// SPDX-License-Identifier: MPL-2.0

//! Versioned, bounded local transport for bundled Runyte clients.

use std::{
    fs::{self, OpenOptions},
    io::{self, Read as _},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::{
    net::{UnixListener, UnixStream, unix::OwnedReadHalf, unix::OwnedWriteHalf},
    sync::{Semaphore, mpsc, oneshot},
};

use crate::{app::FrameGeometry, external_open, user_paths::system_home_directory};

pub use crate::protocol::{
    CLIENT_VERSION, ClientKind, ClientRequest, ClientRole, FeatureGroup, HostResponse,
    MAX_FEATURE_GROUPS, TransportChange, decode_path, encode_path,
};

#[cfg(test)]
use super::accept::Starved;
use super::accept::{Accept, Acceptor};
#[cfg(test)]
use super::transport_shared::{
    CONNECTION_WRITE_STALL, MAX_MESSAGE_BYTES, RESPONSE_CAPACITY, request_allowed_for_role,
    write_message_with_timeout,
};
use super::transport_shared::{
    FrameCoalescer, MAX_HOST_MESSAGE_BYTES, MessageReader, serve_connection, write_client_message,
    write_message,
};
pub use super::transport_shared::{
    ResponseReceiver, ResponseSender, ServerEvent, TransportFailureCause, response_channel,
};

pub const PROTOCOL_VERSION: u32 = crate::protocol::VERSION;
const EVENT_CAPACITY: usize = 64;
/// A local host normally has one interactive connection and a handful of
/// short-lived control connections. Bounding accepted peers prevents a burst
/// of incomplete handshakes from retaining one task and framing buffer each.
const MAX_CONNECTIONS: usize = 16;
/// How long one connection past that limit waits for another to end. A host that
/// was suspended finds every connection made meanwhile at once, mostly from
/// clients that have given up, and must not turn away the one still waiting
/// among them. Longer than a client may take to say what it wants. Once one has
/// waited in vain, the next are refused at once until a connection ends, so that
/// a host that stays full does not leave them queued.
const CONNECTION_SLOT_WAIT: Duration = Duration::from_secs(3);
const HOST_ID_LENGTH: usize = crate::workspace::WORKSPACE_ID_LENGTH;
#[cfg(test)]
pub(crate) use super::session_name::MAX_HOST_NAME_BYTES;
pub(super) use super::session_name::validate_host_name;
const MAX_METADATA_BYTES: usize = 64 * 1024;
const MAX_STORED_NAME_BYTES: usize = 1024;
pub(super) const MAX_PERSISTED_PATH_BYTES: usize = 4 * 1024;
const MAX_REGISTERED_HOSTS: usize = 1024;
/// How long discovery waits for an endpoint to accept a probe connection. The
/// same bound as registry discovery uses: long enough for a busy host, short
/// enough that listing a directory of workspaces stays interactive.
const PUBLISHED_HOST_PROBE: Duration = Duration::from_millis(250);

#[cfg(unix)]
fn socket_path_capacity() -> usize {
    // `sockaddr_un` is a plain C address struct; its all-zero representation
    // is valid and lets this build read the target platform's `sun_path` size.
    let address = unsafe { std::mem::zeroed::<libc::sockaddr_un>() };
    address.sun_path.len().saturating_sub(1)
}

fn effective_uid() -> u32 {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() }
}

fn short_runtime_base() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("RUNYTE_TEST_SOCKET_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return path;
    }
    PathBuf::from(format!("/tmp/runyte-{}", effective_uid()))
}

fn short_endpoint_directory(
    base: &Path,
    location: &crate::workspace_state::StateLocation,
) -> PathBuf {
    let state = location.as_path();
    let namespace = state.parent().and_then(Path::parent).unwrap_or(state);
    let namespace = crate::hash::sha256_hex(&crate::native_path::encode_path(namespace));
    base.join(&namespace[..crate::workspace::WORKSPACE_ID_LENGTH])
        .join(state.file_name().unwrap_or_default())
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EndpointMetadata {
    pub protocol: u32,
    pub pid: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    pub project_root_bytes: Vec<u8>,
    pub socket_bytes: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out_of_tree_state_bytes: Option<Vec<u8>>,
}

/// What an endpoint file publishes about the host holding it, read without a
/// handshake. A host of another protocol version can be described this way but
/// never spoken to, so this carries only what listing and stopping need.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedHost {
    pub id: String,
    pub name: Option<String>,
    pub pid: u32,
    pub protocol: u32,
    pub project_root: PathBuf,
}

impl PublishedHost {
    pub fn speaks_current_protocol(&self) -> bool {
        self.protocol == PROTOCOL_VERSION
    }
}

/// A running host whose protocol this build cannot speak.
///
/// It is a type rather than a message because callers act on it: `--wait` has
/// to tell "cannot speak to this host" apart from "no host is there" before it
/// decides whether starting one is safe, and `--session-stop` has to fall
/// back to stopping it without a handshake. Both decisions once depended on
/// matching the word "incompatible" in the error text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IncompatibleHost {
    pub protocol: u32,
    pub pid: u32,
    pub project_root: PathBuf,
}

impl std::fmt::Display for IncompatibleHost {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "workspace host protocol {} is incompatible with client protocol {}; \
             process {} is still running it, so stop it with `runyte --session-stop {}`",
            self.protocol,
            PROTOCOL_VERSION,
            self.pid,
            self.project_root.display()
        )
    }
}

impl std::error::Error for IncompatibleHost {}

#[derive(Clone, Debug)]
pub struct LocalEndpoint {
    directory: PathBuf,
    metadata: PathBuf,
    socket: PathBuf,
    project_root: PathBuf,
    id: String,
    registry: Option<PathBuf>,
    secondary_registry: Option<PathBuf>,
    /// Owner-wide discovery used only by explicit all-namespace lifecycle
    /// operations. It never participates in ordinary session selection or
    /// name allocation, so deliberately isolated namespaces stay isolated.
    inventory_registry: InventoryRegistry,
    /// Integration-only ownership carried by explicitly injected endpoints.
    /// Detached children inherit it so abrupt test-runner termination retires
    /// them just like foreground test hosts.
    test_supervisor: Option<u32>,
    name_file: Option<PathBuf>,
    runtime_root: Option<PathBuf>,
    state_location: crate::workspace_state::StateLocation,
}

struct EndpointPublication {
    registry: Option<PathBuf>,
    secondary_registry: Option<PathBuf>,
    inventory_registry: InventoryRegistry,
    test_supervisor: Option<u32>,
    runtime_root: Option<PathBuf>,
}

#[derive(Clone, Debug)]
enum InventoryRegistry {
    Disabled,
    ResolveForPublication(std::sync::Arc<std::sync::OnceLock<Option<PathBuf>>>),
    Exact(PathBuf),
}

impl InventoryRegistry {
    fn resolve_for_publication() -> Self {
        Self::ResolveForPublication(std::sync::Arc::new(std::sync::OnceLock::new()))
    }

    fn resolve(&self) -> Result<Option<PathBuf>> {
        self.resolve_with(all_hosts_registry_root)
    }

