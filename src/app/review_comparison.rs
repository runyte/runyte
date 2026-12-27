// SPDX-License-Identifier: MPL-2.0

//! Choosing what the changes tree of an agent review compares.
//!
//! The choice is a [`ChangesComparison`]. It holds what the person chose and
//! none of the commits that it means: the Git service looks those up for each
//! read, so a branch that moves is followed. A new choice takes the place of
//! the current one when its changes have been read. If they can't be read,
//! the reason is reported and the current comparison stays.
//!
//! The branches and commits of the lists come from Git, off the interface
//! thread, and a list opens when its answer arrives. The snapshots of the
//! working tree come from the session, which remembers the ones that the
//! person took.
//!
//! All of it is about the worktree that the review reads. The branches and
//! commits are listed in that worktree, and a comparison is of its files.

use super::{App, ListAction, ListPicker, PickerItem};
use crate::git::{
    ChangeSet, ChangesComparison, CommitSearchResult, ComparedBranch, ComparisonChoices, GitError,
    GitOperation, GitRequestId,
};

/// The most characters of a name that a title shows. A branch can have a
/// much longer name than a sidebar has columns, and so can a directory.
const LABEL_CHARACTERS: usize = 60;

/// What a row of the lists of comparisons stands for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum ReviewChoice {
    Compare(ChangesComparison),
    /// Goes on to the list of branches.
    Branches,
    /// Goes on to the list of commits.
    Commits,
    /// Goes on to the list of worktrees, to review another one.
    Worktrees,
}

/// What a review compares, and the choice of something else.
#[derive(Default)]
pub(super) struct ChosenComparison {
    /// What the changes tree shows. It is kept until the session ends, until
    /// the review reads another worktree, or until the project has another
    /// repository.
    current: ChangesComparison,
    /// A choice whose changes haven't been read yet.
    wanted: Option<ChangesComparison>,
    /// The branches that the list of comparisons was opened with, for the
    /// list of branches that can follow it.
    branches: Vec<ComparedBranch>,
    /// The request for the commits to choose one from.
    commits: Option<GitRequestId>,
}

impl ChosenComparison {
    /// The comparison that a review of another worktree starts with. Its
    /// changes haven't been read, and nothing was chosen in its place.
    pub(super) fn starting_with(current: ChangesComparison) -> Self {
        Self {
            current,
            ..Self::default()
        }
    }

    pub(super) fn current(&self) -> &ChangesComparison {
        &self.current
    }

    /// What the next read of the changes is for.
    pub(super) fn to_read(&self) -> &ChangesComparison {
        self.wanted.as_ref().unwrap_or(&self.current)
    }

    /// The name of the current comparison for a title.
    pub(super) fn label(&self) -> String {
        label(&self.current)
    }
}

/// The name of a comparison, cut where it is longer than a title has room.
pub(super) fn label(comparison: &ChangesComparison) -> String {
    shortened(comparison.label())
}

/// A name for a title, cut where it is longer than a title has room.
pub(super) fn shortened(name: String) -> String {
    if name.chars().count() <= LABEL_CHARACTERS {
        return name;
    }
    let mut short = name.chars().take(LABEL_CHARACTERS - 1).collect::<String>();
    short.push('…');
    short
}

/// The two sides of a comparison in a few words.
fn sides(comparison: &ChangesComparison) -> String {
    match comparison {
        ChangesComparison::Uncommitted => "HEAD with the working tree".to_owned(),
        ChangesComparison::Staged => "HEAD with the index".to_owned(),
        ChangesComparison::SinceBranch(_) => {
            "the commit where the current branch left it, with the working tree".to_owned()
        }
        ChangesComparison::Commit(_) => "the commit with its parent".to_owned(),
        ChangesComparison::SinceSnapshot(snapshot) => {
            format!("{} with the working tree", snapshot.name())
        }
    }
}

impl App {
    /// Asks Git for the branches to compare with. The list of comparisons
    /// opens when they are known.
    pub(super) fn choose_review_comparison(&mut self) {
        if !self.reviewing() {
            self.action_failed("open the agent review first");
            return;
        }
        let Some(repository) = self.reviewed_repository().cloned() else {
            self.action_failed("this project has no Git repository");
            return;
        };
        if self.ports.git_service.is_some() {
            let _ = self.request_git_page(GitOperation::ReviewChoices { repository });
        } else if let Some(git) = self.ports.git.as_deref() {
            // Synchronous providers are injected by the test facade only.
            match git.comparison_choices(&repository) {
                Ok(choices) => self.open_review_comparison_list(choices),
                Err(error) => self.action_failed(error.to_string()),
            }
        } else {
            self.action_failed("Git is unavailable");
        }
    }

