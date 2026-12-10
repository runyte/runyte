// SPDX-License-Identifier: MPL-2.0

//! Starting and reaching persistent session hosts.
//!
//! Every caller that needs a host running at a known endpoint — restarting one,
//! serving a `--wait` request, or opening a workspace from the editor — goes
//! through [`start_detached_host`]. Keeping one recipe means the detachment,
//! environment, and readiness rules cannot drift apart between them.
//!
//! Nothing here owns a terminal or an editor. The executable to run is a
//! parameter rather than [`std::env::current_exe`] so tests can point it at a
//! test binary.

use std::{
    ffi::OsString,
    fmt, fs, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};

#[path = "lifecycle/stderr.rs"]
mod stderr;

use crate::app::FrameGeometry;
use crate::protocol::{ClientRequest, HostResponse, validate_welcome};
use crate::{config, external_open, project_root};

use super::transport::{
    IncompatibleHost, LocalClient, LocalEndpoint, PublishedHost, RegisteredHost, process_is_alive,
    registered_hosts, request_process_exit,
};

/// A detached host could not start because the executable selected by its
/// caller disappeared before spawn.
#[derive(Debug)]
pub struct UnavailableStartupExecutable {
    executable: PathBuf,
    source: io::Error,
}

impl fmt::Display for UnavailableStartupExecutable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "startup executable {} is no longer available; it may have been rebuilt, moved, or upgraded while this client was running",
            self.executable.display()
        )
    }
}

impl std::error::Error for UnavailableStartupExecutable {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// How long a host may take to answer a client that starts it or switches to it,
/// as wall-clock time from the request. Publishing an endpoint syncs several files, so a
/// stalled disk can hold up a healthy host for many seconds.
///
/// An integrated terminal gives the outer client 30 seconds to switch to the
/// session its `runyte -a` asked for. The whole switch must fail well within
/// that, or the shell would report a failure for a switch that still succeeds.
pub const HOST_START_LIMIT: Duration = Duration::from_secs(15);

/// [`HOST_START_LIMIT`], which a fixture may replace with a number of seconds.
/// Release builds do not consult it.
pub(crate) fn host_start_limit() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(seconds) = std::env::var("RUNYTE_TEST_HOST_START_LIMIT")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
    {
        return Duration::from_secs(seconds);
    }
    HOST_START_LIMIT
}

/// How many times to look whether a host has stopped before giving up.
const STOP_ATTEMPTS: u32 = 200;
/// How often to look whether a host has started or stopped.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
/// A lifecycle control peer must complete its welcome or one request/response
/// exchange promptly. Interactive connections remain long-lived; this bound
/// applies only to the short control operations in this module.
#[cfg(not(test))]
const LIFECYCLE_IO_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(test)]
const LIFECYCLE_IO_TIMEOUT: Duration = Duration::from_secs(1);
/// What an attachment to a host that has just been started gets at least, also
/// when the start took up the limit.
const MINIMUM_ATTACH_TIME: Duration = Duration::from_secs(5);

/// Opens a non-interactive control connection and completes its handshake.
///
/// This doubles as the liveness check for a host: a successful return means the
/// host is accepting connections and speaks a compatible protocol.
pub async fn connect_control(endpoint: &LocalEndpoint) -> Result<LocalClient> {
    connect_control_process(endpoint)
        .await
        .map(|(client, _)| client)
}

/// Returns the identity from this connection's handshake, so a caller can
/// observe that process before sending a lifecycle request on the same stream.
pub(crate) async fn connect_control_process(
    endpoint: &LocalEndpoint,
) -> Result<(LocalClient, u32)> {
    timeout(LIFECYCLE_IO_TIMEOUT, handshake(endpoint))
        .await
        .context("workspace host handshake timed out")?
}

/// Like [`connect_control`], but waits for as long as a running host takes: a
/// busy one is no reason to fail a client that has nothing to fall back on. The
/// caller offers a way to interrupt this.
pub(crate) async fn connect_control_unhurried(endpoint: &LocalEndpoint) -> Result<LocalClient> {
    handshake(endpoint).await.map(|(client, _)| client)
}

async fn handshake(endpoint: &LocalEndpoint) -> Result<(LocalClient, u32)> {
    let mut client = LocalClient::connect(endpoint, FrameGeometry::default(), false).await?;
    match client.recv().await? {
        Some(response @ HostResponse::Welcome { pid, .. }) => {
            validate_welcome(&response, false).map_err(anyhow::Error::msg)?;
            anyhow::ensure!(
                pid > 0 && pid <= libc::pid_t::MAX as u32,
                "workspace host welcome has an invalid PID"
            );
            Ok((client, pid))
        }
        Some(HostResponse::Refused { message } | HostResponse::Error { message }) => {
            anyhow::bail!(message)
        }
        Some(response) => {
            anyhow::bail!("unexpected workspace handshake response: {response:?}")
        }
        None => anyhow::bail!("workspace host disconnected during handshake"),
    }
}

