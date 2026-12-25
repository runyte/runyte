// SPDX-License-Identifier: MPL-2.0

use super::super::{
    ChangeSet, ChangeSize, ChangedEntry, ChangedFile, FileState, RepositoryStatus, ReviewBase,
    ReviewBaseSource,
    changes::{parse_changes, parse_untracked},
};
use super::*;
use crate::diff::align_text;

/// How many files that left the index but not the disk are compared by
/// reading both sides. Each takes a process, and past this many the rows are
/// shown without counts.
const MAX_UNINDEXED_COMPARISONS: usize = 64;

impl GitCliProvider {
    /// The old text of a changed file, as Git stores it.
    pub(super) fn read_review_base(
        &self,
        repository: &Repository,
        path: &Path,
        source: &ReviewBaseSource,
        limit: usize,
    ) -> Result<ReviewBase> {
        if let Some(filter) = self.content_filter(repository, path)? {
            return Ok(ReviewBase::Filtered(filter));
        }
        let (ReviewBaseSource::Object(id) | ReviewBaseSource::Commit(id)) = source;
        if !valid_object_id(id) {
            return Err(GitError::Malformed {
                command: "git cat-file".to_owned(),
                detail: "invalid object identity".to_owned(),
            });
        }
        let object = match source {
            ReviewBaseSource::Object(object) => object.clone(),
            ReviewBaseSource::Commit(commit) => {
                let arguments = [
                    OsStr::new("--literal-pathspecs"),
                    OsStr::new("ls-tree"),
                    OsStr::new("--full-tree"),
                    OsStr::new("-z"),
                    OsStr::new(commit),
                    OsStr::new("--"),
                    path.as_os_str(),
                ];
                let entries =
                    self.run_read_bounded(repository.workdir(), &arguments, self.max_output_bytes)?;
                match tree_object(&entries) {
                    Some(object) => object,
                    None => return Ok(ReviewBase::Absent),
                }
            }
        };
        let arguments = ["cat-file", "blob", &object];
        let content = match self.run_read_bounded(repository.workdir(), &arguments, limit) {
            Ok(content) => content,
            Err(GitError::TooLarge { .. }) => return Ok(ReviewBase::TooLarge),
            Err(error) => return Err(error),
        };
        if crate::external_open::is_binary(&content, true) {
            return Ok(ReviewBase::Binary);
        }
        Ok(String::from_utf8(content).map_or(ReviewBase::Binary, ReviewBase::Text))
    }

    /// The filter that changes a file's content on its way into Git.
    fn content_filter(&self, repository: &Repository, path: &Path) -> Result<Option<String>> {
        let arguments = [
            OsStr::new("check-attr"),
            OsStr::new("-z"),
            OsStr::new("filter"),
            OsStr::new("--"),
            path.as_os_str(),
        ];
        let output =
            self.run_read_bounded(repository.workdir(), &arguments, self.max_output_bytes)?;
        // The path, the attribute and its value, each ended by a zero byte.
        let value = output.split(|byte| *byte == 0).nth(2).unwrap_or_default();
        let value = String::from_utf8_lossy(value).into_owned();
        Ok((!matches!(value.as_str(), "" | "unspecified" | "unset")).then_some(value))
    }