    /// Lists what the changes tree can compare. The branch that Git knows as
    /// the default one of the origin is offered by name. Any other branch
    /// and a commit are chosen from a list of their own.
    pub(super) fn open_review_comparison_list(&mut self, choices: ComparisonChoices) {
        if !self.reviewing() {
            return;
        }
        let current = self.review.changes.compared.current.clone();
        let mut rows = vec![
            (
                "Uncommitted".to_owned(),
                sides(&ChangesComparison::Uncommitted),
                ReviewChoice::Compare(ChangesComparison::Uncommitted),
            ),
            (
                "Staged".to_owned(),
                sides(&ChangesComparison::Staged),
                ReviewChoice::Compare(ChangesComparison::Staged),
            ),
        ];
        let suggested = choices.default_branch.is_some();
        if let Some(branch) = &choices.default_branch {
            let comparison = ChangesComparison::SinceBranch(branch.reference.clone());
            rows.push((
                format!("Since {}", branch.name),
                sides(&comparison),
                ReviewChoice::Compare(comparison),
            ));
        }
        rows.push((
            if suggested {
                "Since another branch…".to_owned()
            } else {
                "Since a branch…".to_owned()
            },
            "choose the branch".to_owned(),
            ReviewChoice::Branches,
        ));
        rows.push((
            "One commit…".to_owned(),
            "choose the commit, which is compared with its parent".to_owned(),
            ReviewChoice::Commits,
        ));
        // One row for each snapshot that the session remembers, newest first.
        for snapshot in self.offered_review_snapshots() {
            let compared = snapshot.compared();
            rows.push((
                format!("Since {} ({})", compared.name(), compared.time),
                snapshot.detail(),
                ReviewChoice::Compare(ChangesComparison::SinceSnapshot(compared)),
            ));
        }
        // The comparisons above are of one worktree. This row leads to the
        // others, each of which starts with a comparison of its own.
        rows.push((
            "Another worktree…".to_owned(),
            match self.reviewed_worktree_name() {
                Some(worktree) => format!("choose the worktree to review · now: {worktree}"),
                None => "choose the worktree to review".to_owned(),
            },
            ReviewChoice::Worktrees,
        ));
        let (items, actions) = rows
            .into_iter()
            .enumerate()
            .map(|(index, (name, detail, choice))| {
                let mut item = PickerItem::new(name, detail, index);
                if choice == ReviewChoice::Compare(current.clone()) {
                    item = item.with_trailing_detail("current");
                }
                (item, ListAction::ReviewComparison(choice))
            })
            .unzip::<_, _, Vec<_>, Vec<_>>();
        self.review.changes.compared.branches = choices.branches;
        self.list = Some(
            ListPicker::new(format!("Compare · now: {}", label(&current)), items)
                .with_primary_action("compare"),
        );
        self.list_actions = actions;
    }

    /// Does what a row of a list of comparisons stands for.
    pub(super) fn accept_review_choice(&mut self, choice: ReviewChoice) {
        match choice {
            ReviewChoice::Compare(comparison) => self.compare_in_review(comparison),
            ReviewChoice::Branches => self.open_review_branch_list(),
            ReviewChoice::Commits => self.request_review_commits(),
            ReviewChoice::Worktrees => self.choose_review_worktree(),
        }
    }

    /// Lists the branches that the list of comparisons was opened with.
    fn open_review_branch_list(&mut self) {
        let branches = std::mem::take(&mut self.review.changes.compared.branches);
        if branches.is_empty() {
            self.action_failed("this repository has no branch to compare with");
            return;
        }
        let (items, actions) = branches
            .into_iter()
            .enumerate()
            .map(|(index, branch)| {
                let item = PickerItem::new(branch.name, "", index);
                let comparison = ChangesComparison::SinceBranch(branch.reference);
                let choice = ReviewChoice::Compare(comparison);
                (item, ListAction::ReviewComparison(choice))
            })
            .unzip::<_, _, Vec<_>, Vec<_>>();
        self.list =
            Some(ListPicker::fuzzy("Changes since a branch", items).with_primary_action("compare"));
        self.list_actions = actions;
    }

    /// Asks Git for the newest commits, to choose one from.
    fn request_review_commits(&mut self) {
        let Some(repository) = self.reviewed_repository().cloned() else {
            self.action_failed("this project has no Git repository");
            return;
        };
        if self.ports.git_service.is_some() {
            let request = self.request_git_page(GitOperation::SearchCommits { repository });
            self.review.changes.compared.commits = request;
        } else if let Some(git) = self.ports.git.as_deref() {
            match git.search_commits(&repository) {
                Ok(commits) => self.open_review_commit_list(commits),
                Err(error) => self.action_failed(error.to_string()),
            }
        } else {
            self.action_failed("Git is unavailable");
        }
    }