/// Waits for a host that is already published to answer a client that asked at
/// `asked`. The host is left running whatever happens: other clients may use it.
pub(crate) async fn answer_in_time<T>(
    endpoint: &LocalEndpoint,
    asked: Instant,
    answer: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    answer_within(endpoint, asked, host_start_limit(), answer).await
}

async fn answer_within<T>(
    endpoint: &LocalEndpoint,
    asked: Instant,
    limit: Duration,
    answer: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::pin!(answer);
    // The last chance below counts towards the minimum.
    let minimum = Instant::now() + MINIMUM_ATTACH_TIME.saturating_sub(LIFECYCLE_IO_TIMEOUT);
    if let Ok(answer) = timeout_at(minimum.max(asked + limit), &mut answer).await {
        return answer;
    }
    // A client that was suspended past its limit has not had the chance to
    // read an answer that is already there.
    match timeout(LIFECYCLE_IO_TIMEOUT, answer).await {
        Ok(answer) => answer,
        Err(_) => {
            let pid = endpoint.listening_process().await;
            Err(unanswered(endpoint, pid, limit, ""))
        }
    }
}

/// The error for a host that runs without answering. Nothing can ask it to stop,
/// so this names its process, ahead of a path that may not fit a status line.
fn unanswered(
    endpoint: &LocalEndpoint,
    pid: Option<u32>,
    limit: Duration,
    detail: &str,
) -> anyhow::Error {
    let (process, remedy) = match pid {
        Some(pid) => (
            format!(" (process {pid})"),
            "; end it if it does not recover",
        ),
        None => (String::new(), ""),
    };
    anyhow::anyhow!(
        "session host{process} gave no answer within {} seconds{remedy} (left running: {}){}",
        limit.as_secs_f32(),
        endpoint.project_root().display(),
        stderr_suffix(detail)
    )
}

/// The process of a live host that this build can speak to.
fn running_host(endpoint: &LocalEndpoint) -> Option<u32> {
    let host = endpoint.published_host().ok().flatten()?;
    host.speaks_current_protocol().then_some(host.pid)
}

/// Resolves a running host by full ID, unambiguous ID prefix, exact name, or
/// project directory.
pub fn resolve_registered_host(selector: &Path) -> Result<RegisteredHost> {
    let working_directory = std::env::current_dir().ok();
    resolve_registered_host_from(selector, working_directory.as_deref(), registered_hosts()?)
}

/// Resolves a running host while interpreting relative directory selectors
/// from `working_directory`. Exact names and IDs still compare against the
/// selector itself.
pub fn resolve_registered_host_from_directory(
    selector: &Path,
    working_directory: &Path,
) -> Result<RegisteredHost> {
    resolve_registered_host_from(selector, Some(working_directory), registered_hosts()?)
}

pub(super) fn resolve_registered_host_from(
    selector: &Path,
    working_directory: Option<&Path>,
    hosts: Vec<RegisteredHost>,
) -> Result<RegisteredHost> {
    let text = selector.to_str();
    let lower_id = text.map(str::to_ascii_lowercase);
    let id_selector = lower_id
        .as_deref()
        .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let supplied_directory = if selector.is_absolute() {
        Some(selector.to_path_buf())
    } else {
        working_directory.map(|current| current.join(selector))
    };
    let directory =
        supplied_directory.map(|directory| directory.canonicalize().unwrap_or(directory));
    let mut exact = hosts
        .iter()
        .filter(|host| {
            lower_id
                .as_deref()
                .is_some_and(|id| id.len() == host.id.len() && host.id == id)
                || text.is_some_and(|name| host.name.as_deref() == Some(name))
                || directory
                    .as_ref()
                    .is_some_and(|directory| host.project_root == *directory)
        })
        .cloned()
        .collect::<Vec<_>>();
    exact.dedup_by(|left, right| left.id == right.id);
    if exact.len() == 1 {
        return Ok(exact.pop().expect("one exact host matched"));
    }
    if exact.len() > 1 {
        anyhow::bail!(
            "workspace selector {} is ambiguous; use the displayed workspace ID or directory",
            selector.display()
        );
    }

    let mut prefixes = hosts
        .into_iter()
        .filter(|host| id_selector.is_some_and(|id| host.id.starts_with(id)))
        .collect::<Vec<_>>();
    prefixes.dedup_by(|left, right| left.id == right.id);
    match prefixes.len() {
        0 => anyhow::bail!(
            "no running session matches {}; use --session-list to see available sessions",
            selector.display()
        ),
        1 => Ok(prefixes.pop().expect("one host matched")),
        _ => anyhow::bail!(
            "workspace selector {} is ambiguous; use the displayed workspace ID or directory",
            selector.display()
        ),
    }
}

