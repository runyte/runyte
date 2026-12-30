// SPDX-License-Identifier: MPL-2.0

//! Writing a snapshot of the working tree, and telling later which files are
//! still what it has.
//!
//! The snapshot is written through a copy of the index in a directory of
//! Runyte's own, outside the repository. The copy has the time of the index,
//! so Git reads the same files as it would for the index itself. The
//! commands that write get that copy as their index, and nothing else of the
//! repository to write to but the object database: the index of the
//! repository, the working tree, the references and the stash are not
//! touched. What a snapshot holds and when it is refused is decided in
//! [`snapshots`](super::super::snapshots).

use super::super::{
    ChangeSize, ChangedEntry, ChangedFile, FileState,
    snapshots::{
        MAX_SNAPSHOT_FILE_BYTES, MAX_SNAPSHOT_HASHES, SnapshotRefusal, UntrackedKind,
        WorkingTreeSnapshot, parse_filtered_paths, quoted_path_line, select_untracked,
        without_filtered,
    },
};
use super::*;
use std::{
    collections::{BTreeMap, HashSet},
    sync::atomic::AtomicU64,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Settings for the commands that write the snapshot, whatever the
/// repository or the person has configured:
///
/// - a line ending that doesn't survive the round trip must not stop them;
/// - the copy of the index is one file, with no shared part beside it;
/// - no file system monitor is started or asked on their account.
const WRITING: [&str; 6] = [
    "-c",
    "core.safecrlf=false",
    "-c",
    "core.splitIndex=false",
    "-c",
    "core.fsmonitor=false",
];

/// The arguments of a command that writes the snapshot.
fn writing(command: &[&'static str]) -> Vec<&'static str> {
    [&WRITING[..], command].concat()
}

/// A directory of Runyte's own for the copy of the index, and for the lock
/// that Git makes beside an index while it writes one. It is removed with
/// everything in it when the value goes away, on every way out.
struct ScratchDirectory {
    path: PathBuf,
}

impl ScratchDirectory {
    /// Makes a new directory in `parent`. On Unix only this account can
    /// read it. Elsewhere it has the permissions of `parent`, which is the
    /// temporary directory of the account.
    fn create(parent: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut last = None;
        for _ in 0..8 {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let name = format!(
                "runyte-snapshot-{}-{}-{nonce:x}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = parent.join(name);
            #[cfg(not(unix))]
            let builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            let builder = {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = std::fs::DirBuilder::new();
                builder.mode(0o700);
                builder
            };
            // Never an existing directory, which somebody else could own.
            match builder.create(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = Some(error),
                Err(error) => return Err(error),
            }
        }
        Err(last.unwrap_or_else(|| io::Error::other("no free name")))
    }
}

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// What is at an untracked path. A link is not followed.
fn untracked_kind(path: &Path) -> UntrackedKind {
    match std::fs::symlink_metadata(path) {
        Ok(found) if found.file_type().is_file() => UntrackedKind::File(found.len()),
        Ok(_) => UntrackedKind::Special,
        Err(_) => UntrackedKind::Gone,
    }
}

/// Copies the index of a repository, with the time it was written at.
///
/// Git takes a file for unchanged when its size and its times are those of
/// its entry in the index, unless the entry is as new as the index itself:
/// then it reads the file. A copy with the time of now would be newer than
/// every entry, and a file that was edited in the second it was added in,
/// without a change of its size, would be taken for unchanged. So the copy
/// gets the time of the index, as `cp -p` gives it. An older time is safe:
/// Git then reads more files than it has to.
///
/// Without an index there is nothing to copy, and that is no failure. A
/// failure names what could not be done.
fn copy_index(index: &Path, copy: &Path) -> std::result::Result<(), (&'static str, io::Error)> {
    use std::io::Read;
    let mut source = match std::fs::File::open(index) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(("read the index at", error)),
    };
    // One file gives the time and the content. Git replaces the index and
    // never writes into it.
    let written = source
        .metadata()
        .and_then(|found| found.modified())
        .map_err(|error| ("read the time of the index at", error))?;
    let mut content = Vec::new();
    source
        .read_to_end(&mut content)
        .map_err(|error| ("read the index at", error))?;
    std::fs::write(copy, content).map_err(|error| ("copy the index at", error))?;
    // Nothing is written through this handle, so no later write moves the
    // time again.
    let kept = std::fs::File::options()
        .write(true)
        .open(copy)
        .and_then(|file| file.set_modified(written))
        .and_then(|()| std::fs::metadata(copy))
        .and_then(|found| found.modified())
        .map_err(|error| ("keep the time of the index at", error))?;
    if kept > written {
        let error = io::Error::other("the copy of the index is newer than the index");
        return Err(("keep the time of the index at", error));
    }
    Ok(())
}

/// The size of the regular file at a path, if there is one. A link is not
/// followed.
fn regular_file_size(path: &Path) -> Option<u64> {
    let found = std::fs::symlink_metadata(path).ok()?;
    found.file_type().is_file().then_some(found.len())
}

/// A file that a snapshot has and the index doesn't, and what is known of it.
struct OutsideIndex {
    /// The file as the comparing command reported it: deleted.
    file: ChangedFile,
    /// Whether its content can be named: it is small enough, and its path
    /// has no filter.
    hashed: bool,
}

impl GitCliProvider {
    /// Writes the working tree as a tree object and returns its ID.
    pub(super) fn take_snapshot(&self, repository: &Repository) -> Result<WorkingTreeSnapshot> {
        self.take_snapshot_in(repository, &std::env::temp_dir())
    }

    /// Writes the snapshot with the copy of the index in a new directory
    /// inside `scratch`.
    ///
    /// Everything is looked at before anything is written, so a snapshot
    /// that is refused leaves nothing in the repository.
    pub(super) fn take_snapshot_in(
        &self,
        repository: &Repository,
        scratch: &Path,
    ) -> Result<WorkingTreeSnapshot> {
        let directory = repository.workdir();
        let refused = |refusal: SnapshotRefusal| match refusal {
            SnapshotRefusal::TooMuch(reason) => GitError::Refused { reason },
            SnapshotRefusal::Unreadable(detail) => GitError::Malformed {
                command: "git ls-files".to_owned(),
                detail,
            },
        };
        let arguments = ["ls-files", "--others", "--exclude-standard", "-z"];
        let untracked = self.run_read_bounded(directory, &arguments, self.max_output_bytes)?;
        let selection = select_untracked(&untracked, |path| untracked_kind(&directory.join(path)))
            .map_err(refused)?;
        let paths = selection.files.iter().map(|(path, _)| *path);
        let attributes = self.filter_attributes(directory, paths)?;
        let selection = without_filtered(selection, &parse_filtered_paths(&attributes))
            .map_err(|reason| GitError::Refused { reason })?;

        // Before the first commit `HEAD` names nothing.
        let arguments = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"];
        let head = match self.run_text(directory, &arguments) {
            Ok(head) => Some(head).filter(|head| valid_object_id(head)),
            Err(GitError::Failed { .. }) => None,
            Err(error) => return Err(error),
        };

        let index = self.run_text(directory, &["rev-parse", "--git-path", "index"])?;
        let index = directory.join(index);
        let failed = |action: &'static str, path: &Path, error: io::Error| GitError::Io {
            action,
            path: path.to_path_buf(),
            detail: error.to_string(),
        };
        let scratch = ScratchDirectory::create(scratch)
            .map_err(|error| failed("make a directory for a snapshot in", scratch, error))?;
        let copy = scratch.path.join("index");
        // An ordinary read and write. The index of the repository is only
        // read, and without one, before the first `git add`, Git starts from
        // an empty one.
        copy_index(&index, &copy).map_err(|(action, error)| failed(action, &index, error))?;

        let writer = self.with_index_file(&copy);
        // Tracked files as they are on disk: edited, deleted, and unmerged
        // ones with their conflict markers.
        writer.run(directory, &writing(&["add", "--update"]))?;
        if !selection.files.is_empty() {
            // The paths go through standard input, each ended by a zero
            // byte, so no name is read as an option or as a pattern. A file
            // that went away meanwhile is passed over, and a file where a
            // tracked directory was takes its place.
            let arguments = writing(&[
                "update-index",
                "--add",
                "--remove",
                "--replace",
                "-z",
                "--stdin",
            ]);
            let mut input = Vec::new();
            for (path, _) in &selection.files {
                input.extend_from_slice(path);
                input.push(0);
            }
            // Like other commands that write, it finishes or is cancelled.
            writer.run_with_input_until(
                directory,
                &arguments,
                &input,
                self.max_output_bytes,
                Duration::MAX,
            )?;
        }
        let tree = writer.run_text(directory, &writing(&["write-tree"]))?;
        if !valid_object_id(&tree) {
            return Err(GitError::Malformed {
                command: "git write-tree".to_owned(),
                detail: "invalid tree identity".to_owned(),
            });
        }
        Ok(WorkingTreeSnapshot {
            tree,
            head,
            omitted: selection.omitted,
        })
    }

    /// Asks for the `filter` attribute of paths, which are given as Git
    /// wrote them. Asking runs no filter.
    fn filter_attributes<'a>(
        &self,
        directory: &Path,
        paths: impl Iterator<Item = &'a [u8]>,
    ) -> Result<Vec<u8>> {
        let mut input = Vec::new();
        for path in paths {
            input.extend_from_slice(path);
            input.push(0);
        }
        if input.is_empty() {
            return Ok(Vec::new());
        }
        let arguments = ["check-attr", "-z", "--stdin", "filter"];
        self.run_with_input_bounded(directory, &arguments, &input, self.max_output_bytes)
    }

    /// The objects that Git would store for the files at `paths`, in their
    /// order. Nothing is written: the content is only named.
    ///
    /// Git applies what it applies when a file is added, such as the
    /// conversion of line endings, so the same content has the name that a
    /// snapshot has for it.
    fn content_objects(&self, directory: &Path, paths: &[&Path]) -> Result<Vec<String>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut input = Vec::new();
        for path in paths {
            input.extend(quoted_path_line(path.as_os_str().as_encoded_bytes()));
        }
        let arguments = ["-c", "core.safecrlf=false", "hash-object", "--stdin-paths"];
        let output =
            self.run_with_input_bounded(directory, &arguments, &input, self.max_output_bytes)?;
        let objects = String::from_utf8_lossy(&output)
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if objects.len() != paths.len() || !objects.iter().all(|object| valid_object_id(object)) {
            return Err(GitError::Malformed {
                command: "git hash-object".to_owned(),
                detail: "the objects don't match the files that were named".to_owned(),
            });
        }
        Ok(objects)
    }

    /// Settles the files that the comparing command can't decide against a
    /// snapshot, by naming the content of each file on disk and comparing
    /// the name with the object of the snapshot:
    ///
    /// - A file that the snapshot has and the index doesn't, because Git
    ///   didn't track it when the snapshot was taken, is reported as deleted
    ///   although it is on disk. It is a modified file, or no change.
    /// - A binary file is reported with the same record whether it changed
    ///   or not. `undecided` names these.
    ///
    /// One command names the content of at most [`MAX_SNAPSHOT_HASHES`]
    /// files. Past that, and for a file outside the index that is too large
    /// to have been in the snapshot or whose path has a filter now, the file
    /// keeps a row: modified without line counts, or binary.
    ///
    /// Git can pair such a file with one that was added since, and report
    /// the added one as renamed from it. While the old file is still there,
    /// nothing was renamed: the added file is new, and is reported so.
    ///
    /// Returns the files outside the index that are what the snapshot has.
    /// The list of untracked files names them too, and they are not new.
    pub(super) fn settle_against_snapshot(
        &self,
        repository: &Repository,
        files: &mut BTreeMap<PathBuf, ChangedFile>,
        undecided: &[PathBuf],
        comparisons: &mut usize,
        budget: &mut usize,
    ) -> Result<HashSet<PathBuf>> {
        let directory = repository.workdir();
        let mut outside = Vec::new();
        let mut copies = Vec::new();
        let mut named = 0;
        for file in files.values() {
            if file.entry != ChangedEntry::File || file.old_object.is_none() {
                continue;
            }
            let candidate = match (file.state, &file.original_path) {
                (FileState::Deleted, _) => file.clone(),
                // Git paired the file with one that was added, as a rename,
                // while the file itself is still there.
                (FileState::Renamed, Some(original)) if !files.contains_key(original) => {
                    ChangedFile {
                        path: original.clone(),
                        original_path: None,
                        state: FileState::Deleted,
                        entry: ChangedEntry::File,
                        old_object: file.old_object.clone(),
                        new_object: None,
                        mode_changed: false,
                        size: ChangeSize::Unknown,
                    }
                }
                _ => continue,
            };
            if let Some(size) = regular_file_size(&directory.join(&candidate.path)) {
                if file.state == FileState::Renamed {
                    copies.push(file.path.clone());
                }
                let hashed = size <= MAX_SNAPSHOT_FILE_BYTES && named < MAX_SNAPSHOT_HASHES;
                named += usize::from(hashed);
                outside.push(OutsideIndex {
                    file: candidate,
                    hashed,
                });
            }
        }

        // Naming the content of a file runs the filter of its path. Git
        // runs none for a file that it doesn't track, and neither does this.
        let paths = outside
            .iter()
            .filter(|outside| outside.hashed)
            .map(|outside| outside.file.path.as_os_str().as_encoded_bytes());
        let attributes = self.filter_attributes(directory, paths)?;
        let filtered = parse_filtered_paths(&attributes);
        for outside in &mut outside {
            let path = outside.file.path.as_os_str().as_encoded_bytes();
            outside.hashed &= !filtered.contains(&path);
        }

        // Git reads a tracked file that the status lists for every status,
        // so reading it once more here costs nothing new.
        let binaries = undecided
            .iter()
            .filter(|path| regular_file_size(&directory.join(path)).is_some())
            .collect::<Vec<_>>();
        let named = outside
            .iter()
            .filter(|outside| outside.hashed)
            .map(|outside| outside.file.path.as_path())
            .chain(binaries.iter().map(|path| path.as_path()))
            .take(MAX_SNAPSHOT_HASHES)
            .collect::<Vec<_>>();
        let objects = self.content_objects(directory, &named)?;
        let objects = named
            .into_iter()
            .zip(objects)
            .collect::<BTreeMap<&Path, String>>();
        let unchanged = |file: &ChangedFile| {
            objects
                .get(file.path.as_path())
                .is_some_and(|object| file.old_object.as_deref() == Some(object.as_str()))
        };

        let mut same = HashSet::new();
        let mut settled = Vec::new();
        for outside in &outside {
            let path = outside.file.path.clone();
            let known = objects.contains_key(path.as_path());
            let change = if unchanged(&outside.file) {
                None
            } else if known {
                self.unindexed_change(repository, outside.file.clone(), comparisons)?
            } else {
                // Nothing says whether it changed, so it keeps a row.
                self.unindexed_change(repository, outside.file.clone(), &mut 0)?
            };
            settled.push((path, change));
        }
        let dropped = binaries
            .into_iter()
            .filter(|path| files.get(*path).is_some_and(&unchanged))
            .cloned()
            .collect::<Vec<_>>();
        for (path, change) in settled {
            match change {
                Some(file) => {
                    files.insert(path, file);
                }
                None => {
                    // The old name of a renamed file has no entry to remove.
                    if files
                        .get(&path)
                        .is_some_and(|file| file.state == FileState::Deleted)
                    {
                        files.remove(&path);
                    }
                    same.insert(path);
                }
            }
        }
        for path in dropped {
            files.remove(&path);
        }
        for path in copies {
            let Some(file) = files.get(&path) else {
                continue;
            };
            let (entry, size) = self.untracked_size(repository, &path, file.entry, budget);
            let new = ChangedFile {
                path: path.clone(),
                original_path: None,
                state: FileState::Added,
                entry,
                old_object: None,
                new_object: file.new_object.clone(),
                mode_changed: false,
                size,
            };
            files.insert(path, new);
        }
        Ok(same)
    }
}