    /// Whether the commits of a finished request were asked for to choose a
    /// comparison from, and not for the list that opens a commit.
    pub(super) fn review_awaits_commits(&mut self, request: Option<GitRequestId>) -> bool {
        let commits = &mut self.review.changes.compared.commits;
        request.is_some()
            && commits
                .take_if(|awaited| Some(*awaited) == request)
                .is_some()
    }

    /// Lists commits of the current branch, newest first. Each stands for
    /// the comparison of that commit with its parent.
    pub(super) fn open_review_commit_list(&mut self, result: CommitSearchResult) {
        if !self.reviewing() {
            return;
        }
        if result.commits.is_empty() {
            self.action_failed("there is no commit yet");
            return;
        }
        let title = if result.limited {
            format!(
                "Changes of one commit · newest {} (limit reached)",
                result.commits.len()
            )
        } else {
            "Changes of one commit".to_owned()
        };
        let (items, actions) = result
            .commits
            .into_iter()
            .enumerate()
            .map(|(index, commit)| {
                let search = commit.haystack();
                let preview = format!(
                    "{} · {}\n\n{}",
                    commit.summary.author, commit.summary.author_date, commit.message
                );
                let name = format!("{} {}", commit.summary.abbreviated, commit.summary.subject);
                let item = PickerItem::searchable(name, "", search, index).with_preview(preview);
                let comparison = ChangesComparison::Commit(commit.summary.oid);
                let choice = ReviewChoice::Compare(comparison);
                (item, ListAction::ReviewComparison(choice))
            })
            .unzip::<_, _, Vec<_>, Vec<_>>();
        self.list = Some(
            ListPicker::fuzzy(title, items)
                .with_preview("Commit")
                .with_primary_action("compare"),
        );
        self.list_actions = actions;
    }

    /// Makes the changes tree compare something else, once its changes have
    /// been read. Choosing what it compares already reads the changes again.
    pub(super) fn compare_in_review(&mut self, comparison: ChangesComparison) {
        if !self.reviewing() {
            self.action_failed("open the agent review first");
            return;
        }
        self.status(format!("reading changes: {}", label(&comparison)));
        let compared = &mut self.review.changes.compared;
        compared.wanted = (compared.current != comparison).then_some(comparison);
        // Without the Git service, in tests, the changes are given directly.
        self.read_review_changes();
    }

    /// Takes the changes that Git read of the reviewed worktree for
    /// `comparison`, or why they couldn't be read. A refresh reads those of
    /// the project's own worktree, and a read of its own those of another.
    ///
    /// The changes of a new choice make it the current comparison. Without
    /// them the choice is dropped, with the reason, and what the tree shows
    /// stays. Changes of a comparison that is neither are too late.
    ///
    /// A snapshot whose objects Git has removed is forgotten. If the tree
    /// compares with it, the comparison goes back to the uncommitted changes
    /// and they are read.
    pub(super) fn receive_changes(
        &mut self,
        comparison: &ChangesComparison,
        changes: Result<ChangeSet, GitError>,
    ) {
        self.forget_changes_of_another_repository();
        let compared = &mut self.review.changes.compared;
        // Git refuses a snapshot only when its objects are gone.
        let gone = matches!(
            (comparison, &changes),
            (
                ChangesComparison::SinceSnapshot(_),
                Err(GitError::Refused { .. })
            )
        );
        if gone && (compared.wanted.as_ref() == Some(comparison) || compared.current == *comparison)
        {
            self.forget_gone_review_snapshot(comparison);
        }
        let compared = &mut self.review.changes.compared;
        if compared.wanted.as_ref() == Some(comparison) {
            compared.wanted = None;
            match changes {
                Ok(changes) => {
                    compared.current = comparison.clone();
                    self.status(format!("comparing {}", sides(comparison)));
                    // The open diff puts its texts away first, so the hunks
                    // of its file are listed from the new ones as well.
                    self.review_comparison_changed();
                    self.apply_change_set(Ok(changes));
                }
                Err(error) => {
                    let current = compared.label();
                    self.action_failed(format!(
                        "{}: {error}. The comparison stays: {current}",
                        label(comparison)
                    ));
                }
            }
        } else if compared.current == *comparison {
            match changes {
                Err(error) if gone => {
                    // Nothing can be compared with it any more, so the tree
                    // shows the uncommitted changes again.
                    compared.current = ChangesComparison::Uncommitted;
                    self.action_failed(format!("{error}. The comparison is: uncommitted"));
                    self.review_comparison_changed();
                    self.review.changes.tree.clear();
                    self.read_review_changes();
                }
                changes => self.apply_change_set(changes),
            }
        }
    }

    /// Goes back to the default comparison. Branches and commits of one
    /// repository mean nothing in another.
    pub(super) fn forget_review_comparison(&mut self) {
        self.review.changes.compared = ChosenComparison::default();
    }
}
