// SPDX-License-Identifier: MPL-2.0

//! Explicit filesystem plans for editable directory buffers.
//!
//! Planning and application are deliberately separate. Building a plan only
//! compares an edited projection with the snapshot captured when the directory
//! was opened. Applying it first verifies that snapshot, then performs the
//! already-confirmed operations in a collision-safe order.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    fmt,
    fs::{self, OpenOptions},
    path::{Component, Path, PathBuf},
    sync::{Arc, atomic::AtomicU64},
    time::UNIX_EPOCH,
};

#[cfg(not(any(unix, windows)))]
use anyhow::bail;
use anyhow::{Context, Result, anyhow, ensure};

mod platform;
mod staging;
#[cfg(test)]
mod tests;

use staging::{Identity, OwnedTree, StagedMove};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IoStep {
    Allocate,
    Probe,
    Stage,
    Publish,
    Restore,
    CopyEntry,
    Cleanup,
}

#[cfg(test)]
type IoHook = Box<dyn FnMut(IoStep, &Path, &Path) -> std::io::Result<()>>;

#[derive(Default)]
struct ApplyIo {
    copy_budget: Option<TreeBudget>,
    #[cfg(test)]
    hook: Option<IoHook>,
}

impl ApplyIo {
    fn before(&mut self, _step: IoStep, _source: &Path, _target: &Path) -> std::io::Result<()> {
        #[cfg(test)]
        if let Some(hook) = &mut self.hook {
            hook(_step, _source, _target)?;
        }
        Ok(())
    }

    fn rename(&mut self, step: IoStep, source: &Path, target: &Path) -> std::io::Result<()> {
        self.before(step, source, target)?;
        platform::rename_noreplace(source, target)
    }
}

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

#[derive(Debug)]
pub(crate) struct DirectoryLimitExceeded;
impl std::fmt::Display for DirectoryLimitExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("directory exceeds entry limit")
    }
}
impl std::error::Error for DirectoryLimitExceeded {}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EntryId(u64);

impl EntryId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct EntryDetailFields {
    pub kind: EntryKind,
    pub len: u64,
    pub modified_nanos: Option<u128>,
    pub unix: Option<(u32, u32, u32)>,
}