    fn resolve_with(
        &self,
        resolver: impl FnOnce() -> Result<Option<PathBuf>>,
    ) -> Result<Option<PathBuf>> {
        match self {
            Self::Disabled => Ok(None),
            Self::Exact(path) => Ok(Some(path.clone())),
            Self::ResolveForPublication(resolved) => {
                if let Some(path) = resolved.get() {
                    return Ok(path.clone());
                }
                let path = resolver()?;
                let _ = resolved.set(path.clone());
                Ok(path)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct RegisteredHost {
    pub id: String,
    pub name: Option<String>,
    pub pid: u32,
    pub protocol: u32,
    pub project_root: PathBuf,
    endpoint: LocalEndpoint,
}

impl RegisteredHost {
    pub fn display_id(&self) -> &str {
        &self.id
    }

    pub fn endpoint(&self) -> &LocalEndpoint {
        &self.endpoint
    }

    pub fn speaks_current_protocol(&self) -> bool {
        self.protocol == PROTOCOL_VERSION
    }
}

impl LocalEndpoint {
    /// Discovers the per-workspace endpoint, preferring a valid user runtime
    /// directory and falling back to the configured workspace runtime root.
    pub fn discover(state_root: &Path, project_root: &Path) -> Result<Self> {
        // Legacy path consumers use the same placement decision as startup.
        let selected =
            crate::project_root::resolve_state_location(project_root, Path::new(".runyte"));
        let location = if selected.as_path() == state_root {
            selected
        } else {
            crate::workspace_state::StateLocation::InTree(state_root.to_owned())
        };
        Self::discover_location(&location, project_root)
    }

    pub fn discover_location(
        location: &crate::workspace_state::StateLocation,
        project_root: &Path,
    ) -> Result<Self> {
        Self::discover_location_impl(
            location,
            project_root,
            std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .as_deref(),
            &short_runtime_base(),
            true,
        )
    }

    /// Explicit roots keep tests away from account-wide runtime directories.
    pub fn discover_location_with(
        location: &crate::workspace_state::StateLocation,
        project_root: &Path,
        runtime: Option<&Path>,
        short_base: &Path,
    ) -> Result<Self> {
        Self::discover_location_impl(location, project_root, runtime, short_base, false)
    }

    fn discover_location_impl(
        location: &crate::workspace_state::StateLocation,
        project_root: &Path,
        runtime: Option<&Path>,
        short_base: &Path,
        account_registries: bool,
    ) -> Result<Self> {
        let fallback_registry = || {
            if account_registries {
                usable_fallback_registry_root()
            } else {
                Some(short_base.join("hosts"))
            }
        };
        let inventory = || {
            if account_registries {
                InventoryRegistry::resolve_for_publication()
            } else {
                InventoryRegistry::Exact(short_base.join("all-hosts"))
            }
        };
        let state_root = location.as_path();
        if let Some(runtime) = runtime.filter(|runtime| {
            prepare_runtime_root(runtime)
                && (!matches!(
                    location,
                    crate::workspace_state::StateLocation::OutOfTree(_)
                ) || runtime
                    .join("runyte")
                    .join(workspace_id(project_root))
                    .join("workspace.sock")
                    .as_os_str()
                    .as_encoded_bytes()
                    .len()
                    <= socket_path_capacity())
        }) {
            let runyte = runtime.join("runyte");
            let id = workspace_id(project_root);
            let runtime_registry = runyte.join("hosts");
            let registry = fallback_registry();
            let mut endpoint = Self::at_directory(
                runyte.join(&id),
                state_root,
                project_root,
                EndpointPublication {
                    registry: registry.clone().or_else(|| Some(runtime_registry.clone())),
                    secondary_registry: registry.map(|_| runtime_registry),
                    inventory_registry: inventory(),
                    test_supervisor: (!account_registries).then(std::process::id),
                    runtime_root: Some(runtime.to_path_buf()),
                },
            )?;
            endpoint.state_location = location.clone();
            return Ok(endpoint);
        }
        if let crate::workspace_state::StateLocation::OutOfTree(_) = location {
            let directory = short_endpoint_directory(short_base, location);
            // Validate each private boundary before the transport creates its
            // files. No foreign-writable directory is silently repaired.
            for path in [
                directory.parent().and_then(Path::parent),
                directory.parent(),
                Some(directory.as_path()),
            ]
            .into_iter()
            .flatten()
            {
                crate::private_storage::Directory::open_private_checked(path)?;
            }
            let mut endpoint = Self::at_directory_with_socket(
                directory,
                state_root,
                project_root,
                "s",
                EndpointPublication {
                    registry: fallback_registry(),
                    secondary_registry: None,
                    inventory_registry: inventory(),
                    test_supervisor: (!account_registries).then(std::process::id),
                    runtime_root: None,
                },
            )?;
            endpoint.state_location = location.clone();
            return Ok(endpoint);
        }
        Self::at_directory(
            state_root.join("host"),
            state_root,
            project_root,
            EndpointPublication {
                registry: fallback_registry(),
                secondary_registry: None,
                inventory_registry: inventory(),
                test_supervisor: (!account_registries).then(std::process::id),
                runtime_root: None,
            },
        )
    }

    /// Discovers the endpoint against an explicit user runtime directory.
    ///
    /// This convenience route still resolves production home placement.
    /// Fixtures use [`Self::discover_in_tree_with_runtime`] for a known in-tree
    /// path or [`Self::discover_location_with`] for an injected placement.
    pub fn discover_with_runtime(
        state_root: &Path,
        project_root: &Path,
        runtime: Option<&Path>,
    ) -> Result<Self> {
        let selected =
            crate::project_root::resolve_state_location(project_root, Path::new(".runyte"));
        if matches!(
            selected,
            crate::workspace_state::StateLocation::OutOfTree(_)
        ) && selected.as_path() == state_root
        {
            return Self::discover_location_with(
                &selected,
                project_root,
                runtime,
                &short_runtime_base(),
            );
        }
        Self::discover_in_tree_with_runtime(state_root, project_root, runtime)
    }

    /// Explicit placement for callers with an injected in-tree fixture. This
    /// never resolves account homes, per-user state, or environment storage.
    pub fn discover_in_tree_with_runtime(
        state_root: &Path,
        project_root: &Path,
        runtime: Option<&Path>,
    ) -> Result<Self> {
        if let Some(runtime) = runtime.filter(|runtime| prepare_runtime_root(runtime)) {
            let runyte = runtime.join("runyte");
            let id = workspace_id(project_root);
            return Self::at_directory(
                runyte.join(&id),
                state_root,
                project_root,
                EndpointPublication {
                    registry: Some(runyte.join("hosts")),
                    secondary_registry: None,
                    inventory_registry: InventoryRegistry::Exact(runyte.join("all-hosts")),
                    test_supervisor: Some(std::process::id()),
                    runtime_root: Some(runtime.to_path_buf()),
                },
            );
        }
        Self::new(state_root, project_root)
    }

    /// A captured placement with an explicit runtime selection. Keep the
    /// caller's placement instead of repeating home/account discovery.
    pub(crate) fn discover_selected_with_runtime(
        location: &crate::workspace_state::StateLocation,
        project: &Path,
        runtime: Option<&Path>,
    ) -> Result<Self> {
        match location {
            crate::workspace_state::StateLocation::InTree(state) => {
                Self::discover_in_tree_with_runtime(state, project, runtime)
            }
            crate::workspace_state::StateLocation::OutOfTree(_) => {
                Self::discover_location_with(location, project, runtime, &short_runtime_base())
            }
        }
    }

    pub fn new(state_root: &Path, project_root: &Path) -> Result<Self> {
        Self::at_directory(
            state_root.join("host"),
            state_root,
            project_root,
            EndpointPublication {
                registry: None,
                secondary_registry: None,
                inventory_registry: InventoryRegistry::Disabled,
                test_supervisor: None,
                runtime_root: None,
            },
        )
    }

    fn at_directory(
        directory: PathBuf,
        state_root: &Path,
        project_root: &Path,
        publication: EndpointPublication,
    ) -> Result<Self> {
        Self::at_directory_with_socket(
            directory,
            state_root,
            project_root,
            "workspace.sock",
            publication,
        )
    }

    fn at_directory_with_socket(
        directory: PathBuf,
        state_root: &Path,
        project_root: &Path,
        socket_name: &str,
        publication: EndpointPublication,
    ) -> Result<Self> {
        let socket = directory.join(socket_name);
        let id = workspace_id(project_root);
        #[cfg(unix)]
        ensure!(
            socket.as_os_str().as_encoded_bytes().len() <= socket_path_capacity(),
            "workspace host socket path is too long: {}; configure a shorter workspace.state path",
            socket.display()
        );
        Ok(Self {
            metadata: directory.join("endpoint.json"),
            directory,
            socket,
            project_root: project_root.to_path_buf(),
            name_file: Some(state_root.join("host-names").join(format!("{id}.json"))),
            id,
            registry: publication.registry,
            secondary_registry: publication.secondary_registry,
            inventory_registry: publication.inventory_registry,
            test_supervisor: publication.test_supervisor,
            runtime_root: publication.runtime_root,
            state_location: crate::workspace_state::StateLocation::InTree(state_root.to_owned()),
        })
    }

    pub fn from_parent_metadata(path: &Path) -> Result<Self> {
        verify_private(path, false)?;
        let metadata = read_endpoint_metadata(path, "parent host endpoint")?;
        let endpoint = Self::from_registered(&metadata, path)?;
        ensure!(
            endpoint.metadata() == path,
            "parent context does not identify the host endpoint"
        );
        endpoint.verify_for_connect()?;
        Ok(endpoint)
    }

    fn from_registered(metadata: &EndpointMetadata, registration: &Path) -> Result<Self> {
        let project_root = decode_path(metadata.project_root_bytes.clone())?;
        let socket = decode_path(metadata.socket_bytes.clone())?;
        ensure!(
            socket.is_absolute(),
            "registered host socket is not absolute"
        );
        let directory = socket
            .parent()
            .context("registered host socket has no parent directory")?
            .to_path_buf();
        ensure!(
            metadata.id == workspace_id(&project_root),
            "registered host identity does not match its project directory"
        );
        let runtime_root = directory
            .parent()
            .filter(|runyte| runyte.file_name().is_some_and(|name| name == "runyte"))
            .filter(|_| {
                directory
                    .file_name()
                    .is_some_and(|name| name == metadata.id.as_str())
            })
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let registry = registration
            .parent()
            .context("host registration has no registry directory")?
            .to_path_buf();
        let inventory_row = registration
            .file_name()
            .is_some_and(|name| name == inventory_registration_file_name(metadata).as_str());
        Ok(Self {
            metadata: directory.join("endpoint.json"),
            directory: directory.clone(),
            socket,
            project_root,
            id: metadata.id.clone(),
            registry: (!inventory_row).then_some(registry.clone()),
            secondary_registry: None,
            inventory_registry: if inventory_row {
                InventoryRegistry::Exact(registry)
            } else {
                // Reconstructed local endpoints are used for discovery and
                // lifecycle requests, never publication. The owning host
                // removes its broad row during graceful shutdown; an abrupt
                // stop is retired by the next explicit broad scan.
                InventoryRegistry::Disabled
            },
            test_supervisor: None,
            name_file: None,
            runtime_root,
            state_location: match &metadata.out_of_tree_state_bytes {
                Some(bytes) => {
                    crate::workspace_state::StateLocation::OutOfTree(decode_path(bytes.clone())?)
                }
                None => crate::workspace_state::StateLocation::InTree(directory.clone()),
            },
        })
    }

    #[cfg(any(test, debug_assertions))]
    pub(crate) fn state_location(&self) -> &crate::workspace_state::StateLocation {
        &self.state_location
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    pub fn runtime_root(&self) -> Option<&Path> {
        self.runtime_root.as_deref()
    }

    pub(crate) fn inventory_registry(&self) -> Option<&Path> {
        match &self.inventory_registry {
            InventoryRegistry::Exact(path) => Some(path),
            InventoryRegistry::ResolveForPublication(resolved) => {
                resolved.get().and_then(Option::as_deref)
            }
            InventoryRegistry::Disabled => None,
        }
    }

    pub(crate) fn test_supervisor(&self) -> Option<u32> {
        self.test_supervisor
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn metadata(&self) -> &Path {
        &self.metadata
    }

    /// Reports whether this endpoint has a listener that is accepting
    /// connections. A `false` result is reserved for an absent endpoint or a
    /// conclusively stale socket whose recorded process is no longer alive.
    pub async fn listener_is_live(&self) -> Result<bool> {
        if !self.socket.exists() {
            return Ok(false);
        }
        verify_private(&self.socket, false)?;
        match UnixStream::connect(&self.socket).await {
            Ok(_) => Ok(true),
            Err(error) if is_conclusive_stale(&error) => {
                ensure!(
                    !self.recorded_host_is_alive()?,
                    "workspace host process is still alive but its endpoint is not accepting connections; refusing unsafe stale recovery"
                );
                Ok(false)
            }
            Err(error) => Err(error).with_context(|| {
                format!(
                    "cannot determine whether workspace host {} is healthy; endpoint was left intact",
                    self.socket.display()
                )
            }),
        }
    }

    pub async fn bind(&self) -> Result<UnixListener> {
        self.bind_with_before_identity_lock(|| Ok(())).await
    }

    async fn bind_with_before_identity_lock(
        &self,
        before_identity_lock: impl FnOnce() -> Result<()>,
    ) -> Result<UnixListener> {
        before_identity_lock()?;
        let identity_lock = self.lock_identity()?;
        // A retiring host may clean up again when LocalServer drops, after
        // restart has already observed its unpublished endpoint. Preparing
        // outside this lock lets that cleanup remove the replacement's empty
        // directory before bind creates its socket.
        self.prepare_directory()?;
        self.ensure_no_registered_host()?;
        if self.socket.exists() {
            if self.listener_is_live().await? {
                bail!(
                    "a workspace host is already listening at {}",
                    self.socket.display()
                );
            }
            self.remove_stale_unlocked()?;
        }
        // `bind` creates the socket with the ambient umask, so narrowing the
        // umask first means it is never briefly group- or world-accessible.
        // The 0o700 parent directory verified above is the primary barrier;
        // this closes the window behind it.
        let listener = {
            let _umask = UmaskGuard::narrow();
            UnixListener::bind(&self.socket)
                .with_context(|| format!("cannot bind workspace host {}", self.socket.display()))?
        };
        if let Err(error) = set_mode(&self.socket, 0o600) {
            drop(listener);
            let _ = remove_if_exists(&self.socket);
            return Err(error);
        }
        let name = match self.load_stored_name() {
            Ok(name) => name,
            Err(error) => {
                drop(listener);
                let _ = remove_if_exists(&self.socket);
                return Err(error);
            }
        };
        let name_lock = match name.as_deref() {
            Some(_) => match PrivateFileLock::acquire(
                self.registry.as_deref(),
                self.secondary_registry.as_deref(),
                self.name_file.as_deref().and_then(Path::parent),
                ".host-names.lock",
                "session name",
            ) {
                Ok(lock) => Some(lock),
                Err(error) => {
                    drop(listener);
                    let _ = remove_if_exists(&self.socket);
                    return Err(error);
                }
            },
            None => None,
        };
        if let Some(name) = name.as_deref()
            && let Err(error) = ensure_host_name_available(
                name,
                &self.id,
                self.registry.as_deref(),
                self.secondary_registry.as_deref(),
            )
        {
            drop(name_lock);
            drop(listener);
            let _ = remove_if_exists(&self.socket);
            return Err(error);
        }
        let metadata = EndpointMetadata {
            protocol: PROTOCOL_VERSION,
            pid: std::process::id(),
            id: self.id.clone(),
            name,
            project_root_bytes: encode_path(&self.project_root),
            socket_bytes: encode_path(&self.socket),
            out_of_tree_state_bytes: match &self.state_location {
                crate::workspace_state::StateLocation::OutOfTree(path) => Some(encode_path(path)),
                _ => None,
            },
        };
        if let Err(error) = self.publish_metadata(&metadata) {
            drop(name_lock);
            let _ = self.remove_registrations_if_matches(Some(std::process::id()));
            drop(identity_lock);
            drop(listener);
            let _ = remove_if_exists(&self.socket);
            let _ = remove_if_exists(&self.metadata);
            return Err(error);
        }
        drop(name_lock);
        drop(identity_lock);
        Ok(listener)
    }

    pub fn verify_for_connect(&self) -> Result<EndpointMetadata> {
        let metadata = self.read_metadata_for_connect()?;
        self.verify_metadata_identity(&metadata)?;
        Ok(metadata)
    }

    fn verify_compatible_for_connect(&self) -> Result<EndpointMetadata> {
        let metadata = self.read_metadata_for_connect()?;
        if metadata.protocol != PROTOCOL_VERSION {
            // Liveness decides which refusal this is. A host that is still
            // running owns its endpoint and must not be displaced, so it is
            // reported as incompatible. One that has already exited left
            // nothing but files, and refusing on the protocol alone would make
            // that leftover permanent: no code below this point ever runs to
            // notice the process is gone, so the endpoint could never be
            // cleared or replaced. Reporting it as stale hands it to the
            // ordinary recovery every caller already performs.
            ensure!(
                process_is_alive(metadata.pid)?,
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "workspace host endpoint was left behind by a host that is no longer running",
                )
            );
            return Err(anyhow::Error::new(IncompatibleHost {
                protocol: metadata.protocol,
                pid: metadata.pid,
                project_root: self.project_root.clone(),
            }));
        }
        self.verify_metadata_identity(&metadata)?;
        Ok(metadata)
    }

    /// Reads what this endpoint publishes without requiring a protocol this
    /// build can speak.
    ///
    /// [`Self::verify_compatible_for_connect`] is the connecting client's view
    /// and refuses anything it could not talk to. Discovery needs the opposite:
    /// something has to be able to see a host of another version in order to
    /// list it or stop it, and the host registry cannot, because it only keeps
    /// entries whose identity this build's metadata shape can validate.
    ///
    /// `None` means no host is there: no endpoint, an unreadable one, a
    /// recorded process that has exited, or a socket that no longer accepts
    /// connections.
    pub fn published_host(&self) -> Result<Option<PublishedHost>> {
        if !self.metadata.exists() || !self.socket.exists() {
            return Ok(None);
        }
        let Ok(metadata) = self.read_metadata_for_connect() else {
            return Ok(None);
        };
        if metadata.project_root_bytes != encode_path(&self.project_root)
            || metadata.socket_bytes != encode_path(&self.socket)
            || !process_is_alive(metadata.pid)?
        {
            return Ok(None);
        }
        match probe_unix_socket(&self.socket, PUBLISHED_HOST_PROBE) {
            Ok(Some(true)) => {}
            // A timeout is not proof of death, but it is also not something a
            // listing can report as reachable, so both stay silent here.
            _ => return Ok(None),
        }
        Ok(Some(PublishedHost {
            id: self.id.clone(),
            // Pre-identity metadata carries no name, so the workspace shows
            // under its directory until a current host republishes one.
            name: metadata.name,
            pid: metadata.pid,
            protocol: metadata.protocol,
            project_root: self.project_root.clone(),
        }))
    }

    /// The process listening at this endpoint, as the kernel names it. Metadata
    /// in a directory shared with a container can name another one.
    pub(crate) async fn listening_process(&self) -> Option<u32> {
        let stream = UnixStream::connect(&self.socket).await.ok()?;
        socket_peer_process(&stream).filter(|pid| *pid > 0)
    }

    /// Removes the endpoint left behind by `pid`, which must be the process
    /// this endpoint still records. Anything published by another process is
    /// left alone, so a replacement host that bound between the caller's
    /// decision and this call keeps its endpoint.
    pub fn clear_published_host(&self, pid: u32) -> Result<()> {
        let _identity_lock = self.lock_identity()?;
        if self.metadata.exists() {
            let metadata = self.read_metadata_for_connect()?;
            ensure!(
                metadata.pid == pid,
                "workspace host endpoint now belongs to another process"
            );
        }
        remove_if_exists(&self.socket)?;
        remove_if_exists(&self.metadata)?;
        self.remove_registrations_if_matches(Some(pid))?;
        remove_empty_directory(&self.directory)?;
        Ok(())
    }

    fn read_metadata_for_connect(&self) -> Result<EndpointMetadata> {
        use std::os::unix::fs::FileTypeExt;
        verify_private(&self.directory, true)?;
        verify_private(&self.metadata, false)?;
        verify_private(&self.socket, false)?;
        ensure!(
            fs::symlink_metadata(&self.metadata)?.is_file(),
            "workspace host metadata is not a regular file"
        );
        ensure!(
            fs::symlink_metadata(&self.socket)?.file_type().is_socket(),
            "workspace host endpoint is not a Unix-domain socket"
        );
        let metadata = read_endpoint_metadata(&self.metadata, "host metadata")?;
        Ok(metadata)
    }

    fn verify_metadata_identity(&self, metadata: &EndpointMetadata) -> Result<()> {
        ensure!(metadata.id == self.id, "workspace host identity changed");
        ensure!(
            metadata.project_root_bytes == encode_path(&self.project_root),
            "workspace host metadata belongs to a different project"
        );
        ensure!(
            metadata.socket_bytes == encode_path(&self.socket),
            "workspace host socket identity changed"
        );
        Ok(())
    }

    fn remove_stale_unlocked(&self) -> Result<()> {
        remove_if_exists(&self.socket)?;
        remove_if_exists(&self.metadata)?;
        self.remove_registrations_if_matches(None)?;
        Ok(())
    }

    pub fn cleanup(&self) -> Result<()> {
        let _identity_lock = self.lock_identity()?;
        let pid = std::process::id();
        let owns_endpoint = self.endpoint_metadata_matches(Some(pid))?;
        let owns_registration = self.registrations_match(Some(pid))?;
        if owns_endpoint || owns_registration {
            remove_if_exists(&self.socket)?;
            remove_if_exists(&self.metadata)?;
        }
        self.remove_registrations_if_matches(Some(pid))?;
        remove_empty_directory(&self.directory)?;
        Ok(())
    }

    pub fn rename(&self, name: &str) -> Result<()> {
        validate_host_name(name)?;
        let _name_lock = PrivateFileLock::acquire(
            self.registry.as_deref(),
            self.secondary_registry.as_deref(),
            self.name_file.as_deref().and_then(Path::parent),
            ".host-names.lock",
            "session name",
        )?;
        ensure_host_name_available(
            name,
            &self.id,
            self.registry.as_deref(),
            self.secondary_registry.as_deref(),
        )?;
        let mut metadata = self.verify_for_connect()?;
        let previous_metadata = metadata.clone();
        let previous_name = metadata.name.clone();
        metadata.name = Some(name.to_owned());

        self.write_stored_name(name)?;
        if let Err(error) = self.publish_metadata(&metadata) {
            let _ = self.publish_metadata(&previous_metadata);
            let _ = self.restore_stored_name(previous_name.as_deref());
            return Err(error);
        }
        Ok(())
    }

    /// Persists an automatically allocated name without replacing a name the
    /// person explicitly chose for this workspace.
    pub fn store_name_if_absent(&self, name: &str) -> Result<()> {
        validate_host_name(name)?;
        let _name_lock = PrivateFileLock::acquire(
            self.registry.as_deref(),
            self.secondary_registry.as_deref(),
            self.name_file.as_deref().and_then(Path::parent),
            ".host-names.lock",
            "session name",
        )?;
        if self.load_stored_name()?.is_some() {
            return Ok(());
        }
        ensure_host_name_available(
            name,
            &self.id,
            self.registry.as_deref(),
            self.secondary_registry.as_deref(),
        )?;
        self.write_stored_name(name)
    }

    fn publish_metadata(&self, metadata: &EndpointMetadata) -> Result<()> {
        validate_metadata_fields(metadata)?;
        self.verify_metadata_identity(metadata)?;
        for path in self.registration_paths(metadata)? {
            prepare_private_directory(path.parent().expect("registration has a parent"))?;
            write_json_atomic(&path, metadata)?;
        }
        // Endpoint metadata is the readiness marker used by startup and
        // connection paths. Publish it only after every registry row so that
        // observing a ready endpoint also means a concurrent session listing
        // can discover it. A registry reader that arrives earlier is safe: it
        // already rejects a row until this endpoint metadata exists.
        write_json_atomic(&self.metadata, metadata)?;
        Ok(())
    }

    fn endpoint_metadata_matches(&self, expected_pid: Option<u32>) -> Result<bool> {
        let metadata = match read_endpoint_metadata(&self.metadata, "host metadata") {
            Ok(metadata) => metadata,
            Err(error) if is_not_found(&error) => return Ok(false),
            Err(error) => return Err(error),
        };
        Ok(self.metadata_matches(&metadata, expected_pid))
    }

    fn registrations_match(&self, expected_pid: Option<u32>) -> Result<bool> {
        let metadata = EndpointMetadata {
            protocol: PROTOCOL_VERSION,
            pid: expected_pid.unwrap_or_else(std::process::id),
            id: self.id.clone(),
            name: None,
            project_root_bytes: encode_path(&self.project_root),
            socket_bytes: encode_path(&self.socket),
            out_of_tree_state_bytes: match &self.state_location {
                crate::workspace_state::StateLocation::OutOfTree(path) => Some(encode_path(path)),
                _ => None,
            },
        };
        for path in self.registration_paths(&metadata)? {
            let metadata = match read_endpoint_metadata(&path, "host registry entry") {
                Ok(metadata) => metadata,
                Err(error) if is_not_found(&error) => continue,
                Err(error) => return Err(error),
            };
            if self.metadata_matches(&metadata, expected_pid) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn remove_registrations_if_matches(&self, expected_pid: Option<u32>) -> Result<()> {
        let metadata = EndpointMetadata {
            protocol: PROTOCOL_VERSION,
            pid: expected_pid.unwrap_or_else(std::process::id),
            id: self.id.clone(),
            name: None,
            project_root_bytes: encode_path(&self.project_root),
            socket_bytes: encode_path(&self.socket),
            out_of_tree_state_bytes: match &self.state_location {
                crate::workspace_state::StateLocation::OutOfTree(path) => Some(encode_path(path)),
                _ => None,
            },
        };
        for path in self.registration_paths(&metadata)? {
            let metadata = match read_endpoint_metadata(&path, "host registry entry") {
                Ok(metadata) => metadata,
                Err(error) if is_not_found(&error) => continue,
                Err(error) => return Err(error),
            };
            if self.metadata_matches(&metadata, expected_pid) {
                remove_if_exists(&path)?;
            }
        }
        Ok(())
    }

    fn metadata_matches(&self, metadata: &EndpointMetadata, expected_pid: Option<u32>) -> bool {
        metadata.id == self.id
            && metadata.project_root_bytes == encode_path(&self.project_root)
            && metadata.socket_bytes == encode_path(&self.socket)
            && expected_pid.is_none_or(|pid| metadata.pid == pid)
    }

    fn registration_paths(&self, metadata: &EndpointMetadata) -> Result<Vec<PathBuf>> {
        let mut paths = [self.registry.as_ref(), self.secondary_registry.as_ref()]
            .into_iter()
            .flatten()
            .map(|registry| registry.join(format!("{}.json", self.id)))
            .collect::<Vec<_>>();
        let inventory = self.inventory_registry.resolve()?;
        if let Some(inventory) = inventory.as_deref() {
            paths.push(inventory.join(inventory_registration_file_name(metadata)));
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    fn lock_identity(&self) -> Result<PrivateFileLock> {
        PrivateFileLock::acquire(
            self.registry.as_deref(),
            self.secondary_registry.as_deref(),
            self.name_file.as_deref().and_then(Path::parent),
            &format!(".host-{}.lock", self.id),
            "host identity",
        )
    }

    fn ensure_no_registered_host(&self) -> Result<()> {
        let mut roots = registry_roots_with(self.registry.as_deref());
        if let Some(registry) = self.secondary_registry.as_deref()
            && !roots.iter().any(|root| root == registry)
        {
            roots.push(registry.to_path_buf());
        }
        if let Some(host) = registered_hosts_in(&roots)?
            .into_iter()
            .find(|host| host.id == self.id)
        {
            bail!(
                "a workspace host for {} is already running at {}",
                self.project_root.display(),
                host.endpoint.socket().display()
            );
        }
        Ok(())
    }

    fn load_stored_name(&self) -> Result<Option<String>> {
        let Some(path) = self.name_file.as_ref() else {
            return Ok(None);
        };
        if !path.exists() {
            return Ok(None);
        }
        verify_private(path, false)?;
        let bytes = read_bounded_file(path, MAX_STORED_NAME_BYTES, "stored session name")?;
        let name: String = serde_json::from_slice(&bytes)
            .with_context(|| format!("malformed stored session name {}", path.display()))?;
        validate_host_name(&name)?;
        Ok(Some(name))
    }

    fn write_stored_name(&self, name: &str) -> Result<()> {
        let path = self
            .name_file
            .as_ref()
            .context("selected host has no persistent name location")?;
        let parent = path
            .parent()
            .context("session name location has no parent directory")?;
        prepare_private_directory(parent)?;
        write_json_atomic(path, &name)
    }

    fn restore_stored_name(&self, name: Option<&str>) -> Result<()> {
        match name {
            Some(name) => self.write_stored_name(name),
            None => {
                if let Some(path) = self.name_file.as_ref() {
                    remove_if_exists(path)?;
                }
                Ok(())
            }
        }
    }

    fn prepare_directory(&self) -> Result<()> {
        // Bind holds the identity lock against retiring-host cleanup while
        // creating and verifying the directory through socket publication.
        prepare_private_directory(&self.directory)
    }

    fn recorded_host_is_alive(&self) -> Result<bool> {
        if !self.metadata.exists() {
            return Ok(false);
        }
        verify_private(&self.metadata, false)?;
        let metadata = read_endpoint_metadata(&self.metadata, "host metadata")?;
        process_is_alive(metadata.pid)
    }
}

pub fn registered_hosts() -> Result<Vec<RegisteredHost>> {
    registered_hosts_in(&registry_roots())
}

/// Enumerates every live host that opted into the owner-wide inventory.
///
/// Current-namespace roots are included as a compatibility path for hosts
/// started by an older build which did not publish the additional row.
pub fn registered_hosts_all_namespaces() -> Result<Vec<RegisteredHost>> {
    registered_hosts_in(&all_registry_roots()?)
}

pub(super) fn registered_hosts_in(roots: &[PathBuf]) -> Result<Vec<RegisteredHost>> {
    let mut hosts = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for registry in roots {
        if !registry.exists() {
            continue;
        }
        verify_private(registry, true)?;
        let directory = fs::read_dir(registry)
            .with_context(|| format!("cannot read host registry {}", registry.display()))?;
        let mut entries = Vec::new();
        for entry in directory {
            let entry = entry?;
            if entry
                .path()
                .extension()
                .and_then(|extension| extension.to_str())
                != Some("json")
            {
                continue;
            }
            ensure!(
                entries.len() < MAX_REGISTERED_HOSTS,
                "host registry {} contains more than {MAX_REGISTERED_HOSTS} entries",
                registry.display()
            );
            entries.push(entry);
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            if verify_private(&path, false).is_err() {
                continue;
            }
            if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                continue;
            }
            let metadata = match read_endpoint_metadata(&path, "host registry entry") {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            if validate_registered_metadata(&metadata, &path).is_err() {
                continue;
            }
            let Ok(endpoint) = LocalEndpoint::from_registered(&metadata, &path) else {
                continue;
            };
            let process_visible = process_is_alive(metadata.pid)?;
            let live_metadata = match endpoint.verify_for_connect() {
                Ok(metadata) => metadata,
                // Publication writes the registry row before endpoint metadata
                // because the latter is the readiness marker. A visible
                // process with a missing endpoint can therefore be in the
                // intentional publication window rather than dead.
                // If the PID is not visible, only a conclusively dead socket
                // permits mutation: another PID namespace can hide a live
                // process from `kill(pid, 0)` while its endpoint remains real.
                Err(error) if is_stale_endpoint_error(&error) => {
                    if !process_visible
                        && matches!(
                            probe_unix_socket(endpoint.socket(), Duration::from_millis(250)),
                            Ok(Some(false))
                        )
                    {
                        remove_registration_if_pid_matches(&path, metadata.pid)?;
                    }
                    continue;
                }
                Err(_) => continue,
            };
            if live_metadata.protocol != metadata.protocol
                || live_metadata.pid != metadata.pid
                || live_metadata.id != metadata.id
                || live_metadata.project_root_bytes != metadata.project_root_bytes
                || live_metadata.socket_bytes != metadata.socket_bytes
            {
                continue;
            }
            match probe_unix_socket(endpoint.socket(), Duration::from_millis(250)) {
                Ok(Some(true)) => {}
                Ok(Some(false)) => {
                    // Once endpoint metadata is complete, a refused or absent
                    // socket is conclusive even if the recorded PID has been
                    // reused by an unrelated process. The publication-window
                    // exception above applies only before that readiness
                    // marker exists.
                    remove_registration_if_pid_matches(&path, metadata.pid)?;
                    continue;
                }
                Ok(None) | Err(_) => continue,
                // A saturated or unresponsive endpoint is omitted without
                // deleting its registration. Timeout is not proof of death.
            }
            if !seen.insert((live_metadata.id.clone(), live_metadata.socket_bytes.clone())) {
                continue;
            }
            hosts.push(RegisteredHost {
                id: live_metadata.id,
                name: live_metadata.name,
                pid: live_metadata.pid,
                protocol: live_metadata.protocol,
                project_root: endpoint.project_root.clone(),
                endpoint,
            });
        }
    }
    hosts.sort_by(|left, right| left.project_root.cmp(&right.project_root));
    Ok(hosts)
}

/// Probes a Unix-domain listener without allowing a saturated accept queue to
/// block registry discovery indefinitely. `None` is a timeout, `Some(false)`
/// is conclusive staleness, and `Some(true)` is a completed connection.
fn probe_unix_socket(path: &Path, timeout: Duration) -> Result<Option<bool>> {
    use std::os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    };

    let raw = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    if raw == -1 {
        return Err(io::Error::last_os_error()).context("cannot create workspace probe socket");
    }
    let socket = unsafe { OwnedFd::from_raw_fd(raw) };
    let status_flags = unsafe { libc::fcntl(socket.as_raw_fd(), libc::F_GETFL) };
    if status_flags == -1 {
        return Err(io::Error::last_os_error()).context("cannot inspect workspace probe socket");
    }
    let result = unsafe {
        libc::fcntl(
            socket.as_raw_fd(),
            libc::F_SETFL,
            status_flags | libc::O_NONBLOCK,
        )
    };
    if result == -1 {
        return Err(io::Error::last_os_error()).context("cannot make workspace probe nonblocking");
    }
    let descriptor_flags = unsafe { libc::fcntl(socket.as_raw_fd(), libc::F_GETFD) };
    if descriptor_flags == -1 {
        return Err(io::Error::last_os_error())
            .context("cannot inspect workspace probe descriptor");
    }
    let result = unsafe {
        libc::fcntl(
            socket.as_raw_fd(),
            libc::F_SETFD,
            descriptor_flags | libc::FD_CLOEXEC,
        )
    };
    if result == -1 {
        return Err(io::Error::last_os_error())
            .context("cannot make workspace probe close-on-exec");
    }
    let mut address = unsafe { std::mem::zeroed::<libc::sockaddr_un>() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let bytes = path.as_os_str().as_bytes();
    ensure!(
        bytes.len() <= socket_path_capacity(),
        "workspace host socket path is too long: {}",
        path.display()
    );
    for (target, source) in address.sun_path.iter_mut().zip(bytes.iter().copied()) {
        *target = source as libc::c_char;
    }
    let length = std::mem::offset_of!(libc::sockaddr_un, sun_path) + bytes.len() + 1;
    let result = unsafe {
        libc::connect(
            socket.as_raw_fd(),
            std::ptr::from_ref(&address).cast::<libc::sockaddr>(),
            length as libc::socklen_t,
        )
    };
    if result == 0 {
        return Ok(Some(true));
    }
    let error = io::Error::last_os_error();
    if matches!(
        error.raw_os_error(),
        Some(libc::ENOENT | libc::ECONNREFUSED)
    ) {
        return Ok(Some(false));
    }
    ensure!(
        matches!(error.raw_os_error(), Some(libc::EINPROGRESS | libc::EAGAIN)),
        "cannot probe workspace host {}: {error}",
        path.display()
    );
    let mut descriptor = libc::pollfd {
        fd: socket.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    let milliseconds = timeout.as_millis().min(libc::c_int::MAX as u128) as libc::c_int;
    let polled = unsafe { libc::poll(&mut descriptor, 1, milliseconds) };
    if polled == 0 {
        return Ok(None);
    }
    if polled == -1 {
        return Err(io::Error::last_os_error()).context("cannot poll workspace probe socket");
    }
    let mut socket_error: libc::c_int = 0;
    let mut size = std::mem::size_of_val(&socket_error) as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_ERROR,
            std::ptr::from_mut(&mut socket_error).cast(),
            &mut size,
        )
    };
    if result == -1 {
        return Err(io::Error::last_os_error()).context("cannot inspect workspace probe socket");
    }
    match socket_error {
        0 => Ok(Some(true)),
        libc::ENOENT | libc::ECONNREFUSED => Ok(Some(false)),
        code => Err(io::Error::from_raw_os_error(code))
            .with_context(|| format!("cannot probe workspace host {}", path.display())),
    }
}

/// Removes a stale registry row only when it still names the process the scan
/// inspected. A replacement host may publish the same workspace identity
/// between the liveness check and cleanup.
fn remove_registration_if_pid_matches(path: &Path, expected_pid: u32) -> Result<()> {
    let metadata = match read_endpoint_metadata(path, "host registry entry") {
        Ok(metadata) => metadata,
        Err(error) if is_not_found(&error) => return Ok(()),
        Err(error) => return Err(error),
    };
    if metadata.pid == expected_pid {
        remove_if_exists(path)?;
    }
    Ok(())
}

fn validate_registered_metadata(metadata: &EndpointMetadata, path: &Path) -> Result<()> {
    validate_metadata_fields(metadata)?;
    ensure!(
        metadata.id.len() == HOST_ID_LENGTH
            && metadata.id.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "host registry entry has an invalid ID: {}",
        path.display()
    );
    let expected_file = format!("{}.json", metadata.id);
    let expected_inventory_file = inventory_registration_file_name(metadata);
    ensure!(
        path.file_name().is_some_and(|name| {
            name == expected_file.as_str() || name == expected_inventory_file.as_str()
        }),
        "host registry filename does not match its ID: {}",
        path.display()
    );
    Ok(())
}

fn inventory_registration_file_name(metadata: &EndpointMetadata) -> String {
    let endpoint = &crate::hash::sha256_hex(&metadata.socket_bytes)[..HOST_ID_LENGTH];
    format!("{}-{endpoint}.json", metadata.id)
}

fn validate_metadata_fields(metadata: &EndpointMetadata) -> Result<()> {
    ensure!(
        metadata.pid > 0 && metadata.pid <= libc::pid_t::MAX as u32,
        "host metadata has an invalid PID"
    );
    if !metadata.id.is_empty() {
        ensure!(
            metadata.id.len() == HOST_ID_LENGTH
                && metadata.id.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "host metadata has an invalid ID"
        );
    }
    validate_metadata_path(&metadata.project_root_bytes, "project directory")?;
    validate_metadata_path(&metadata.socket_bytes, "socket path")?;
    if let Some(bytes) = &metadata.out_of_tree_state_bytes {
        validate_metadata_path(bytes, "out-of-tree state path")?;
        let state = decode_path(bytes.clone())?;
        ensure!(
            state.is_absolute()
                && state
                    .file_name()
                    .is_some_and(|name| name == metadata.id.as_str())
                && state
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|name| name == "workspaces"),
            "invalid out-of-tree workspace state location"
        );
    }
    let project_root = decode_path(metadata.project_root_bytes.clone())?;
    let socket = decode_path(metadata.socket_bytes.clone())?;
    ensure!(
        project_root.is_absolute(),
        "host metadata project directory is not absolute"
    );
    ensure!(socket.is_absolute(), "host metadata socket is not absolute");
    #[cfg(unix)]
    ensure!(
        metadata.socket_bytes.len() <= socket_path_capacity(),
        "host metadata socket path is too long"
    );
    if let Some(name) = metadata.name.as_deref() {
        validate_host_name(name)?;
    }
    Ok(())
}

fn validate_metadata_path(bytes: &[u8], description: &str) -> Result<()> {
    ensure!(
        !bytes.is_empty(),
        "host metadata has an empty {description}"
    );
    ensure!(
        bytes.len() <= MAX_PERSISTED_PATH_BYTES,
        "host metadata {description} exceeds {MAX_PERSISTED_PATH_BYTES} bytes"
    );
    ensure!(
        !bytes.contains(&0),
        "host metadata {description} contains a null byte"
    );
    Ok(())
}

fn read_endpoint_metadata(path: &Path, description: &str) -> Result<EndpointMetadata> {
    let bytes = read_bounded_file(path, MAX_METADATA_BYTES, description)?;
    let metadata: EndpointMetadata = serde_json::from_slice(&bytes)
        .with_context(|| format!("malformed {description} {}", path.display()))?;
    validate_metadata_fields(&metadata)
        .with_context(|| format!("invalid {description} {}", path.display()))?;
    Ok(metadata)
}

fn read_bounded_file(path: &Path, maximum: usize, description: &str) -> Result<Vec<u8>> {
    let file = crate::path_safety::open_regular_file(path, false)
        .with_context(|| format!("cannot read {description} {}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(maximum.saturating_add(1) as u64)
        .read_to_end(&mut bytes)
        .with_context(|| format!("cannot read {description} {}", path.display()))?;
    ensure!(
        bytes.len() <= maximum,
        "{description} {} exceeds {maximum} bytes",
        path.display()
    );
    Ok(bytes)
}

fn is_not_found(error: &anyhow::Error) -> bool {
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<io::Error>())
        .any(|error| error.kind() == io::ErrorKind::NotFound)
}

fn ensure_host_name_available(
    name: &str,
    owner: &str,
    registry: Option<&Path>,
    secondary_registry: Option<&Path>,
) -> Result<()> {
    let mut roots = registry_roots_with(registry);
    if let Some(secondary_registry) = secondary_registry
        && !roots.iter().any(|root| root == secondary_registry)
    {
        roots.push(secondary_registry.to_path_buf());
    }
    if let Some(host) = registered_hosts_in(&roots)?
        .into_iter()
        .find(|host| host.id != owner && host.name.as_deref() == Some(name))
    {
        bail!(
            "session name {name:?} is already used by {} ({})",
            host.project_root.display(),
            host.display_id()
        );
    }
    Ok(())
}

/// Serializes registry scans and publications which claim global identities.
///
/// Every normal discovery path shares the fallback user registry, even when
/// its endpoint lives below `XDG_RUNTIME_DIR`, so that registry is the stable
/// lock location across processes with different runtime directories. The
/// endpoint-local location is only a last resort for deliberately unregistered
/// endpoints constructed by tests or embedders.
struct PrivateFileLock(Vec<fs::File>);

impl PrivateFileLock {
    fn acquire(
        registry: Option<&Path>,
        secondary_registry: Option<&Path>,
        local_fallback: Option<&Path>,
        file_name: &str,
        description: &str,
    ) -> Result<Self> {
        use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};

        let mut roots = [registry, secondary_registry]
            .into_iter()
            .flatten()
            .map(Path::to_path_buf)
            .collect::<Vec<_>>();
        if roots.is_empty()
            && let Some(local_fallback) = local_fallback
        {
            roots.push(local_fallback.to_path_buf());
        }
        ensure!(
            !roots.is_empty(),
            "{description} locking has no private storage location"
        );
        roots.sort();
        roots.dedup();

        let mut files = Vec::with_capacity(roots.len());
        for root in roots {
            prepare_private_directory(&root)?;
            let path = root.join(file_name);
            let file = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(&path)
                .with_context(|| format!("cannot open {description} lock {}", path.display()))?;
            verify_private(&path, false)?;
            let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
            if result == -1 {
                return Err(io::Error::last_os_error()).with_context(|| {
                    format!("cannot lock {description} registry {}", path.display())
                });
            }
            files.push(file);
        }
        Ok(Self(files))
    }
}

impl Drop for PrivateFileLock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;
        for file in self.0.iter().rev() {
            let _ = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) };
        }
    }
}

/// Derives the transport identity for a canonical workspace project root.
pub(super) fn workspace_id(project_root: &Path) -> String {
    super::identity::workspace_id(project_root)
}

pub(super) fn registry_roots() -> Vec<PathBuf> {
    if cfg!(test) {
        return Vec::new();
    }
    let mut roots = Vec::new();
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|runtime| valid_runtime_directory(runtime))
    {
        roots.push(runtime.join("runyte/hosts"));
    }
    if let Some(fallback) =
        fallback_registry_root().filter(|root| root.exists() && verify_private(root, true).is_ok())
        && !roots.contains(&fallback)
    {
        roots.push(fallback);
    }
    roots
}

/// Registry roots used only when a lifecycle command explicitly requests the
/// broader owner-wide scope.
pub(super) fn all_registry_roots() -> Result<Vec<PathBuf>> {
    let mut roots = registry_roots();
    if let Some(inventory) = all_hosts_registry_root()?
        && !roots.contains(&inventory)
    {
        roots.push(inventory);
    }
    Ok(roots)
}

/// A machine/boot-local state location independent of XDG namespaces.
///
/// Integration tests override it so subprocess tests never inspect or mutate
/// the person's real inventory. Unit tests do not publish outside their
/// temporary endpoints at all.
fn all_hosts_registry_root() -> Result<Option<PathBuf>> {
    if cfg!(test) {
        return Ok(None);
    }
    if let Some(path) = std::env::var_os("RUNYTE_ALL_HOSTS_DIR").map(PathBuf::from)
        && path.is_absolute()
    {
        return Ok(Some(path));
    }
    let home = system_home_directory().context(
        "cannot resolve the operating-system account home required for owner-wide session inventory",
    )?;
    let namespace = boot_namespace()?;
    Ok(Some(all_hosts_registry_root_for_home(&home, &namespace)))
}

fn all_hosts_registry_root_for_home(home: &Path, namespace: &str) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Runyte/all-hosts")
            .join(namespace)
    } else {
        home.join(".local/state/runyte/all-hosts").join(namespace)
    }
}

