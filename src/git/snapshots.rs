// SPDX-License-Identifier: MPL-2.0

//! A snapshot of the working tree: what it holds, what it leaves out, and
//! when it is refused.
//!
//! A snapshot is a tree object written through a temporary index. No
//! reference names it, so the index, the working tree, the branches and the
//! stash stay as they are, and Git's garbage collection removes its objects
//! later. It holds the tracked files as they are on disk, and the files that
//! Git neither tracks nor ignores, within the limits below.
//!
//! This module is pure. It decides from names, sizes and attributes;
//! [`GitCliProvider`](super::GitCliProvider) runs the commands.

use std::path::{Component, Path};

/// The largest untracked file that a snapshot holds. A larger one is left
/// out. This is the size up to which the review compares a file.
pub const MAX_SNAPSHOT_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// The most untracked files that a snapshot holds. With more of them the
/// snapshot is refused: a build directory that nobody has ignored yet is no
/// work to review, and its files would all be written to the repository.
pub const MAX_SNAPSHOT_UNTRACKED_FILES: usize = 2_000;

/// The most content of untracked files, in bytes, that a snapshot holds.
/// With more of it the snapshot is refused.
pub const MAX_SNAPSHOT_UNTRACKED_BYTES: u64 = 64 * 1024 * 1024;

/// How many files one comparison with a snapshot tells from their content,
/// because nothing else says whether they changed: files that the snapshot
/// has and the index doesn't, and binary files. They are named to one
/// command. Past this many, a file keeps its row.
pub const MAX_SNAPSHOT_HASHES: usize = 4_096;

/// The directory of the editor's runtime state, which is never work to
/// review.
const RUNTIME_DIRECTORY: &str = ".runyte";

/// The files of the working tree that a snapshot doesn't hold, by the reason.
/// Each of them is new in a comparison with the snapshot.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SnapshotOmissions {
    /// Untracked repositories inside this one. Git doesn't look into them.
    pub repositories: usize,
    /// Untracked files larger than [`MAX_SNAPSHOT_FILE_BYTES`].
    pub large: usize,
    /// Untracked files whose path has a `filter` attribute. Storing one
    /// would run the program of the filter.
    pub filtered: usize,
    /// Untracked files of the editor's runtime state, under `.runyte/`.
    pub runtime: usize,
    /// Untracked symbolic links and other things that are no regular file.
    pub special: usize,
}

impl SnapshotOmissions {
    pub fn total(&self) -> usize {
        self.repositories + self.large + self.filtered + self.runtime + self.special
    }

    /// The reasons with their counts, such as `1 larger than 4 MiB, 2 under
    /// .runyte/`. Empty where nothing was left out.
    pub fn reasons(&self) -> String {
        let megabytes = MAX_SNAPSHOT_FILE_BYTES / (1024 * 1024);
        [
            (self.large, format!("larger than {megabytes} MiB")),
            (self.filtered, "stored through a content filter".to_owned()),
            (self.repositories, "a repository of its own".to_owned()),
            (self.runtime, format!("under {RUNTIME_DIRECTORY}/")),
            (self.special, "not a regular file".to_owned()),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, reason)| format!("{count} {reason}"))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

/// A snapshot that was taken.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkingTreeSnapshot {
    /// The tree that has the files, by its full object ID.
    pub tree: String,
    /// The commit that `HEAD` named then, absent before the first commit.
    pub head: Option<String>,
    pub omitted: SnapshotOmissions,
}

/// What the file system says about one untracked path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UntrackedKind {
    /// A regular file of this many bytes.
    File(u64),
    /// A symbolic link, a device, or anything else that is no regular file.
    Special,
    /// Not there anymore.
    Gone,
}

/// The untracked files that a snapshot is about to hold, and what it leaves
/// out, before the attributes of the paths are known.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct UntrackedSelection<'a> {
    /// The paths as Git wrote them, each with the size of its file.
    pub files: Vec<(&'a [u8], u64)>,
    pub omitted: SnapshotOmissions,
}

/// Why the untracked files give no snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotRefusal {
    /// There is more than a snapshot holds. The reason is for the person.
    TooMuch(String),
    /// Git named a path that can't be read as one.
    Unreadable(String),
}