impl EntryKind {
    pub fn marker(self) -> &'static str {
        match self {
            Self::Directory => "/",
            Self::File | Self::Symlink | Self::Other => "",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EntryFingerprint {
    kind: EntryKind,
    len: u64,
    modified_nanos: Option<u128>,
    symlink_target: Option<PathBuf>,
    readonly: bool,
    unix: Option<UnixFingerprint>,
    /// `None` only for a listed entry that Windows refuses to open; see
    /// [`EntryFingerprint::capture_listed`].
    #[cfg(windows)]
    native: Option<crate::windows_fs::Identity>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct UnixFingerprint {
    device: u64,
    inode: u64,
    mode: u32,
    uid: u32,
    gid: u32,
    changed_seconds: i64,
    changed_nanoseconds: i64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct OperationLimits {
    pub entries: usize,
    pub depth: usize,
    pub bytes: u64,
    pub metadata_bytes: usize,
}

#[derive(Debug)]
pub(crate) struct OperationLimitExceeded;
impl fmt::Display for OperationLimitExceeded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("filesystem operation exceeds resource limits")
    }
}
impl std::error::Error for OperationLimitExceeded {}

#[derive(Debug)]
struct TreeBudget {
    limits: OperationLimits,
    entries: usize,
    bytes: u64,
    metadata_bytes: usize,
}
impl TreeBudget {
    fn new(limits: OperationLimits) -> Self {
        Self {
            limits,
            entries: 0,
            bytes: 0,
            metadata_bytes: 0,
        }
    }
    fn charge(&mut self, relative: &Path, kind: EntryKind, len: u64) -> Result<()> {
        self.entries = self.entries.saturating_add(1);
        self.metadata_bytes = self
            .metadata_bytes
            .saturating_add(relative.as_os_str().len())
            .saturating_add(512);
        if kind == EntryKind::File {
            self.bytes = self.bytes.saturating_add(len);
        } else if kind == EntryKind::Symlink {
            self.metadata_bytes = self
                .metadata_bytes
                .saturating_add(usize::try_from(len).unwrap_or(usize::MAX));
        }
        if self.entries > self.limits.entries
            || relative.components().count() > self.limits.depth
            || self.bytes > self.limits.bytes
            || self.metadata_bytes > self.limits.metadata_bytes
        {
            return Err(OperationLimitExceeded.into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceFingerprint {
    entry: EntryFingerprint,
    descendants: Vec<(PathBuf, EntryFingerprint)>,
}

impl SourceFingerprint {
    pub fn capture(path: &Path) -> Result<Self> {
        Self::capture_limited(path, None)
    }

    pub(crate) fn capture_limited(path: &Path, limits: Option<OperationLimits>) -> Result<Self> {
        let entry = EntryFingerprint::capture(path, "transfer source")?;
        let mut descendants = Vec::new();
        let mut budget = limits.map(TreeBudget::new);
        if let Some(budget) = &mut budget {
            budget.charge(
                Path::new(""),
                entry.kind,
                entry
                    .symlink_target
                    .as_ref()
                    .map_or(entry.len, |target| target.as_os_str().len() as u64),
            )?;
        }
        if entry.kind == EntryKind::Directory {
            capture_descendants(path, Path::new(""), &mut descendants, &mut budget)?;
        }
        descendants.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(Self { entry, descendants })
    }

    pub(crate) fn shallow(path: &Path, purpose: &str) -> Result<Self> {
        Ok(Self {
            entry: EntryFingerprint::capture(path, purpose)?,
            descendants: Vec::new(),
        })
    }

    pub(crate) fn revision_key(&self) -> String {
        format!(
            "s:{}",
            crate::hash::sha256_hex(format!("{self:?}").as_bytes())
        )
    }

    pub fn kind(&self) -> EntryKind {
        self.entry.kind
    }

    /// The path this entry links to, exactly as the link stores it.
    pub fn symlink_target(&self) -> Option<&Path> {
        self.entry.symlink_target.as_deref()
    }

    pub(crate) fn detail_fields(&self) -> EntryDetailFields {
        self.entry.detail_fields()
    }
}

impl EntryFingerprint {
    fn capture(path: &Path, purpose: &str) -> Result<Self> {
        Self::capture_with(path, purpose, false)
    }

    /// Fingerprints an entry for a listing.
    ///
    /// Windows refuses to open some entries at all: directories whose access
    /// list admits only the system, such as `System Volume Information` in
    /// every drive root, and files the kernel holds exclusively, such as the
    /// page file. Their name, kind, size and time still come from the
    /// directory, so they are listed without a file identity. A plan refuses
    /// to change such an entry, because nothing could verify it afterwards.
    fn capture_listed(path: &Path) -> Result<Self> {
        Self::capture_with(path, "directory entry", true)
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    fn capture_with(path: &Path, purpose: &str, listed: bool) -> Result<Self> {
        let metadata = fs::symlink_metadata(path)
            .with_context(|| format!("failed to inspect {purpose} {}", path.display()))?;
        let kind = entry_kind(metadata.file_type());
        let modified_nanos = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos());
        let symlink_target = (kind == EntryKind::Symlink)
            .then(|| fs::read_link(path))
            .transpose()
            .with_context(|| format!("failed to read link {}", path.display()))?;
        Ok(Self {
            kind,
            len: metadata.len(),
            modified_nanos,
            symlink_target,
            readonly: metadata.permissions().readonly(),
            unix: unix_fingerprint(&metadata),
            #[cfg(windows)]
            native: match crate::windows_fs::Identity::read(path) {
                Ok(identity) => Some(identity),
                Err(error) if listed && crate::windows_fs::refuses_open(&error) => None,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("failed to identify {purpose} {}", path.display())
                    });
                }
            },
        })
    }

    fn detail_fields(&self) -> EntryDetailFields {
        EntryDetailFields {
            kind: self.kind,
            len: self.len,
            modified_nanos: self.modified_nanos,
            unix: self
                .unix
                .as_ref()
                .map(|unix| (unix.mode, unix.uid, unix.gid)),
        }
    }
}

#[cfg(unix)]
fn unix_fingerprint(metadata: &fs::Metadata) -> Option<UnixFingerprint> {
    use std::os::unix::fs::MetadataExt;

    Some(UnixFingerprint {
        device: metadata.dev(),
        inode: metadata.ino(),
        mode: metadata.mode(),
        uid: metadata.uid(),
        gid: metadata.gid(),
        changed_seconds: metadata.ctime(),
        changed_nanoseconds: metadata.ctime_nsec(),
    })
}

#[cfg(not(unix))]
fn unix_fingerprint(_metadata: &fs::Metadata) -> Option<UnixFingerprint> {
    None
}

fn capture_descendants(
    root: &Path,
    relative: &Path,
    captured: &mut Vec<(PathBuf, EntryFingerprint)>,
    budget: &mut Option<TreeBudget>,
) -> Result<()> {
    let directory = root.join(relative);
    for entry in fs::read_dir(&directory)
        .with_context(|| format!("failed to inspect directory source {}", directory.display()))?
    {
        let entry = entry?;
        let name = entry.file_name();
        let path = entry.path();
        let child = relative.join(name);
        let fingerprint = EntryFingerprint::capture(&path, "directory source entry")?;
        if let Some(budget) = budget {
            budget.charge(
                &child,
                fingerprint.kind,
                fingerprint
                    .symlink_target
                    .as_ref()
                    .map_or(fingerprint.len, |target| target.as_os_str().len() as u64),
            )?;
        }
        let recurse = fingerprint.kind == EntryKind::Directory;
        captured.push((child.clone(), fingerprint));
        if recurse {
            capture_descendants(root, &child, captured, budget)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotEntry {
    pub id: EntryId,
    pub path: PathBuf,
    pub kind: EntryKind,
    fingerprint: EntryFingerprint,
}

impl SnapshotEntry {
    fn from_path(id: EntryId, root: &Path, path: PathBuf) -> Result<Self> {
        let absolute = root.join(&path);
        let fingerprint = EntryFingerprint::capture_listed(&absolute)?;
        Ok(Self {
            id,
            path,
            kind: fingerprint.kind,
            fingerprint,
        })
    }

    /// Whether a plan may rename, move, copy or delete this entry.
    fn changeable(&self) -> bool {
        #[cfg(windows)]
        return self.fingerprint.native.is_some();
        #[cfg(not(windows))]
        true
    }

    pub fn display_name(&self) -> Result<String> {
        let name = self
            .path
            .to_str()
            .with_context(|| format!("{} is not valid UTF-8", self.path.display()))?;
        Ok(format!("{name}{}", self.kind.marker()))
    }

    /// The path this entry links to, exactly as the link stores it.
    pub fn symlink_target(&self) -> Option<&Path> {
        self.fingerprint.symlink_target.as_deref()
    }

    pub fn source_fingerprint(&self) -> SourceFingerprint {
        SourceFingerprint {
            entry: self.fingerprint.clone(),
            descendants: Vec::new(),
        }
    }

    pub(crate) fn detail_fields(&self) -> EntryDetailFields {
        self.fingerprint.detail_fields()
    }
}

/// The rows a directory listing projects: one name and kind per listed entry,
/// in listing order.
///
/// Deliberately smaller than a [`DirectorySnapshot`], because it answers one
/// question: does the directory still list what an explorer accepted. A child
/// directory's own length and modification time describe that child's
/// contents rather than this listing, and fingerprinting every entry to
/// compare them would make a periodic check cost a `stat` per row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirectoryListing {
    rows: Vec<(PathBuf, EntryKind)>,
    show_hidden: bool,
}

impl DirectoryListing {
    /// Reads the rows a listing covers, under the same dotfile choice and the
    /// same name restrictions [`DirectorySnapshot::read_with`] applies.
    ///
    /// Kinds come from the directory read itself wherever the platform
    /// reports them, so this costs one directory read rather than one read
    /// plus a `stat` per entry.
    pub fn read(root: &Path, show_hidden: bool) -> Result<Self> {
        Ok(Self {
            rows: read_listed_rows(root, show_hidden)?,
            show_hidden,
        })
    }
}

/// Reads one directory's listed names and kinds, sorted by name.
///
/// The one place that decides which entries a listing covers and which names
/// the editable explorer can represent, so a staleness check and a plan
/// baseline never disagree about what the directory contains.
fn read_listed_rows(root: &Path, show_hidden: bool) -> Result<Vec<(PathBuf, EntryKind)>> {
    read_listed_rows_bounded(root, show_hidden, usize::MAX)
}

fn read_listed_rows_bounded(
    root: &Path,
    show_hidden: bool,
    limit: usize,
) -> Result<Vec<(PathBuf, EntryKind)>> {
    ensure!(root.is_dir(), "{} is not a directory", root.display());
    let mut rows = fs::read_dir(root)
        .with_context(|| format!("failed to read directory {}", root.display()))?
        .filter_map(|entry| {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    return Some(
                        Err(error)
                            .with_context(|| format!("failed to read entry in {}", root.display())),
                    );
                }
            };
            let name = entry.file_name();
            let Some(text) = name.to_str() else {
                return Some(Err(anyhow::anyhow!(
                    "{} contains a non-UTF-8 entry",
                    root.display()
                )));
            };
            (show_hidden || !text.starts_with('.')).then(|| {
                ensure!(
                    !text.chars().any(char::is_control),
                    "{} contains a filename with control characters that the editable directory explorer cannot represent",
                    root.display()
                );
                ensure!(
                    !text.chars().last().is_some_and(char::is_whitespace),
                    "{} contains a filename ending in whitespace that the editable directory explorer cannot represent",
                    root.display()
                );
                let kind = entry_kind(entry.file_type().with_context(|| {
                    format!("failed to inspect directory entry {}", entry.path().display())
                })?);
                Ok((PathBuf::from(&name), kind))
            })
        })
        .take(limit.saturating_add(1))
        .collect::<Result<Vec<_>>>()?;
    if rows.len() > limit {
        return Err(DirectoryLimitExceeded.into());
    }
    rows.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(rows)
}

fn entry_kind(file_type: fs::FileType) -> EntryKind {
    if file_type.is_symlink() {
        EntryKind::Symlink
    } else if file_type.is_dir() {
        EntryKind::Directory
    } else if file_type.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirectorySnapshot {
    entries: Vec<SnapshotEntry>,
    show_hidden: bool,
}

impl DirectorySnapshot {
    /// Reads every entry, including dotfiles.
    pub fn read(root: &Path) -> Result<Self> {
        Self::read_with(root, true)
    }

    /// Reads the entries a listing covers.
    ///
    /// Dotfiles are left out unless `show_hidden`, and the choice is kept on
    /// the snapshot so a later re-read compares the same set of entries. A
    /// plan built from a listing without them is therefore about the entries
    /// it showed: an unlisted dotfile is neither deleted for being absent nor
    /// reported as a change when it appears.
    pub fn read_with(root: &Path, show_hidden: bool) -> Result<Self> {
        Self::read_bounded(root, show_hidden, usize::MAX)
    }

    pub(crate) fn read_bounded(root: &Path, show_hidden: bool, limit: usize) -> Result<Self> {
        let entries = read_listed_rows_bounded(root, show_hidden, limit)?
            .into_iter()
            .enumerate()
            .map(|(index, (path, _))| {
                SnapshotEntry::from_path(EntryId::new(index as u64 + 1), root, path)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            entries,
            show_hidden,
        })
    }

    /// What this snapshot lists, without the per-entry fingerprints.
    pub fn listing(&self) -> DirectoryListing {
        DirectoryListing {
            rows: self
                .entries
                .iter()
                .map(|entry| (entry.path.clone(), entry.kind))
                .collect(),
            show_hidden: self.show_hidden,
        }
    }

    /// Whether this snapshot covers dotfiles.
    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    pub fn entries(&self) -> &[SnapshotEntry] {
        &self.entries
    }

    pub fn entry(&self, id: EntryId) -> Option<&SnapshotEntry> {
        // Snapshot identities are assigned once in listing order by
        // read_bounded; the private entry table is never reordered afterward.
        let index = usize::try_from(id.0.checked_sub(1)?).ok()?;
        self.entries.get(index).filter(|entry| entry.id == id)
    }

    /// Compares the directory's visible entries without treating changes
    /// inside child directories as a change to this directory.
    ///
    /// A child directory's length and modification time describe its own
    /// contents. Those values can change while the entry in this explorer is
    /// still the same directory, so sources used by the plan are checked
    /// separately before application.
    fn matches_current(&self, current: &Self) -> bool {
        self.entries.len() == current.entries.len()
            && self
                .entries
                .iter()
                .zip(&current.entries)
                .all(|(expected, current)| {
                    expected.id == current.id
                        && expected.path == current.path
                        && expected.kind == current.kind
                })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesiredEntry {
    pub id: Option<EntryId>,
    pub path: PathBuf,
    pub kind: EntryKind,
    transfer: Option<TransferSource>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferMode {
    Copy,
    Move,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TransferSource {
    path: PathBuf,
    mode: TransferMode,
    expected: SourceFingerprint,
}

impl DesiredEntry {
    pub fn existing(entry: &SnapshotEntry, path: impl Into<PathBuf>) -> Self {
        Self {
            id: Some(entry.id),
            path: path.into(),
            kind: entry.kind,
            transfer: None,
        }
    }

    pub fn identified(id: EntryId, path: impl Into<PathBuf>, kind: EntryKind) -> Self {
        Self {
            id: Some(id),
            path: path.into(),
            kind,
            transfer: None,
        }
    }

    pub fn create(path: impl Into<PathBuf>, kind: EntryKind) -> Self {
        Self {
            id: None,
            path: path.into(),
            kind,
            transfer: None,
        }
    }

    pub fn transfer(
        source: impl Into<PathBuf>,
        path: impl Into<PathBuf>,
        kind: EntryKind,
        mode: TransferMode,
        expected: SourceFingerprint,
    ) -> Self {
        Self {
            id: None,
            path: path.into(),
            kind,
            transfer: Some(TransferSource {
                path: source.into(),
                mode,
                expected,
            }),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FsOperation {
    Create {
        path: PathBuf,
        kind: EntryKind,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        kind: EntryKind,
    },
    Move {
        from: PathBuf,
        to: PathBuf,
        kind: EntryKind,
    },
    Copy {
        from: PathBuf,
        to: PathBuf,
        kind: EntryKind,
    },
    Delete {
        path: PathBuf,
        kind: EntryKind,
    },
}

impl FsOperation {
    pub fn description(&self) -> String {
        match self {
            Self::Create { path, kind } => {
                format!("create {}{}", path.display(), kind.marker())
            }
            Self::Rename { from, to, kind } => {
                format!(
                    "rename {}{} → {}{}",
                    from.display(),
                    kind.marker(),
                    to.display(),
                    kind.marker()
                )
            }
            Self::Move { from, to, kind } => {
                format!(
                    "move {}{} → {}{}",
                    from.display(),
                    kind.marker(),
                    to.display(),
                    kind.marker()
                )
            }
            Self::Copy { from, to, kind } => {
                format!(
                    "copy {}{} → {}{}",
                    from.display(),
                    kind.marker(),
                    to.display(),
                    kind.marker()
                )
            }
            Self::Delete { path, kind } => {
                format!("delete {}{}", path.display(), kind.marker())
            }
        }
    }

    fn staged_source(&self) -> Option<&Path> {
        match self {
            Self::Rename { from, .. } | Self::Move { from, .. } => Some(from),
            Self::Create { .. } | Self::Copy { .. } | Self::Delete { .. } => None,
        }
    }

    fn target(&self) -> Option<&Path> {
        match self {
            Self::Create { path, .. } => Some(path),
            Self::Rename { to, .. } | Self::Move { to, .. } | Self::Copy { to, .. } => Some(to),
            Self::Delete { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeletionMode {
    Trash,
    Permanent,
}

/// Boundary that moves a confirmed deletion into a recoverable trash.
///
/// The live editor uses [`SystemTrash`]. Tests and embedders may provide an
/// isolated implementation without touching the person's platform trash.
pub trait TrashBackend: Send + Sync {
    fn delete(&self, path: &Path) -> Result<()>;
}

/// Platform-native trash used by the live editor.
pub struct SystemTrash;

impl TrashBackend for SystemTrash {
    fn delete(&self, path: &Path) -> Result<()> {
        trash::delete(path).map_err(anyhow::Error::from)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ApplyReport {
    pub applied: Vec<FsOperation>,
    pub recovery: Vec<RecoveryEntry>,
}

/// Why an artifact was retained after filesystem-plan application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoveryKind {
    Original,
    Copy,
    Staging,
}

/// Recovery locations are absolute and never automatically swept or deleted.
/// A missing/substituted artifact is reported here too; `reason` explains why
/// its identity could not be established, rather than promising it survived.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryEntry {
    pub original: PathBuf,
    pub retained: PathBuf,
    pub kind: RecoveryKind,
    pub reason: String,
}

impl ApplyReport {
    pub fn summary(&self) -> String {
        match self.applied.as_slice() {
            [] => "no operations applied".to_owned(),
            operations => operations
                .iter()
                .map(FsOperation::description)
                .collect::<Vec<_>>()
                .join(", "),
        }
    }

    pub fn recovery_summary(&self) -> String {
        self.recovery
            .iter()
            .map(|entry| {
                format!(
                    "recovery for {} at {} ({}): {}",
                    entry.original.display(),
                    entry.retained.display(),
                    match entry.kind {
                        RecoveryKind::Original => "original entry",
                        RecoveryKind::Copy => "copy staging",
                        RecoveryKind::Staging => "staging directory",
                    },
                    entry.reason
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

#[derive(Debug)]
pub struct ApplyError {
    pub report: Box<ApplyReport>,
    pub failed: Option<FsOperation>,
    message: String,
}

impl ApplyError {
    fn new(report: ApplyReport, failed: Option<FsOperation>, error: impl fmt::Display) -> Self {
        Self {
            report: Box::new(report),
            failed,
            message: format!("{error:#}"),
        }
    }
}

impl fmt::Display for ApplyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(operation) = &self.failed {
            write!(
                formatter,
                "filesystem plan stopped at {}: {} · applied: {}",
                operation.description(),
                self.message,
                self.report.summary()
            )
        } else {
            write!(
                formatter,
                "{} · applied: {}",
                self.message,
                self.report.summary()
            )
        }?;
        if !self.report.recovery.is_empty() {
            write!(formatter, " · {}", self.report.recovery_summary())?;
        }
        Ok(())
    }
}

impl std::error::Error for ApplyError {}

#[derive(Clone, Debug)]
pub struct FsPlan {
    limits: Option<OperationLimits>,
    root: PathBuf,
    expected: Option<DirectorySnapshot>,
    expected_directories: Vec<(PathBuf, DirectorySnapshot)>,
    operations: Vec<FsOperation>,
    transfer_sources: Vec<(PathBuf, SourceFingerprint)>,
    confirmed_sources: Vec<(PathBuf, Option<SourceFingerprint>)>,
    retained_sources: Vec<(PathBuf, Arc<crate::private_storage::OwnedFile>, String)>,
}

impl FsPlan {
    pub fn build(
        root: PathBuf,
        expected: DirectorySnapshot,
        desired: Vec<DesiredEntry>,
    ) -> Result<Self> {
        Self::build_with_limits(root, expected, desired, None)
    }

    pub(crate) fn build_bounded(
        root: PathBuf,
        expected: DirectorySnapshot,
        desired: Vec<DesiredEntry>,
        limits: OperationLimits,
    ) -> Result<Self> {
        Self::build_with_limits(root, expected, desired, Some(limits))
    }

    fn build_with_limits(
        root: PathBuf,
        expected: DirectorySnapshot,
        desired: Vec<DesiredEntry>,
        limits: Option<OperationLimits>,
    ) -> Result<Self> {
        ensure!(root.is_absolute(), "directory plan root must be absolute");
        let root = fs::canonicalize(&root)
            .with_context(|| format!("failed to resolve directory plan root {}", root.display()))?;
        let desired = desired
            .into_iter()
            .map(|mut entry| {
                entry.path = normalize_desired_path(&root, &entry.path)?;
                if let Some(transfer) = entry.transfer.as_mut() {
                    ensure!(
                        transfer.path.is_absolute(),
                        "directory transfer source must be absolute"
                    );
                    transfer.path = relative_from_root(&root, &lexical_normalize(&transfer.path))?;
                }
                Ok(entry)
            })
            .collect::<Result<Vec<_>>>()?;
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let mut names: Vec<Vec<u16>> = desired
                .iter()
                .map(|entry| entry.path.as_os_str().encode_wide().collect())
                .collect();
            names.sort_unstable_by(|left, right| crate::windows_fs::compare_names(left, right));
            ensure!(
                !names
                    .windows(2)
                    .any(|pair| crate::windows_fs::compare_names(&pair[0], &pair[1]).is_eq()),
                "duplicate Windows directory entry (case-insensitive)"
            );
        }
        #[cfg(not(windows))]
        let mut paths = HashSet::new();
        for entry in &desired {
            #[cfg(not(windows))]
            ensure!(
                paths.insert(entry.path.clone()),
                "duplicate directory entry: {}",
                entry.path.display()
            );
            if let Some(id) = entry.id {
                ensure!(
                    expected.entry(id).is_some(),
                    "directory entry identity is stale"
                );
            } else {
                ensure!(
                    entry.transfer.is_some()
                        || matches!(entry.kind, EntryKind::File | EntryKind::Directory),
                    "new entries must be files or directories"
                );
                if let Some(transfer) = &entry.transfer {
                    ensure!(
                        transfer.expected.kind() == entry.kind,
                        "directory transfer source kind changed"
                    );
                }
            }
        }

        let transfer_sources = desired
            .iter()
            .filter_map(|entry| {
                entry
                    .transfer
                    .as_ref()
                    .map(|transfer| (transfer.path.clone(), transfer.expected.clone()))
            })
            .collect::<Vec<_>>();

        let mut creates = Vec::new();
        let mut changes = Vec::new();
        let mut copies = Vec::new();
        let mut deletes = Vec::new();
        let mut by_identity: HashMap<EntryId, Vec<&DesiredEntry>> = HashMap::new();
        for entry in &desired {
            if let Some(id) = entry.id {
                by_identity.entry(id).or_default().push(entry);
            }
        }

        for entry in desired.iter().filter(|entry| entry.id.is_none()) {
            let Some(transfer) = &entry.transfer else {
                creates.push(FsOperation::Create {
                    path: entry.path.clone(),
                    kind: entry.kind,
                });
                continue;
            };
            ensure!(
                transfer.path != entry.path,
                "cannot {} {} onto itself",
                match transfer.mode {
                    TransferMode::Copy => "copy",
                    TransferMode::Move => "move",
                },
                transfer.path.display()
            );
            let source = lexical_normalize(&root.join(&transfer.path));
            let target = lexical_normalize(&root.join(&entry.path));
            ensure!(
                entry.kind != EntryKind::Directory || !directory_contains(&source, &target, false)?,
                "cannot {} {} inside itself",
                match transfer.mode {
                    TransferMode::Copy => "copy",
                    TransferMode::Move => "move",
                },
                transfer.path.display()
            );
            match transfer.mode {
                TransferMode::Copy => copies.push(FsOperation::Copy {
                    from: transfer.path.clone(),
                    to: entry.path.clone(),
                    kind: entry.kind,
                }),
                TransferMode::Move => changes.push(FsOperation::Move {
                    from: transfer.path.clone(),
                    to: entry.path.clone(),
                    kind: entry.kind,
                }),
            }
        }
        for original in expected.entries() {
            let entries = by_identity.remove(&original.id).unwrap_or_default();
            let unchanged = matches!(entries.as_slice(), [entry] if entry.path == original.path);
            ensure!(
                unchanged || original.changeable(),
                "cannot change {}: the system does not allow it to be opened",
                original.path.display()
            );
            let Some(primary) = entries
                .iter()
                .copied()
                .find(|entry| entry.path == original.path)
                .or_else(|| entries.first().copied())
            else {
                deletes.push(FsOperation::Delete {
                    path: original.path.clone(),
                    kind: original.kind,
                });
                continue;
            };
            if original.path != primary.path {
                ensure!(
                    original.kind != EntryKind::Directory
                        || !directory_contains(
                            &root.join(&original.path),
                            &root.join(&primary.path),
                            true
                        )?,
                    "cannot move {} inside itself",
                    original.path.display()
                );
                let operation = if original.path.parent() == primary.path.parent() {
                    FsOperation::Rename {
                        from: original.path.clone(),
                        to: primary.path.clone(),
                        kind: original.kind,
                    }
                } else {
                    FsOperation::Move {
                        from: original.path.clone(),
                        to: primary.path.clone(),
                        kind: original.kind,
                    }
                };
                changes.push(operation);
            }
            for duplicate in entries
                .into_iter()
                .filter(|entry| !std::ptr::eq(*entry, primary))
            {
                ensure!(
                    original.kind != EntryKind::Directory
                        || !directory_contains(
                            &root.join(&primary.path),
                            &root.join(&duplicate.path),
                            false
                        )?,
                    "cannot copy {} inside itself",
                    primary.path.display()
                );
                copies.push(FsOperation::Copy {
                    from: primary.path.clone(),
                    to: duplicate.path.clone(),
                    kind: original.kind,
                });
            }
        }

        for source in desired.iter().filter_map(|entry| {
            entry
                .transfer
                .as_ref()
                .filter(|transfer| transfer.mode == TransferMode::Copy)
                .map(|transfer| &transfer.path)
        }) {
            let destroys_source = changes.iter().chain(&deletes).any(|operation| {
                let vacated = match operation {
                    FsOperation::Rename { from, .. } | FsOperation::Move { from, .. } => from,
                    FsOperation::Delete { path, .. } => path,
                    FsOperation::Create { .. } | FsOperation::Copy { .. } => return false,
                };
                source.starts_with(vacated)
            });
            ensure!(
                !destroys_source,
                "copy source will be moved or deleted by the same plan: {}",
                source.display()
            );
        }

        creates.sort_by_key(operation_order);
        changes.sort_by_key(operation_order);
        copies.sort_by_key(operation_order);
        deletes.sort_by_key(|operation| Reverse(operation_order(operation)));
        creates.extend(changes);
        creates.extend(copies);
        creates.extend(deletes);

        let original_paths: HashSet<_> =
            expected.entries().iter().map(|entry| &entry.path).collect();
        let mut seen_sources = HashSet::new();
        let confirmed_sources = creates
            .iter()
            .filter_map(|operation| match operation {
                FsOperation::Rename { from, .. }
                | FsOperation::Move { from, .. }
                | FsOperation::Copy { from, .. } => Some(from),
                FsOperation::Delete { path, .. } => Some(path),
                FsOperation::Create { .. } => None,
            })
            .filter(|source| original_paths.contains(source))
            .filter(|source| seen_sources.insert((*source).clone()))
            .map(|source| {
                let captured = SourceFingerprint::capture_limited(&root.join(source), limits);
                let captured = if limits.is_some() {
                    Some(captured?)
                } else {
                    captured.ok()
                };
                Ok((source.clone(), captured))
            })
            .collect::<Result<Vec<_>>>()?;

        Ok(Self {
            limits,
            root,
            expected: Some(expected),
            expected_directories: Vec::new(),
            operations: creates,
            transfer_sources,
            confirmed_sources,
            retained_sources: Vec::new(),
        })
    }

    /// Builds one plan from explicitly staged operations across directories.
    /// The caller supplies baselines and source fingerprints captured when
    /// each intention was staged, never freshly during review.
    pub fn build_explicit(
        root: PathBuf,
        operations: Vec<FsOperation>,
        expected_directories: Vec<(PathBuf, DirectorySnapshot)>,
        sources: Vec<(PathBuf, SourceFingerprint)>,
    ) -> Result<Self> {
        ensure!(root.is_absolute(), "directory plan root must be absolute");
        let root = fs::canonicalize(root)?;
        ensure!(!operations.is_empty(), "directory plan has no operations");
        ensure!(operations.len() <= 4096, "too many directory operations");
        let mut normalized = Vec::with_capacity(operations.len());
        let mut targets = HashSet::new();
        let mut sources_used = HashSet::new();
        for operation in operations {
            let operation = match operation {
                FsOperation::Create { path, kind } => FsOperation::Create {
                    path: normalize_desired_path(&root, &path)?,
                    kind,
                },
                FsOperation::Delete { path, kind } => FsOperation::Delete {
                    path: normalize_desired_path(&root, &path)?,
                    kind,
                },
                FsOperation::Rename { from, to, kind } => FsOperation::Rename {
                    from: normalize_desired_path(&root, &from)?,
                    to: normalize_desired_path(&root, &to)?,
                    kind,
                },
                FsOperation::Move { from, to, kind } => FsOperation::Move {
                    from: normalize_desired_path(&root, &from)?,
                    to: normalize_desired_path(&root, &to)?,
                    kind,
                },
                FsOperation::Copy { from, to, kind } => FsOperation::Copy {
                    from: normalize_desired_path(&root, &from)?,
                    to: normalize_desired_path(&root, &to)?,
                    kind,
                },
            };
            if let Some(target) = operation.target() {
                ensure!(
                    targets.insert(target.to_path_buf()),
                    "duplicate final target: {}",
                    target.display()
                );
            }
            if let Some(source) = match &operation {
                FsOperation::Delete { path, .. } => Some(path),
                FsOperation::Rename { from, .. }
                | FsOperation::Move { from, .. }
                | FsOperation::Copy { from, .. } => Some(from),
                FsOperation::Create { .. } => None,
            } {
                ensure!(
                    sources_used.insert(source.clone()),
                    "duplicate source: {}",
                    source.display()
                );
            }
            normalized.push(operation);
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let mut target_names: Vec<Vec<u16>> = targets
                .iter()
                .map(|path| path.as_os_str().encode_wide().collect())
                .collect();
            target_names
                .sort_unstable_by(|left, right| crate::windows_fs::compare_names(left, right));
            ensure!(
                !target_names
                    .windows(2)
                    .any(|pair| { crate::windows_fs::compare_names(&pair[0], &pair[1]).is_eq() }),
                "duplicate Windows final target (case-insensitive)"
            );
        }
        let sources = sources
            .into_iter()
            .map(|(path, fingerprint)| Ok((normalize_desired_path(&root, &path)?, fingerprint)))
            .collect::<Result<Vec<_>>>()?;
        for source in &sources_used {
            ensure!(
                sources.iter().any(|(path, _)| path == source),
                "source was not captured when staged: {}",
                source.display()
            );
        }
        let expected_directories = expected_directories
            .into_iter()
            .map(|(path, baseline)| {
                let path = if path.as_os_str().is_empty() {
                    path
                } else {
                    normalize_desired_path(&root, &path)?
                };
                Ok((path, baseline))
            })
            .collect::<Result<Vec<_>>>()?;
        let baseline_paths = expected_directories
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<HashSet<_>>();
        let created_directories = normalized
            .iter()
            .filter_map(|operation| match operation {
                FsOperation::Create {
                    path,
                    kind: EntryKind::Directory,
                } => Some(path.clone()),
                _ => None,
            })
            .collect::<HashSet<_>>();
        for operation in &normalized {
            let (source, target, kind) = match operation {
                FsOperation::Create { path, kind } => (None, Some(path), *kind),
                FsOperation::Delete { path, kind } => (Some(path), None, *kind),
                FsOperation::Rename { from, to, kind }
                | FsOperation::Move { from, to, kind }
                | FsOperation::Copy { from, to, kind } => (Some(from), Some(to), *kind),
            };
            if let Some(source) = source {
                ensure!(
                    baseline_paths.contains(source.parent().unwrap_or(Path::new(""))),
                    "source parent baseline was not captured: {}",
                    source.display()
                );
                ensure!(
                    sources
                        .iter()
                        .any(|(path, fingerprint)| path == source && fingerprint.kind() == kind),
                    "source kind changed: {}",
                    source.display()
                );
                if kind == EntryKind::Directory {
                    if let Some(target) = target {
                        ensure!(
                            !target.starts_with(source),
                            "cannot move a directory inside itself"
                        );
                    }
                    for other in &normalized {
                        if std::ptr::eq(operation, other) {
                            continue;
                        }
                        let other_paths = match other {
                            FsOperation::Create { path, .. } | FsOperation::Delete { path, .. } => {
                                [Some(path), None]
                            }
                            FsOperation::Rename { from, to, .. }
                            | FsOperation::Move { from, to, .. }
                            | FsOperation::Copy { from, to, .. } => [Some(from), Some(to)],
                        };
                        ensure!(
                            other_paths
                                .into_iter()
                                .flatten()
                                .all(|path| !path.starts_with(source)),
                            "directory and descendant changes must be applied separately: {}",
                            source.display()
                        );
                    }
                }
            }
            if let Some(target) = target {
                let parent = target.parent().unwrap_or(Path::new(""));
                ensure!(
                    baseline_paths.contains(parent) || created_directories.contains(parent),
                    "destination parent baseline was not captured: {}",
                    target.display()
                );
            }
        }
        let mut creates = Vec::new();
        let mut changes = Vec::new();
        let mut deletes = Vec::new();
        for operation in normalized {
            match operation {
                FsOperation::Create { .. } => creates.push(operation),
                FsOperation::Delete { .. } => deletes.push(operation),
                _ => changes.push(operation),
            }
        }
        creates.sort_by_key(operation_order);
        changes.sort_by_key(operation_order);
        deletes.sort_by_key(|operation| Reverse(operation_order(operation)));
        creates.extend(changes);
        creates.extend(deletes);
        let plan = Self {
            limits: Some(OperationLimits {
                entries: 50_000,
                depth: 128,
                bytes: u64::MAX,
                metadata_bytes: 64 * 1024 * 1024,
            }),
            root,
            expected: None,
            expected_directories,
            operations: creates,
            transfer_sources: Vec::new(),
            confirmed_sources: sources
                .into_iter()
                .map(|(path, expected)| (path, Some(expected)))
                .collect(),
            retained_sources: Vec::new(),
        };
        plan.preflight()?;
        Ok(plan)
    }

    pub(crate) fn retain_source(
        &mut self,
        source: Arc<crate::private_storage::OwnedFile>,
        label: &str,
    ) -> Result<()> {
        let relative = relative_from_root(&self.root, source.path())?;
        ensure!(
            self.operations.iter().any(|operation| {
                matches!(operation, FsOperation::Copy { from, .. } if from == &relative)
            }),
            "retained source is not copied by this plan"
        );
        self.retained_sources.push((relative, source, label.into()));
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn operations(&self) -> &[FsOperation] {
        &self.operations
    }

    pub fn is_empty(&self) -> bool {
        self.operations.is_empty()
    }

    pub fn lines(&self) -> Vec<String> {
        self.operations
            .iter()
            .map(|operation| {
                if let FsOperation::Copy { from, to, .. } = operation
                    && let Some((_, _, label)) = self
                        .retained_sources
                        .iter()
                        .find(|(path, _, _)| path == from)
                {
                    return format!("copy {label} → {}", to.display());
                }
                operation.description()
            })
            .collect()
    }

    pub fn apply(&self, deletion: DeletionMode) -> Result<ApplyReport, ApplyError> {
        self.apply_with_trash(deletion, &SystemTrash)
    }

    pub fn apply_with_trash(
        &self,
        deletion: DeletionMode,
        trash: &dyn TrashBackend,
    ) -> Result<ApplyReport, ApplyError> {
        self.apply_with_io(deletion, trash, &mut ApplyIo::default())
    }

    fn apply_with_io(
        &self,
        deletion: DeletionMode,
        trash: &dyn TrashBackend,
        io: &mut ApplyIo,
    ) -> Result<ApplyReport, ApplyError> {
        self.apply_with_io_bounded(deletion, trash, io, usize::MAX)
    }

    pub(crate) fn apply_bounded(
        &self,
        deletion: DeletionMode,
        trash: &dyn TrashBackend,
        limit: usize,
    ) -> Result<ApplyReport, ApplyError> {
        self.apply_with_io_bounded(deletion, trash, &mut ApplyIo::default(), limit)
    }

    fn apply_with_io_bounded(
        &self,
        deletion: DeletionMode,
        trash: &dyn TrashBackend,
        io: &mut ApplyIo,
        limit: usize,
    ) -> Result<ApplyReport, ApplyError> {
        io.copy_budget = self.limits.map(TreeBudget::new);
        for (source, expected) in &self.transfer_sources {
            let absolute = self.root.join(source);
            let current = SourceFingerprint::capture_limited(&absolute, self.limits)
                .map_err(|error| ApplyError::new(ApplyReport::default(), None, error))?;
            if &current != expected {
                return Err(ApplyError::new(
                    ApplyReport::default(),
                    None,
                    format!(
                        "transfer source changed on disk; select it again before applying: {}",
                        absolute.display()
                    ),
                ));
            }
        }
        let baseline_matches = self.expected.as_ref().is_none_or(|expected| {
            DirectorySnapshot::read_bounded(&self.root, expected.show_hidden(), limit)
                .is_ok_and(|current| expected.matches_current(&current))
        }) && self.expected_directories.iter().all(|(path, expected)| {
            DirectorySnapshot::read_bounded(&self.root.join(path), expected.show_hidden(), limit)
                .is_ok_and(|current| expected.matches_current(&current))
        });
        if !baseline_matches
            || !self.operation_sources_unchanged()
            || !self.confirmed_sources_unchanged()
        {
            return Err(ApplyError::new(
                ApplyReport::default(),
                None,
                "directory changed on disk; reopen it before applying",
            ));
        }
        self.preflight()
            .map_err(|error| ApplyError::new(ApplyReport::default(), None, error))?;

        let mut report = ApplyReport::default();
        if let Err(error) = self.preflight_rename_support(&mut report, io) {
            return Err(ApplyError::new(report, None, error));
        }
        let moves = self
            .operations
            .iter()
            .filter(|operation| operation.staged_source().is_some())
            .cloned()
            .collect::<Vec<_>>();
        let mut staged = Vec::new();
        for operation in &moves {
            let original = lexical_normalize(
                &self
                    .root
                    .join(operation.staged_source().expect("move source")),
            );
            let result = (|| -> Result<StagedMove> {
                let identity = Identity::read(&original)?;
                let tree = OwnedTree::allocate(&self.root, "move", io)?;
                if let Err(error) = io.rename(IoStep::Stage, &original, &tree.payload()) {
                    tree.cleanup_report(&original, RecoveryKind::Staging, &mut report, io);
                    return Err(error.into());
                }
                Ok(StagedMove {
                    operation: operation.clone(),
                    original,
                    tree,
                    identity,
                })
            })();
            match result {
                Ok(entry) => staged.push(entry),
                Err(error) => {
                    rollback_staged(&staged, &mut report, io);
                    return Err(ApplyError::new(report, Some(operation.clone()), error));
                }
            }
        }

        for operation in self
            .operations
            .iter()
            .filter(|operation| matches!(operation, FsOperation::Delete { .. }))
        {
            let FsOperation::Delete { path, kind } = operation else {
                unreachable!();
            };
            if let Err(error) = delete_path(&self.root.join(path), *kind, deletion, trash) {
                rollback_staged(&staged, &mut report, io);
                return Err(ApplyError::new(report, Some(operation.clone()), error));
            }
            report.applied.push(operation.clone());
        }

        // Creates and staged moves depend on each other in both directions: a
        // moved entry may land inside a directory this plan creates, and a new
        // entry may name a directory this plan renames into place. Neither
        // order is correct on its own, so each pass runs every remaining step
        // whose parent directory is already on disk and defers the rest.
        let mut pending = self
            .operations
            .iter()
            .filter(|operation| matches!(operation, FsOperation::Create { .. }))
            .map(|operation| PendingStep::Create(operation.clone()))
            .chain(staged.iter().cloned().map(PendingStep::Finalize))
            .collect::<Vec<_>>();
        let mut unfinalized = staged.clone();
        while !pending.is_empty() {
            let mut deferred = Vec::new();
            let mut progressed = false;
            for step in pending {
                if !self.parent_is_ready(step.target()) {
                    deferred.push(step);
                    continue;
                }
                let (operation, result) = match &step {
                    PendingStep::Create(operation) => {
                        let FsOperation::Create { path, kind } = operation else {
                            unreachable!();
                        };
                        let result = match kind {
                            EntryKind::Directory => fs::create_dir(self.root.join(path)),
                            EntryKind::File => OpenOptions::new()
                                .write(true)
                                .create_new(true)
                                .open(self.root.join(path))
                                .map(drop),
                            EntryKind::Symlink | EntryKind::Other => {
                                Err(std::io::Error::other("unsupported create kind"))
                            }
                        };
                        (operation, result)
                    }
                    PendingStep::Finalize(staged) => {
                        let target = self
                            .root
                            .join(staged.operation.target().expect("move target"));
                        let result = staged.check().and_then(|()| {
                            io.rename(IoStep::Publish, &staged.tree.payload(), &target)
                        });
                        (&staged.operation, result)
                    }
                };
                if let Err(error) = result {
                    rollback_staged(&unfinalized, &mut report, io);
                    return Err(ApplyError::new(report, Some(operation.clone()), error));
                }
                if let PendingStep::Finalize(finalized) = &step {
                    unfinalized.retain(|candidate| candidate.operation != finalized.operation);
                    finalized.tree.cleanup_report(
                        &finalized.original,
                        RecoveryKind::Staging,
                        &mut report,
                        io,
                    );
                }
                report.applied.push(operation.clone());
                progressed = true;
            }
            if !progressed {
                let blocked = deferred
                    .first()
                    .map(|step| step.target().display().to_string())
                    .unwrap_or_default();
                rollback_staged(&unfinalized, &mut report, io);
                let message = format!(
                    "no parent directory for {blocked}; reopen the directory before applying"
                );
                return Err(ApplyError::new(report, None, message));
            }
            pending = deferred;
        }

        for operation in self
            .operations
            .iter()
            .filter(|operation| matches!(operation, FsOperation::Copy { .. }))
        {
            let FsOperation::Copy { from, to, .. } = operation else {
                unreachable!();
            };
            if let Err(error) = copy_path(
                &lexical_normalize(&self.root.join(from)),
                &lexical_normalize(&self.root.join(to)),
                &mut report,
                io,
            ) {
                return Err(ApplyError::new(report, Some(operation.clone()), error));
            }
            report.applied.push(operation.clone());
        }
        if !report.recovery.is_empty() {
            return Err(ApplyError::new(
                report,
                None,
                "filesystem operations completed with retained staging artifacts",
            ));
        }
        Ok(report)
    }

    fn operation_sources_unchanged(&self) -> bool {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                FsOperation::Rename { from, .. }
                | FsOperation::Move { from, .. }
                | FsOperation::Copy { from, .. } => Some(from),
                FsOperation::Delete { path, .. } => Some(path),
                FsOperation::Create { .. } => None,
            })
            .filter_map(|source| {
                self.expected.as_ref().and_then(|expected| {
                    expected
                        .entries()
                        .iter()
                        .find(|entry| &entry.path == source)
                })
            })
            .all(|expected| {
                SourceFingerprint::shallow(&self.root.join(&expected.path), "plan source")
                    .is_ok_and(|current| current == expected.source_fingerprint())
            })
    }

    fn confirmed_sources_unchanged(&self) -> bool {
        self.confirmed_sources.iter().all(|(source, expected)| {
            expected.as_ref().is_some_and(|expected| {
                SourceFingerprint::capture_limited(&self.root.join(source), self.limits)
                    .is_ok_and(|current| &current == expected)
            })
        })
    }

    fn preflight(&self) -> Result<()> {
        let vacated = self
            .operations
            .iter()
            .filter_map(|operation| match operation {
                FsOperation::Rename { from, .. } | FsOperation::Move { from, .. } => {
                    Some(from.clone())
                }
                FsOperation::Delete { path, .. } => Some(path.clone()),
                FsOperation::Create { .. } | FsOperation::Copy { .. } => None,
            })
            .collect::<HashSet<_>>();
        #[cfg(windows)]
        let vacated_entries = vacated
            .iter()
            .map(|path| crate::windows_fs::entry_path(&self.root.join(path)))
            .collect::<std::io::Result<HashSet<_>>>()?;
        for operation in &self.operations {
            let Some(target) = operation.target() else {
                continue;
            };
            match fs::symlink_metadata(self.root.join(target)) {
                Ok(_) => {
                    #[cfg(not(windows))]
                    let will_vacate = vacated.contains(target);
                    #[cfg(windows)]
                    let will_vacate = vacated_entries
                        .contains(&crate::windows_fs::entry_path(&self.root.join(target))?);
                    ensure!(will_vacate, "target already exists: {}", target.display());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error)
                        .with_context(|| format!("failed to inspect target {}", target.display()));
                }
            }
        }
        let final_directory_targets = self
            .operations
            .iter()
            .filter_map(|operation| match operation {
                FsOperation::Create {
                    path,
                    kind: EntryKind::Directory,
                }
                | FsOperation::Rename {
                    to: path,
                    kind: EntryKind::Directory,
                    ..
                }
                | FsOperation::Move {
                    to: path,
                    kind: EntryKind::Directory,
                    ..
                }
                | FsOperation::Copy {
                    to: path,
                    kind: EntryKind::Directory,
                    ..
                } => Some(path.clone()),
                _ => None,
            })
            .collect::<HashSet<_>>();
        for target in self.operations.iter().filter_map(FsOperation::target) {
            let mut relative = PathBuf::new();
            let Some(parent) = target.parent() else {
                continue;
            };
            for component in parent.components() {
                relative.push(component.as_os_str());
                let absolute = self.root.join(&relative);
                ensure!(
                    !vacated.contains(&relative) || final_directory_targets.contains(&relative),
                    "target parent will be moved or deleted: {}",
                    relative.display()
                );
                match fs::symlink_metadata(&absolute) {
                    Ok(metadata) => ensure!(
                        metadata.is_dir() && !metadata.file_type().is_symlink(),
                        "target parent is not a real directory: {}",
                        relative.display()
                    ),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => ensure!(
                        final_directory_targets.contains(&relative),
                        "target parent does not exist: {}",
                        relative.display()
                    ),
                    Err(error) => {
                        return Err(error).with_context(|| {
                            format!("failed to inspect target parent {}", absolute.display())
                        });
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the directory that will hold `target` already exists.
    ///
    /// A target directly in the plan's root always qualifies; the root itself
    /// was verified before any operation ran.
    fn parent_is_ready(&self, target: &Path) -> bool {
        match target.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => self.root.join(parent).is_dir(),
            _ => true,
        }
    }

    fn preflight_rename_support(&self, report: &mut ApplyReport, io: &mut ApplyIo) -> Result<()> {
        let mut parents = HashSet::new();
        let mut move_sources = Vec::new();
        let mut move_targets = Vec::new();
        for operation in &self.operations {
            match operation {
                FsOperation::Rename { from, to, .. } | FsOperation::Move { from, to, .. } => {
                    parents.insert(self.root.clone());
                    let parent = self.existing_target_parent(to)?;
                    parents.insert(parent.clone());
                    move_sources.push(self.root.join(from));
                    move_targets.push(parent);
                }
                FsOperation::Copy { to, .. } => {
                    parents.insert(self.existing_target_parent(to)?);
                }
                _ => (),
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if !move_sources.is_empty() {
                let device = fs::metadata(&self.root)?.dev();
                for source in &move_sources {
                    ensure!(
                        fs::symlink_metadata(source)?.dev() == device,
                        "cross-filesystem move is unsupported: {}",
                        source.display()
                    );
                }
                for parent in &move_targets {
                    ensure!(
                        fs::metadata(parent)?.dev() == device,
                        "cross-filesystem move is unsupported: {}",
                        parent.display()
                    );
                }
            }
        }
        #[cfg(windows)]
        if !move_sources.is_empty() {
            let volume = crate::windows_fs::Identity::read(&self.root)?.volume;
            for path in move_sources.iter().chain(&move_targets) {
                ensure!(
                    crate::windows_fs::Identity::read(path)?.volume == volume,
                    "cross-filesystem move is unsupported: {}",
                    path.display()
                );
            }
        }
        let mut parents = parents.into_iter().collect::<Vec<_>>();
        parents.sort();
        for parent in parents {
            staging::probe(&parent, report, io).with_context(|| {
                format!("cannot safely install entries in {}", parent.display())
            })?;
            ensure!(
                report.recovery.is_empty(),
                "could not clean filesystem capability probe"
            );
        }
        Ok(())
    }

    fn existing_target_parent(&self, target: &Path) -> Result<PathBuf> {
        // Resolve directories produced by this plan back to their existing
        // locations before probing. Longest target prefix wins. The mapping
        // is simultaneous, so a rename cycle is resolved exactly once.
        let mut parent = target.parent().unwrap_or(Path::new("")).to_path_buf();
        if let Some((from, to)) = self
            .operations
            .iter()
            .filter_map(|op| match op {
                FsOperation::Rename {
                    from,
                    to,
                    kind: EntryKind::Directory,
                }
                | FsOperation::Move {
                    from,
                    to,
                    kind: EntryKind::Directory,
                } if parent.starts_with(to) => Some((from, to)),
                _ => None,
            })
            .max_by_key(|(_, to)| to.components().count())
        {
            parent = from.join(parent.strip_prefix(to)?);
        }
        let mut absolute = lexical_normalize(&self.root.join(parent));
        loop {
            match fs::symlink_metadata(&absolute) {
                Ok(metadata) => {
                    ensure!(
                        metadata.is_dir() && !metadata.file_type().is_symlink(),
                        "target parent is not a real directory: {}",
                        absolute.display()
                    );
                    return Ok(absolute);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    ensure!(absolute.pop(), "no existing target parent");
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

fn normalize_desired_path(root: &Path, path: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    crate::windows_fs::validate_relative(path)?;
    ensure!(
        !path.as_os_str().is_empty(),
        "directory entries cannot be empty"
    );
    ensure!(!path.is_absolute(), "directory entries must be relative");
    let target = lexical_normalize(&root.join(path));
    let relative = relative_from_root(root, &target)?;
    ensure!(
        !relative.as_os_str().is_empty(),
        "directory entries cannot name the explorer root"
    );
    Ok(relative)
}

pub(crate) fn relative_from_root(root: &Path, target: &Path) -> Result<PathBuf> {
    let root_components = root.components().collect::<Vec<_>>();
    let target_components = target.components().collect::<Vec<_>>();
    let common = root_components
        .iter()
        .zip(&target_components)
        .take_while(|(left, right)| left == right)
        .count();
    ensure!(
        common > 0
            && root_components[common..]
                .iter()
                .all(|component| matches!(component, Component::Normal(_)))
            && target_components[common..]
                .iter()
                .all(|component| matches!(component, Component::Normal(_))),
        "path is not reachable from its explorer root: {}",
        target.display()
    );
    let mut relative = PathBuf::new();
    for _ in &root_components[common..] {
        relative.push("..");
    }
    for component in &target_components[common..] {
        relative.push(component.as_os_str());
    }
    Ok(relative)
}

fn directory_contains(source: &Path, target: &Path, allow_same: bool) -> std::io::Result<bool> {
    #[cfg(windows)]
    {
        crate::windows_fs::contains_proposal(source, target, allow_same)
    }
    #[cfg(not(windows))]
    {
        let _ = allow_same;
        Ok(target.starts_with(source))
    }
}

pub(crate) fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    normalized
}

fn operation_order(operation: &FsOperation) -> (usize, PathBuf) {
    let path = match operation {
        FsOperation::Create { path, .. } | FsOperation::Delete { path, .. } => path,
        FsOperation::Rename { to, .. }
        | FsOperation::Move { to, .. }
        | FsOperation::Copy { to, .. } => to,
    };
    (path.components().count(), path.clone())
}

fn delete_path(
    path: &Path,
    kind: EntryKind,
    deletion: DeletionMode,
    trash: &dyn TrashBackend,
) -> Result<()> {
    match deletion {
        DeletionMode::Trash => trash
            .delete(path)
            .map_err(|error| anyhow!("failed to trash {}: {error}", path.display())),
        DeletionMode::Permanent if kind == EntryKind::Directory => fs::remove_dir_all(path)
            .with_context(|| format!("failed to permanently delete {}", path.display())),
        DeletionMode::Permanent => fs::remove_file(path)
            .with_context(|| format!("failed to permanently delete {}", path.display())),
    }
}

fn copy_path(
    source: &Path,
    target: &Path,
    report: &mut ApplyReport,
    io: &mut ApplyIo,
) -> Result<()> {
    let parent = target.parent().context("copy target has no parent")?;
    let mut tree = OwnedTree::allocate(parent, "copy", io)?;
    let temporary = tree.payload();
    let result = tree
        .copy_entry(source, &temporary, io)
        .and_then(|()| tree.check_root())
        .and_then(|()| io.rename(IoStep::Publish, &temporary, target));
    if result.is_ok() {
        tree.published();
    }
    tree.cleanup_report(source, RecoveryKind::Copy, report, io);
    result.with_context(|| {
        format!(
            "failed to copy {} to {}",
            source.display(),
            target.display()
        )
    })
}

#[cfg(unix)]
fn create_symlink(_source: &Path, link: &Path, target: &Path) -> Result<()> {
    std::os::unix::fs::symlink(link, target)
        .with_context(|| format!("failed to copy symlink to {}", target.display()))
}

#[cfg(windows)]
fn create_symlink(source: &Path, link: &Path, target: &Path) -> Result<()> {
    let result = match fs::metadata(source) {
        Ok(metadata) if metadata.is_dir() => std::os::windows::fs::symlink_dir(link, target),
        Ok(_) => std::os::windows::fs::symlink_file(link, target),
        Err(error) => return Err(error).context("failed to inspect symlink target kind"),
    };
    result.with_context(|| format!("failed to copy symlink to {}", target.display()))
}

#[cfg(not(any(unix, windows)))]
fn create_symlink(_source: &Path, _link: &Path, target: &Path) -> Result<()> {
    bail!(
        "copying symlinks is unsupported on this platform: {}",
        target.display()
    )
}

/// One step of the interleaved create/finalize phase of [`FsPlan::apply`].
///
/// Both variants are ordered by the same rule — the parent directory of the
/// path they produce has to exist first — so they share one work list.
#[derive(Clone, Debug)]
enum PendingStep {
    Create(FsOperation),
    Finalize(StagedMove),
}

impl PendingStep {
    /// The path this step brings into existence.
    fn target(&self) -> &Path {
        match self {
            Self::Create(FsOperation::Create { path, .. }) => path,
            Self::Create(_) => unreachable!("only creates are queued as create steps"),
            Self::Finalize(staged) => staged.operation.target().expect("move target"),
        }
    }
}

fn rollback_staged(staged: &[StagedMove], report: &mut ApplyReport, io: &mut ApplyIo) {
    for entry in staged.iter().rev() {
        entry.restore(report, io);
    }
}