fn boot_namespace() -> Result<String> {
    let identifier = boot_identifier()?;
    boot_namespace_from_identifier(&identifier)
}

fn boot_namespace_from_identifier(identifier: &[u8]) -> Result<String> {
    ensure!(
        !identifier.is_empty() && identifier.len() <= 1024,
        "operating system returned an invalid boot identifier"
    );
    Ok(crate::hash::sha256_hex(identifier)[..HOST_ID_LENGTH].to_owned())
}

#[cfg(target_os = "linux")]
fn boot_identifier() -> Result<Vec<u8>> {
    let identifier = fs::read("/proc/sys/kernel/random/boot_id")
        .context("cannot read the Linux boot identity required for owner-wide session inventory")?;
    let identifier = identifier
        .into_iter()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect::<Vec<_>>();
    ensure!(
        !identifier.is_empty(),
        "Linux returned an empty boot identity"
    );
    Ok(identifier)
}

#[cfg(target_os = "macos")]
fn boot_identifier() -> Result<Vec<u8>> {
    use std::ffi::CString;

    let name = CString::new("kern.bootsessionuuid").expect("static sysctl name has no NUL");
    let mut length = 0_usize;
    // SAFETY: the first `sysctlbyname` call requests only the required output
    // length and supplies no input value.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if status == -1 {
        return Err(io::Error::last_os_error()).context(
            "cannot read the macOS boot identity required for owner-wide session inventory",
        );
    }
    ensure!(
        (2..=1024).contains(&length),
        "macOS returned an invalid boot identity length"
    );
    let mut identifier = vec![0_u8; length];
    // SAFETY: `identifier` is writable for `length` bytes and the second call
    // uses the size returned for the same read-only sysctl.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            identifier.as_mut_ptr().cast(),
            &mut length,
            std::ptr::null_mut(),
            0,
        )
    };
    if status == -1 {
        return Err(io::Error::last_os_error()).context(
            "cannot read the macOS boot identity required for owner-wide session inventory",
        );
    }
    identifier.truncate(length);
    while identifier.last().is_some_and(|byte| *byte == 0) {
        identifier.pop();
    }
    Ok(identifier)
}

