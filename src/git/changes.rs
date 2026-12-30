// SPDX-License-Identifier: MPL-2.0

//! The files that differ between the two sides of a comparison, such as a
//! commit and the working tree.
//!
//! [`status`](super::status) answers what is staged and what isn't, so one
//! file can appear in it twice. A change set answers a different question,
//! "what is different now", with one entry for each file, whatever is staged.
//!
//! A person chooses a [`ChangesComparison`]. Before anything is compared it
//! is resolved to [`ChangeSides`], which hold object IDs and no names, so
//! nothing a person or a repository named reaches a comparing command.
//!
//! This module is pure. It takes the bytes Git wrote and returns values;
//! [`GitCliProvider`](super::GitCliProvider) runs the commands.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use super::{FileState, LineStats, RepositoryStatus, status::path_from_bytes};

/// The most untracked files a change set names. A build directory nobody has
/// ignored yet can hold any number of them, and a tree of that many rows
/// helps nobody.
pub const MAX_UNTRACKED_CHANGES: usize = 10_000;

/// The mode Git gives a symbolic link.
const LINK_MODE: &str = "120000";
/// The mode Git gives a submodule, whose object is a commit.
const SUBMODULE_MODE: &str = "160000";

/// What a change set compares, as the person chose it. The commits it means
/// are looked up again for each read, because branches move.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum ChangesComparison {
    /// `HEAD` with the working tree.
    #[default]
    Uncommitted,
    /// `HEAD` with the index.
    Staged,
    /// The commit where the current branch left another one, with the working
    /// tree. The branch is a full reference name, such as `refs/heads/main`.
    SinceBranch(String),
    /// A commit, by its full object ID, with its first parent.
    Commit(String),
    /// A snapshot of the working tree, taken earlier in the session, with
    /// the working tree as it is now.
    SinceSnapshot(ComparedSnapshot),
}

/// A snapshot of the working tree as a comparison names it.
///
/// The files are in a tree that no reference names. The number and the time
/// are the session's and say which snapshot it is to the person. Only the
/// object ID reaches Git.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ComparedSnapshot {
    /// Counted from 1 in the order the snapshots were taken.
    pub number: usize,
    /// The time of day it was taken at, such as `14:32`.
    pub time: String,
    /// The tree that has the files, by its full object ID.
    pub tree: String,
}

impl ComparedSnapshot {
    /// What a title calls the side that the snapshot is, such as
    /// `snapshot 3`.
    pub fn name(&self) -> String {
        format!("snapshot {}", self.number)
    }
}

impl ChangesComparison {
    /// A few words for a title, such as `since main`.
    pub fn label(&self) -> String {
        match self {
            Self::Uncommitted => "uncommitted".to_owned(),
            Self::Staged => "staged".to_owned(),
            Self::SinceBranch(reference) => format!("since {}", short_branch(reference)),
            Self::Commit(commit) => format!("commit {}", short_commit(commit)),
            Self::SinceSnapshot(snapshot) => {
                format!("since {} ({})", snapshot.name(), snapshot.time)
            }
        }
    }
}

/// A branch as people write it: `main` for `refs/heads/main` and
/// `origin/main` for `refs/remotes/origin/main`.
pub fn short_branch(reference: &str) -> &str {
    reference
        .strip_prefix("refs/heads/")
        .or_else(|| reference.strip_prefix("refs/remotes/"))
        .unwrap_or(reference)
}

/// The first characters of an object ID, enough to tell commits apart.
pub fn short_commit(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// The old side of a comparison.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum OldSide {
    /// A commit, by its full object ID.
    Commit(String),
    /// A snapshot of the working tree. It is a tree and no commit: it has no
    /// parent, no message and no place in the history.
    Snapshot(ComparedSnapshot),
    /// Nothing: before the first commit, and for a commit without a parent.
    EmptyTree,
}

/// The new side of a comparison.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub enum NewSide {
    #[default]
    WorkingTree,
    Index,
    /// A commit, by its full object ID.
    Commit(String),
}

/// The two sides of a comparison, resolved to objects.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ChangeSides {
    pub old: OldSide,
    pub new: NewSide,
    /// Whether the old side is what `HEAD` names. Only then does the status
    /// say which files of the working tree differ from the old side.
    pub old_is_head: bool,
}

