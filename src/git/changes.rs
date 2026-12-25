// SPDX-License-Identifier: MPL-2.0

//! The files that differ between a commit and the working tree.
//!
//! [`status`](super::status) answers what is staged and what isn't, so one
//! file can appear in it twice. A change set answers a different question,
//! "what is different now", with one entry for each file, whatever is staged.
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

/// Where the old text of a file is in Git.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewBaseSource {
    /// The object a change set names.
    Object(String),
    /// The path as a commit has it, for a file that no longer differs and so
    /// isn't in the change set.
    Commit(String),
}

/// The old text of a file, or why it can't be compared with the file on disk.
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
    /// Whether the file mode changed, such as the executable bit.
    pub mode_changed: bool,
    pub size: ChangeSize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ChangeSet {
    /// The commit on the old side, absent before the first commit.
    pub base: Option<String>,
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
}

/// Reads one `git diff --raw --numstat --no-abbrev -z` document and removes
/// what is not a change.
///
/// The document has all raw records and then all line counts. It is read
/// with `diff.autoRefreshIndex=false`, which keeps the command from writing
/// the index and has a price: a file whose time changed and whose content
/// didn't is listed too. A text file is then recognized by having no line
/// count record. A binary file has the same record either way, so `status`
/// decides, which does compare the content.
pub fn parse_changes(
    output: &[u8],
    status: &RepositoryStatus,
) -> Result<BTreeMap<PathBuf, ChangedFile>, String> {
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

    let listed = status
        .files
        .iter()
        .map(|file| file.path.as_path())
        .collect::<HashSet<_>>();
    let mut files = BTreeMap::new();
    for change in raw {
        let size = sizes.get(&change.path).copied();
        let mode_changed = change.old_mode != change.new_mode;
        if change.state == FileState::Modified && !mode_changed {
            match size {
                None => continue,
                Some(ChangeSize::Binary) if !listed.contains(change.path.as_path()) => continue,
                Some(_) => {}
            }
        }
        let entry = entry_of(&change);
        let had_file = !matches!(change.state, FileState::Added);
        files.insert(
            change.path.clone(),
            ChangedFile {
                original_path: change.original_path,
                state: change.state,
                entry,
                old_object: had_file.then_some(change.old_object),
                // An added or a deleted file has no mode on one side.
                mode_changed: mode_changed
                    && !matches!(change.state, FileState::Added | FileState::Deleted),
                size: size.unwrap_or(ChangeSize::Unknown),
                path: change.path,
            },
        );
    }

    // A comparison with a commit lists an unmerged file as modified, or not at
    // all when that commit doesn't have it. Only the status knows.
    for conflicted in status.files.iter().filter(|file| file.is_conflicted()) {
        files
            .entry(conflicted.path.clone())
            .and_modify(|file| file.state = FileState::Conflicted)
            .or_insert_with(|| ChangedFile {
                path: conflicted.path.clone(),
                original_path: None,
                state: FileState::Conflicted,
                entry: ChangedEntry::File,
                old_object: None,
                mode_changed: false,
                size: ChangeSize::Unknown,
            });
    }
    Ok(files)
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
    let [old_mode, new_mode, old_object, _, state] = parts[..] else {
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

    fn raw(modes: &str, state: &str) -> String {
        format!(":{modes} {OLD} {NONE} {state}")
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
        let files = parse_changes(&output, &status(&[])).unwrap();
        assert_eq!(files.len(), 3);
        let changed = &files[Path::new("src/a b.rs")];
        assert_eq!(changed.state, FileState::Modified);
        assert_eq!(changed.size, lines(3, 1));
        assert_eq!(changed.old_object.as_deref(), Some(OLD));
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
        let files = parse_changes(&output, &status).unwrap();
        assert_eq!(
            files.keys().collect::<Vec<_>>(),
            [Path::new("changed.bin"), Path::new("tool")]
        );
        assert_eq!(files[Path::new("changed.bin")].size, ChangeSize::Binary);
        assert!(files[Path::new("tool")].mode_changed);
    }

    #[test]
    fn the_status_decides_which_files_are_unmerged() {
        let output = document(&[&raw("100644 100644", "M"), "both", "4\t0\tboth"]);
        let conflict = FileState::Conflicted;
        let status = status(&[("both", conflict, conflict), ("theirs", conflict, conflict)]);
        let files = parse_changes(&output, &status).unwrap();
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
        let files = parse_changes(&output, &status(&[])).unwrap();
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
                parse_changes(&document(records), &status(&[])).is_err(),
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