fn registry_roots_with(extra: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = registry_roots();
    if let Some(extra) = extra
        && !roots.iter().any(|root| root == extra)
    {
        roots.push(extra.to_path_buf());
    }
    roots
}

fn fallback_registry_root() -> Option<PathBuf> {
    external_open::cache_root().map(|root| root.join("hosts"))
}

fn usable_fallback_registry_root() -> Option<PathBuf> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    static PROBE_ID: AtomicU64 = AtomicU64::new(1);
    let root = fallback_registry_root()?;
    if prepare_private_directory(&root).is_err() {
        return None;
    }
    let probe = root.join(format!(
        ".probe-{}-{}",
        std::process::id(),
        PROBE_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let usable = match OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            remove_if_exists(&probe).is_ok()
        }
        Err(_) => false,
    };
    usable.then_some(root)
}

pub(super) fn process_is_alive(pid: u32) -> Result<bool> {
    ensure!(
        pid > 0 && pid <= libc::pid_t::MAX as u32,
        "workspace host metadata has an invalid PID"
    );
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if result == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ESRCH) => Ok(false),
        Some(libc::EPERM) => Ok(true),
        _ => Err(error).context("cannot verify registered workspace host process"),
    }
}

/// Asks a host process to exit. Only hosts this build cannot speak to are ever
/// stopped this way; a compatible one answers a `Shutdown` request instead, so
/// its own refusal on unsaved buffers is what decides whether it stops.
pub(super) fn request_process_exit(pid: u32) -> Result<()> {
    ensure!(
        pid > 0 && pid <= libc::pid_t::MAX as u32,
        "workspace host metadata has an invalid PID"
    );
    if unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        // Already gone is the outcome the caller wanted.
        Some(libc::ESRCH) => Ok(()),
        _ => Err(error).context("cannot stop the workspace host process"),
    }
}

fn is_stale_endpoint_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.downcast_ref::<io::Error>().is_some_and(|error| {
            matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            )
        })
    })
}

pub struct LocalServer {
    events: mpsc::Receiver<ServerEvent>,
    task: tokio::task::JoinHandle<()>,
    shutdown: Option<oneshot::Sender<()>>,
    endpoint: LocalEndpoint,
    cleanup_on_drop: bool,
}

impl LocalServer {
    pub async fn bind(endpoint: &LocalEndpoint) -> Result<Self> {
        Ok(Self::serve(endpoint, endpoint.bind().await?))
    }

    fn serve<L>(endpoint: &LocalEndpoint, listener: L) -> Self
    where
        L: Accept + std::os::fd::AsRawFd + Send + Sync + 'static,
    {
        let project_root_bytes = encode_path(&endpoint.project_root);
        let (events_tx, events) = mpsc::channel(EVENT_CAPACITY);
        let (shutdown, mut shutdown_rx) = oneshot::channel();
        let task = tokio::spawn(async move {
            let mut next_id = 1_u64;
            let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
            let mut slot_wait = CONNECTION_SLOT_WAIT;
            let mut acceptor = Acceptor::new("session");
            loop {
                let accepted = async {
                    let stream = acceptor.accept(&listener).await;
                    // The kernel keeps the ones behind it queued.
                    let slot = connections.clone().acquire_owned();
                    let slot = tokio::time::timeout(slot_wait, slot).await;
                    (stream, slot)
                };
                let (stream, slot) = tokio::select! {
                    biased;
                    _ = &mut shutdown_rx => {
                        // Closing a listener with a connection queued in the
                        // kernel can leave that socket connectable briefly on
                        // some platforms. Shut the socket down while this task
                        // still owns its descriptor, then let normal task exit
                        // drop and deregister it.
                        let _ = unsafe {
                            libc::shutdown(listener.as_raw_fd(), libc::SHUT_RDWR)
                        };
                        break;
                    },
                    accepted = accepted => accepted,
                };
                let Ok(Ok(permit)) = slot else {
                    slot_wait = Duration::ZERO;
                    continue;
                };
                slot_wait = CONNECTION_SLOT_WAIT;
                let id = next_id;
                next_id = next_id.wrapping_add(1);
                let events = events_tx.clone();
                let project_root_bytes = project_root_bytes.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let peer_process = socket_peer_process(&stream);
                    let _ = serve_connection(id, stream, events, project_root_bytes, peer_process)
                        .await;
                });
            }
        });
        Self {
            events,
            task,
            shutdown: Some(shutdown),
            endpoint: endpoint.clone(),
            cleanup_on_drop: true,
        }
    }

    pub async fn recv(&mut self) -> Option<ServerEvent> {
        self.events.recv().await
    }

    #[cfg(test)]
    async fn stop_abruptly(mut self) {
        self.cleanup_on_drop = false;
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        let _ = (&mut self.task).await;
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        self.task.abort();
        if self.cleanup_on_drop {
            // Stopping the accept task is asynchronous. Clean the published
            // endpoint synchronously so callers cannot observe this server as
            // live after its owner has been dropped.
            let _ = self.endpoint.cleanup();
        }
    }
}

pub struct LocalClient {
    reader: MessageReader<OwnedReadHalf>,
    writer: Option<OwnedWriteHalf>,
}

/// A local client whose dedicated socket-reader thread stays responsive while
/// its consumer is doing synchronous work.
///
/// The terminal frontend can block while writing a frame to the outer
/// terminal, including when Tokio has only one worker. Reading the host on an
/// OS thread keeps that backpressure from reaching the host's bounded
/// connection writer. The same response channel used by the server keeps
/// semantic replies FIFO and coalesces visual updates into one replaceable
/// slot, so a blocked frontend does not create an unbounded client-side queue.
pub struct BufferedLocalClient {
    writer: Option<UnixStream>,
    responses: Option<ResponseReceiver>,
    shutdown: Option<std::os::unix::net::UnixStream>,
    reader: Option<std::thread::JoinHandle<Result<()>>>,
}

fn client_hello(
    endpoint: &LocalEndpoint,
    geometry: FrameGeometry,
    interactive: bool,
    directory_handoff: bool,
) -> ClientRequest {
    ClientRequest::Hello {
        workspace_open: false,
        protocol: PROTOCOL_VERSION,
        directory_handoff,
        native_media: false,
        features: if interactive {
            vec![
                FeatureGroup::Snapshots,
                FeatureGroup::Input,
                FeatureGroup::Buffers,
                FeatureGroup::Wait,
            ]
        } else {
            vec![
                FeatureGroup::Control,
                FeatureGroup::Buffers,
                FeatureGroup::Wait,
            ]
        },
        project_root_bytes: encode_path(&endpoint.project_root),
        client_kind: if interactive {
            ClientKind::Tui
        } else {
            ClientKind::Control
        },
        client_version: CLIENT_VERSION.to_owned(),
        role: if interactive {
            ClientRole::Interactive
        } else {
            ClientRole::Control
        },
        geometry: geometry.into(),
    }
}

impl LocalClient {
    pub async fn connect(
        endpoint: &LocalEndpoint,
        geometry: FrameGeometry,
        interactive: bool,
    ) -> Result<Self> {
        Self::connect_with_handoff(endpoint, geometry, interactive, false).await
    }

    /// Connects and declares whether this client can hand a directory chosen by
    /// `:quit-here` to its shell.
    pub async fn connect_with_handoff(
        endpoint: &LocalEndpoint,
        geometry: FrameGeometry,
        interactive: bool,
        directory_handoff: bool,
    ) -> Result<Self> {
        Self::connect_with_media(endpoint, geometry, interactive, directory_handoff, false).await
    }

    pub async fn connect_with_media(
        endpoint: &LocalEndpoint,
        geometry: FrameGeometry,
        interactive: bool,
        directory_handoff: bool,
        native_media: bool,
    ) -> Result<Self> {
        Self::connect_for_workspace_open(
            endpoint,
            geometry,
            interactive,
            directory_handoff,
            native_media,
            false,
        )
        .await
    }

    /// Connects a deliberate frontend opening when `workspace_open` is true.
    /// Automatic transport reconnections must pass false.
    #[doc(hidden)]
    pub async fn connect_for_workspace_open(
        endpoint: &LocalEndpoint,
        geometry: FrameGeometry,
        interactive: bool,
        directory_handoff: bool,
        native_media: bool,
        workspace_open: bool,
    ) -> Result<Self> {
        let metadata = endpoint.verify_compatible_for_connect()?;
        let socket = decode_path(metadata.socket_bytes)?;
        let stream = UnixStream::connect(&socket)
            .await
            .with_context(|| format!("cannot attach to workspace host {}", socket.display()))?;
        let (reader, writer) = stream.into_split();
        let mut client = Self {
            reader: MessageReader::host_responses(reader),
            writer: Some(writer),
        };
        let mut hello = client_hello(endpoint, geometry, interactive, directory_handoff);
        if let ClientRequest::Hello {
            native_media: capability,
            workspace_open: open,
            ..
        } = &mut hello
        {
            *capability = native_media;
            *open = workspace_open;
        }
        client.send(&hello).await?;
        Ok(client)
    }

    pub async fn send(&mut self, request: &ClientRequest) -> Result<()> {
        write_client_message(&mut self.writer, request).await
    }

    /// Cancellation-safe: a partially received response is retained by the
    /// reader, so racing this against terminal input in `select!` cannot
    /// desynchronize the stream.
    pub async fn recv(&mut self) -> Result<Option<HostResponse>> {
        self.reader.read().await
    }
}

impl BufferedLocalClient {
    /// Connects an interactive client whose response reader cannot be blocked
    /// by the synchronous terminal renderer or by Tokio worker availability.
    pub async fn connect_with_handoff(
        endpoint: &LocalEndpoint,
        geometry: FrameGeometry,
        directory_handoff: bool,
    ) -> Result<Self> {
        Self::connect_with_media(endpoint, geometry, directory_handoff, false).await
    }

    pub async fn connect_with_media(
        endpoint: &LocalEndpoint,
        geometry: FrameGeometry,
        directory_handoff: bool,
        native_media: bool,
    ) -> Result<Self> {
        Self::connect_for_workspace_open(endpoint, geometry, directory_handoff, native_media, false)
            .await
    }

    pub(crate) async fn connect_for_workspace_open(
        endpoint: &LocalEndpoint,
        geometry: FrameGeometry,
        directory_handoff: bool,
        native_media: bool,
        workspace_open: bool,
    ) -> Result<Self> {
        let metadata = endpoint.verify_compatible_for_connect()?;
        let socket = decode_path(metadata.socket_bytes)?;
        let mut stream = UnixStream::connect(&socket)
            .await
            .with_context(|| format!("cannot attach to workspace host {}", socket.display()))?;
        let mut hello = client_hello(endpoint, geometry, true, directory_handoff);
        if let ClientRequest::Hello {
            native_media: capability,
            workspace_open: open,
            ..
        } = &mut hello
        {
            *capability = native_media;
            *open = workspace_open;
        }
        write_message(&mut stream, &hello).await?;
        Self::from_connected_stream(stream)
    }

    pub(crate) fn from_connected_stream(stream: UnixStream) -> Result<Self> {
        let reader = stream.into_std()?;
        let shutdown = reader
            .try_clone()
            .context("cannot clone local socket for reader shutdown")?;
        let writer = reader
            .try_clone()
            .context("cannot clone local socket for client writes")?;
        writer.set_nonblocking(true)?;
        let writer = UnixStream::from_std(writer)?;
        let (responses, response_rx) = response_channel();
        let thread = std::thread::Builder::new()
            .name("runyte-host-responses".to_owned())
            .spawn(move || buffer_host_responses(reader, responses))
            .context("cannot start local response reader")?;
        Ok(Self {
            writer: Some(writer),
            responses: Some(response_rx),
            shutdown: Some(shutdown),
            reader: Some(thread),
        })
    }

    pub async fn send(&mut self, request: &ClientRequest) -> Result<()> {
        write_client_message(&mut self.writer, request).await
    }

    /// Receives the semantic response that answers this client's handshake.
    ///
    /// The reader thread classifies visual responses into a replaceable slot
    /// of their own, and one `select!` pass polls its branches in turn: a
    /// frame that lands after the semantic branch has been polled and found
    /// empty otherwise wins the pass, even though the host wrote `Welcome`
    /// first. Waiting on the semantic queue alone makes the handshake
    /// ordering the same explicit rule on both ends of the connection.
    pub async fn recv_handshake(&mut self) -> Result<Option<HostResponse>> {
        let responses = self
            .responses
            .as_mut()
            .expect("buffered response receiver exists until drop");
        if let Some(response) = responses.recv_handshake().await {
            return Ok(Some(response));
        }
        let Some(reader) = self.reader.take() else {
            return Ok(None);
        };
        reader
            .join()
            .map_err(|_| anyhow::anyhow!("local response reader panicked"))??;
        Ok(None)
    }

    /// Cancellation-safe for the same reason as an ordinary Tokio channel
    /// receive: cancelling this future cannot consume part of a response.
    pub async fn recv(&mut self) -> Result<Option<HostResponse>> {
        let responses = self
            .responses
            .as_mut()
            .expect("buffered response receiver exists until drop");
        if let Some(response) = responses.recv().await {
            responses.mark_delivered();
            return Ok(Some(response));
        }
        let Some(reader) = self.reader.take() else {
            return Ok(None);
        };
        reader
            .join()
            .map_err(|_| anyhow::anyhow!("local response reader panicked"))??;
        Ok(None)
    }
}

impl Drop for BufferedLocalClient {
    fn drop(&mut self) {
        use std::net::Shutdown;

        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.shutdown(Shutdown::Both);
        }
        drop(self.responses.take());
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn buffer_host_responses(
    stream: std::os::unix::net::UnixStream,
    responses: ResponseSender,
) -> Result<()> {
    let mut reader = BlockingMessageReader::new(stream);
    let mut coalescer = FrameCoalescer::default();
    while let Some(response) = reader.read::<HostResponse>()? {
        let response = coalescer.coalesce(response);
        responses
            .blocking_send(response)
            .map_err(|_| anyhow::anyhow!("local response consumer stopped"))?;
    }
    Ok(())
}

/// Cancellation-safe newline framing for the dedicated nonblocking socket
/// reader. Polling happens on this OS thread, independently of Tokio's runtime
/// workers; bytes beyond one message remain in `BufReader` for the next call.
struct BlockingMessageReader {
    reader: std::io::BufReader<std::os::unix::net::UnixStream>,
    pending: Vec<u8>,
}

impl BlockingMessageReader {
    fn new(stream: std::os::unix::net::UnixStream) -> Self {
        Self {
            reader: std::io::BufReader::new(stream),
            pending: Vec::new(),
        }
    }

    fn read<T: DeserializeOwned>(&mut self) -> Result<Option<T>> {
        use std::io::BufRead as _;
        use std::os::fd::AsRawFd as _;

        loop {
            let available = match self.reader.fill_buf() {
                Ok(available) => available,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    wait_for_socket_readable(self.reader.get_ref().as_raw_fd())?;
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            if available.is_empty() {
                if self.pending.is_empty() {
                    return Ok(None);
                }
                let pending = self.pending.len();
                self.pending.clear();
                bail!("workspace transport ended {pending} bytes inside a message");
            }
            let take = available
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(available.len(), |position| position + 1);
            if self.pending.len().saturating_add(take) > MAX_HOST_MESSAGE_BYTES {
                self.pending.clear();
                bail!("workspace transport message exceeds {MAX_HOST_MESSAGE_BYTES} bytes");
            }
            self.pending.extend_from_slice(&available[..take]);
            self.reader.consume(take);
            if self.pending.last() == Some(&b'\n') {
                self.pending.pop();
                let message = serde_json::from_slice(&self.pending)
                    .context("malformed workspace transport message");
                self.pending.clear();
                return message.map(Some);
            }
        }
    }
}

fn wait_for_socket_readable(descriptor: std::os::fd::RawFd) -> io::Result<()> {
    let mut poll = libc::pollfd {
        fd: descriptor,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        // SAFETY: `poll` points to one initialized writable descriptor record,
        // and the descriptor belongs to the reader for this complete call.
        let result = unsafe { libc::poll(&mut poll, 1, -1) };
        if result == -1 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if poll.revents & libc::POLLNVAL != 0 {
            return Err(io::Error::from_raw_os_error(libc::EBADF));
        }
        return Ok(());
    }
}

fn socket_peer_process(stream: &UnixStream) -> Option<u32> {
    #[cfg(target_os = "linux")]
    {
        stream
            .peer_cred()
            .ok()?
            .pid()
            .and_then(|pid| u32::try_from(pid).ok())
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let mut process: libc::pid_t = 0;
        let mut length = std::mem::size_of_val(&process) as libc::socklen_t;
        // LOCAL_PEERPID is kernel-authenticated; no protocol field supplies it.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&mut process as *mut libc::pid_t).cast(),
                &mut length,
            )
        };
        (result == 0).then(|| u32::try_from(process).ok()).flatten()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = stream;
        None
    }
}

fn write_json_atomic(path: &Path, value: &impl Serialize) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    let bytes = serde_json::to_vec_pretty(value)?;
    ensure!(
        bytes.len() <= MAX_METADATA_BYTES,
        "host metadata exceeds {MAX_METADATA_BYTES} bytes"
    );
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)
        .with_context(|| format!("cannot create host metadata {}", temporary.display()))?;
    use std::io::Write;
    let result = (|| -> Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)?;
        if let Some(parent) = path.parent() {
            fs::File::open(parent)?.sync_all()?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = remove_if_exists(&temporary);
    }
    result
}

fn prepare_private_directory(path: &Path) -> Result<()> {
    if path.exists() {
        return verify_private(path, true);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create directory parent {}", parent.display()))?;
    }
    match create_private_directory(path) {
        Ok(()) => Ok(()),
        Err(_) if path.exists() => verify_private(path, true),
        Err(error) => Err(error),
    }
}