/// Chooses from the records of `git ls-files --others --exclude-standard -z`
/// the files that a snapshot holds. `kind` looks at one path, which is
/// relative to the repository.
///
/// With more than [`MAX_SNAPSHOT_UNTRACKED_FILES`] of them the snapshot is
/// refused.
pub fn select_untracked<'a>(
    output: &'a [u8],
    mut kind: impl FnMut(&Path) -> UntrackedKind,
) -> Result<UntrackedSelection<'a>, SnapshotRefusal> {
    let mut selection = UntrackedSelection::default();
    for record in output
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        // Only a repository of its own is named as a directory.
        if record.ends_with(b"/") {
            selection.omitted.repositories += 1;
            continue;
        }
        let path = super::status::path_from_bytes(record).map_err(SnapshotRefusal::Unreadable)?;
        if is_runtime_state(&path) {
            selection.omitted.runtime += 1;
            continue;
        }
        match kind(&path) {
            UntrackedKind::Gone => {}
            UntrackedKind::Special => selection.omitted.special += 1,
            UntrackedKind::File(size) if size > MAX_SNAPSHOT_FILE_BYTES => {
                selection.omitted.large += 1;
            }
            UntrackedKind::File(size) => {
                selection.files.push((record, size));
                if selection.files.len() > MAX_SNAPSHOT_UNTRACKED_FILES {
                    return Err(SnapshotRefusal::TooMuch(format!(
                        "there are more than {MAX_SNAPSHOT_UNTRACKED_FILES} untracked files, \
                         which is more than a snapshot holds; ignore or remove the ones that \
                         are no part of the work"
                    )));
                }
            }
        }
    }
    Ok(selection)
}

/// Leaves out the files whose path has a `filter` attribute, and refuses a
/// snapshot whose untracked files have more content than
/// [`MAX_SNAPSHOT_UNTRACKED_BYTES`].
///
/// `filtered` holds the paths of the selection that have a filter, as Git
/// wrote them.
pub fn without_filtered<'a>(
    mut selection: UntrackedSelection<'a>,
    filtered: &[&[u8]],
) -> Result<UntrackedSelection<'a>, String> {
    let before = selection.files.len();
    selection.files.retain(|(path, _)| !filtered.contains(path));
    selection.omitted.filtered += before - selection.files.len();
    let bytes = selection.files.iter().map(|(_, size)| size).sum::<u64>();
    if bytes > MAX_SNAPSHOT_UNTRACKED_BYTES {
        return Err(format!(
            "the untracked files have {} MiB of content, which is more than the {} MiB that a \
             snapshot holds; ignore or remove the ones that are no part of the work",
            bytes.div_ceil(1024 * 1024),
            MAX_SNAPSHOT_UNTRACKED_BYTES / (1024 * 1024)
        ));
    }
    Ok(selection)
}

/// Whether a path lies in a directory of the editor's runtime state, at any
/// depth: the workspace can be a directory inside the repository.
fn is_runtime_state(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => name
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(RUNTIME_DIRECTORY)),
        _ => false,
    })
}

/// Reads `git check-attr -z --stdin filter`: a path, the attribute and its
/// value, each ended by a zero byte. Returns the paths that have a filter.
pub fn parse_filtered_paths(output: &[u8]) -> Vec<&[u8]> {
    let fields = output.split(|byte| *byte == 0).collect::<Vec<_>>();
    fields
        .chunks_exact(3)
        .filter(|record| {
            record[1] == b"filter" && !matches!(record[2], b"" | b"unspecified" | b"unset")
        })
        .map(|record| record[0])
        .collect()
}