/// Changes a running host's persistent display name.
pub async fn rename_host(endpoint: &LocalEndpoint, name: &str) -> Result<()> {
    let mut client = connect_control(endpoint).await?;
    tokio::time::timeout(LIFECYCLE_IO_TIMEOUT, async {
        client
            .send(&ClientRequest::RenameHost {
                name: name.to_owned(),
            })
            .await?;
        match client.recv().await? {
            Some(HostResponse::HostRenamed { name: renamed }) if renamed == name => Ok(()),
            Some(HostResponse::Refused { message } | HostResponse::Error { message }) => {
                anyhow::bail!(message)
            }
            Some(response) => anyhow::bail!("unexpected host-rename response: {response:?}"),
            None => anyhow::bail!("workspace host disconnected while being renamed"),
        }
    })
    .await
    .context("workspace host rename request timed out")?
}

/// Asks a running host to stop. The host owns the dirty-buffer refusal.
pub async fn shutdown_host(endpoint: &LocalEndpoint) -> Result<()> {
    let mut client = connect_control(endpoint).await?;
    shutdown_request(&mut client, ClientRequest::Shutdown, "shutdown").await
}

/// Explicitly stops a host even when doing so abandons protected live state.
pub async fn force_shutdown_host(endpoint: &LocalEndpoint) -> Result<()> {
    let mut client = connect_control(endpoint).await?;
    shutdown_request(&mut client, ClientRequest::ForceShutdown, "force-shutdown").await
}

pub(crate) async fn shutdown_request(
    client: &mut LocalClient,
    request: ClientRequest,
    description: &str,
) -> Result<()> {
    tokio::time::timeout(LIFECYCLE_IO_TIMEOUT, async {
        client.send(&request).await?;
        match client.recv().await? {
            Some(HostResponse::ShuttingDown) | None => Ok(()),
            Some(HostResponse::Refused { message } | HostResponse::Error { message }) => {
                anyhow::bail!(message)
            }
            Some(response) => anyhow::bail!("unexpected {description} response: {response:?}"),
        }
    })
    .await
    .with_context(|| format!("workspace host {description} request timed out"))?
}

