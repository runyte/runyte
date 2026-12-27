// SPDX-License-Identifier: MPL-2.0

//! The worktree that an agent review reads.
//!
//! A review reads the worktree that the project is in, until the person
//! chooses another worktree of the same repository. Nothing else about the
//! session changes then: the project, its Git state and its panes stay where
//! they are, and only the review reads elsewhere.
//!
//! A refresh of the project reads the changes of its own worktree with the
//! rest of its state. The changes of another worktree are a read of their
//! own, which is asked for whenever the project is refreshed while the
//! review is shown. So the tree is as current for another worktree as it is
//! for the project's own. An answer is taken only while the review still
//! reads the worktree that it is about.

use std::path::{Component, Path, Prefix};

use super::{
    App, ListAction, ListPicker, PickerItem,
    review_comparison::{label, shortened},
};
use crate::{
    git::{
        ChangeSet, ChangesComparison, GitError, GitOperation, GitRequestId, Head, Repository,
        Worktree, display_path,
    },
    snapshot::escape_tree_controls,
};

/// What a worktree is called in a title, in a notice and in a list: the
/// last part of its directory, cut where it is longer than a title has room.
/// A directory can have any name, so control characters are written out
/// here, as the tree writes them, for every place that shows the name.
pub(super) fn name(worktree: &Path) -> String {
    let name = worktree
        .file_name()
        .map_or_else(|| worktree.to_string_lossy(), |name| name.to_string_lossy());
    escape_tree_controls(&shortened(name.into_owned()))
}

/// A path with `/` between its parts on every system, as feedback writes it.
/// A Windows path in its long form is written in the usual one, which is the
/// one that other programs take.
fn with_slashes(path: &Path) -> String {
    let mut written = String::new();
    for part in path.components() {
        match part {
            Component::RootDir => written.push('/'),
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(disk) | Prefix::VerbatimDisk(disk) => {
                    written.push(char::from(disk));
                    written.push(':');
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    written.push_str("//");
                    written.push_str(&server.to_string_lossy());
                    written.push('/');
                    written.push_str(&share.to_string_lossy());
                }
                Prefix::Verbatim(_) | Prefix::DeviceNS(_) => {
                    written.push_str(&prefix.as_os_str().to_string_lossy());
                }
            },
            part => {
                if !written.is_empty() && !written.ends_with('/') {
                    written.push('/');
                }
                written.push_str(&part.as_os_str().to_string_lossy());
            }
        }
    }
    written
}

impl App {
    /// The name of the reviewed worktree for a title, if the review reads
    /// another one than the project's own.
    pub(super) fn reviewed_worktree_name(&self) -> Option<String> {
        self.reviewed_worktree()
            .map(|worktree| name(worktree.workdir()))
    }

    /// Whether a worktree that Git lists is the one that the project is in.
    fn is_project_worktree(&self, project: &Repository, worktree: &Path) -> bool {
        worktree == project.workdir() || worktree == self.project_root
    }