fn verify_private(path: &Path, directory: bool) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("workspace host endpoint is missing: {}", path.display()))?;
    ensure!(
        !metadata.file_type().is_symlink(),
        "refusing symlinked host endpoint {}",
        path.display()
    );
    ensure!(
        metadata.uid() == unsafe { libc::geteuid() },
        "workspace host endpoint is owned by another user: {}",
        path.display()
    );
    ensure!(
        metadata.mode() & 0o077 == 0,
        "workspace host endpoint permissions are not private: {}",
        path.display()
    );
    ensure!(
        !directory || metadata.is_dir(),
        "workspace host directory is not a directory"
    );
    Ok(())
}

fn valid_runtime_directory(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    path.is_absolute()
        && !metadata.file_type().is_symlink()
        && metadata.is_dir()
        && metadata.uid() == unsafe { libc::geteuid() }
        && metadata.mode() & 0o077 == 0
}

fn prepare_runtime_root(path: &Path) -> bool {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    static PROBE_ID: AtomicU64 = AtomicU64::new(1);
    if !valid_runtime_directory(path) {
        return false;
    }
    let runyte = path.join("runyte");
    // Two Runyte processes starting at once both find this directory missing
    // and both try to create it. Testing existence separately would make the
    // loser fall back to the workspace-root endpoint, so that the two could
    // no longer find each other. Create optimistically, then verify whoever
    // won left a private directory we own.
    if create_private_directory(&runyte).is_err() && !runyte.exists() {
        return false;
    }
    if verify_private(&runyte, true).is_err() {
        return false;
    }
    let probe = runyte.join(format!(
        ".probe-{}-{}",
        std::process::id(),
        PROBE_ID.fetch_add(1, Ordering::Relaxed)
    ));
    match OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            remove_if_exists(&probe).is_ok()
        }
        Err(_) => false,
    }
}

/// Restores the process umask when it leaves scope, including on unwind.
///
/// The umask is process-global, so this is deliberately held across one
/// `bind` and nothing else. It masks only group and other, leaving owner
/// permissions alone: anything another thread creates inside that window
/// stays usable but becomes private, never more accessible.
struct UmaskGuard(libc::mode_t);

impl UmaskGuard {
    fn narrow() -> Self {
        Self(unsafe { libc::umask(0o077) })
    }
}

impl Drop for UmaskGuard {
    fn drop(&mut self) {
        unsafe { libc::umask(self.0) };
    }
}

fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .with_context(|| format!("cannot secure host endpoint {}", path.display()))
}

fn create_private_directory(path: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder
        .create(path)
        .with_context(|| format!("cannot create host directory {}", path.display()))
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("cannot remove stale endpoint {}", path.display()))
        }
    }
}

/// Retires the per-host directory after its socket and metadata are gone.
/// Shared registry and runtime roots remain; a concurrent file causes the
/// ordinary non-empty result and is never removed.
fn remove_empty_directory(path: &Path) -> Result<()> {
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error)
            if matches!(
                error.raw_os_error(),
                Some(libc::ENOTEMPTY) | Some(libc::EEXIST)
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(error)
            .with_context(|| format!("cannot remove retired host directory {}", path.display())),
    }
}