impl ChangeSides {
    /// `HEAD`, absent before the first commit, with the working tree or the
    /// index.
    pub fn of_head(head: Option<&str>, new: NewSide) -> Self {
        Self {
            old: head.map_or(OldSide::EmptyTree, |head| OldSide::Commit(head.to_owned())),
            new,
            old_is_head: true,
        }
    }
}

/// A branch that changes can be listed since.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComparedBranch {
    /// The full reference name, such as `refs/remotes/origin/main`.
    pub reference: String,
    /// The name as people write it, such as `origin/main`.
    pub name: String,
}

impl ComparedBranch {
    pub fn new(reference: impl Into<String>) -> Self {
        let reference = reference.into();
        Self {
            name: short_branch(&reference).to_owned(),
            reference,
        }
    }
}

/// The branches a person can choose for a comparison.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ComparisonChoices {
    /// The branch that `refs/remotes/origin/HEAD` names, where the
    /// repository knows the default branch of its origin.
    pub default_branch: Option<ComparedBranch>,
    /// Local branches and then the branches of remotes.
    pub branches: Vec<ComparedBranch>,
}

/// Reads `git for-each-ref --format=%(refname)%00%(symref)` for
/// `refs/heads` and `refs/remotes`, one reference on each line.
///
/// A symbolic reference, such as `refs/remotes/origin/HEAD`, is no branch of
/// its own. The one of `origin` says which branch is the default.
pub fn parse_comparison_choices(output: &[u8]) -> ComparisonChoices {
    let mut choices = ComparisonChoices::default();
    let mut default = None;
    for line in output.split(|byte| *byte == b'\n') {
        let mut fields = line.split(|byte| *byte == 0);
        let (Some(reference), Some(target)) = (fields.next(), fields.next()) else {
            continue;
        };
        let (Ok(reference), Ok(target)) =
            (std::str::from_utf8(reference), std::str::from_utf8(target))
        else {
            continue;
        };
        if !is_branch_reference(reference) {
            continue;
        }
        if target.is_empty() {
            choices.branches.push(ComparedBranch::new(reference));
        } else if reference == "refs/remotes/origin/HEAD" {
            default = Some(target.to_owned());
        }
    }
    // A default that names a branch that is gone is no suggestion.
    choices.default_branch = default.and_then(|target| {
        let mut listed = choices.branches.iter();
        listed.find(|branch| branch.reference == target).cloned()
    });
    choices
}

/// Whether a name is the full name of a local branch or of a branch of a
/// remote. Such a name can't be taken for an option.
pub fn is_branch_reference(reference: &str) -> bool {
    ["refs/heads/", "refs/remotes/"].iter().any(|prefix| {
        reference
            .strip_prefix(prefix)
            .is_some_and(|name| !name.is_empty())
    }) && !reference.chars().any(char::is_control)
}

/// How much of a file changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeSize {
    Lines(LineStats),
    Binary,
    /// Not counted, because the file is too large or could not be read.
    Unknown,
}

/// What kind of thing a changed path names. Only a file has text to compare.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangedEntry {
    File,
    SymbolicLink,
    Submodule,
    /// An untracked repository inside this one. Git doesn't look into it.
    Repository,
}

/// Where the text of one side of a file is in Git.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ReviewBaseSource {
    /// The object a change set names.
    Object(String),
    /// The path as a commit has it, for a file that no longer differs and so
    /// isn't in the change set.
    Commit(String),
    /// The path as the tree of a snapshot has it, for the same case when the
    /// old side is a snapshot.
    Tree(String),
    /// The path as the index has it, for the same case when the new side is
    /// the index.
    Index,
}