    /// Asks Git for the worktrees of the repository. The list to choose the
    /// reviewed one from opens when they are known.
    pub(super) fn choose_review_worktree(&mut self) {
        if let Some(reason) = self.agent_review_unavailable() {
            self.action_failed(reason);
            return;
        }
        self.forget_changes_of_another_repository();
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed("this project has no Git repository");
            return;
        };
        if self.ports.git_service.is_some() {
            let request = self.request_git_page(GitOperation::Worktrees { repository });
            self.review.changes.worktrees = request;
        } else if let Some(git) = self.ports.git.as_deref() {
            // Synchronous providers are injected by the test facade only.
            match git.worktrees(&repository) {
                Ok(worktrees) => self.open_review_worktree_list(worktrees),
                Err(error) => self.action_failed(error.to_string()),
            }
        } else {
            self.action_failed("Git is unavailable");
        }
    }

    /// Whether the worktrees of a finished request were asked for to choose
    /// the reviewed one from, and not for the worktree list.
    pub(super) fn review_awaits_worktrees(&mut self, request: Option<GitRequestId>) -> bool {
        let worktrees = &mut self.review.changes.worktrees;
        request.is_some()
            && worktrees
                .take_if(|awaited| Some(*awaited) == request)
                .is_some()
    }

    /// Lists the worktrees that a review can read, named as the worktree
    /// list names them. One without files to read, bare or missing, is left
    /// out. The project's own worktree is in the list, which is the way
    /// back to it.
    pub(super) fn open_review_worktree_list(&mut self, worktrees: Vec<Worktree>) {
        let Some(project) = self.git.repository().cloned() else {
            return;
        };
        let reviewed = self
            .reviewed_worktree()
            .map(|worktree| worktree.workdir().to_path_buf());
        let (items, actions) = worktrees
            .into_iter()
            .filter(|worktree| !worktree.bare && !worktree.missing)
            .enumerate()
            .map(|(index, worktree)| {
                let own = self.is_project_worktree(&project, &worktree.path);
                let current = match &reviewed {
                    Some(reviewed) => *reviewed == worktree.path,
                    None => own,
                };
                let path = display_path(&worktree.path);
                let mut detail = match &worktree.branch {
                    Some(branch) => branch.strip_prefix("refs/heads/").unwrap_or(branch),
                    None if worktree.detached => "detached",
                    None => "unknown head",
                }
                .to_owned();
                if own {
                    detail.push_str(" · this project");
                }
                let search = format!("{path} {detail}");
                let mut item = PickerItem::searchable(path, detail, search, index);
                if current {
                    item = item.with_trailing_detail("current");
                }
                (item, ListAction::ReviewWorktree(Box::new(worktree)))
            })
            .unzip::<_, _, Vec<_>, Vec<_>>();
        if items.is_empty() {
            self.action_failed("this repository has no worktree with files to review");
            return;
        }
        self.list =
            Some(ListPicker::fuzzy("Review a worktree", items).with_primary_action("review"));
        self.list_actions = actions;
    }

    /// Reviews the worktree on the selected row of the worktree list.
    pub(super) fn review_selected_worktree(&mut self) {
        let Some(row) = self.selected_worktree() else {
            return;
        };
        self.review_worktree(row.worktree);
    }

    /// Makes the review read a worktree of the project's repository, and
    /// opens the review if it isn't open.
    ///
    /// Another worktree starts with everything since the branch that the
    /// project has checked out, which is what merging it would bring. The
    /// project's own starts with its uncommitted changes. The comparison of
    /// a worktree isn't remembered when the review reads another.
    pub(super) fn review_worktree(&mut self, worktree: Worktree) {
        let Some(project) = self.git.repository().cloned() else {
            self.action_failed("this project has no Git repository");
            return;
        };
        if worktree.bare || worktree.missing {
            self.action_failed("this worktree has no files to review");
            return;
        }
        if !self.reviewing() {
            if let Some(reason) = self.agent_review_unavailable() {
                self.action_failed(reason);
                return;
            }
            self.toggle_agent_review();
            if !self.reviewing() {
                return;
            }
        }
        let own = self.is_project_worktree(&project, &worktree.path);
        let (target, comparison, reason) = if own {
            (None, ChangesComparison::Uncommitted, None)
        } else {
            let target = Repository::with_common_dir(&worktree.path, project.common_dir());
            let (comparison, reason) = self.starting_comparison(&worktree);
            (Some(target), comparison, reason)
        };
        let named = if own {
            "this project's worktree".to_owned()
        } else {
            name(&worktree.path)
        };
        if !self.set_reviewed_worktree(target, comparison.clone()) {
            self.status(format!("the review already reads {named}"));
            return;
        }
        self.select_active_file_when_read();
        let compared = label(&comparison);
        self.status(match reason {
            Some(reason) => format!("reviewing {named}: {compared}, because {reason}"),
            None => format!("reviewing {named}: {compared}"),
        });
        self.read_review_changes();
    }

    /// What a review of another worktree compares first, and why if it is
    /// not everything since the project's branch.
    fn starting_comparison(&self, worktree: &Worktree) -> (ChangesComparison, Option<String>) {
        let uncommitted = |reason: String| (ChangesComparison::Uncommitted, Some(reason));
        match self.git.status().map(|status| &status.head) {
            Some(Head::Branch(branch)) => {
                let reference = format!("refs/heads/{branch}");
                if worktree.branch.as_deref() == Some(reference.as_str()) {
                    uncommitted(format!("it has {branch} checked out as this project does"))
                } else {
                    (ChangesComparison::SinceBranch(reference), None)
                }
            }
            Some(Head::Detached(_)) => {
                uncommitted("this project has no branch checked out to compare with".to_owned())
            }
            Some(Head::Unborn(_)) => {
                uncommitted("the branch of this project has no commit yet".to_owned())
            }
            None => uncommitted("the branch of this project is not known yet".to_owned()),
        }
    }

    /// Reads the changes of the reviewed worktree again: with a refresh of
    /// the project for its own worktree, and alone for another one.
    pub(super) fn read_review_changes(&mut self) {
        if self.reviewed_worktree().is_some() {
            self.request_review_changes();
        } else {
            let _ = self.request_git_refresh();
        }
    }

    /// Asks Git for the changes of another worktree that the review reads.
    /// The project's own worktree is read by its refresh, and nothing is
    /// read for a review that isn't shown.
    ///
    /// Without the Git service, in tests, the changes are given directly.
    pub(super) fn request_review_changes(&mut self) {
        if !self.reviewing() || self.ports.git_service.is_none() {
            return;
        }
        let Some(repository) = self.reviewed_worktree().cloned() else {
            return;
        };
        let comparison = self.review.changes.compared.to_read().clone();
        let _ = self.request_git(GitOperation::ReviewChanges {
            repository,
            comparison,
        });
    }

    /// Takes the changes that Git read of another worktree. The review may
    /// read a different one by now, and then they are too late.
    pub(super) fn receive_review_changes(
        &mut self,
        repository: &Repository,
        comparison: &ChangesComparison,
        changes: Result<ChangeSet, GitError>,
    ) {
        if self.reviewed_worktree() == Some(repository) {
            self.receive_changes(comparison, changes);
        }
    }

    /// Whether the answer to a read is for the review, although the project
    /// is in another worktree than the one that was read.
    ///
    /// The reads of a review are for the worktree that it reads. A snapshot
    /// is remembered for its own worktree, so one of any worktree of the
    /// project's repository is taken, also after the review went on to
    /// another.
    pub(super) fn review_reads(&self, operation: &GitOperation) -> bool {
        match operation {
            GitOperation::ReviewChanges { repository, .. }
            | GitOperation::ReviewBase { repository, .. }
            | GitOperation::ReviewChoices { repository }
            | GitOperation::SearchCommits { repository } => {
                self.reviewed_worktree() == Some(repository)
            }
            GitOperation::ReviewSnapshot { repository } => self
                .git
                .repository()
                .is_some_and(|project| project.common_dir() == repository.common_dir()),
            _ => false,
        }
    }

    /// The path of a quoted file as feedback names it.
    ///
    /// The agent of this session works in the directory of the project, so
    /// a file inside that directory is named from it, as it always was. That
    /// holds for a file of another worktree that lies inside the project,
    /// and for a file of the project when the reviewed worktree encloses
    /// it. A file of the reviewed worktree anywhere else is named by its
    /// whole path, which leads there from every directory. Every other file
    /// is named from the project as before.
    pub(super) fn quoted_path(&self, path: &Path) -> String {
        let reviewed = self
            .reviewed_worktree()
            .is_some_and(|worktree| path.starts_with(worktree.workdir()));
        if reviewed && !path.starts_with(&self.project_root) {
            with_slashes(path)
        } else {
            crate::feedback::relative_path(&self.project_root, path)
        }
    }

    /// Makes the review read the project's own worktree again when the
    /// directory at `path`, which Git is about to be asked to remove, holds
    /// the worktree that it reads. Says whether it did.
    ///
    /// A review that went on reading the worktree would show a failure in
    /// its tree at every refresh. The file of an open diff is no longer
    /// followed when this returns, and its directory no longer watched: on
    /// Windows a handle inside the directory can keep Git from removing it.
    /// A list that is open for the review closes. The review stays with the
    /// project's own worktree if the removal is refused or fails afterwards.
    pub(super) fn stop_reviewing_removed_worktree(&mut self, path: &Path) -> bool {
        let Some(reviewed) = self
            .reviewed_worktree()
            .map(|worktree| worktree.workdir().to_path_buf())
            .filter(|worktree| worktree.starts_with(path))
        else {
            return false;
        };
        self.set_reviewed_worktree(None, ChangesComparison::Uncommitted);
        self.release_review_file();
        // A list that is open for the review offers the comparisons and the
        // snapshots of this worktree, or the worktree itself.
        let offers_it = |action: &ListAction| {
            matches!(
                action,
                ListAction::ReviewComparison(_) | ListAction::ReviewWorktree(_)
            )
        };
        // The actions of a list that has closed stay until the next list
        // brings its own, so they count only with as many rows.
        let rows = self.list.as_ref().map_or(0, |list| list.items.len());
        if rows > 0 && rows == self.list_actions.len() && self.list_actions.iter().any(offers_it) {
            self.list = None;
            self.list_actions.clear();
        }
        if self.reviewing() {
            self.select_active_file_when_read();
            let _ = self.request_git_refresh();
        }
        self.status(format!(
            "the review reads this project's worktree again, because {} is being removed",
            name(&reviewed)
        ));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::with_slashes;
    use std::path::Path;

    #[test]
    fn a_relative_path_is_written_with_slashes() {
        let path = Path::new("src").join("app").join("x.rs");
        assert_eq!(with_slashes(&path), "src/app/x.rs");
        assert_eq!(with_slashes(Path::new("")), "");
    }

    #[cfg(unix)]
    #[test]
    fn a_whole_path_keeps_its_root() {
        assert_eq!(
            with_slashes(Path::new("/work/tree/x.rs")),
            "/work/tree/x.rs"
        );
        assert_eq!(with_slashes(Path::new("/")), "/");
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_path_is_written_in_its_usual_form() {
        for (path, written) in [
            (r"C:\work\tree\x.rs", "C:/work/tree/x.rs"),
            (r"C:\", "C:/"),
            // The long form that the system gives for a resolved path.
            (r"\\?\C:\work\tree\x.rs", "C:/work/tree/x.rs"),
            // The letter of a drive is written in upper case.
            (r"\\?\c:\work", "C:/work"),
            (r"c:\work", "C:/work"),
            // A share, in the usual and in the long form.
            (r"\\server\share\tree\x.rs", "//server/share/tree/x.rs"),
            (
                r"\\?\UNC\server\share\tree\x.rs",
                "//server/share/tree/x.rs",
            ),
            (r"\\server\share", "//server/share/"),
        ] {
            assert_eq!(with_slashes(Path::new(path)), written, "{path}");
        }
    }
}