fn is_conclusive_stale(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
    )
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    use super::*;
    use crate::{
        app::App, config::Config, test_support::TestRuntimeRoot, workspace::WorkspaceHost,
    };
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn temporary_root() -> TestRuntimeRoot {
        TestRuntimeRoot::new("transport").unwrap()
    }

    fn endpoint(_name: &str) -> (TestRuntimeRoot, LocalEndpoint) {
        let root = temporary_root();
        let endpoint = LocalEndpoint::new(&root.join(".runyte"), &root).unwrap();
        (root, endpoint)
    }

    #[test]
    fn constructing_endpoint_is_side_effect_free() {
        let root = temporary_root();
        let workspace = root.join(".runyte");
        let _endpoint = LocalEndpoint::new(&workspace, &root).unwrap();
        assert!(!workspace.exists());
    }

    #[test]
    fn special_file_endpoint_reads_refuse_without_blocking() {
        use std::process::{Command, Stdio};

        let root = temporary_root();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "workspace::transport::tests::special_file_endpoint_fixture",
                "--nocapture",
            ])
            .env("RUNYTE_ENDPOINT_SPECIAL_FILE_TEST_ROOT", root.as_ref())
            .envs(crate::test_support::state_environment(
                std::path::Path::new(&(root.join("xdg"))),
            ))
            .env("XDG_CONFIG_HOME", root.join("xdg"))
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(
                    status.success(),
                    "endpoint special-file fixture failed: {status}"
                );
                break;
            }
            if std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("persistent-session metadata I/O blocked on a special file");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    #[ignore = "owned by the bounded endpoint special-file parent fixture"]
    fn special_file_endpoint_fixture() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};

        let root =
            PathBuf::from(std::env::var_os("RUNYTE_ENDPOINT_SPECIAL_FILE_TEST_ROOT").unwrap());
        let endpoint = LocalEndpoint::new(&root.join(".runyte"), &root).unwrap();
        endpoint.prepare_directory().unwrap();
        let name = endpoint.name_file.as_ref().unwrap();
        prepare_private_directory(name.parent().unwrap()).unwrap();
        for path in [endpoint.metadata(), name.as_path()] {
            let native = CString::new(path.as_os_str().as_bytes()).unwrap();
            // SAFETY: native is NUL-terminated and the FIFO is fixture-owned.
            assert_eq!(unsafe { libc::mkfifo(native.as_ptr(), 0o600) }, 0);
            verify_private(path, false).unwrap();
        }
        assert!(endpoint.recorded_host_is_alive().is_err());
        assert!(endpoint.load_stored_name().is_err());
        assert!(read_bounded_file(Path::new("/dev/null"), 10, "test metadata").is_err());

        fs::remove_file(endpoint.metadata()).unwrap();
        fs::remove_file(name).unwrap();
        assert!(!endpoint.recorded_host_is_alive().unwrap());
        assert_eq!(endpoint.load_stored_name().unwrap(), None);
        endpoint.write_stored_name("fixture").unwrap();
        assert_eq!(
            endpoint.load_stored_name().unwrap().as_deref(),
            Some("fixture")
        );
    }

    #[test]
    fn registry_entry_count_is_bounded_while_the_directory_is_streamed() {
        let root = temporary_root();
        let registry = root.join("registry");
        prepare_private_directory(&registry).unwrap();
        fs::write(registry.join("ignored.txt"), b"not a registry row").unwrap();
        for index in 0..=MAX_REGISTERED_HOSTS {
            fs::write(registry.join(format!("{index:04}.json")), b"{}").unwrap();
        }

        let error = registered_hosts_in(std::slice::from_ref(&registry)).unwrap_err();
        assert!(error.to_string().contains("more than"), "{error:#}");

        drop(root);
    }

    #[test]
    fn endpoint_path_limit_follows_the_platform_socket_capacity() {
        const SUFFIX: &str = "/host/workspace.sock";

        let state_root_for_socket_length = |length: usize| {
            let component_length = length.checked_sub(1 + SUFFIX.len()).unwrap();
            PathBuf::from(format!("/{}", "x".repeat(component_length)))
        };
        let capacity = socket_path_capacity();
        let allowed = state_root_for_socket_length(capacity);
        let oversized = state_root_for_socket_length(capacity + 1);

        assert!(LocalEndpoint::new(&allowed, Path::new("/project")).is_ok());
        let error = LocalEndpoint::new(&oversized, Path::new("/project")).unwrap_err();
        assert!(error.to_string().contains("socket path is too long"));
    }

    #[test]
    fn a_shared_secondary_registry_serializes_different_primary_roots() {
        let root = temporary_root();
        let first = root.join("cache-a");
        let second = root.join("cache-b");
        let shared = root.join("runtime");
        let (first_ready_tx, first_ready_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (second_ready_tx, second_ready_rx) = std::sync::mpsc::channel();

        std::thread::scope(|scope| {
            let first_primary = first.clone();
            let first_shared = shared.clone();
            scope.spawn(move || {
                let _locks = PrivateFileLock::acquire(
                    Some(&first_primary),
                    Some(&first_shared),
                    None,
                    ".test.lock",
                    "test",
                )
                .unwrap();
                first_ready_tx.send(()).unwrap();
                release_rx.recv().unwrap();
            });
            first_ready_rx.recv().unwrap();
            let second_primary = second.clone();
            let second_shared = shared.clone();
            scope.spawn(move || {
                let _locks = PrivateFileLock::acquire(
                    Some(&second_primary),
                    Some(&second_shared),
                    None,
                    ".test.lock",
                    "test",
                )
                .unwrap();
                second_ready_tx.send(()).unwrap();
            });
            assert!(matches!(
                second_ready_rx.recv_timeout(Duration::from_millis(100)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ));
            release_tx.send(()).unwrap();
            second_ready_rx
                .recv_timeout(Duration::from_secs(1))
                .unwrap();
        });

        drop(root);
    }

    #[test]
    fn symlinked_host_directory_is_refused_without_changing_target_permissions() {
        use std::os::unix::fs::symlink;

        let (root, endpoint) = endpoint("symlink-directory");
        let host = endpoint.metadata().parent().unwrap();
        fs::create_dir_all(host.parent().unwrap()).unwrap();
        let target = root.join("target");
        fs::create_dir(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        symlink(&target, host).unwrap();

        let error = endpoint.prepare_directory().unwrap_err().to_string();
        assert!(error.contains("symlinked host endpoint"), "{error}");
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o777, 0o755);
        drop(root);
    }

    #[tokio::test]
    async fn symlinked_owner_wide_inventory_is_refused_without_following_it() {
        use std::os::unix::fs::symlink;

        let (root, fallback) = endpoint("symlink-inventory");
        let runtime = temporary_root();
        let endpoint = LocalEndpoint::discover_with_runtime(
            fallback.directory.parent().unwrap(),
            &root,
            Some(&runtime),
        )
        .unwrap();
        let target = root.join("inventory-target");
        fs::create_dir(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        symlink(&target, runtime.join("runyte/all-hosts")).unwrap();

        let error = match LocalServer::bind(&endpoint).await {
            Ok(_) => panic!("symlinked owner-wide inventory was accepted"),
            Err(error)
                if error.chain().any(|cause| {
                    cause
                        .downcast_ref::<io::Error>()
                        .is_some_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
                }) =>
            {
                let metadata = EndpointMetadata {
                    protocol: PROTOCOL_VERSION,
                    pid: std::process::id(),
                    id: endpoint.id.clone(),
                    name: None,
                    project_root_bytes: encode_path(&root),
                    socket_bytes: encode_path(endpoint.socket()),
                    out_of_tree_state_bytes: None,
                };
                endpoint
                    .publish_metadata(&metadata)
                    .unwrap_err()
                    .to_string()
            }
            Err(error) => format!("{error:#}"),
        };
        assert!(error.contains("symlinked host endpoint"), "{error}");
        assert_eq!(fs::metadata(&target).unwrap().mode() & 0o777, 0o755);

        drop(runtime);
        drop(root);
    }

    #[test]
    fn discovery_prefers_only_a_private_user_runtime_directory() {
        let (root, fallback) = endpoint("runtime-discovery");
        let runtime = temporary_root();
        let preferred = LocalEndpoint::discover_with_runtime(
            fallback.directory.parent().unwrap(),
            &root,
            Some(&runtime),
        )
        .unwrap();
        assert!(preferred.socket().starts_with(runtime.join("runyte")));

        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o755)).unwrap();
        let rejected = LocalEndpoint::discover_with_runtime(
            fallback.directory.parent().unwrap(),
            &root,
            Some(&runtime),
        )
        .unwrap();
        assert_eq!(rejected.socket(), fallback.socket());
        drop(runtime);
        drop(root);
    }

    #[test]
    fn owner_wide_inventory_is_durable_and_boot_scoped() {
        let home = Path::new("/accounts/example");
        let inventory = all_hosts_registry_root_for_home(home, "boot-one");
        assert!(inventory.starts_with(home));
        assert_eq!(inventory.file_name().unwrap(), "boot-one");
        assert_ne!(
            inventory,
            all_hosts_registry_root_for_home(home, "boot-two")
        );
        assert!(!inventory.starts_with(std::env::temp_dir()));
        #[cfg(target_os = "macos")]
        assert_eq!(
            inventory,
            home.join("Library/Application Support/Runyte/all-hosts/boot-one")
        );
        #[cfg(not(target_os = "macos"))]
        assert_eq!(
            inventory,
            home.join(".local/state/runyte/all-hosts/boot-one")
        );
    }

    #[test]
    fn boot_namespace_is_stable_and_path_safe() {
        // Some sandboxed macOS test processes cannot read
        // `kern.bootsessionuuid`. Namespace derivation is independent of that
        // platform capability and remains fully deterministic here.
        let first = boot_namespace_from_identifier(b"test boot identity").unwrap();
        let second = boot_namespace_from_identifier(b"test boot identity").unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), HOST_ID_LENGTH);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert!(boot_namespace_from_identifier(b"").is_err());
        assert!(boot_namespace_from_identifier(&vec![0; 1025]).is_err());

        match boot_namespace() {
            Ok(namespace) => {
                assert_eq!(namespace.len(), HOST_ID_LENGTH);
                assert!(namespace.bytes().all(|byte| byte.is_ascii_hexdigit()));
            }
            Err(error) => assert!(
                error.chain().any(|cause| cause
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| { error.kind() == io::ErrorKind::PermissionDenied })),
                "boot identifier failed for an unexpected reason: {error:#}"
            ),
        }
    }

    #[test]
    fn publication_inventory_resolution_is_retained_for_cleanup() {
        let runtime = temporary_root();
        let inventory = runtime.join("owner-wide");
        let publication = InventoryRegistry::resolve_for_publication();
        assert_eq!(
            publication
                .resolve_with(|| Ok(Some(inventory.clone())))
                .unwrap(),
            Some(inventory.clone())
        );
        assert_eq!(
            publication
                .resolve_with(|| anyhow::bail!("resolver became unavailable"))
                .unwrap(),
            Some(inventory)
        );
    }

    async fn bind_or_skip(endpoint: &LocalEndpoint) -> Option<LocalServer> {
        let listener = listener_or_skip(endpoint).await?;
        Some(LocalServer::serve(endpoint, listener))
    }

    async fn listener_or_skip(endpoint: &LocalEndpoint) -> Option<UnixListener> {
        match endpoint.bind().await {
            Ok(listener) => Some(listener),
            Err(error)
                if error.chain().any(|cause| {
                    cause
                        .downcast_ref::<io::Error>()
                        .is_some_and(|error| error.raw_os_error() == Some(libc::EPERM))
                }) =>
            {
                None
            }
            Err(error) => panic!("cannot bind test transport: {error:#}"),
        }
    }

    /// Rewrites the published metadata, keeping everything but the protocol
    /// and the process it records. This is what an endpoint left by a host of
    /// another version looks like: its shape predates registered identities,
    /// so it carries no `id` either.
    fn republish_metadata(endpoint: &LocalEndpoint, protocol: u32, pid: u32) {
        let metadata = serde_json::json!({
            "protocol": protocol,
            "pid": pid,
            "project_root_bytes": encode_path(&endpoint.project_root),
            "socket_bytes": encode_path(endpoint.socket()),
        });
        fs::write(endpoint.metadata(), serde_json::to_vec(&metadata).unwrap()).unwrap();
        set_mode(endpoint.metadata(), 0o600).unwrap();
    }

    /// A PID that has certainly been released: the process ran to completion
    /// and was reaped, so nothing answers for it.
    fn exited_process_id() -> u32 {
        let mut child = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg("exit 0")
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    }

    #[tokio::test]
    async fn an_incompatible_endpoint_is_stale_once_its_host_has_exited() {
        let (root, endpoint) = endpoint("incompatible-liveness");
        let Some(_server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let older = PROTOCOL_VERSION.checked_sub(1).unwrap();

        republish_metadata(&endpoint, older, std::process::id());
        let error = endpoint.verify_compatible_for_connect().unwrap_err();
        let incompatible = error.downcast_ref::<IncompatibleHost>().unwrap_or_else(|| {
            panic!("a running host of another protocol was not named: {error:#}")
        });
        assert_eq!(incompatible.protocol, older);
        assert_eq!(incompatible.pid, std::process::id());
        assert!(!is_stale_endpoint_error(&error));
        // A host that is still running owns its endpoint, so discovery has to
        // be able to describe it rather than pretend the workspace is idle.
        let published = endpoint.published_host().unwrap().unwrap();
        assert_eq!(published.protocol, older);
        assert!(!published.speaks_current_protocol());

        // The same files, once nothing is running behind them, are leftovers.
        // Refusing them on the protocol would make them permanent: no caller
        // would ever be allowed to replace the endpoint.
        republish_metadata(&endpoint, older, exited_process_id());
        let error = endpoint.verify_compatible_for_connect().unwrap_err();
        assert!(
            error.downcast_ref::<IncompatibleHost>().is_none(),
            "{error:#}"
        );
        assert!(is_stale_endpoint_error(&error), "{error:#}");

        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn retiring_host_cleanup_before_bind_lock_cannot_remove_the_replacement_directory() {
        let (_root, endpoint) = endpoint("bind-cleanup-race");
        let Some(server) = bind_or_skip(&endpoint).await else {
            return;
        };
        // Host shutdown unpublishes before flushing connections. The old
        // LocalServer then performs a second cleanup when it finally drops.
        endpoint.cleanup().unwrap();
        assert!(!endpoint.directory.exists());
        let replacement = endpoint
            .bind_with_before_identity_lock(|| {
                // Force the second cleanup at the exact ownership boundary.
                // Previously bind had already prepared its empty directory
                // here, and cleanup removed it, making socket bind fail ENOENT.
                drop(server);
                assert!(!endpoint.directory.exists());
                Ok(())
            })
            .await
            .unwrap();
        assert!(endpoint.verify_for_connect().is_ok());
        let connection = UnixStream::connect(endpoint.socket()).await.unwrap();
        drop(connection);
        drop(replacement);
        endpoint.cleanup().unwrap();
    }

    #[tokio::test]
    async fn endpoint_metadata_is_atomic_private_and_stale_socket_recovers() {
        let (root, endpoint) = endpoint("metadata");
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let metadata = endpoint.verify_for_connect().unwrap();
        assert_eq!(metadata.protocol, PROTOCOL_VERSION);
        assert_eq!(
            fs::metadata(endpoint.metadata()).unwrap().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(endpoint.socket()).unwrap().mode() & 0o777,
            0o600
        );
        server.stop_abruptly().await;
        let mut metadata = endpoint.verify_for_connect().unwrap();
        metadata.pid = 2_000_000_000;
        fs::write(
            endpoint.metadata(),
            serde_json::to_vec_pretty(&metadata).unwrap(),
        )
        .unwrap();

        let replacement = LocalServer::bind(&endpoint).await.unwrap();
        drop(replacement);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn registry_lists_names_rejects_duplicates_and_preserves_a_name_across_restart() {
        let (first_root, first_fallback) = endpoint("registry-first");
        let (second_root, second_fallback) = endpoint("registry-second");
        let runtime = temporary_root();
        let first = LocalEndpoint::discover_with_runtime(
            first_fallback.directory.parent().unwrap(),
            &first_root,
            Some(&runtime),
        )
        .unwrap();
        let second = LocalEndpoint::discover_with_runtime(
            second_fallback.directory.parent().unwrap(),
            &second_root,
            Some(&runtime),
        )
        .unwrap();
        let Some(first_server) = bind_or_skip(&first).await else {
            drop(runtime);
            drop(first_root);
            drop(second_root);
            return;
        };
        let Some(second_server) = bind_or_skip(&second).await else {
            drop(first_server);
            first.cleanup().unwrap();
            drop(runtime);
            drop(first_root);
            drop(second_root);
            return;
        };

        first.rename("backend").unwrap();
        let error = second.rename("backend").unwrap_err().to_string();
        assert!(error.contains("already used"), "{error}");
        let registry = runtime.join("runyte/hosts");
        let hosts = registered_hosts_in(std::slice::from_ref(&registry)).unwrap();
        assert_eq!(hosts.len(), 2);
        let inventory = runtime.join("runyte/all-hosts");
        let inventory_entries = fs::read_dir(&inventory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(inventory_entries.len(), 2);
        assert!(
            inventory_entries.iter().all(|path| path
                .extension()
                .is_some_and(|extension| extension == "json")),
            "owner-wide inventory must not retain identity lock files"
        );
        assert_eq!(
            registered_hosts_in(std::slice::from_ref(&inventory))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            hosts
                .iter()
                .find(|host| host.id == first.id())
                .and_then(|host| host.name.as_deref()),
            Some("backend")
        );

        drop(first_server);
        first.cleanup().unwrap();
        let replacement = LocalServer::bind(&first).await.unwrap();
        assert_eq!(
            first.verify_for_connect().unwrap().name.as_deref(),
            Some("backend")
        );

        drop(replacement);
        drop(second_server);
        first.cleanup().unwrap();
        second.cleanup().unwrap();
        assert!(!first.directory.exists());
        assert!(!second.directory.exists());
        assert!(
            registered_hosts_in(std::slice::from_ref(&registry))
                .unwrap()
                .is_empty()
        );
        assert!(
            registered_hosts_in(std::slice::from_ref(&inventory))
                .unwrap()
                .is_empty()
        );
        drop(runtime);
        drop(first_root);
        drop(second_root);
    }

    #[test]
    fn registry_scan_keeps_a_live_row_before_endpoint_readiness() {
        let (root, fallback) = endpoint("registry-publication-window");
        let runtime = temporary_root();
        let endpoint = LocalEndpoint::discover_with_runtime(
            fallback.directory.parent().unwrap(),
            &root,
            Some(&runtime),
        )
        .unwrap();
        endpoint.prepare_directory().unwrap();

        let registry = runtime.join("runyte/hosts");
        prepare_private_directory(&registry).unwrap();
        let registration = registry.join(format!("{}.json", endpoint.id()));
        let metadata = EndpointMetadata {
            protocol: PROTOCOL_VERSION,
            pid: std::process::id(),
            id: endpoint.id().to_owned(),
            name: None,
            project_root_bytes: encode_path(&root),
            socket_bytes: encode_path(endpoint.socket()),
            out_of_tree_state_bytes: None,
        };
        write_json_atomic(&registration, &metadata).unwrap();
        assert!(!endpoint.metadata().exists());

        assert!(
            registered_hosts_in(std::slice::from_ref(&registry))
                .unwrap()
                .is_empty()
        );
        assert!(
            registration.exists(),
            "a concurrent scan deleted the live host's early registry row"
        );

        drop(runtime);
        drop(root);
    }

    #[tokio::test]
    async fn malformed_registry_rows_do_not_hide_valid_hosts() {
        let (root, fallback) = endpoint("malformed-registry");
        let runtime = temporary_root();
        let endpoint = LocalEndpoint::discover_with_runtime(
            fallback.directory.parent().unwrap(),
            &root,
            Some(&runtime),
        )
        .unwrap();
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(runtime);
            drop(root);
            return;
        };
        let registry = runtime.join("runyte/hosts");
        let malformed = registry.join("malformed.json");
        fs::write(&malformed, b"not json").unwrap();
        fs::set_permissions(&malformed, fs::Permissions::from_mode(0o600)).unwrap();
        let oversized = registry.join("oversized.json");
        fs::write(&oversized, vec![b'x'; 64 * 1024 + 1]).unwrap();
        fs::set_permissions(&oversized, fs::Permissions::from_mode(0o600)).unwrap();

        let hosts = registered_hosts_in(std::slice::from_ref(&registry)).unwrap();
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].id, endpoint.id());

        drop(server);
        endpoint.cleanup().unwrap();
        drop(runtime);
        drop(root);
    }

    #[tokio::test]
    async fn concurrent_hosts_cannot_claim_the_same_name() {
        let (first_root, first_fallback) = endpoint("name-race-first");
        let (second_root, second_fallback) = endpoint("name-race-second");
        let runtime = temporary_root();
        let first = LocalEndpoint::discover_with_runtime(
            first_fallback.directory.parent().unwrap(),
            &first_root,
            Some(&runtime),
        )
        .unwrap();
        let second = LocalEndpoint::discover_with_runtime(
            second_fallback.directory.parent().unwrap(),
            &second_root,
            Some(&runtime),
        )
        .unwrap();
        let Some(first_server) = bind_or_skip(&first).await else {
            drop(runtime);
            drop(first_root);
            drop(second_root);
            return;
        };
        let Some(second_server) = bind_or_skip(&second).await else {
            drop(first_server);
            first.cleanup().unwrap();
            drop(runtime);
            drop(first_root);
            drop(second_root);
            return;
        };

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let (first_result, second_result) = std::thread::scope(|scope| {
            let first_barrier = barrier.clone();
            let first_endpoint = first.clone();
            let first_thread = scope.spawn(move || {
                first_barrier.wait();
                first_endpoint.rename("shared")
            });
            let second_barrier = barrier.clone();
            let second_endpoint = second.clone();
            let second_thread = scope.spawn(move || {
                second_barrier.wait();
                second_endpoint.rename("shared")
            });
            barrier.wait();
            (first_thread.join().unwrap(), second_thread.join().unwrap())
        });
        assert_ne!(first_result.is_ok(), second_result.is_ok());
        let refusal = first_result
            .err()
            .or_else(|| second_result.err())
            .unwrap()
            .to_string();
        assert!(refusal.contains("already used"), "{refusal}");
        let registry = runtime.join("runyte/hosts");
        assert_eq!(
            registered_hosts_in(std::slice::from_ref(&registry))
                .unwrap()
                .iter()
                .filter(|host| host.name.as_deref() == Some("shared"))
                .count(),
            1
        );

        drop(first_server);
        drop(second_server);
        first.cleanup().unwrap();
        second.cleanup().unwrap();
        drop(runtime);
        drop(first_root);
        drop(second_root);
    }

    #[tokio::test]
    async fn old_cleanup_cannot_remove_a_replacement_hosts_registration() {
        let (root, fallback) = endpoint("cleanup-race");
        let runtime = temporary_root();
        let registry = runtime.join("registry");
        let workspace = fallback.directory.parent().unwrap();
        let first = LocalEndpoint::at_directory(
            runtime.join("first"),
            workspace,
            &root,
            EndpointPublication {
                registry: Some(registry.clone()),
                secondary_registry: None,
                inventory_registry: InventoryRegistry::Disabled,
                test_supervisor: None,
                runtime_root: None,
            },
        )
        .unwrap();
        let second = LocalEndpoint::at_directory(
            runtime.join("second"),
            workspace,
            &root,
            EndpointPublication {
                registry: Some(registry.clone()),
                secondary_registry: None,
                inventory_registry: InventoryRegistry::Disabled,
                test_supervisor: None,
                runtime_root: None,
            },
        )
        .unwrap();

        let Some(first_server) = bind_or_skip(&first).await else {
            drop(runtime);
            drop(root);
            return;
        };
        drop(first_server);
        let Some(second_server) = bind_or_skip(&second).await else {
            first.cleanup().unwrap();
            drop(runtime);
            drop(root);
            return;
        };
        first.cleanup().unwrap();

        assert!(second.verify_for_connect().is_ok());
        let registration = registry.join(format!("{}.json", second.id()));
        let metadata: EndpointMetadata =
            serde_json::from_slice(&fs::read(registration).unwrap()).unwrap();
        assert_eq!(decode_path(metadata.socket_bytes).unwrap(), second.socket());

        drop(second_server);
        second.cleanup().unwrap();
        drop(runtime);
        drop(root);
    }

    #[tokio::test]
    async fn dead_registry_entries_are_removed_while_listing() {
        let (root, fallback) = endpoint("dead-registry");
        let runtime = temporary_root();
        let endpoint = LocalEndpoint::discover_with_runtime(
            fallback.directory.parent().unwrap(),
            &root,
            Some(&runtime),
        )
        .unwrap();
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(runtime);
            drop(root);
            return;
        };
        let record = runtime
            .join("runyte/hosts")
            .join(format!("{}.json", endpoint.id()));
        let mut metadata: EndpointMetadata =
            serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
        // Simulate a crashed host whose PID has already been reused by this
        // still-live test process. PID liveness alone must not retain it.
        metadata.pid = std::process::id();
        write_json_atomic(&record, &metadata).unwrap();
        server.stop_abruptly().await;

        assert!(
            registered_hosts_in(&[runtime.join("runyte/hosts")])
                .unwrap()
                .is_empty()
        );
        assert!(!record.exists());

        endpoint.cleanup().unwrap();
        drop(runtime);
        drop(root);
    }

    #[tokio::test]
    async fn an_unobservable_pid_does_not_remove_a_responsive_endpoint() {
        let (root, fallback) = endpoint("hidden-pid-registry");
        let runtime = temporary_root();
        let endpoint = LocalEndpoint::discover_with_runtime(
            fallback.directory.parent().unwrap(),
            &root,
            Some(&runtime),
        )
        .unwrap();
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(runtime);
            drop(root);
            return;
        };
        let record = runtime
            .join("runyte/hosts")
            .join(format!("{}.json", endpoint.id()));
        let mut metadata: EndpointMetadata =
            serde_json::from_slice(&fs::read(endpoint.metadata()).unwrap()).unwrap();
        metadata.pid = 2_000_000_000;
        write_json_atomic(endpoint.metadata(), &metadata).unwrap();
        write_json_atomic(&record, &metadata).unwrap();

        let hosts = registered_hosts_in(&[runtime.join("runyte/hosts")]).unwrap();
        assert_eq!(hosts.len(), 1);
        assert!(record.exists());

        metadata.pid = std::process::id();
        write_json_atomic(endpoint.metadata(), &metadata).unwrap();
        write_json_atomic(&record, &metadata).unwrap();
        drop(server);
        endpoint.cleanup().unwrap();
        drop(runtime);
        drop(root);
    }

    #[tokio::test]
    async fn hostile_endpoint_permissions_are_refused() {
        let (root, endpoint) = endpoint("permissions");
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let directory = endpoint.metadata().parent().unwrap();
        fs::set_permissions(directory, fs::Permissions::from_mode(0o755)).unwrap();
        let error = endpoint.verify_for_connect().unwrap_err().to_string();
        assert!(error.contains("permissions are not private"), "{error}");
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(fs::metadata(directory).unwrap().uid(), unsafe {
            libc::geteuid()
        });
        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn endpoint_metadata_is_bounded_and_validated_before_acceptance() {
        let (root, endpoint) = endpoint("bounded-metadata");
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let original = fs::read(endpoint.metadata()).unwrap();
        let mut metadata: EndpointMetadata = serde_json::from_slice(&original).unwrap();

        fs::write(endpoint.metadata(), vec![b' '; MAX_METADATA_BYTES + 1]).unwrap();
        let error = endpoint.verify_for_connect().unwrap_err().to_string();
        assert!(error.contains("exceeds"), "{error}");

        metadata.project_root_bytes = vec![b'/'; MAX_PERSISTED_PATH_BYTES + 1];
        fs::write(endpoint.metadata(), serde_json::to_vec(&metadata).unwrap()).unwrap();
        let error = format!("{:#}", endpoint.verify_for_connect().unwrap_err());
        assert!(error.contains("project directory exceeds"), "{error}");

        metadata.project_root_bytes = encode_path(&root);
        metadata.name = Some("x".repeat(MAX_HOST_NAME_BYTES + 1));
        fs::write(endpoint.metadata(), serde_json::to_vec(&metadata).unwrap()).unwrap();
        let error = format!("{:#}", endpoint.verify_for_connect().unwrap_err());
        assert!(error.contains("session name cannot exceed"), "{error}");

        fs::write(endpoint.metadata(), original).unwrap();
        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[test]
    fn stored_session_name_input_is_byte_bounded() {
        let (root, endpoint) = endpoint("bounded-stored-name");
        let name_file = endpoint.name_file.as_ref().unwrap();
        prepare_private_directory(name_file.parent().unwrap()).unwrap();
        fs::write(name_file, vec![b'x'; MAX_STORED_NAME_BYTES + 1]).unwrap();
        fs::set_permissions(name_file, fs::Permissions::from_mode(0o600)).unwrap();

        let error = endpoint.load_stored_name().unwrap_err().to_string();
        assert!(error.contains("exceeds"), "{error}");

        drop(root);
    }

    #[tokio::test]
    async fn handshake_is_versioned_and_response_backpressure_is_bounded() {
        let (root, endpoint) = endpoint("handshake");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let geometry = FrameGeometry::default();
        let mut client = LocalClient::connect(&endpoint, geometry, true)
            .await
            .unwrap();
        let ServerEvent::Connected {
            interactive,
            responses,
            ..
        } = server.recv().await.unwrap()
        else {
            panic!("expected connection")
        };
        assert!(interactive);
        responses
            .send(HostResponse::Welcome {
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                features: vec![FeatureGroup::Snapshots, FeatureGroup::Input],
                host_version: CLIENT_VERSION.to_owned(),
            })
            .await
            .unwrap();
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Welcome { .. })
        ));
        let (responses, _held_receiver) = mpsc::channel(RESPONSE_CAPACITY);
        for index in 0..RESPONSE_CAPACITY {
            responses
                .try_send(HostResponse::Error {
                    message: index.to_string(),
                })
                .unwrap();
        }
        assert!(
            responses
                .try_send(HostResponse::Error {
                    message: "slow".to_owned(),
                })
                .is_err()
        );
        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn interactive_handshake_precedes_a_visual_that_woke_the_writer_first() {
        let (root, endpoint) = endpoint("handshake-before-visual");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let mut client = LocalClient::connect(&endpoint, FrameGeometry::default(), true)
            .await
            .unwrap();
        let ServerEvent::Connected { responses, .. } = server.recv().await.unwrap() else {
            panic!("expected connection")
        };
        let mut host = WorkspaceHost::new(App::new(Config::default(), None).unwrap());
        responses
            .try_send(HostResponse::Frame {
                frame: Box::new(host.prepare_frame(FrameGeometry::default()).into()),
            })
            .unwrap();
        // Let the connection writer observe the visual slot while its semantic
        // queue is still empty. The handshake gate must keep that ready frame
        // off the wire until the host supplies its semantic answer.
        tokio::task::yield_now().await;
        responses
            .try_send(HostResponse::Welcome {
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                features: vec![FeatureGroup::Snapshots, FeatureGroup::Input],
                host_version: CLIENT_VERSION.to_owned(),
            })
            .unwrap();

        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Welcome { .. })
        ));
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Frame { .. })
        ));

        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn visual_slot_stays_pending_until_the_connection_finishes_delivery() {
        let mut host = WorkspaceHost::new(App::new(Config::default(), None).unwrap());
        let first = host.prepare_frame(FrameGeometry::default());
        let second = host.prepare_frame(FrameGeometry::default());
        let (responses, mut receiver) = response_channel();
        assert!(!responses.visual_pending());

        responses
            .try_send(HostResponse::Frame {
                frame: Box::new(first.into()),
            })
            .unwrap();
        responses
            .try_send(HostResponse::Frame {
                frame: Box::new(second.into()),
            })
            .unwrap();
        assert!(responses.visual_pending());

        let delivered = receiver.recv().await.unwrap();
        assert!(matches!(delivered, HostResponse::Frame { .. }));
        assert!(
            responses.visual_pending(),
            "taking a frame is not delivery while its socket write is pending"
        );
        receiver.mark_delivered();
        assert!(!responses.visual_pending());
    }

    #[tokio::test]
    async fn replacing_an_in_flight_visual_keeps_the_new_one_pending() {
        let mut host = WorkspaceHost::new(App::new(Config::default(), None).unwrap());
        let frame: crate::protocol::HostFrame = host.prepare_frame(FrameGeometry::default()).into();
        let (responses, mut receiver) = response_channel();
        responses
            .try_send(HostResponse::Frame {
                frame: Box::new(frame.clone()),
            })
            .unwrap();
        assert!(matches!(
            receiver.recv().await,
            Some(HostResponse::Frame { .. })
        ));
        responses
            .try_send(HostResponse::Frame {
                frame: Box::new(frame),
            })
            .unwrap();
        receiver.mark_delivered();
        assert!(
            responses.visual_pending(),
            "acknowledging the old write cannot acknowledge its replacement"
        );
        assert!(matches!(
            receiver.recv().await,
            Some(HostResponse::Frame { .. })
        ));
        receiver.mark_delivered();
        assert!(!responses.visual_pending());
    }

    #[test]
    fn reader_coalesces_editor_damage_chain_while_renderer_is_stalled() {
        let mut host = WorkspaceHost::new(App::new(Config::default(), None).unwrap());
        let base: crate::protocol::HostFrame = host.prepare_frame(FrameGeometry::default()).into();
        let mut middle = base.clone();
        middle.id = crate::protocol::FrameId::from_raw(base.id.get() + 1);
        middle.editor.panes[0].cursor_screen_row = Some(1);
        let mut final_frame = middle.clone();
        final_frame.id = crate::protocol::FrameId::from_raw(middle.id.get() + 1);
        final_frame.editor.panes[0].cursor_screen_row = Some(2);
        let first = crate::protocol::EditorDamageFrame::between(&base, &middle).unwrap();
        let second = crate::protocol::EditorDamageFrame::between(&middle, &final_frame).unwrap();
        let mut reader = FrameCoalescer::default();
        let _unrendered = reader.coalesce(HostResponse::Frame {
            frame: Box::new(base),
        });
        let _unrendered = reader.coalesce(HostResponse::EditorDamage {
            damage: Box::new(first),
        });
        let latest = reader.coalesce(HostResponse::EditorDamage {
            damage: Box::new(second),
        });
        assert!(matches!(latest, HostResponse::Frame { frame } if *frame == final_frame));
    }

    #[tokio::test]
    async fn final_response_survives_a_full_semantic_queue() {
        let (responses, mut receiver) = response_channel();
        for index in 0..RESPONSE_CAPACITY {
            responses
                .try_send(HostResponse::Error {
                    message: index.to_string(),
                })
                .unwrap();
        }
        responses
            .try_send(HostResponse::Detached {
                directory_bytes: None,
            })
            .unwrap();
        drop(responses);

        for index in 0..RESPONSE_CAPACITY {
            assert_eq!(
                receiver.recv().await,
                Some(HostResponse::Error {
                    message: index.to_string(),
                })
            );
        }
        assert_eq!(
            receiver.recv().await,
            Some(HostResponse::Detached {
                directory_bytes: None,
            })
        );
        assert_eq!(receiver.recv().await, None);
    }

    #[tokio::test]
    async fn mismatched_handshake_is_actionably_refused() {
        let (root, endpoint) = endpoint("mismatch");
        let Some(_server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let stream = UnixStream::connect(endpoint.socket()).await.unwrap();
        let (reader, mut writer) = stream.into_split();
        write_message(
            &mut writer,
            &ClientRequest::Hello {
                workspace_open: false,
                protocol: PROTOCOL_VERSION + 1,
                native_media: false,
                directory_handoff: false,
                features: vec![FeatureGroup::Snapshots, FeatureGroup::Input],
                project_root_bytes: encode_path(&endpoint.project_root),
                client_kind: ClientKind::Tui,
                client_version: CLIENT_VERSION.to_owned(),
                role: ClientRole::Interactive,
                geometry: FrameGeometry::default().into(),
            },
        )
        .await
        .unwrap();
        let mut reader = MessageReader::new(reader);
        let response: HostResponse = reader.read().await.unwrap().unwrap();
        assert!(matches!(
            response,
            HostResponse::Refused { message }
                if message.contains("incompatible") && message.contains("protocol")
        ));
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn large_previews_survive_attach_and_buffered_reattach() {
        use super::super::transport_shared::preview_tests::{
            assert_large_previews, large_preview_response,
        };
        let (root, endpoint) = endpoint("large-previews");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            return;
        };
        // Exercise the async reader, then the dedicated blocking reader used
        // by an attached frontend, with the same retained capture generation.
        for buffered in [false, true] {
            let mut client = if buffered {
                None
            } else {
                Some(
                    LocalClient::connect_with_media(
                        &endpoint,
                        FrameGeometry::default(),
                        true,
                        false,
                        true,
                    )
                    .await
                    .unwrap(),
                )
            };
            let mut buffered_client = if buffered {
                Some(
                    BufferedLocalClient::connect_with_media(
                        &endpoint,
                        FrameGeometry::default(),
                        false,
                        true,
                    )
                    .await
                    .unwrap(),
                )
            } else {
                None
            };
            let ServerEvent::Connected { responses, .. } = server.recv().await.unwrap() else {
                panic!("expected attachment");
            };
            responses
                .send(HostResponse::Welcome {
                    protocol: PROTOCOL_VERSION,
                    pid: std::process::id(),
                    features: vec![],
                    host_version: CLIENT_VERSION.into(),
                })
                .await
                .unwrap();
            let welcome = if let Some(client) = client.as_mut() {
                client.recv().await.unwrap()
            } else {
                buffered_client
                    .as_mut()
                    .unwrap()
                    .recv_handshake()
                    .await
                    .unwrap()
            };
            assert!(matches!(welcome, Some(HostResponse::Welcome { .. })));
            responses.send(large_preview_response()).await.unwrap();
            let frame = if let Some(client) = client.as_mut() {
                client.recv().await.unwrap()
            } else {
                buffered_client.as_mut().unwrap().recv().await.unwrap()
            };
            assert_large_previews(frame.unwrap());
            drop(client);
            drop(buffered_client);
            assert!(matches!(
                server.recv().await,
                Some(ServerEvent::Disconnected { .. })
            ));
        }
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn invalid_handshake_fields_are_refused_before_connection() {
        let (root, endpoint) = endpoint("invalid-handshake");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let stream = UnixStream::connect(endpoint.socket()).await.unwrap();
        let (reader, mut writer) = stream.into_split();
        write_message(
            &mut writer,
            &ClientRequest::Hello {
                workspace_open: false,
                protocol: PROTOCOL_VERSION,
                native_media: false,
                directory_handoff: false,
                features: vec![
                    FeatureGroup::Control,
                    FeatureGroup::Buffers,
                    FeatureGroup::Wait,
                ],
                project_root_bytes: encode_path(&endpoint.project_root),
                client_kind: ClientKind::Control,
                client_version: String::new(),
                role: ClientRole::Control,
                geometry: FrameGeometry::default().into(),
            },
        )
        .await
        .unwrap();
        let response: HostResponse = MessageReader::new(reader).read().await.unwrap().unwrap();
        assert!(matches!(
            response,
            HostResponse::Refused { message } if message.contains("version length")
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), server.recv())
                .await
                .is_err(),
            "an invalid handshake reached the workspace host"
        );
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn malformed_established_messages_always_disconnect_host_state() {
        for (name, payload) in [
            ("malformed-established", b"{not-json}\n".as_slice()),
            ("truncated-established", b"{\"type\":\"health\"".as_slice()),
        ] {
            let (host_stream, stream) = tokio::io::duplex(MAX_MESSAGE_BYTES + 1);
            let (events, mut server) = mpsc::channel(EVENT_CAPACITY);
            let project_root = encode_path(Path::new("/malformed-frame-test"));
            tokio::spawn(serve_connection(
                17,
                host_stream,
                events,
                project_root.clone(),
                None,
            ));
            let (reader, mut writer) = tokio::io::split(stream);
            write_message(
                &mut writer,
                &ClientRequest::Hello {
                    workspace_open: false,
                    protocol: PROTOCOL_VERSION,
                    native_media: false,
                    directory_handoff: false,
                    features: vec![
                        FeatureGroup::Control,
                        FeatureGroup::Buffers,
                        FeatureGroup::Wait,
                    ],
                    project_root_bytes: project_root,
                    client_kind: ClientKind::Control,
                    client_version: CLIENT_VERSION.to_owned(),
                    role: ClientRole::Control,
                    geometry: FrameGeometry::default().into(),
                },
            )
            .await
            .unwrap();
            let ServerEvent::Connected { id, responses, .. } = server.recv().await.unwrap() else {
                panic!("expected connection");
            };
            responses
                .send(HostResponse::Welcome {
                    protocol: PROTOCOL_VERSION,
                    pid: std::process::id(),
                    features: vec![
                        FeatureGroup::Control,
                        FeatureGroup::Buffers,
                        FeatureGroup::Wait,
                    ],
                    host_version: CLIENT_VERSION.to_owned(),
                })
                .await
                .unwrap();
            let mut reader = MessageReader::new(reader);
            assert!(matches!(
                reader.read::<HostResponse>().await.unwrap(),
                Some(HostResponse::Welcome { .. })
            ));
            writer.write_all(payload).await.unwrap();
            writer.shutdown().await.unwrap();
            let failure = tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap();
            let Some(ServerEvent::TransportFailure {
                id: failed,
                message,
                cause,
            }) = failure
            else {
                panic!("expected a transport failure before disconnection, got {failure:?}");
            };
            assert_eq!(failed, id);
            assert_eq!(cause, TransportFailureCause::InvalidMessage, "{name}");
            assert!(
                message.contains("workspace transport"),
                "the {name} framing reason must survive: {message}"
            );
            assert!(matches!(
                tokio::time::timeout(Duration::from_secs(1), server.recv())
                    .await
                    .unwrap(),
                Some(ServerEvent::Disconnected { id: disconnected }) if disconnected == id
            ));
        }
    }

    fn workspace_handoff() -> HostResponse {
        HostResponse::SwitchWorkspace {
            target: Box::new(crate::protocol::WorkspaceSwitchTarget::Previous),
            working_directory_bytes: encode_path(std::path::Path::new("/")),
            running_only: false,
            visit: None,
            arrive_in_working_directory: false,
        }
    }

    /// A connection past its handshake, with the host's end of it.
    async fn welcomed_connection(
        server: &mut LocalServer,
        endpoint: &LocalEndpoint,
    ) -> (LocalClient, u64, ResponseSender) {
        let mut client = LocalClient::connect(endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        let Some(ServerEvent::Connected { id, responses, .. }) = server.recv().await else {
            panic!("expected connection");
        };
        responses
            .send(HostResponse::Welcome {
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                features: vec![FeatureGroup::Control],
                host_version: CLIENT_VERSION.to_owned(),
            })
            .await
            .unwrap();
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Welcome { .. })
        ));
        (client, id, responses)
    }

    #[tokio::test]
    async fn a_written_handoff_is_reported_before_the_connection_closes() {
        let (root, endpoint) = endpoint("handoff-delivered");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let (mut client, id, responses) = welcomed_connection(&mut server, &endpoint).await;
        responses.try_send(workspace_handoff()).unwrap();
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::SwitchWorkspace { .. })
        ));
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap(),
            Some(ServerEvent::HandoffDelivered { id: delivered }) if delivered == id
        ));
        drop(client);
        drop(responses);
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap(),
            Some(ServerEvent::Disconnected { id: closed }) if closed == id
        ));
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_handoff_queued_for_a_departed_client_is_never_reported_delivered() {
        let (root, endpoint) = endpoint("handoff-undelivered");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let (client, id, responses) = welcomed_connection(&mut server, &endpoint).await;
        drop(client);
        // Whether the write observes the hang-up or EOF ends the connection
        // first, the reply never reaches anyone.
        let _ = responses.try_send(workspace_handoff());
        let event = tokio::time::timeout(Duration::from_secs(1), server.recv())
            .await
            .unwrap();
        assert!(
            matches!(event, Some(ServerEvent::Disconnected { id: closed }) if closed == id),
            "a departed client must close with no delivery report or failure: {event:?}"
        );
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_refused_reply_marks_the_queue_as_overrun() {
        let (responses, receiver) = response_channel();
        let reply = || HostResponse::Error {
            message: "x".to_owned(),
        };
        for _ in 0..super::super::transport_shared::RESPONSE_CAPACITY {
            responses.try_send(reply()).unwrap();
        }
        assert!(!receiver.overrun(), "a queue that still fits is healthy");
        assert!(matches!(
            responses.try_send(reply()),
            Err(tokio::sync::mpsc::error::TrySendError::Full(_))
        ));
        assert!(receiver.overrun());
    }

    #[tokio::test]
    async fn requests_outside_the_connection_role_receive_an_error() {
        assert!(!request_allowed_for_role(
            &ClientRequest::Invoke {
                command: crate::protocol::CommandRequest::at(
                    "write",
                    crate::protocol::FrameId::from_raw(1),
                    crate::protocol::BufferId::from(crate::workspace::BufferId::from_raw(1)),
                    crate::protocol::BufferRevision::from(
                        crate::workspace::BufferRevision::from_raw(1),
                    ),
                ),
            },
            ClientRole::Control,
        ));
        assert!(!request_allowed_for_role(
            &ClientRequest::RenameHost {
                name: "renamed".to_owned(),
            },
            ClientRole::Interactive,
        ));
        assert!(request_allowed_for_role(
            &ClientRequest::Health,
            ClientRole::Interactive,
        ));
        assert!(request_allowed_for_role(
            &ClientRequest::Health,
            ClientRole::Control,
        ));
        for request in [
            ClientRequest::NativeSwitchCommit { receipt: 1 },
            ClientRequest::NativeParentSwitchCommitObserved { receipt: 1 },
            ClientRequest::NativeSwitchAbort { receipt: 1 },
        ] {
            assert!(request_allowed_for_role(&request, ClientRole::Interactive));
            assert!(!request_allowed_for_role(&request, ClientRole::Control));
        }
        let (root, endpoint) = endpoint("role-request");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let mut client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        let ServerEvent::Connected { id, responses, .. } = server.recv().await.unwrap() else {
            panic!("expected connection");
        };
        responses
            .send(HostResponse::Welcome {
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                features: vec![
                    FeatureGroup::Control,
                    FeatureGroup::Buffers,
                    FeatureGroup::Wait,
                ],
                host_version: CLIENT_VERSION.to_owned(),
            })
            .await
            .unwrap();
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Welcome { .. })
        ));
        client.send(&ClientRequest::Health).await.unwrap();
        client
            .send(&ClientRequest::Input {
                presented_frame: None,
                event: crate::protocol::InputEvent::Text("not control input".to_owned()),
                repeated: false,
            })
            .await
            .unwrap();
        assert!(matches!(
            server.recv().await,
            Some(ServerEvent::Request {
                id: request_id,
                request: ClientRequest::Health,
            }) if request_id == id
        ));
        responses
            .send(HostResponse::Health {
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                interactive_attached: false,
                unsaved_buffers: 0,
                open_buffers: 0,
                pending_wait_requests: 0,
                plugin_jobs: 0,
                activity_leases: 0,
                activities: Box::new([]),
                live_terminals: 0,
                terminal_sessions: 0,
                terminal_line_activity_unix_seconds: None,
                unread_terminals: 0,
                terminal_bell: false,
                attachment: None,
            })
            .await
            .unwrap();
        let Some(ServerEvent::ProtocolError {
            id: rejected_id,
            message,
        }) = server.recv().await
        else {
            panic!("expected role rejection after health request");
        };
        assert_eq!(rejected_id, id);
        assert!(message.contains("connection role"), "{message}");
        responses
            .send(HostResponse::Error { message })
            .await
            .unwrap();
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Health { .. })
        ));
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Error { message }) if message.contains("connection role")
        ));
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn incomplete_handshakes_cannot_grow_connection_tasks_without_bound() {
        let (root, endpoint) = endpoint("connection-bound");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let mut held = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            let mut stream = UnixStream::connect(endpoint.socket()).await.unwrap();
            stream.write_all(b"{").await.unwrap();
            held.push(stream);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;

        let client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(200), server.recv())
                .await
                .is_err(),
            "an excess connection retained another handshake task"
        );
        // It waits for a slot, as after a suspension, rather than being refused.
        drop(held.pop());
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap(),
            Some(ServerEvent::Connected {
                interactive: false,
                ..
            })
        ));
        drop(client);
        drop(held);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_failed_accept_is_tried_again_until_the_server_stops() {
        use std::sync::atomic::Ordering;

        let (root, endpoint) = endpoint("accept-failure");
        let Some(listener) = listener_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let (listener, failures) = Starved::new(listener);
        let mut server = LocalServer::serve(&endpoint, listener);
        let mut clients = Vec::new();
        for _ in 0..2 {
            failures.store(3, Ordering::SeqCst);
            let client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
                .await
                .unwrap();
            let event = tokio::time::timeout(Duration::from_secs(10), server.recv())
                .await
                .unwrap();
            assert!(matches!(&event, Some(ServerEvent::Connected { .. })));
            assert_eq!(failures.load(Ordering::SeqCst), 0);
            clients.push((client, event));
        }

        failures.store(usize::MAX, Ordering::SeqCst);
        let _client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        while failures.load(Ordering::SeqCst) == usize::MAX {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tokio::time::timeout(Duration::from_secs(10), server.stop_abruptly())
            .await
            .expect("a failing accept kept the server from stopping");
        assert!(UnixStream::connect(endpoint.socket()).await.is_err());
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_connection_is_refused_when_no_other_one_ends() {
        let (root, endpoint) = endpoint("connection-refusal");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let mut held = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            let client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
                .await
                .unwrap();
            let event = tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap();
            held.push((client, event));
        }

        let started = std::time::Instant::now();
        for _ in 0..4 {
            let mut excess = UnixStream::connect(endpoint.socket()).await.unwrap();
            let mut byte = [0_u8; 1];
            let read = excess.read(&mut byte).await;
            assert_eq!(read.unwrap(), 0);
        }
        assert!(started.elapsed() >= CONNECTION_SLOT_WAIT);
        assert!(
            started.elapsed() < CONNECTION_SLOT_WAIT * 2,
            "every excess connection waited"
        );

        // One that ends makes room again.
        drop(held.pop());
        // Unanswered, so the host reports a failure before the disconnection.
        while !matches!(
            tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap(),
            Some(ServerEvent::Disconnected { .. })
        ) {}
        // Its task gives the slot back just after saying so.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap(),
            Some(ServerEvent::Connected { .. })
        ));
        drop(held);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_peer_that_stops_reading_cannot_hold_a_write_forever() {
        let (mut writer, _reader) = tokio::io::duplex(1);
        let error = write_message_with_timeout(
            &mut writer,
            &serde_json::json!({ "payload": "x".repeat(64 * 1024) }),
            Duration::from_millis(20),
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(error.contains("timed out"), "{error}");
    }

    #[tokio::test]
    async fn a_slow_but_reading_peer_receives_a_whole_message() {
        // The message is far larger than the pipe, so every write blocks
        // until the peer drains what is already there. No single write waits
        // longer than the peer's pause, while the transfer as a whole takes
        // several times the stall budget: a deadline spanning the message
        // would cut this frame in half and leave the peer reading a message
        // that ends inside itself.
        let (mut writer, mut reader) = tokio::io::duplex(512);
        let message = serde_json::json!({ "payload": "x".repeat(8 * 1024) });
        let drain = tokio::spawn(async move {
            let mut received = Vec::new();
            let mut chunk = [0_u8; 512];
            loop {
                tokio::time::sleep(Duration::from_millis(20)).await;
                let count = reader.read(&mut chunk).await.unwrap();
                if count == 0 {
                    break;
                }
                received.extend_from_slice(&chunk[..count]);
                if received.last() == Some(&b'\n') {
                    break;
                }
            }
            received
        });
        let stall = Duration::from_millis(250);
        let started = std::time::Instant::now();
        write_message_with_timeout(&mut writer, &message, stall)
            .await
            .unwrap();
        assert!(
            started.elapsed() > stall,
            "the transfer was too quick to distinguish a stall budget from a message one"
        );
        let received = drain.await.unwrap();
        assert_eq!(received.last(), Some(&b'\n'), "message was not terminated");
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&received[..received.len() - 1]).unwrap(),
            message,
            "the peer read a truncated message"
        );
    }

    #[tokio::test]
    async fn closing_the_response_channel_delivers_what_is_queued_before_disconnecting() {
        // How a shutting-down host ends an attachment without truncating it:
        // the queued responses are written first and the socket closes on a
        // frame boundary, so the peer reads a clean end of stream.
        let (root, endpoint) = endpoint("shutdown-flush");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let mut client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        let ServerEvent::Connected { id, responses, .. } = server.recv().await.unwrap() else {
            panic!("expected connection");
        };
        responses
            .try_send(HostResponse::Error {
                message: "x".repeat(64 * 1024),
            })
            .unwrap();
        responses.try_send(HostResponse::ShuttingDown).unwrap();
        drop(responses);
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Error { message }) if message.len() == 64 * 1024
        ));
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::ShuttingDown)
        ));
        assert!(
            client.recv().await.unwrap().is_none(),
            "the connection did not end on a frame boundary"
        );
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(3), server.recv())
                .await
                .expect("connection did not report its end"),
            Some(ServerEvent::Disconnected { id: disconnected }) if disconnected == id
        ));
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_buffered_client_handshake_is_not_answered_by_a_waiting_frame() {
        use std::io::Write as _;

        let (client, mut server) = std::os::unix::net::UnixStream::pair().unwrap();
        client.set_nonblocking(true).unwrap();
        let client = UnixStream::from_std(client).unwrap();
        let mut client = BufferedLocalClient::from_connected_stream(client).unwrap();
        let mut host = WorkspaceHost::new(App::new(Config::default(), None).unwrap());
        let mut frame = serde_json::to_vec(&HostResponse::Frame {
            frame: Box::new(host.prepare_frame(FrameGeometry::default()).into()),
        })
        .unwrap();
        frame.push(b'\n');
        server.write_all(&frame).unwrap();

        // The reader thread puts that frame in the replaceable visual slot,
        // where a `select!` pass can reach it while the semantic queue is
        // still empty. The handshake must wait for the semantic answer.
        assert!(
            tokio::time::timeout(Duration::from_millis(250), client.recv_handshake())
                .await
                .is_err(),
            "a frame answered the client handshake"
        );

        let mut welcome = serde_json::to_vec(&HostResponse::Welcome {
            protocol: PROTOCOL_VERSION,
            pid: std::process::id(),
            features: vec![FeatureGroup::Snapshots, FeatureGroup::Input],
            host_version: CLIENT_VERSION.to_owned(),
        })
        .unwrap();
        welcome.push(b'\n');
        server.write_all(&welcome).unwrap();

        assert!(matches!(
            client.recv_handshake().await.unwrap(),
            Some(HostResponse::Welcome { .. })
        ));
        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Frame { .. })
        ));
    }

    #[tokio::test]
    async fn buffered_client_drains_the_socket_while_its_consumer_is_blocked() {
        use std::io::Write as _;

        // `#[tokio::test]` uses one current-thread worker. Both the blocking
        // wait below and a synchronous terminal draw therefore prevent any
        // Tokio response task from running; only a genuinely independent
        // reader can drain more than the socket buffer during that interval.
        let (client, mut server) = std::os::unix::net::UnixStream::pair().unwrap();
        client.set_nonblocking(true).unwrap();
        let client = UnixStream::from_std(client).unwrap();
        let mut client = BufferedLocalClient::from_connected_stream(client).unwrap();
        let payload = "x".repeat(4 * 1024 * 1024);
        let mut encoded = serde_json::to_vec(&HostResponse::Error {
            message: payload.clone(),
        })
        .unwrap();
        encoded.push(b'\n');
        let (finished, completion) = std::sync::mpsc::sync_channel(1);
        let writer = std::thread::spawn(move || {
            let result = server.write_all(&encoded);
            let _ = finished.send(result);
        });

        std::thread::sleep(CONNECTION_WRITE_STALL + Duration::from_millis(250));
        let written = completion
            .try_recv()
            .expect("the independent reader did not drain a blocked one-worker client");
        if written
            .as_ref()
            .err()
            .is_some_and(|error| error.raw_os_error() == Some(libc::EPERM))
        {
            writer.join().unwrap();
            drop(client);
            return;
        }
        written.unwrap();

        assert!(matches!(
            client.recv().await.unwrap(),
            Some(HostResponse::Error { message }) if message == payload
        ));
        writer.join().unwrap();
        drop(client);
    }

    #[tokio::test]
    async fn a_peer_that_closed_first_disconnects_without_a_transport_failure() {
        // A client that has what it came for exits, and the host's next write
        // to it fails. The connection ended the way connections are meant to,
        // so the host must not be told the transport broke.
        let (root, endpoint) = endpoint("peer-hangup");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let client = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        let ServerEvent::Connected { id, responses, .. } = server.recv().await.unwrap() else {
            panic!("expected connection");
        };
        drop(client);
        // Large enough that the write cannot be absorbed by a send buffer
        // belonging to a peer that is already gone.
        responses
            .try_send(HostResponse::Error {
                message: "x".repeat(4 * 1024 * 1024),
            })
            .unwrap();
        let event = tokio::time::timeout(Duration::from_secs(3), server.recv())
            .await
            .expect("connection did not report its end");
        assert!(
            matches!(event, Some(ServerEvent::Disconnected { id: disconnected }) if disconnected == id),
            "a closed peer must be reported only as a disconnection, got {event:?}"
        );
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn an_established_stalled_peer_disconnects_and_releases_its_slot() {
        let (root, endpoint) = endpoint("write-timeout");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let stream = UnixStream::connect(endpoint.socket()).await.unwrap();
        let (reader, mut writer) = stream.into_split();
        write_message(
            &mut writer,
            &ClientRequest::Hello {
                workspace_open: false,
                protocol: PROTOCOL_VERSION,
                native_media: false,
                directory_handoff: false,
                features: vec![
                    FeatureGroup::Control,
                    FeatureGroup::Buffers,
                    FeatureGroup::Wait,
                ],
                project_root_bytes: encode_path(&endpoint.project_root),
                client_kind: ClientKind::Control,
                client_version: CLIENT_VERSION.to_owned(),
                role: ClientRole::Control,
                geometry: FrameGeometry::default().into(),
            },
        )
        .await
        .unwrap();
        let ServerEvent::Connected { id, responses, .. } = server.recv().await.unwrap() else {
            panic!("expected connection");
        };
        responses
            .send(HostResponse::Welcome {
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                features: vec![
                    FeatureGroup::Control,
                    FeatureGroup::Buffers,
                    FeatureGroup::Wait,
                ],
                host_version: CLIENT_VERSION.to_owned(),
            })
            .await
            .unwrap();
        let mut reader = MessageReader::new(reader);
        assert!(matches!(
            reader.read::<HostResponse>().await.unwrap(),
            Some(HostResponse::Welcome { .. })
        ));
        responses
            .send(HostResponse::Error {
                message: "x".repeat(7 * 1024 * 1024),
            })
            .await
            .unwrap();
        let failure = tokio::time::timeout(
            CONNECTION_WRITE_STALL + Duration::from_secs(3),
            server.recv(),
        )
        .await
        .expect("stalled write did not time out");
        let Some(ServerEvent::TransportFailure {
            id: failed,
            message,
            cause,
        }) = failure
        else {
            panic!("expected a write failure before disconnection, got {failure:?}");
        };
        assert_eq!(failed, id);
        assert_eq!(cause, TransportFailureCause::WriteTimedOut);
        assert!(
            message.contains("workspace transport write timed out"),
            "{message}"
        );
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap(),
            Some(ServerEvent::Disconnected { id: disconnected }) if disconnected == id
        ));
        drop(reader);
        drop(writer);
        tokio::time::sleep(Duration::from_millis(20)).await;

        let _replacement = LocalClient::connect(&endpoint, FrameGeometry::default(), false)
            .await
            .unwrap();
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(1), server.recv())
                .await
                .unwrap(),
            Some(ServerEvent::Connected { .. })
        ));
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_timed_out_client_writer_is_poisoned() {
        let (writer, _reader) = tokio::io::duplex(1);
        let mut writer = Some(writer);
        let error = write_client_message(
            &mut writer,
            &serde_json::json!({ "payload": "x".repeat(64 * 1024) }),
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(error.contains("timed out"), "{error}");
        assert!(writer.is_none());
        let error = write_client_message(&mut writer, &serde_json::json!({ "next": true }))
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("writer is closed"), "{error}");
    }

    #[tokio::test]
    async fn live_recorded_process_prevents_socket_unlink_and_transient_errors_are_not_stale() {
        let (root, endpoint) = endpoint("live-process");
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        server.stop_abruptly().await;
        let error = match LocalServer::bind(&endpoint).await {
            Ok(_) => panic!("live recorded process unexpectedly allowed endpoint replacement"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("process is still alive"), "{error}");
        assert!(endpoint.socket().exists());
        assert!(endpoint.metadata().exists());
        assert!(!is_conclusive_stale(&io::Error::from(
            io::ErrorKind::Interrupted
        )));
        assert!(!is_conclusive_stale(&io::Error::from(
            io::ErrorKind::PermissionDenied
        )));
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn missing_required_feature_groups_are_refused() {
        let (root, endpoint) = endpoint("features");
        let Some(_server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let stream = UnixStream::connect(endpoint.socket()).await.unwrap();
        let (reader, mut writer) = stream.into_split();
        write_message(
            &mut writer,
            &ClientRequest::Hello {
                workspace_open: false,
                protocol: PROTOCOL_VERSION,
                native_media: false,
                directory_handoff: false,
                features: vec![FeatureGroup::Snapshots],
                project_root_bytes: encode_path(&endpoint.project_root),
                client_kind: ClientKind::Tui,
                client_version: CLIENT_VERSION.to_owned(),
                role: ClientRole::Interactive,
                geometry: FrameGeometry::default().into(),
            },
        )
        .await
        .unwrap();
        let mut reader = MessageReader::new(reader);
        let response: HostResponse = reader.read().await.unwrap().unwrap();
        assert!(matches!(
            response,
            HostResponse::Refused { message } if message.contains("feature set")
        ));
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn a_client_advertising_extra_feature_groups_is_accepted() {
        // Role coverage is what matters, not an exact list, so a later client
        // can gain a group without the host refusing it. Order must not
        // matter either.
        let (root, endpoint) = endpoint("superset-features");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let stream = UnixStream::connect(endpoint.socket()).await.unwrap();
        let (_reader, mut writer) = stream.into_split();
        write_message(
            &mut writer,
            &ClientRequest::Hello {
                workspace_open: false,
                protocol: PROTOCOL_VERSION,
                native_media: false,
                directory_handoff: false,
                features: vec![
                    FeatureGroup::Wait,
                    FeatureGroup::Input,
                    FeatureGroup::Control,
                    FeatureGroup::Buffers,
                    FeatureGroup::Snapshots,
                ],
                project_root_bytes: encode_path(&endpoint.project_root),
                client_kind: ClientKind::Tui,
                client_version: CLIENT_VERSION.to_owned(),
                role: ClientRole::Interactive,
                geometry: FrameGeometry::default().into(),
            },
        )
        .await
        .unwrap();
        assert!(matches!(
            server.recv().await.unwrap(),
            ServerEvent::Connected {
                interactive: true,
                ..
            }
        ));
        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn oversized_wire_messages_are_rejected_before_deserialization() {
        let (mut writer, reader) = tokio::io::duplex(64 * 1024);
        let write = tokio::spawn(async move {
            let chunk = vec![b'x'; 64 * 1024];
            let mut remaining = MAX_MESSAGE_BYTES + 1;
            while remaining > 0 {
                let take = remaining.min(chunk.len());
                writer.write_all(&chunk[..take]).await.unwrap();
                remaining -= take;
            }
            writer.write_all(b"\n").await.unwrap();
        });
        let error = MessageReader::new(reader)
            .read::<serde_json::Value>()
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("exceeds"), "{error}");
        write.abort();
    }

    #[tokio::test]
    async fn a_partially_read_message_survives_select_cancellation() {
        // Both transport loops read inside `select!`. A message larger than
        // the internal buffer arrives in pieces, and the competing branch
        // becomes ready only after the read has consumed part of it and
        // parked. Losing those bytes would resume mid-message and desync the
        // stream for the rest of the connection.
        let (mut writer, reader) = tokio::io::duplex(1024 * 1024);
        let message = serde_json::json!({ "payload": "y".repeat(200_000) });
        let encoded = serde_json::to_vec(&message).unwrap();
        let mut reader = MessageReader::new(reader);
        let (other_tx, mut other_rx) = mpsc::channel::<()>(8);

        writer.write_all(&encoded[..100_000]).await.unwrap();
        let rest = encoded[100_000..].to_vec();
        let feeder = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            other_tx.send(()).await.unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            writer.write_all(&rest).await.unwrap();
            writer.write_all(b"\n").await.unwrap();
            // Hold the writer so the reader never observes a premature EOF.
            tokio::time::sleep(Duration::from_secs(5)).await;
        });

        let mut cancellations = 0;
        let received = loop {
            tokio::select! {
                Some(()) = other_rx.recv() => cancellations += 1,
                result = reader.read::<serde_json::Value>() => break result.unwrap().unwrap(),
            }
        };
        assert_eq!(cancellations, 1, "the read was not actually cancelled");
        assert_eq!(received, message);
        feeder.abort();
    }

    #[tokio::test]
    async fn framing_stays_aligned_across_repeated_cancellation() {
        // Every message must still be delivered, in order, when the reader is
        // cancelled repeatedly while messages stream in.
        let (mut writer, reader) = tokio::io::duplex(1024 * 1024);
        let mut reader = MessageReader::new(reader);
        let expected = (0..8)
            .map(|index| serde_json::json!({ "index": index, "pad": "z".repeat(30_000) }))
            .collect::<Vec<_>>();
        let payload = expected.clone();
        let feeder = tokio::spawn(async move {
            for message in payload {
                writer
                    .write_all(&serde_json::to_vec(&message).unwrap())
                    .await
                    .unwrap();
                writer.write_all(b"\n").await.unwrap();
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        });

        let mut interrupts = tokio::time::interval(Duration::from_micros(200));
        let mut received = Vec::new();
        while received.len() < expected.len() {
            tokio::select! {
                _ = interrupts.tick() => {}
                result = reader.read::<serde_json::Value>() => {
                    received.push(result.unwrap().unwrap());
                }
            }
        }
        assert_eq!(received, expected);
        feeder.abort();
    }
}

#[cfg(test)]
mod state_location_tests {
    use super::*;
    use crate::{test_support::TestRuntimeRoot, workspace_state::StateLocation};

    #[test]
    fn short_socket_budget_covers_long_macos_homes_and_largest_uid() {
        let project = Path::new("/Users/example");
        let location = StateLocation::out_of_tree(
            project,
            Path::new("/Users/example/Library/Application Support/runyte"),
        );
        let ordinary = location.as_path().join("host/workspace.sock");
        assert_eq!(ordinary.as_os_str().as_encoded_bytes().len(), 113);
        for base in ["/tmp", "/private/tmp"] {
            let socket = short_endpoint_directory(
                &Path::new(base).join(format!("runyte-{}", u32::MAX)),
                &location,
            )
            .join("s");
            assert_eq!(
                socket.as_os_str().as_encoded_bytes().len(),
                if base == "/tmp" { 90 } else { 98 }
            );
            assert!(socket.as_os_str().as_encoded_bytes().len() <= 103);
            assert!(socket.as_os_str().as_encoded_bytes().len() <= socket_path_capacity());
        }
    }

    #[test]
    fn state_namespaces_keep_full_workspace_identity_and_respect_runtime_preference() {
        let root = TestRuntimeRoot::new("state-sock").unwrap();
        let project = root.create_private_dir("p").unwrap();
        let first = StateLocation::out_of_tree(&project, &root.join("a"));
        let second = StateLocation::out_of_tree(&project, &root.join("b"));
        let a = LocalEndpoint::discover_location_with(&first, &project, None, root.path()).unwrap();
        let b =
            LocalEndpoint::discover_location_with(&second, &project, None, root.path()).unwrap();
        assert_ne!(a.socket(), b.socket());
        assert_eq!(a.id(), workspace_id(&project));
        assert_eq!(a.socket().parent().unwrap().file_name().unwrap(), a.id());
        let runtime = root.create_private_dir("runtime").unwrap();
        let preferred =
            LocalEndpoint::discover_location_with(&first, &project, Some(&runtime), root.path())
                .unwrap();
        assert!(preferred.socket().starts_with(runtime.join("runyte")));
        assert_eq!(preferred.state_location(), &first);
        let long_runtime = root.join("r".repeat(socket_path_capacity()));
        fs::create_dir(&long_runtime).unwrap();
        set_mode(&long_runtime, 0o700).unwrap();
        let fallback = LocalEndpoint::discover_location_with(
            &first,
            &project,
            Some(&long_runtime),
            root.path(),
        )
        .unwrap();
        assert_eq!(fallback.socket(), a.socket());
        assert_eq!(fallback.state_location(), &first);
        let metadata = EndpointMetadata {
            protocol: PROTOCOL_VERSION,
            pid: std::process::id(),
            id: a.id().to_owned(),
            name: None,
            project_root_bytes: encode_path(&project),
            socket_bytes: encode_path(a.socket()),
            out_of_tree_state_bytes: Some(encode_path(first.as_path())),
        };
        validate_metadata_fields(&metadata).unwrap();
        let recovered =
            LocalEndpoint::from_registered(&metadata, &root.join("registry/row.json")).unwrap();
        assert_eq!(recovered.state_location(), &first);
        assert_eq!(recovered.socket(), a.socket());
        let mut bad = metadata;
        bad.out_of_tree_state_bytes = Some(encode_path(&root.join("other")));
        assert!(validate_metadata_fields(&bad).is_err());
    }
}