/// Stops a host whose protocol this build cannot speak, then clears the
/// endpoint it leaves behind.
///
/// [`shutdown_host`] is always the right call first: a host that can be asked
/// to stop owns the answer, and refuses while it holds unsaved buffers. Nothing
/// can ask a host of another version that question — the request would not
/// parse — so the choice is between stopping its process and leaving the
/// workspace permanently unreachable. This refuses a host that could have been
/// asked, so the abrupt path can never stand in for the protocol one.
pub async fn terminate_incompatible_host(endpoint: &LocalEndpoint) -> Result<PublishedHost> {
    let host = endpoint
        .published_host()?
        .context("no workspace host is running there")?;
    anyhow::ensure!(
        !host.speaks_current_protocol(),
        "this persistent session speaks the current protocol; stop it with --session-stop so its unsaved buffers are respected"
    );
    request_process_exit(host.pid)?;
    for _ in 0..STOP_ATTEMPTS {
        if !process_is_alive(host.pid)? {
            endpoint.clear_published_host(host.pid)?;
            return Ok(host);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    anyhow::bail!(
        "workspace host process {} did not stop; end it and run this again",
        host.pid
    )
}

/// Waits for the host that accepted a stop to stop owning its endpoint.
///
/// A host answers the request and *then* exits, so the acknowledgement on its
/// own says nothing about what the next inventory scan will find: a listing
/// taken between the two still reads the endpoint and its registration and
/// reports the session running. Teardown removes the socket, the endpoint
/// metadata, and the registrations together, so an endpoint no longer
/// published is one no listing can resolve to a live host.
///
/// A stop is about the host it names, so this waits for `pid` to let the
/// endpoint go rather than for the endpoint to stay empty. Another process may
/// open the same workspace the moment the old host unpublishes; the files come
/// back, but they belong to a session this stop was never about, and the one
/// it was about is over. [`await_free_endpoint`] is the stricter question, and
/// the one a restart has to ask.
pub async fn await_host_stopped(endpoint: &LocalEndpoint, pid: u32) -> Result<()> {
    for _ in 0..STOP_ATTEMPTS {
        match endpoint.published_host() {
            // Nothing is published there, or what is has died: either way the
            // stopped host is gone.
            Ok(None) => return Ok(()),
            Ok(Some(host)) if host.pid != pid => return Ok(()),
            // A read that failed says nothing yet; the loop's own bound is
            // what ends the wait.
            Ok(Some(_)) | Err(_) => {}
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    anyhow::bail!("workspace host did not finish shutting down")
}

/// Waits for an endpoint to be free for a host to be published at.
///
/// Unlike [`await_host_stopped`], a replacement arriving first is not an
/// answer: the caller is about to publish there itself.
pub async fn await_free_endpoint(endpoint: &LocalEndpoint) -> Result<()> {
    for _ in 0..STOP_ATTEMPTS {
        if !endpoint.metadata().exists() && !endpoint.socket().exists() {
            return Ok(());
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    anyhow::bail!("workspace host did not finish shutting down")
}

/// Stops a running host and starts a detached replacement at the same endpoint.
pub async fn restart_host(endpoint: &LocalEndpoint, startup: HostStartup) -> Result<()> {
    shutdown_host(endpoint).await?;
    await_free_endpoint(endpoint).await?;
    start_replacement_host(endpoint, startup).await
}

/// Starts the host that replaces one which has stopped. Unlike another start, an interrupt does not stop it: the session was running before.
pub(crate) async fn start_replacement_host(
    endpoint: &LocalEndpoint,
    mut startup: HostStartup,
) -> Result<()> {
    startup.outlives_interrupt = true;
    start_detached_host(endpoint, startup).await
}

/// Resolves a directory to the endpoint for the workspace discovered there.
/// This is shared by the attached-client switch loop and background starts so
/// both enforce the same project and state-root safety rules.
pub fn resolve_workspace_endpoint(
    requested: &Path,
    state: &Path,
    config_path: Option<&Path>,
) -> Result<LocalEndpoint> {
    resolve_workspace_endpoint_with_runtime(requested, state, config_path, None)
}

pub(super) fn resolve_workspace_endpoint_with_runtime(
    requested: &Path,
    state: &Path,
    config_path: Option<&Path>,
    runtime: Option<&Path>,
) -> Result<LocalEndpoint> {
    anyhow::ensure!(
        requested.is_dir(),
        "workspace is unavailable: {}",
        requested.display()
    );
    let requested = requested
        .canonicalize()
        .with_context(|| format!("cannot resolve workspace {}", requested.display()))?;
    let discovered = project_root::discover(&requested, state)?;
    let candidate = discovered
        .as_ref()
        .map_or(requested.as_path(), |found| found.root.as_path());
    let mut reserved = config_path
        .map(|path| config::config_root_for(path, candidate))
        .into_iter()
        .collect::<Vec<_>>();
    if let Some(cache) = external_open::cache_root() {
        reserved.push(cache);
    }
    let safety = crate::workspace_state::StartupSafety::capture(&reserved);
    let project_root = match discovered {
        Some(found) => Some(found),
        None => project_root::discover_with_home_safety(&requested, state, &safety)?,
    }
    .map(|found| found.root)
    .with_context(|| {
        project_root::WorkspaceRequirement::new(project_root::WorkspaceMode::Mux, true).refusal(
            &requested,
            None,
            crate::app::user_home_directory().as_deref(),
        )
    })?;
    let location = project_root::resolve_state_location_with_safety(&project_root, state, &safety)?;
    safety.validate(&project_root, &location)?;
    match runtime {
        Some(runtime) => {
            LocalEndpoint::discover_selected_with_runtime(&location, &project_root, Some(runtime))
        }
        None => LocalEndpoint::discover_location(&location, &project_root),
    }
}

/// Reaches a workspace, starting its detached host when necessary.
pub async fn ensure_workspace_host(
    requested: &Path,
    state: &Path,
    config_path: Option<&Path>,
    startup: HostStartup,
) -> Result<LocalEndpoint> {
    let endpoint = resolve_workspace_endpoint(requested, state, config_path)?;
    if let Err(error) = connect_control(&endpoint).await {
        // A host of another version still owns this endpoint, so no
        // replacement could bind here anyway. The error names the process and
        // how to stop it rather than reporting a failure to start.
        if error.downcast_ref::<IncompatibleHost>().is_some() {
            return Err(error);
        }
        start_detached_host(&endpoint, startup).await?;
    }
    Ok(endpoint)
}

/// What a new host process needs beyond its endpoint.
#[derive(Clone, Debug)]
pub struct HostStartup {
    /// The Runyte executable to run. A parameter so tests can inject theirs.
    pub executable: PathBuf,
    /// Directory the editor should begin in. This may be below the endpoint's
    /// project root, but must still resolve to that project. Callers which are
    /// not continuing an editor invocation leave this unset and start at the
    /// project root.
    pub working_directory: Option<PathBuf>,
    /// Configuration to hand the host. Resolved to an absolute path before the
    /// child is spawned, because the child may run in another directory.
    pub config: Option<PathBuf>,
    /// Files the host should open, used by `--wait`.
    pub targets: Vec<PathBuf>,
    /// Environment overrides for the child, beyond the runtime directory this
    /// module derives from the endpoint. Tests inject their private
    /// `XDG_CACHE_HOME` here so a spawned host cannot register itself in the
    /// person's real cache, the same reason
    /// [`LocalEndpoint::discover_in_tree_with_runtime`] takes explicit fixture roots.
    pub env: Vec<(OsString, OsString)>,
    /// What the failure message calls this host, for example `"restarted"`.
    pub description: &'static str,
    /// How many `-v` occurrences the host should start with. Verbosity is a
    /// property of host startup: an attachment never reconfigures a running
    /// host's logger.
    pub verbosity: u8,
    /// An explicit diagnostic log destination for the host. Resolved to an
    /// absolute path before the child is spawned, because the child may run in
    /// another directory.
    pub log: Option<PathBuf>,
    workspace_origin: Option<crate::project_root::WorkspaceOrigin>,
    start_limit: Duration,
    /// When the wait for this host began, if before its start.
    asked: Option<Instant>,
    outlives_interrupt: bool,
}

impl HostStartup {
    pub fn new(executable: impl Into<PathBuf>, description: &'static str) -> Self {
        Self {
            executable: executable.into(),
            working_directory: None,
            config: None,
            targets: Vec::new(),
            env: Vec::new(),
            description,
            verbosity: 0,
            log: None,
            workspace_origin: None,
            start_limit: host_start_limit(),
            asked: None,
            outlives_interrupt: false,
        }
    }

    /// Replaces [`HOST_START_LIMIT`], so a test need not wait it out.
    pub fn with_start_limit(mut self, limit: Duration) -> Self {
        self.start_limit = limit;
        self
    }

    /// Counts the limit from when the person asked for the session, which may
    /// have been looked for first.
    pub(crate) fn asked_at(mut self, asked: Instant) -> Self {
        self.asked = Some(asked);
        self
    }

    pub(crate) fn with_workspace_origin(
        mut self,
        origin: Option<crate::project_root::WorkspaceOrigin>,
    ) -> Self {
        self.workspace_origin = origin;
        self
    }

    /// Hands this process's selected logging to the host it starts.
    pub fn with_logging(mut self, verbosity: u8, log: Option<&Path>) -> Self {
        self.verbosity = verbosity;
        self.log = log.map(absolute);
        self
    }

    pub fn with_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn with_envs(
        mut self,
        values: impl IntoIterator<Item = (impl Into<OsString>, impl Into<OsString>)>,
    ) -> Self {
        for (key, value) in values {
            self.env.push((key.into(), value.into()));
        }
        self
    }

    pub fn with_working_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.working_directory = Some(directory.into());
        self
    }

    pub fn with_config(mut self, config: Option<&Path>) -> Self {
        // The child's working directory can differ from the caller's, so a
        // relative path given on the invoking command line needs resolving
        // before the child starts.
        self.config = config.map(absolute);
        self
    }

    pub fn with_targets(mut self, targets: Vec<PathBuf>) -> Self {
        self.targets = targets;
        self
    }
}

/// Resolves a path the spawned child will read from another directory.
fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|directory| directory.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

/// Starts a host for `endpoint` and returns once it accepts connections.
///
/// The child is detached with `setsid` so it outlives the caller's controlling
/// terminal, and it is reaped on a thread of its own: a long-lived editor that
/// starts hosts must not leave zombies behind, because `kill(pid, 0)` reports a
/// zombie as alive and a stale registration would then block the next start.
///
/// Dropping the returned future interrupts the start: a child that has not
/// published its endpoint is stopped. One that has is an ordinary session, to
/// which another client may already be attached, and is left running.
pub async fn start_detached_host(endpoint: &LocalEndpoint, startup: HostStartup) -> Result<()> {
    let deadline = startup.asked.unwrap_or_else(Instant::now) + startup.start_limit;
    let project_root = endpoint.project_root().to_path_buf();
    let working_directory = startup
        .working_directory
        .as_deref()
        .unwrap_or(&project_root)
        .canonicalize()
        .with_context(|| {
            format!(
                "cannot resolve workspace host working directory {}",
                startup
                    .working_directory
                    .as_deref()
                    .unwrap_or(&project_root)
                    .display()
            )
        })?;
    anyhow::ensure!(
        working_directory.starts_with(&project_root),
        "workspace host working directory {} is outside project root {}",
        working_directory.display(),
        project_root.display()
    );
    let mut command = Command::new(&startup.executable);
    command
        .arg("--serve")
        .arg("--detached-host")
        // The endpoint already names the workspace this host is being started
        // for, so the child is told it rather than left to rediscover it. Its
        // stdin is null, so a project whose root cannot be derived from the
        // filesystem alone — no Git root and no state directory yet — would
        // otherwise reach an unanswerable prompt and exit.
        .arg("--project-root")
        .arg(&project_root)
        .current_dir(&working_directory)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(runtime_root) = endpoint.runtime_root() {
        command.env("XDG_RUNTIME_DIR", runtime_root);
    } else {
        // Endpoint discovery is environment-dependent. A host chosen at a
        // fallback endpoint must start at that same fallback endpoint even when
        // this process happens to have a usable XDG runtime directory.
        command.env_remove("XDG_RUNTIME_DIR");
    }
    if let Some(inventory_registry) = endpoint.inventory_registry() {
        command.env("RUNYTE_ALL_HOSTS_DIR", inventory_registry);
    }
    if let Some(supervisor) = endpoint.test_supervisor() {
        command.env("RUNYTE_TEST_SUPERVISOR_PID", supervisor.to_string());
    }
    command.env_remove(crate::project_root::STARTUP_ORIGIN_ENV);
    if let Some(origin) = startup.workspace_origin {
        command.env(
            crate::project_root::STARTUP_ORIGIN_ENV,
            origin.startup_handoff(&project_root),
        );
    }
    #[cfg(debug_assertions)]
    if let crate::workspace_state::StateLocation::OutOfTree(path) = endpoint.state_location()
        && let Some(root) = path.parent().and_then(Path::parent)
    {
        command
            .env("RUNYTE_TEST_OUT_OF_TREE_ROOT", &project_root)
            .env("RUNYTE_TEST_STATE_HOME", root);
    }
    for (key, value) in &startup.env {
        command.env(key, value);
    }
    if let Some(config) = startup.config.as_deref() {
        command.arg("--config").arg(config);
    }
    for _ in 0..startup.verbosity {
        command.arg("-v");
    }
    if let Some(log) = startup.log.as_deref() {
        command.arg("--log").arg(log);
    }
    command.args(&startup.targets);

    use std::os::unix::process::CommandExt;
    // SAFETY: `setsid` is async-signal-safe and runs in the child immediately
    // before exec. The host must outlive the caller's controlling terminal and
    // its eventual hangup.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }

    let spawn_context = || {
        format!(
            "cannot start {} workspace host for {}",
            startup.description,
            project_root.display()
        )
    };
    // Reserve the wait owner before launch. Thread exhaustion must not leave a
    // successfully spawned persistent host without anyone to reap it.
    let reaper = ChildReaper::new().with_context(spawn_context)?;
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let executable = startup_executable_path(&startup.executable, &working_directory);
            if error.kind() == io::ErrorKind::NotFound
                && executable.as_deref().is_some_and(|executable| {
                    fs::metadata(executable)
                        .is_err_and(|probe| probe.kind() == io::ErrorKind::NotFound)
                })
            {
                return Err(UnavailableStartupExecutable {
                    executable: executable.expect("the unavailable executable was resolved"),
                    source: error,
                })
                .with_context(spawn_context);
            }
            return Err(error).with_context(spawn_context);
        }
    };
    let mut host = StartingHost {
        child: ReapedChild::new(child, reaper)?,
        endpoint,
        settled: false,
        outlives_interrupt: startup.outlives_interrupt,
    };
    let description = startup.description;
    loop {
        // Connect first. Two clients may race the same workspace, and the
        // loser's child exits immediately because the winner already holds the
        // endpoint. Checking the child before connecting would report that race
        // as a failure even though a host is up.
        if timeout_at(deadline, host.answers()).await == Ok(true) {
            return Ok(());
        }
        let expired = Instant::now() >= deadline;
        let exited = host.child.exited()?;
        // A child also exits because another host has the endpoint. That host
        // may be one that published without answering yet.
        if expired || (exited.is_some() && running_host(endpoint).is_none()) {
            // One last attempt, as long as any other. A host may have answered
            // just now, or long ago if this client was suspended meanwhile.
            if host.answers().await {
                return Ok(());
            }
            let stopped = host.stop_unless_published();
            let child_runs = !stopped && exited.is_none();
            let detail = host.child.stderr_detail().await;
            if expired && (child_runs || running_host(endpoint).is_some()) {
                let (pid, detail) = if child_runs {
                    (host.child.id(), detail.as_str())
                } else {
                    (endpoint.listening_process().await, "")
                };
                return Err(unanswered(endpoint, pid, startup.start_limit, detail));
            }
            let detail = stderr_suffix(&detail);
            match exited {
                Some(status) => {
                    anyhow::bail!("{description} workspace host exited with {status}{detail}")
                }
                None => anyhow::bail!(
                    "{description} workspace host did not answer within {} seconds and was stopped{detail}",
                    startup.start_limit.as_secs_f32(),
                ),
            }
        }
        sleep_until(deadline.min(Instant::now() + POLL_INTERVAL)).await;
    }
}

fn stderr_suffix(detail: &str) -> String {
    if detail.is_empty() {
        String::new()
    } else {
        format!(": {detail}")
    }
}

/// A spawned host that has not answered yet, and what becomes of it if its
/// caller stops waiting.
struct StartingHost<'a> {
    child: ReapedChild,
    endpoint: &'a LocalEndpoint,
    /// The child needs nothing further on drop.
    settled: bool,
    outlives_interrupt: bool,
}

impl StartingHost<'_> {
    /// Whether a host answers at the endpoint, be it the child or another one.
    async fn answers(&mut self) -> bool {
        let answers = connect_control(self.endpoint).await.is_ok();
        self.settled |= answers;
        answers
    }

    /// Whether the child may have published its endpoint. From then on it is a
    /// session that other clients can use, and answering none of them for a
    /// while does not change that, so it must not be stopped from here.
    fn may_have_published(&self) -> bool {
        match self.endpoint.verify_for_connect() {
            Ok(metadata) => self.child.id() == Some(metadata.pid),
            Err(_) => self.endpoint.metadata().exists(),
        }
    }

    /// Returns whether the child was stopped.
    fn stop_unless_published(&mut self) -> bool {
        self.settled = true;
        let stop = !self.may_have_published();
        if stop {
            self.child.kill();
        }
        stop
    }
}

impl Drop for StartingHost<'_> {
    fn drop(&mut self) {
        // Interrupted, or failed unexpectedly.
        if !self.settled && !self.outlives_interrupt {
            self.stop_unless_published();
        }
    }
}