/// The text of a file as Git has it, or why it can't be compared.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewBase {
    Text(String),
    /// Text for which Git takes a CRLF on disk as the LF it stores, so that
    /// the line endings alone are no change.
    ConvertedText(String),
    Absent,
    Binary,
    TooLarge,
    /// Git stores something else than the file has, such as a Git LFS pointer.
    /// Runyte doesn't run the filter that turns one into the other.
    Filtered(String),
    Unreadable(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangedFile {
    /// Relative to the repository, as Git spelled it.
    pub path: PathBuf,
    /// Where a renamed file came from.
    pub original_path: Option<PathBuf>,
    /// Never `Unmodified` or `Ignored`.
    pub state: FileState,
    pub entry: ChangedEntry,
    /// The old content's object, absent where there was no file.
    pub old_object: Option<String>,
    /// The new content's object where the new side is the index or a commit
    /// and has the file. The content of a working tree is on disk.
    pub new_object: Option<String>,
    /// Whether the file mode changed, such as the executable bit.
    pub mode_changed: bool,
    pub size: ChangeSize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ChangeSet {
    /// The commit on the old side, absent where that side is empty: before
    /// the first commit, and for a commit without a parent. A snapshot is no
    /// commit either.
    pub base: Option<String>,
    /// The snapshot on the old side, where that side is one.
    pub snapshot: Option<ComparedSnapshot>,
    /// What the files are compared with.
    pub new_side: NewSide,
    /// In path order, one entry for each path.
    pub files: Vec<ChangedFile>,
    /// Untracked files left out because there were too many.
    pub omitted: usize,
}

/// One `--raw` record.
struct RawChange {
    path: PathBuf,
    original_path: Option<PathBuf>,
    state: FileState,
    old_mode: String,
    new_mode: String,
    old_object: String,
    new_object: String,
}

/// The changes of one comparing command, before what only other commands
/// know has been added.
#[derive(Debug, Default)]
pub struct ParsedChanges {
    pub files: BTreeMap<PathBuf, ChangedFile>,
    /// Binary files of the working tree that may be what the old side has.
    /// Against a commit each is what the index has, because the status
    /// doesn't list it, so its entry in the index says whether it is the old
    /// content. Against a snapshot only the content of the file says.
    pub undecided: Vec<PathBuf>,
}

/// Reads one `git diff --raw --numstat --no-abbrev -z` document and removes
/// what is not a change.
///
/// The document has all raw records and then all line counts. A comparison
/// with the working tree is read with `diff.autoRefreshIndex=false`, which
/// keeps the command from writing the index and has a price: a file whose
/// time changed and whose content didn't is listed too, without the object
/// of its new content. A text file is then recognized by having no line
/// count record. A binary file has the same record either way:
///
/// - If the status lists it, it differs from `HEAD` and is kept.
/// - If the status doesn't, it is what `HEAD` and the index have. Against
///   `HEAD` that is no change. Against another old side the caller compares
///   the old object with the entry of the index, see
///   [`ParsedChanges::undecided`].
/// - Against a snapshot the status says nothing: a file that was changed
///   before the snapshot was taken differs from `HEAD` and can still be what
///   the snapshot has. The caller compares the content of every such file
///   with the old object.
///
/// The index and a commit name the object of every file, so each of their
/// records is a change.
pub fn parse_changes(
    output: &[u8],
    sides: &ChangeSides,
    status: &RepositoryStatus,
) -> Result<ParsedChanges, String> {
    let mut fields = output
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
        .peekable();
    let mut raw = Vec::new();
    while let Some(header) = fields.next_if(|field| field.first() == Some(&b':')) {
        raw.push(raw_change(header, &mut fields)?);
    }
    let mut sizes = BTreeMap::<PathBuf, ChangeSize>::new();
    while let Some(record) = fields.next() {
        let (path, size) = line_count(record, &mut fields)?;
        // A file that became a link has one record for each half.
        sizes
            .entry(path)
            .and_modify(|known| *known = known.and(size))
            .or_insert(size);
    }

    let working = sides.new == NewSide::WorkingTree;
    let snapshot = matches!(sides.old, OldSide::Snapshot(_));
    let listed = status
        .files
        .iter()
        .map(|file| file.path.as_path())
        .collect::<HashSet<_>>();
    let mut parsed = ParsedChanges::default();
    for change in raw {
        let size = sizes.get(&change.path).copied();
        let mode_changed = change.old_mode != change.new_mode;
        if working && change.state == FileState::Modified && !mode_changed {
            let unread = change.new_object.bytes().all(|digit| digit == b'0');
            match size {
                None => continue,
                Some(ChangeSize::Binary)
                    if unread && (snapshot || !listed.contains(change.path.as_path())) =>
                {
                    if sides.old_is_head {
                        continue;
                    }
                    parsed.undecided.push(change.path.clone());
                }
                Some(_) => {}
            }
        }
        let entry = entry_of(&change);
        let had_file = !matches!(change.state, FileState::Added);
        let has_file = !working && change.state != FileState::Deleted;
        parsed.files.insert(
            change.path.clone(),
            ChangedFile {
                original_path: change.original_path,
                state: change.state,
                entry,
                old_object: had_file.then_some(change.old_object),
                new_object: has_file.then_some(change.new_object),
                // An added or a deleted file has no mode on one side.
                mode_changed: mode_changed
                    && !matches!(change.state, FileState::Added | FileState::Deleted),
                size: size.unwrap_or(ChangeSize::Unknown),
                path: change.path,
            },
        );
    }

    // A comparison with a commit lists an unmerged file as modified, or not at
    // all when that commit doesn't have it. Only the status knows. It says
    // nothing about a comparison of two commits.
    if matches!(sides.new, NewSide::Commit(_)) {
        return Ok(parsed);
    }
    for conflicted in status.files.iter().filter(|file| file.is_conflicted()) {
        parsed
            .files
            .entry(conflicted.path.clone())
            .and_modify(|file| {
                file.state = FileState::Conflicted;
                // The index has three texts of the file and not one.
                file.new_object = None;
            })
            .or_insert_with(|| ChangedFile {
                path: conflicted.path.clone(),
                original_path: None,
                state: FileState::Conflicted,
                entry: ChangedEntry::File,
                old_object: None,
                new_object: None,
                mode_changed: false,
                size: ChangeSize::Unknown,
            });
    }
    Ok(parsed)
}

/// One entry of the index: a path, the object of its content and the stage.
/// The stage is 0 for a file the index has one text of, and 1 to 3 for the
/// texts of an unmerged file.
pub type IndexEntry = (PathBuf, String, u8);

/// Reads `git ls-files --stage -z`.
pub fn parse_index_entries(output: &[u8]) -> Result<Vec<IndexEntry>, String> {
    let mut entries = Vec::new();
    for record in output
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        // `<mode> <object> <stage>`, a tab, and the path.
        let unreadable = || {
            format!(
                "cannot read the index entry `{}`",
                String::from_utf8_lossy(record)
            )
        };
        let tab = record
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or_else(unreadable)?;
        let header = std::str::from_utf8(&record[..tab]).map_err(|_| unreadable())?;
        let [_, object, stage] = header.split(' ').collect::<Vec<_>>()[..] else {
            return Err(unreadable());
        };
        let stage = stage.parse::<u8>().map_err(|_| unreadable())?;
        entries.push((
            path_from_bytes(&record[tab + 1..])?,
            object.to_owned(),
            stage,
        ));
    }
    Ok(entries)
}

/// Reads `git ls-files --others -z`. Returns the first
/// [`MAX_UNTRACKED_CHANGES`] paths and how many more there are.
pub fn parse_untracked(output: &[u8]) -> Result<(Vec<(PathBuf, ChangedEntry)>, usize), String> {
    let mut records = output
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let paths = records
        .by_ref()
        .take(MAX_UNTRACKED_CHANGES)
        // Only a repository of its own is named as a directory.
        .map(|record| match record.strip_suffix(b"/") {
            Some(path) => Ok((path_from_bytes(path)?, ChangedEntry::Repository)),
            None => Ok((path_from_bytes(record)?, ChangedEntry::File)),
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok((paths, records.count()))
}

impl ChangeSize {
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Lines(one), Self::Lines(two)) => Self::Lines(one.sum(two)),
            (Self::Lines(_), other) => other,
            (known, _) => known,
        }
    }
}

