// SPDX-License-Identifier: MPL-2.0

use super::super::{
    ChangeSet, ChangeSides, ChangeSize, ChangedEntry, ChangedFile, ChangesComparison,
    ComparisonChoices, FileState, NewSide, OldSide, RepositoryStatus, ReviewBase, ReviewBaseSource,
    changes::{
        IndexEntry, is_branch_reference, parse_changes, parse_comparison_choices,
        parse_index_entries, parse_untracked, short_branch, short_commit,
    },
};
use super::*;
use crate::diff::align_text;
use std::collections::{BTreeMap, HashSet};

/// How many files that left the index but not the disk are compared by
/// reading both sides. Each takes a process, and past this many the rows are
/// shown without counts.
const MAX_UNINDEXED_COMPARISONS: usize = 64;

/// How many binary files with a new time are looked up in the index by one
/// command. Their paths are arguments, and a command line has a limit. Past
/// this many the files keep their rows.
const MAX_INDEX_LOOKUPS: usize = 64;

/// A request that doesn't fit the repository as it is.
fn refused(reason: String) -> GitError {
    GitError::Refused { reason }
}

/// What the attributes of a path say about its content in Git.
struct ContentAttributes {
    /// A configured filter that changes the content.
    filter: Option<String>,
    /// Absent where only the configuration says.
    converts_line_endings: Option<bool>,
}

impl ContentAttributes {
    /// Reads `git check-attr -z`: a path, an attribute and its value, each
    /// ended by a zero byte.
    fn parse(output: &[u8]) -> Self {
        let fields = output.split(|byte| *byte == 0).collect::<Vec<_>>();
        let value = |name: &str| {
            fields
                .chunks_exact(3)
                .find(|record| record[1] == name.as_bytes())
                .map(|record| String::from_utf8_lossy(record[2]).into_owned())
                .filter(|value| !value.is_empty() && value != "unspecified")
        };
        let converts = value("text")
            .or_else(|| value("crlf"))
            .map(|value| value != "unset")
            .or_else(|| value("eol").map(|_| true));
        Self {
            filter: value("filter").filter(|filter| filter != "unset"),
            converts_line_endings: converts,
        }
    }
}