    /// What differs between a commit and the working tree.
    ///
    /// `head` and `status` come from the same refresh, so everything it shows
    /// describes one commit even if the branch moves meanwhile.
    pub(super) fn read_change_set(
        &self,
        repository: &Repository,
        status: &RepositoryStatus,
        head: Option<&str>,
    ) -> Result<ChangeSet> {
        let directory = repository.workdir();
        let malformed = |command: &str, detail: String| GitError::Malformed {
            command: command.to_owned(),
            detail,
        };
        let old_side = match head {
            Some(oid) if valid_object_id(oid) => oid.to_owned(),
            Some(_) => {
                return Err(malformed("git rev-parse", "invalid commit identity".into()));
            }
            // Before the first commit everything is new. The empty tree's
            // name depends on the repository's hash; standard input is empty.
            None => self.run_text(directory, &["hash-object", "-t", "tree", "--stdin"])?,
        };

        // One command for the changes and their line counts, so a file
        // written in between can't make them disagree.
        let arguments = [
            // `git diff` otherwise writes a refreshed index, whatever
            // `--no-optional-locks` says, and competes for its lock with a
            // Git command running at the same time.
            "-c",
            "diff.autoRefreshIndex=false",
            "--literal-pathspecs",
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-relative",
            "--find-renames",
            "-l1000",
            // A submodule is listed when its commit changed. Looking for
            // changes inside each of them would run a status in every one.
            "--ignore-submodules=dirty",
            "--raw",
            "--numstat",
            "--no-abbrev",
            "-z",
            &old_side,
            "--",
        ];
        let output = self.run_read_bounded(directory, &arguments, self.max_output_bytes)?;
        let mut files =
            parse_changes(&output, status).map_err(|detail| malformed("git diff", detail))?;

        let arguments = ["ls-files", "--others", "--exclude-standard", "-z"];
        let output = self.run_read_bounded(directory, &arguments, self.max_output_bytes)?;
        let (untracked, omitted) =
            parse_untracked(&output).map_err(|detail| malformed("git ls-files", detail))?;

        let mut budget = MAX_UNTRACKED_STAT_BUDGET;
        let mut comparisons = MAX_UNINDEXED_COMPARISONS;
        for (path, entry) in untracked {
            match files.get(&path) {
                // Removed from the index and still on disk. Git reports the
                // two halves apart; for the working tree it is one file.
                Some(known) if known.state == FileState::Deleted => {
                    let old = known.clone();
                    match self.unindexed_change(repository, old, &mut comparisons)? {
                        Some(file) => files.insert(path, file),
                        None => files.remove(&path),
                    };
                }
                Some(_) => {}
                None => {
                    let (entry, size) = self.untracked_size(repository, &path, entry, &mut budget);
                    files.insert(
                        path.clone(),
                        ChangedFile {
                            path,
                            original_path: None,
                            state: FileState::Untracked,
                            entry,
                            old_object: None,
                            mode_changed: false,
                            size,
                        },
                    );
                }
            }
        }
        Ok(ChangeSet {
            base: head.map(str::to_owned),
            files: files.into_values().collect(),
            omitted,
        })
    }

    fn untracked_size(
        &self,
        repository: &Repository,
        path: &Path,
        entry: ChangedEntry,
        budget: &mut usize,
    ) -> (ChangedEntry, ChangeSize) {
        if entry != ChangedEntry::File {
            return (entry, ChangeSize::Unknown);
        }
        let path = repository.workdir().join(path);
        if std::fs::symlink_metadata(&path).is_ok_and(|found| found.file_type().is_symlink()) {
            return (ChangedEntry::SymbolicLink, ChangeSize::Unknown);
        }
        let limit = MAX_UNTRACKED_STAT_BYTES.min(*budget);
        let Some(content) = read_bounded_file(repository.workdir(), &path, limit) else {
            return (entry, ChangeSize::Unknown);
        };
        *budget -= content.len();
        let size = count_new_lines(&content).map_or(ChangeSize::Binary, ChangeSize::Lines);
        (entry, size)
    }

    /// The change to a file Git calls deleted because the index no longer has
    /// it, or `None` when the text on disk is still the old text.
    fn unindexed_change(
        &self,
        repository: &Repository,
        mut file: ChangedFile,
        comparisons: &mut usize,
    ) -> Result<Option<ChangedFile>> {
        file.state = FileState::Modified;
        file.size = ChangeSize::Unknown;
        let path = repository.workdir().join(&file.path);
        let Some(object) = file
            .old_object
            .as_deref()
            .filter(|_| file.entry == ChangedEntry::File && *comparisons > 0)
        else {
            return Ok(Some(file));
        };
        *comparisons -= 1;
        let Some(new) = read_bounded_file(repository.workdir(), &path, MAX_UNTRACKED_STAT_BYTES)
        else {
            return Ok(Some(file));
        };
        let old = self.object_content(repository, object)?;
        file.size = match (old, String::from_utf8(new)) {
            (BaseContent::Text(old), Ok(new)) if old == new => return Ok(None),
            (BaseContent::Text(old), Ok(new)) if !new.contains('\0') => {
                let alignment = align_text(&old, &new);
                let changed = alignment.changed().fold(LineStats::default(), |sum, run| {
                    sum.sum(LineStats::new(
                        run.side(crate::diff::Side::Right).len(),
                        run.side(crate::diff::Side::Left).len(),
                    ))
                });
                ChangeSize::Lines(changed)
            }
            _ => ChangeSize::Binary,
        };
        Ok(Some(file))
    }
}