impl ChangeSet {
    pub fn get(&self, path: &Path) -> Option<&ChangedFile> {
        self.files
            .binary_search_by(|file| file.path.as_path().cmp(path))
            .ok()
            .map(|index| &self.files[index])
    }

    /// Lines added and removed in every file that was counted.
    pub fn total(&self) -> LineStats {
        self.files
            .iter()
            .filter_map(|file| match file.size {
                ChangeSize::Lines(stats) => Some(stats),
                ChangeSize::Binary | ChangeSize::Unknown => None,
            })
            .fold(LineStats::default(), LineStats::sum)
    }
}

/// `:<old mode> <new mode> <old object> <new object> <state>`, then one path,
/// or two for a rename.
fn raw_change<'a>(
    header: &[u8],
    fields: &mut impl Iterator<Item = &'a [u8]>,
) -> Result<RawChange, String> {
    let header =
        std::str::from_utf8(header).map_err(|_| "a change record is not UTF-8".to_owned())?;
    let parts = header[1..].split(' ').collect::<Vec<_>>();
    let [old_mode, new_mode, old_object, new_object, state] = parts[..] else {
        return Err(format!("cannot read the change record `{header}`"));
    };
    let mut path = || {
        fields
            .next()
            .ok_or_else(|| format!("the change record `{header}` has no path"))
            .and_then(path_from_bytes)
    };
    let first = path()?;
    let state = match state.as_bytes().first() {
        Some(b'A') => FileState::Added,
        Some(b'D') => FileState::Deleted,
        Some(b'M') => FileState::Modified,
        Some(b'T') => FileState::TypeChanged,
        Some(b'R') => FileState::Renamed,
        Some(b'C') => FileState::Copied,
        Some(b'U') => FileState::Conflicted,
        _ => return Err(format!("unknown state in the change record `{header}`")),
    };
    let (path, original_path) = if matches!(state, FileState::Renamed | FileState::Copied) {
        (path()?, Some(first))
    } else {
        (first, None)
    };
    Ok(RawChange {
        path,
        original_path,
        state,
        old_mode: old_mode.to_owned(),
        new_mode: new_mode.to_owned(),
        old_object: old_object.to_owned(),
        new_object: new_object.to_owned(),
    })
}