impl GitCliProvider {
    /// The text of one side of a changed file, as Git stores it.
    ///
    /// Only a text that is compared with the file on disk depends on the
    /// attributes of the path. Two texts from Git are both as stored.
    pub(super) fn read_review_base(
        &self,
        repository: &Repository,
        path: &Path,
        source: &ReviewBaseSource,
        against_file: bool,
        limit: usize,
    ) -> Result<ReviewBase> {
        let attributes = if against_file {
            let mut attributes = self.content_attributes(repository, path)?;
            if let Some(filter) = attributes.filter.take() {
                return Ok(ReviewBase::Filtered(filter));
            }
            Some(attributes)
        } else {
            None
        };
        if let ReviewBaseSource::Object(id)
        | ReviewBaseSource::Commit(id)
        | ReviewBaseSource::Tree(id) = source
            && !valid_object_id(id)
        {
            return Err(GitError::Malformed {
                command: "git cat-file".to_owned(),
                detail: "invalid object identity".to_owned(),
            });
        }
        let object = match source {
            ReviewBaseSource::Object(object) => object.clone(),
            ReviewBaseSource::Index => {
                let entries = self.index_entries(repository, std::slice::from_ref(&path))?;
                let mut entries = entries.into_iter().filter(|entry| entry.0 == path);
                match entries.next() {
                    Some((_, object, 0)) => object,
                    Some(_) => {
                        return Ok(ReviewBase::Unreadable(
                            "the file is unmerged, so the index has no one text of it".to_owned(),
                        ));
                    }
                    None => return Ok(ReviewBase::Absent),
                }
            }
            // A commit and the tree of a snapshot both name a tree of files.
            ReviewBaseSource::Commit(tree) | ReviewBaseSource::Tree(tree) => {
                let arguments = [
                    OsStr::new("--literal-pathspecs"),
                    OsStr::new("ls-tree"),
                    OsStr::new("--full-tree"),
                    OsStr::new("-z"),
                    OsStr::new(tree),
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
        let Ok(text) = String::from_utf8(content) else {
            return Ok(ReviewBase::Binary);
        };
        let converts = match attributes {
            None => false,
            Some(attributes) => match attributes.converts_line_endings {
                Some(converts) => converts,
                None => self.auto_crlf(repository),
            },
        };
        // Git leaves the line endings of a file alone that has a CRLF stored.
        Ok(if converts && !text.contains("\r\n") {
            ReviewBase::ConvertedText(text)
        } else {
            ReviewBase::Text(text)
        })
    }

    /// What changes a file's content on its way into Git.
    fn content_attributes(
        &self,
        repository: &Repository,
        path: &Path,
    ) -> Result<ContentAttributes> {
        let arguments = [
            OsStr::new("check-attr"),
            OsStr::new("-z"),
            OsStr::new("filter"),
            OsStr::new("text"),
            OsStr::new("eol"),
            // The old name of `text`, still read by Git.
            OsStr::new("crlf"),
            OsStr::new("--"),
            path.as_os_str(),
        ];
        let output =
            self.run_read_bounded(repository.workdir(), &arguments, self.max_output_bytes)?;
        Ok(ContentAttributes::parse(&output))
    }

    /// Whether `core.autocrlf` converts line endings where no attribute says.
    fn auto_crlf(&self, repository: &Repository) -> bool {
        let arguments = ["config", "--get", "core.autocrlf"];
        // The command fails when nothing is configured.
        let value = self
            .run_text(repository.workdir(), &arguments)
            .unwrap_or_default();
        matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "true" | "yes" | "on" | "1" | "input"
        )
    }

    /// The entries that the index has for the given paths, each relative to
    /// the repository. Reading them writes nothing.
    fn index_entries(&self, repository: &Repository, paths: &[&Path]) -> Result<Vec<IndexEntry>> {
        let mut arguments = ["--literal-pathspecs", "ls-files", "--stage", "-z", "--"]
            .map(OsStr::new)
            .to_vec();
        arguments.extend(paths.iter().map(|path| path.as_os_str()));
        let output =
            self.run_read_bounded(repository.workdir(), &arguments, self.max_output_bytes)?;
        parse_index_entries(&output).map_err(|detail| GitError::Malformed {
            command: "git ls-files".to_owned(),
            detail,
        })
    }

    /// The commit that a full reference or an object ID names.
    ///
    /// The name is checked by the callers: it starts with `refs/` or is an
    /// object ID, so it can't be an option. Git is told so as well.
    fn commit_of(&self, directory: &Path, name: &str) -> Result<String> {
        let revision = format!("{name}^{{commit}}");
        let arguments = ["rev-parse", "--verify", "--end-of-options", &revision];
        let oid = self.run_text(directory, &arguments)?;
        if !valid_object_id(&oid) {
            return Err(GitError::Malformed {
                command: "git rev-parse".to_owned(),
                detail: "invalid commit identity".to_owned(),
            });
        }
        Ok(oid)
    }

    /// Looks up the commits that a comparison means now. Every name becomes
    /// an object ID here, and only those go on to the comparing command.
    pub(super) fn resolve_change_sides(
        &self,
        repository: &Repository,
        comparison: &ChangesComparison,
        head: Option<&str>,
    ) -> Result<ChangeSides> {
        let directory = repository.workdir();
        // Git says in its own words why a name is no commit. The person
        // gets what that means for the comparison.
        let or_refused = |result: Result<String>, reason: String| match result {
            Err(GitError::Failed { .. }) => Err(refused(reason)),
            other => other,
        };
        match comparison {
            ChangesComparison::Uncommitted => Ok(ChangeSides::of_head(head, NewSide::WorkingTree)),
            ChangesComparison::Staged => Ok(ChangeSides::of_head(head, NewSide::Index)),
            ChangesComparison::SinceBranch(reference) => {
                let name = short_branch(reference);
                if !is_branch_reference(reference) {
                    return Err(refused(format!("{name} is not the name of a branch")));
                }
                let Some(head) = head.filter(|head| valid_object_id(head)) else {
                    return Err(refused(format!(
                        "there is no commit yet, so nothing has changed since {name}"
                    )));
                };
                let tip = or_refused(
                    self.commit_of(directory, reference),
                    format!("the branch {name} is not there anymore"),
                )?;
                let arguments = ["merge-base", "--all", head, &tip];
                // Without a common commit the command prints nothing and
                // ends with the status 1.
                let bases = match self.run_text(directory, &arguments) {
                    Err(GitError::Failed { code: Some(1), .. }) => String::new(),
                    other => other?,
                };
                let bases = bases.lines().collect::<Vec<_>>();
                match bases[..] {
                    [] => Err(refused(format!(
                        "{name} and the current commit have no commit in common, so there \
                         is no place where they parted"
                    ))),
                    [base] if valid_object_id(base) => Ok(ChangeSides {
                        old: OldSide::Commit(base.to_owned()),
                        new: NewSide::WorkingTree,
                        old_is_head: base == head,
                    }),
                    [_] => Err(GitError::Malformed {
                        command: "git merge-base".to_owned(),
                        detail: "invalid commit identity".to_owned(),
                    }),
                    // Each of them is as good a start as the others, and
                    // each gives another list of changes.
                    _ => Err(refused(format!(
                        "{name} and the current commit have {} merge bases, so there is \
                         no one place where they parted",
                        bases.len()
                    ))),
                }
            }
            ChangesComparison::Commit(commit) => {
                if !valid_object_id(commit) {
                    return Err(GitError::Malformed {
                        command: "git rev-list".to_owned(),
                        detail: "invalid commit identity".to_owned(),
                    });
                }
                // The commit and its parents on one line.
                let arguments = ["rev-list", "--no-walk", "--parents", commit, "--"];
                let line = or_refused(
                    self.run_text(directory, &arguments),
                    format!(
                        "the commit {} is not in this repository",
                        short_commit(commit)
                    ),
                )?;
                let mut identities = line.split_whitespace();
                let found = identities.next().filter(|found| valid_object_id(found));
                let parent = identities.next().filter(|parent| valid_object_id(parent));
                // For an object that is no commit, such as a file, the
                // command prints nothing.
                let Some(found) = found else {
                    return Err(refused(format!("{} is not a commit", short_commit(commit))));
                };
                Ok(ChangeSides {
                    // A merge is compared with its first parent, and a
                    // commit without a parent with nothing.
                    old: parent.map_or(OldSide::EmptyTree, |parent| {
                        OldSide::Commit(parent.to_owned())
                    }),
                    new: NewSide::Commit(found.to_owned()),
                    old_is_head: false,
                })
            }
            ChangesComparison::SinceSnapshot(snapshot) => {
                if !valid_object_id(&snapshot.tree) {
                    return Err(GitError::Malformed {
                        command: "git cat-file".to_owned(),
                        detail: "invalid tree identity".to_owned(),
                    });
                }
                // No reference names the tree, so Git's garbage collection
                // removes it in time. Only the object ID is named here.
                let object = format!("{}^{{tree}}", snapshot.tree);
                let arguments = ["cat-file", "-e", &object];
                match self.run_read_bounded(directory, &arguments, self.max_output_bytes) {
                    Ok(_) => Ok(ChangeSides {
                        old: OldSide::Snapshot(snapshot.clone()),
                        new: NewSide::WorkingTree,
                        // A snapshot is no commit, even one of a clean tree.
                        old_is_head: false,
                    }),
                    Err(GitError::Failed { .. }) => Err(refused(format!(
                        "{} is gone: Git has removed its objects",
                        snapshot.name()
                    ))),
                    Err(error) => Err(error),
                }
            }
        }
    }

    /// The branches that changes can be listed since.
    pub(super) fn read_comparison_choices(
        &self,
        repository: &Repository,
    ) -> Result<ComparisonChoices> {
        let arguments = [
            "for-each-ref",
            "--format=%(refname)%00%(symref)",
            "refs/heads",
            "refs/remotes",
        ];
        let output =
            self.run_read_bounded(repository.workdir(), &arguments, self.max_output_bytes)?;
        Ok(parse_comparison_choices(&output))
    }

    /// What differs between the two sides of a comparison.
    ///
    /// `sides` and `status` come from the same refresh, so everything it
    /// shows describes one commit even if the branch moves meanwhile.
    pub(super) fn read_change_set(
        &self,
        repository: &Repository,
        status: &RepositoryStatus,
        sides: &ChangeSides,
    ) -> Result<ChangeSet> {
        let directory = repository.workdir();
        let malformed = |command: &str, detail: String| GitError::Malformed {
            command: command.to_owned(),
            detail,
        };
        let invalid = || malformed("git rev-parse", "invalid commit identity".into());
        let old_side = match &sides.old {
            OldSide::Commit(oid) if valid_object_id(oid) => oid.clone(),
            OldSide::Snapshot(snapshot) if valid_object_id(&snapshot.tree) => snapshot.tree.clone(),
            OldSide::Commit(_) | OldSide::Snapshot(_) => return Err(invalid()),
            // Before the first commit everything is new. The empty tree's
            // name depends on the repository's hash; standard input is empty.
            OldSide::EmptyTree => {
                self.run_text(directory, &["hash-object", "-t", "tree", "--stdin"])?
            }
        };

        // One command for the changes and their line counts, so a file
        // written in between can't make them disagree.
        let mut arguments = vec![
            // `git diff` otherwise writes a refreshed index, whatever
            // `--no-optional-locks` says, and competes for its lock with a
            // Git command running at the same time. A comparison that doesn't
            // read the working tree refreshes nothing either way.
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
        ];
        // Only object IDs from here on. A name could be read as an option.
        match &sides.new {
            NewSide::WorkingTree => arguments.push(&old_side),
            NewSide::Index => arguments.extend(["--cached", &old_side]),
            NewSide::Commit(new) if valid_object_id(new) => {
                arguments.extend([old_side.as_str(), new.as_str()]);
            }
            NewSide::Commit(_) => return Err(invalid()),
        }
        arguments.push("--");
        let output = self.run_read_bounded(directory, &arguments, self.max_output_bytes)?;
        let parsed = parse_changes(&output, sides, status)
            .map_err(|detail| malformed("git diff", detail))?;
        let mut files = parsed.files;
        let mut comparisons = MAX_UNINDEXED_COMPARISONS;
        let mut budget = MAX_UNTRACKED_STAT_BUDGET;
        // Files outside the index that are what a snapshot has.
        let mut same = HashSet::new();
        let (base, snapshot) = match &sides.old {
            OldSide::Commit(oid) => (Some(oid.clone()), None),
            OldSide::Snapshot(snapshot) => (None, Some(snapshot.clone())),
            OldSide::EmptyTree => (None, None),
        };
        if snapshot.is_some() {
            same = self.settle_against_snapshot(
                repository,
                &mut files,
                &parsed.undecided,
                &mut comparisons,
                &mut budget,
            )?;
        } else {
            self.drop_unchanged_binaries(repository, &mut files, &parsed.undecided)?;
        }
        // Only a working tree has files that Git doesn't track.
        if sides.new != NewSide::WorkingTree {
            return Ok(ChangeSet {
                base,
                snapshot,
                new_side: sides.new.clone(),
                files: files.into_values().collect(),
                omitted: 0,
            });
        }

        let arguments = ["ls-files", "--others", "--exclude-standard", "-z"];
        let output = self.run_read_bounded(directory, &arguments, self.max_output_bytes)?;
        let (untracked, omitted) =
            parse_untracked(&output).map_err(|detail| malformed("git ls-files", detail))?;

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
                // Untracked when the snapshot was taken, and unchanged since.
                None if same.contains(&path) => {}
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
                            new_object: None,
                            mode_changed: false,
                            size,
                        },
                    );
                }
            }
        }
        Ok(ChangeSet {
            base,
            snapshot,
            new_side: NewSide::WorkingTree,
            files: files.into_values().collect(),
            omitted,
        })
    }

    /// Removes binary files that have only a new time, where the old side
    /// isn't `HEAD` and the status therefore doesn't say which they are.
    ///
    /// Each of `undecided` is what the index has. It is no change if the
    /// index has the old object for it.
    fn drop_unchanged_binaries(
        &self,
        repository: &Repository,
        files: &mut BTreeMap<PathBuf, ChangedFile>,
        undecided: &[PathBuf],
    ) -> Result<()> {
        let paths = undecided
            .iter()
            .take(MAX_INDEX_LOOKUPS)
            .map(PathBuf::as_path)
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return Ok(());
        }
        for (path, object, stage) in self.index_entries(repository, &paths)? {
            let unchanged = stage == 0
                && undecided.contains(&path)
                && files
                    .get(&path)
                    .is_some_and(|file| file.old_object.as_deref() == Some(object.as_str()));
            if unchanged {
                files.remove(&path);
            }
        }
        Ok(())
    }

    pub(super) fn untracked_size(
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
    pub(super) fn unindexed_change(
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