/// Resolves only executable arguments that name a path. Bare names are looked
/// up through `PATH` by `Command` and cannot be diagnosed with one metadata
/// probe.
fn startup_executable_path(executable: &Path, working_directory: &Path) -> Option<PathBuf> {
    if executable.is_absolute() {
        Some(executable.to_path_buf())
    } else if executable.components().count() > 1 {
        Some(working_directory.join(executable))
    } else {
        None
    }
}

/// A spawned host that is waited for on a thread rather than left as a zombie.
///
/// Reaping matters beyond tidiness: [`super::transport`] treats a process as
/// alive whenever `kill(pid, 0)` succeeds, which it does for a zombie, so an
/// unreaped dead host would keep its registration looking live and refuse the
/// next start for that workspace.
struct ReapedChild {
    child: Option<Child>,
    stderr: Option<stderr::Capture>,
    reaper: ChildReaper,
}

impl ReapedChild {
    fn new(mut child: Child, reaper: ChildReaper) -> io::Result<Self> {
        let pipe = child.stderr.take();
        let mut owner = Self {
            child: Some(child),
            stderr: None,
            reaper,
        };
        if let Some(pipe) = pipe {
            match stderr::Capture::new(pipe) {
                Ok(capture) => owner.stderr = Some(capture),
                Err(error) => {
                    owner.kill();
                    return Err(error);
                }
            }
        }
        Ok(owner)
    }