/// `<added> TAB <removed> TAB <path>`. A rename has an empty path and its two
/// paths as further fields. Unlike [`parse_numstat`](super::parse_numstat),
/// this keeps binary files, because their record means something here.
fn line_count<'a>(
    record: &[u8],
    fields: &mut impl Iterator<Item = &'a [u8]>,
) -> Result<(PathBuf, ChangeSize), String> {
    let unreadable = || {
        format!(
            "cannot read the line count `{}`",
            String::from_utf8_lossy(record)
        )
    };
    let mut parts = record.splitn(3, |byte| *byte == b'\t');
    let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err(unreadable());
    };
    let path = if path.is_empty() {
        fields.next().ok_or_else(unreadable)?;
        fields.next().ok_or_else(unreadable)?
    } else {
        path
    };
    let number = |field: &[u8]| std::str::from_utf8(field).ok()?.parse::<usize>().ok();
    let size = if added == b"-" && removed == b"-" {
        ChangeSize::Binary
    } else {
        ChangeSize::Lines(LineStats::new(
            number(added).ok_or_else(unreadable)?,
            number(removed).ok_or_else(unreadable)?,
        ))
    };
    Ok((path_from_bytes(path)?, size))
}

fn entry_of(change: &RawChange) -> ChangedEntry {
    // What is there now decides, and for a deleted file what was there.
    let mode = if change.state == FileState::Deleted {
        &change.old_mode
    } else {
        &change.new_mode
    };
    match mode.as_str() {
        LINK_MODE => ChangedEntry::SymbolicLink,
        SUBMODULE_MODE => ChangedEntry::Submodule,
        _ => ChangedEntry::File,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{Divergence, FileStatus, Head};

    const OLD: &str = "1111111111111111111111111111111111111111";
    const NONE: &str = "0000000000000000000000000000000000000000";

    fn document(records: &[&str]) -> Vec<u8> {
        records
            .iter()
            .flat_map(|record| record.bytes().chain([0]))
            .collect()
    }

    const NEW: &str = "2222222222222222222222222222222222222222";

    fn raw(modes: &str, state: &str) -> String {
        format!(":{modes} {OLD} {NONE} {state}")
    }

    /// A record whose new content has an object, as the index and a commit
    /// give it.
    fn stored(modes: &str, state: &str) -> String {
        format!(":{modes} {OLD} {NEW} {state}")
    }

    fn head() -> ChangeSides {
        ChangeSides::of_head(Some(OLD), NewSide::WorkingTree)
    }

    fn snapshot() -> ComparedSnapshot {
        ComparedSnapshot {
            number: 3,
            time: "14:32".to_owned(),
            tree: NEW.to_owned(),
        }
    }

    fn sides(new: NewSide) -> ChangeSides {
        ChangeSides {
            old: OldSide::Commit(OLD.to_owned()),
            new,
            old_is_head: false,
        }
    }

    fn parse(output: &[u8], status: &RepositoryStatus) -> BTreeMap<PathBuf, ChangedFile> {
        parse_changes(output, &head(), status).unwrap().files
    }

    fn status(files: &[(&str, FileState, FileState)]) -> RepositoryStatus {
        RepositoryStatus {
            head: Head::Branch("main".into()),
            upstream: None,
            divergence: Divergence::default(),
            files: files
                .iter()
                .map(|(path, index, worktree)| FileStatus {
                    path: path.into(),
                    original_path: None,
                    index: *index,
                    worktree: *worktree,
                })
                .collect(),
        }
    }

    fn lines(added: usize, removed: usize) -> ChangeSize {
        ChangeSize::Lines(LineStats::new(added, removed))
    }

    #[test]
    fn raw_records_and_line_counts_of_one_document_are_joined_by_path() {
        let output = document(&[
            &raw("100644 100644", "M"),
            "src/a b.rs",
            &raw("100644 000000", "D"),
            "gone",
            &raw("100644 100644", "R087"),
            "old name",
            "new name",
            "3\t1\tsrc/a b.rs",
            "0\t6\tgone",
            "2\t2\t",
            "old name",
            "new name",
        ]);
        let files = parse(&output, &status(&[]));
        assert_eq!(files.len(), 3);
        let changed = &files[Path::new("src/a b.rs")];
        assert_eq!(changed.state, FileState::Modified);
        assert_eq!(changed.size, lines(3, 1));
        assert_eq!(changed.old_object.as_deref(), Some(OLD));
        // The content of a working tree is on disk.
        assert_eq!(changed.new_object, None);
        assert_eq!(files[Path::new("gone")].state, FileState::Deleted);
        assert!(!files[Path::new("gone")].mode_changed);
        let renamed = &files[Path::new("new name")];
        assert_eq!(
            renamed.original_path.as_deref(),
            Some(Path::new("old name"))
        );
        assert_eq!(renamed.size, lines(2, 2));
    }

    #[test]
    fn a_file_with_only_a_new_time_is_not_a_change() {
        let output = document(&[
            &raw("100644 100644", "M"),
            "same.txt",
            &raw("100644 100644", "M"),
            "same.bin",
            &raw("100644 100644", "M"),
            "changed.bin",
            &raw("100644 100755", "M"),
            "tool",
            "-\t-\tsame.bin",
            "-\t-\tchanged.bin",
            "0\t0\ttool",
        ]);
        let status = status(&[("changed.bin", FileState::Unmodified, FileState::Modified)]);
        let parsed = parse_changes(&output, &head(), &status).unwrap();
        assert!(parsed.undecided.is_empty());
        let files = parsed.files;
        assert_eq!(
            files.keys().collect::<Vec<_>>(),
            [Path::new("changed.bin"), Path::new("tool")]
        );
        assert_eq!(files[Path::new("changed.bin")].size, ChangeSize::Binary);
        assert!(files[Path::new("tool")].mode_changed);
    }

    #[test]
    fn against_another_commit_the_index_decides_a_binary_file_the_status_omits() {
        let output = document(&[
            &raw("100644 100644", "M"),
            "same time.txt",
            &raw("100644 100644", "M"),
            "unlisted.bin",
            &raw("100644 100644", "M"),
            "listed.bin",
            &stored("100644 100644", "M"),
            "committed.bin",
            "-\t-\tunlisted.bin",
            "-\t-\tlisted.bin",
            "-\t-\tcommitted.bin",
        ]);
        let status = status(&[("listed.bin", FileState::Unmodified, FileState::Modified)]);
        let parsed = parse_changes(&output, &sides(NewSide::WorkingTree), &status).unwrap();
        // A text file without a line count has only a new time, whatever the
        // old side is.
        assert_eq!(
            parsed.files.keys().collect::<Vec<_>>(),
            [
                Path::new("committed.bin"),
                Path::new("listed.bin"),
                Path::new("unlisted.bin")
            ]
        );
        // Only the file that is what the index has needs its entry there.
        assert_eq!(parsed.undecided, [PathBuf::from("unlisted.bin")]);
    }

    #[test]
    fn the_index_and_a_commit_name_the_object_of_every_new_text() {
        let output = document(&[
            &stored("100644 100644", "M"),
            "image.bin",
            &stored("100644 100644", "M"),
            "uncounted.txt",
            &raw("100644 000000", "D"),
            "gone",
            &format!(":000000 100644 {NONE} {NEW} A"),
            "added",
            "-\t-\timage.bin",
            "0\t2\tgone",
            "3\t0\tadded",
        ]);
        for new in [NewSide::Index, NewSide::Commit(NEW.to_owned())] {
            let parsed = parse_changes(&output, &sides(new), &status(&[])).unwrap();
            assert!(parsed.undecided.is_empty());
            let files = parsed.files;
            // Nothing is dropped: no record of these is about a file's time.
            assert_eq!(files.len(), 4);
            assert_eq!(
                files[Path::new("image.bin")].new_object.as_deref(),
                Some(NEW)
            );
            assert_eq!(files[Path::new("uncounted.txt")].size, ChangeSize::Unknown);
            assert_eq!(files[Path::new("gone")].new_object, None);
            assert_eq!(files[Path::new("added")].old_object, None);
            assert_eq!(files[Path::new("added")].new_object.as_deref(), Some(NEW));
        }
    }

    #[test]
    fn unmerged_files_belong_to_the_index_and_not_to_a_commit() {
        let output = document(&[&stored("100644 100644", "M"), "both", "4\t0\tboth"]);
        let conflict = FileState::Conflicted;
        let status = status(&[("both", conflict, conflict), ("theirs", conflict, conflict)]);
        let staged = parse_changes(&output, &sides(NewSide::Index), &status).unwrap();
        assert_eq!(staged.files[Path::new("both")].state, conflict);
        // The index has no one text of an unmerged file.
        assert_eq!(staged.files[Path::new("both")].new_object, None);
        assert!(staged.files.contains_key(Path::new("theirs")));
        let commit = NewSide::Commit(NEW.to_owned());
        let committed = parse_changes(&output, &sides(commit), &status).unwrap();
        assert_eq!(
            committed.files.keys().collect::<Vec<_>>(),
            [Path::new("both")]
        );
        assert_eq!(
            committed.files[Path::new("both")].state,
            FileState::Modified
        );
    }

    #[test]
    fn index_entries_have_a_path_an_object_and_a_stage() {
        let output = document(&[
            &format!("100644 {OLD} 0\tsrc/a b.rs"),
            &format!("100644 {OLD} 1\tboth"),
            &format!("100755 {NEW} 2\tboth"),
        ]);
        assert_eq!(
            parse_index_entries(&output).unwrap(),
            [
                (PathBuf::from("src/a b.rs"), OLD.to_owned(), 0),
                (PathBuf::from("both"), OLD.to_owned(), 1),
                (PathBuf::from("both"), NEW.to_owned(), 2),
            ]
        );
        for damaged in ["100644 no tab", "100644\tpath", "100644 x stage\tpath"] {
            assert!(parse_index_entries(&document(&[damaged])).is_err());
        }
    }

    #[test]
    fn branches_to_compare_with_leave_out_symbolic_references() {
        let output = b"refs/heads/feature/x\0\n\
            refs/heads/main\0\n\
            refs/remotes/origin/HEAD\0refs/remotes/origin/main\n\
            refs/remotes/origin/main\0\n\
            refs/remotes/fork/HEAD\0refs/remotes/fork/dev\n\
            refs/tags/v1\0\n\
            damaged\n";
        let choices = parse_comparison_choices(output);
        let names = choices.branches.iter().map(|branch| branch.name.as_str());
        assert_eq!(
            names.collect::<Vec<_>>(),
            ["feature/x", "main", "origin/main"]
        );
        let default = choices.default_branch.unwrap();
        assert_eq!(default.reference, "refs/remotes/origin/main");
        assert_eq!(default.name, "origin/main");

        // A default that names a missing branch is no suggestion.
        let dangling = b"refs/heads/main\0\nrefs/remotes/origin/HEAD\0refs/remotes/origin/gone\n";
        assert_eq!(parse_comparison_choices(dangling).default_branch, None);
    }

    #[test]
    fn only_full_branch_names_are_branch_references() {
        for name in ["refs/heads/main", "refs/remotes/origin/a/b"] {
            assert!(is_branch_reference(name), "{name}");
        }
        for name in [
            "main",
            "--upload-pack=x",
            "refs/heads/",
            "refs/tags/v1",
            "refs/heads/a\nb",
            "HEAD",
        ] {
            assert!(!is_branch_reference(name), "{name}");
        }
    }

    #[test]
    fn a_comparison_has_a_few_words_for_a_title() {
        let labels = [
            ChangesComparison::Uncommitted,
            ChangesComparison::Staged,
            ChangesComparison::SinceBranch("refs/remotes/origin/main".into()),
            ChangesComparison::Commit(OLD.into()),
            ChangesComparison::SinceSnapshot(snapshot()),
        ]
        .map(|comparison| comparison.label());
        assert_eq!(
            labels,
            [
                "uncommitted",
                "staged",
                "since origin/main",
                "commit 1111111",
                "since snapshot 3 (14:32)"
            ]
        );
        assert_eq!(snapshot().name(), "snapshot 3");
    }

    #[test]
    fn against_a_snapshot_the_content_decides_every_binary_file() {
        let output = document(&[
            &raw("100644 100644", "M"),
            "same time.txt",
            &raw("100644 100644", "M"),
            "unlisted.bin",
            &raw("100644 100644", "M"),
            "listed.bin",
            "-\t-\tunlisted.bin",
            "-\t-\tlisted.bin",
        ]);
        let status = status(&[("listed.bin", FileState::Unmodified, FileState::Modified)]);
        let sides = ChangeSides {
            old: OldSide::Snapshot(snapshot()),
            new: NewSide::WorkingTree,
            old_is_head: false,
        };
        let parsed = parse_changes(&output, &sides, &status).unwrap();
        assert_eq!(
            parsed.files.keys().collect::<Vec<_>>(),
            [Path::new("listed.bin"), Path::new("unlisted.bin")]
        );
        // A file that the status lists was perhaps changed before the
        // snapshot was taken, and is then what the snapshot has.
        assert_eq!(
            parsed.undecided,
            [PathBuf::from("unlisted.bin"), PathBuf::from("listed.bin")]
        );
    }

    #[test]
    fn the_status_decides_which_files_are_unmerged() {
        let output = document(&[&raw("100644 100644", "M"), "both", "4\t0\tboth"]);
        let conflict = FileState::Conflicted;
        let status = status(&[("both", conflict, conflict), ("theirs", conflict, conflict)]);
        let files = parse(&output, &status);
        assert_eq!(files[Path::new("both")].state, FileState::Conflicted);
        assert_eq!(files[Path::new("both")].size, lines(4, 0));
        assert_eq!(files[Path::new("theirs")].state, FileState::Conflicted);
        assert_eq!(files[Path::new("theirs")].old_object, None);
    }

    #[test]
    fn links_and_submodules_are_told_apart_from_files() {
        let output = document(&[
            &raw("100644 120000", "T"),
            "link",
            &raw("160000 160000", "M"),
            "module",
            "1\t0\tlink",
            "0\t8\tlink",
            "1\t1\tmodule",
        ]);
        let files = parse(&output, &status(&[]));
        assert_eq!(files[Path::new("link")].entry, ChangedEntry::SymbolicLink);
        assert_eq!(files[Path::new("link")].size, lines(1, 8));
        assert_eq!(files[Path::new("module")].entry, ChangedEntry::Submodule);
    }

    #[test]
    fn damaged_records_are_refused() {
        for records in [
            &[":100644 100644 M"][..],
            &[&raw("100644 100644", "M")],
            &[&raw("100644 100644", "X"), "file"],
            &["3\tfile"],
            &["x\t1\tfile"],
            &["1\t1\t", "only one path"],
        ] {
            assert!(
                parse_changes(&document(records), &head(), &status(&[])).is_err(),
                "{records:?}"
            );
        }
    }

    #[test]
    fn untracked_files_are_bounded_and_repositories_recognized() {
        let (paths, omitted) = parse_untracked(&document(&["new file", "nested/"])).unwrap();
        assert_eq!(
            paths,
            [
                (PathBuf::from("new file"), ChangedEntry::File),
                (PathBuf::from("nested"), ChangedEntry::Repository),
            ]
        );
        assert_eq!(omitted, 0);

        let many = (0..MAX_UNTRACKED_CHANGES + 3)
            .flat_map(|index| format!("{index}\0").into_bytes())
            .collect::<Vec<_>>();
        let (paths, omitted) = parse_untracked(&many).unwrap();
        assert_eq!((paths.len(), omitted), (MAX_UNTRACKED_CHANGES, 3));
    }
}