/// A path for `git hash-object --stdin-paths`, which takes one path on each
/// line and reads a line that starts with a quotation mark the way C writes
/// a string. Every path is written that way, so no name can end a line or be
/// taken for something else.
pub fn quoted_path_line(path: &[u8]) -> Vec<u8> {
    let mut line = Vec::with_capacity(path.len() + 3);
    line.push(b'"');
    for byte in path {
        match byte {
            b'"' | b'\\' => line.extend([b'\\', *byte]),
            // Control characters as three octal digits.
            0..=0x1f | 0x7f => line.extend(format!("\\{byte:03o}").bytes()),
            _ => line.push(*byte),
        }
    }
    line.extend(b"\"\n");
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(paths: &[&str]) -> Vec<u8> {
        paths
            .iter()
            .flat_map(|path| path.bytes().chain([0]))
            .collect()
    }

    #[test]
    fn a_snapshot_leaves_out_what_is_no_work_to_review() {
        let output = records(&[
            "kept.txt",
            "nested/",
            ".runyte/cache/images/1.png",
            "sub/.Runyte/state",
            "large.bin",
            "link",
            "gone.txt",
            "dir/also kept.txt",
        ]);
        let selection = select_untracked(&output, |path| match path.to_str().unwrap() {
            "large.bin" => UntrackedKind::File(MAX_SNAPSHOT_FILE_BYTES + 1),
            "link" => UntrackedKind::Special,
            "gone.txt" => UntrackedKind::Gone,
            "kept.txt" => UntrackedKind::File(MAX_SNAPSHOT_FILE_BYTES),
            _ => UntrackedKind::File(3),
        })
        .unwrap();
        assert_eq!(
            selection.files,
            [
                (&b"kept.txt"[..], MAX_SNAPSHOT_FILE_BYTES),
                (&b"dir/also kept.txt"[..], 3)
            ]
        );
        assert_eq!(
            selection.omitted,
            SnapshotOmissions {
                repositories: 1,
                large: 1,
                filtered: 0,
                runtime: 2,
                special: 1,
            }
        );
        assert_eq!(selection.omitted.total(), 5);
        assert_eq!(
            selection.omitted.reasons(),
            "1 larger than 4 MiB, 1 a repository of its own, 2 under .runyte/, \
             1 not a regular file"
        );
        assert_eq!(SnapshotOmissions::default().reasons(), "");
    }

    #[test]
    fn too_many_untracked_files_refuse_the_snapshot() {
        let names = (0..=MAX_SNAPSHOT_UNTRACKED_FILES)
            .map(|index| format!("{index}.txt"))
            .collect::<Vec<_>>();
        let names = names.iter().map(String::as_str).collect::<Vec<_>>();
        let at_the_limit = records(&names[..MAX_SNAPSHOT_UNTRACKED_FILES]);
        let kept = select_untracked(&at_the_limit, |_| UntrackedKind::File(1)).unwrap();
        assert_eq!(kept.files.len(), MAX_SNAPSHOT_UNTRACKED_FILES);

        let all = records(&names);
        let refusal = select_untracked(&all, |_| UntrackedKind::File(1)).unwrap_err();
        let SnapshotRefusal::TooMuch(reason) = refusal else {
            panic!("{refusal:?}");
        };
        assert!(
            reason.contains("more than 2000 untracked files"),
            "{reason}"
        );
        // Files that are left out don't count.
        let large = |_: &Path| UntrackedKind::File(MAX_SNAPSHOT_FILE_BYTES + 1);
        let selection = select_untracked(&all, large).unwrap();
        assert_eq!(selection.omitted.large, MAX_SNAPSHOT_UNTRACKED_FILES + 1);
    }

    #[test]
    fn filtered_files_are_left_out_and_too_much_content_is_refused() {
        let megabyte = 1024 * 1024;
        let selection = UntrackedSelection {
            files: vec![
                (&b"a"[..], 40 * megabyte),
                (&b"b.lfs"[..], 30 * megabyte),
                (&b"c"[..], 24 * megabyte),
            ],
            omitted: SnapshotOmissions::default(),
        };
        let kept = without_filtered(selection, &[&b"b.lfs"[..]]).unwrap();
        assert_eq!(
            kept.files,
            [(&b"a"[..], 40 * megabyte), (&b"c"[..], 24 * megabyte)]
        );
        assert_eq!(kept.omitted.filtered, 1);

        let selection = UntrackedSelection {
            files: vec![(&b"a"[..], 40 * megabyte), (&b"c"[..], 24 * megabyte + 1)],
            omitted: SnapshotOmissions::default(),
        };
        let reason = without_filtered(selection, &[]).unwrap_err();
        assert!(reason.contains("65 MiB of content"), "{reason}");
        assert!(
            reason.contains("the 64 MiB that a snapshot holds"),
            "{reason}"
        );
    }

    #[test]
    fn paths_with_a_filter_are_read_from_the_attributes() {
        let output = b"a.bin\0filter\0lfs\0b.txt\0filter\0unspecified\0c\0filter\0unset\0\
            d e\0filter\0crypt\0e\0text\0set\0";
        assert_eq!(parse_filtered_paths(output), [&b"a.bin"[..], &b"d e"[..]]);
        assert!(parse_filtered_paths(b"").is_empty());
    }

    #[test]
    fn a_path_is_quoted_so_that_it_stays_one_line() {
        assert_eq!(quoted_path_line(b"src/a b.rs"), b"\"src/a b.rs\"\n");
        assert_eq!(quoted_path_line(b"--stdin"), b"\"--stdin\"\n");
        assert_eq!(
            quoted_path_line(b"a\"b\\c\nd\te"),
            b"\"a\\\"b\\\\c\\012d\\011e\"\n"
        );
        // Bytes of other characters go as they are.
        assert_eq!(
            quoted_path_line("zażółć".as_bytes()),
            "\"zażółć\"\n".as_bytes()
        );
    }
}