    fn id(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    fn exited(&mut self) -> Result<Option<std::process::ExitStatus>> {
        let Some(child) = self.child.as_mut() else {
            return Ok(None);
        };
        Ok(child.try_wait()?)
    }

    async fn stderr_detail(&mut self) -> String {
        match self.stderr.take() {
            Some(capture) => capture.finish().await,
            None => String::new(),
        }
    }

    fn kill(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
        }
    }
}

impl Drop for ReapedChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let stderr = self.stderr.take();
            if let Err(undelivered) = self.reaper.0.send((child, stderr)) {
                // The reserved worker normally cannot disappear before its
                // only message. Retain cleanup even if it unexpectedly does.
                child = undelivered.0.0;
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

struct ChildReaper(std::sync::mpsc::Sender<(Child, Option<stderr::Capture>)>);

impl ChildReaper {
    fn new() -> io::Result<Self> {
        let (sender, receiver) = std::sync::mpsc::channel::<(Child, Option<stderr::Capture>)>();
        std::thread::Builder::new()
            .name("workspace-host-reaper".to_owned())
            .spawn(move || {
                if let Ok((mut child, stderr)) = receiver.recv() {
                    let _ = child.wait();
                    // The async reader drains through the host's lifetime,
                    // then stops even if a descendant retains the writer.
                    drop(stderr);
                }
            })?;
        Ok(Self(sender))
    }
}

#[cfg(test)]
#[path = "lifecycle/startup_stderr_tests.rs"]
mod startup_stderr_tests;

#[cfg(test)]
#[path = "lifecycle/start_tests.rs"]
mod start_tests;

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;
    use crate::{
        protocol::FeatureGroup,
        test_support::TestRuntimeRoot,
        workspace::transport::{LocalServer, PROTOCOL_VERSION, ServerEvent},
    };

    pub(super) fn endpoint(label: &str) -> (TestRuntimeRoot, LocalEndpoint) {
        let root = TestRuntimeRoot::new(label).unwrap();
        let endpoint = LocalEndpoint::new(&root.join(".runyte"), &root).unwrap();
        (root, endpoint)
    }

    pub(super) async fn bind_or_skip(endpoint: &LocalEndpoint) -> Option<LocalServer> {
        match LocalServer::bind(endpoint).await {
            Ok(server) => Some(server),
            Err(error)
                if error.chain().any(|cause| {
                    cause
                        .downcast_ref::<io::Error>()
                        .is_some_and(|error| error.raw_os_error() == Some(libc::EPERM))
                }) =>
            {
                None
            }
            Err(error) => panic!("cannot bind lifecycle test transport: {error:#}"),
        }
    }

    pub(super) async fn welcome(responses: &super::super::transport::ResponseSender) {
        responses
            .send(HostResponse::Welcome {
                protocol: PROTOCOL_VERSION,
                pid: std::process::id(),
                features: vec![
                    FeatureGroup::Control,
                    FeatureGroup::Buffers,
                    FeatureGroup::Wait,
                ],
                host_version: env!("CARGO_PKG_VERSION").to_owned(),
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn control_handshake_has_a_deadline() {
        let (root, endpoint) = endpoint("handshake-timeout");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let target = endpoint.clone();
        let connection = tokio::spawn(async move { connect_control(&target).await });
        let Some(ServerEvent::Connected { responses, .. }) = server.recv().await else {
            panic!("control client did not connect")
        };

        let error = match connection.await.unwrap() {
            Ok(_) => panic!("silent host unexpectedly completed its handshake"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("handshake timed out"), "{error}");

        drop(responses);
        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    /// The endpoint being published again is not the stopped host coming back.
    ///
    /// Another process can open the same workspace between the old host
    /// unpublishing and this wait's next look, which recreates both files. A
    /// stop that read those as its own host still going would sit out its
    /// whole budget and then report a failure for a session that had already
    /// exited.
    #[tokio::test]
    async fn a_stop_is_over_once_the_endpoint_belongs_to_another_process() {
        let (root, endpoint) = endpoint("stop-sees-replacement");
        let Some(server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        // The endpoint is published and its owner is alive, so nothing about
        // the files says the stop is over. Only the identity does.
        let stopped = std::process::id().wrapping_add(1);
        let started = Instant::now();
        await_host_stopped(&endpoint, stopped)
            .await
            .expect("a replacement owner ends the wait for the stopped host");
        assert!(
            started.elapsed() < POLL_INTERVAL * STOP_ATTEMPTS / 4,
            "the wait ran on past the replacement rather than reading it"
        );

        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }

    #[tokio::test]
    async fn lifecycle_request_response_has_a_deadline() {
        let (root, endpoint) = endpoint("response-timeout");
        let Some(mut server) = bind_or_skip(&endpoint).await else {
            drop(root);
            return;
        };
        let target = endpoint.clone();
        let rename = tokio::spawn(async move { rename_host(&target, "renamed").await });
        let Some(ServerEvent::Connected { responses, .. }) = server.recv().await else {
            panic!("control client did not connect")
        };
        welcome(&responses).await;
        assert!(matches!(
            server.recv().await,
            Some(ServerEvent::Request {
                request: ClientRequest::RenameHost { .. },
                ..
            })
        ));

        let error = rename.await.unwrap().unwrap_err().to_string();
        assert!(error.contains("rename request timed out"), "{error}");

        drop(server);
        endpoint.cleanup().unwrap();
        drop(root);
    }
}
