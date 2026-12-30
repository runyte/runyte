// SPDX-License-Identifier: MPL-2.0

//! Snapshots of the working tree that an agent review compares with.
//!
//! A snapshot is a tree object that Git wrote when the person asked for it.
//! No reference names it. Runyte remembers its ID, for the session and for
//! the worktree that it was taken in, so nothing about a snapshot is written
//! to disk by Runyte and nothing of it is read back after a restart.
//!
//! The snapshots of each worktree are remembered apart, and a review is
//! offered those of the worktree that it reads. Their numbers are counted
//! over all worktrees, so a number names one snapshot of the session.
//!
//! A snapshot that is no longer remembered can still be what the changes
//! tree compares with. It stays so until the person chooses something else
//! or Git has removed its objects.

use super::App;
use crate::git::{ChangesComparison, ComparedSnapshot, GitOperation, WorkingTreeSnapshot};
use chrono::{DateTime, Duration, Local};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
};

/// The most snapshots of one worktree that are remembered. One more forgets
/// the oldest.
pub(super) const MAX_SNAPSHOTS: usize = 5;

/// How long a snapshot is remembered. Git keeps an object that nothing names
/// for two weeks unless it is configured otherwise, which is longer.
pub(super) const MAX_SNAPSHOT_AGE_DAYS: i64 = 7;

/// A snapshot that the person took.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TakenSnapshot {
    /// Counts the snapshots of the repository in this session, from one.
    pub(super) number: usize,
    pub(super) taken: DateTime<Local>,
    /// The tree object that holds the files.
    pub(super) tree: String,
    /// The commit that `HEAD` named then. `None` before the first commit.
    pub(super) head: Option<String>,
    /// How many untracked files the snapshot doesn't hold.
    pub(super) omitted: usize,
}

impl TakenSnapshot {
    /// The snapshot as a comparison names it.
    pub(super) fn compared(&self) -> ComparedSnapshot {
        ComparedSnapshot {
            number: self.number,
            time: self.taken.format("%H:%M").to_string(),
            tree: self.tree.clone(),
        }
    }

    /// When it was taken and what it holds, for its row in the list of
    /// comparisons.
    pub(super) fn detail(&self) -> String {
        let mut detail = format!(
            "the working tree as it was at {}, with the working tree now",
            self.taken.format("%Y-%m-%d %H:%M")
        );
        if let Some(head) = &self.head {
            let short = head.get(..7).unwrap_or(head);
            detail.push_str(&format!(" · HEAD was {short}"));
        }
        if self.omitted > 0 {
            detail.push_str(&format!(" · {} left out", files(self.omitted)));
        }
        detail
    }
}

fn files(count: usize) -> String {
    match count {
        1 => "1 file".to_owned(),
        count => format!("{count} files"),
    }
}

/// The snapshots of one repository that the session remembers, for each of
/// its worktrees.
#[derive(Default)]
pub(super) struct ReviewSnapshots {
    /// The snapshots of a worktree by its directory, oldest first.
    taken: HashMap<PathBuf, VecDeque<TakenSnapshot>>,
    /// The number of the newest snapshot that was taken in any worktree.
    last: usize,
    /// The time that a test gives in place of the clock.
    #[cfg(test)]
    clock: Option<DateTime<Local>>,
}

impl ReviewSnapshots {
    fn now(&self) -> DateTime<Local> {
        #[cfg(test)]
        if let Some(now) = self.clock {
            return now;
        }
        Local::now()
    }

    #[cfg(test)]
    pub(super) fn set_clock(&mut self, now: DateTime<Local>) {
        self.clock = Some(now);
    }

    /// The snapshots of a worktree that are remembered, oldest first.
    #[cfg(test)]
    pub(super) fn taken(&self, worktree: &Path) -> impl Iterator<Item = &TakenSnapshot> {
        self.taken.get(worktree).into_iter().flatten()
    }

    /// Forgets every snapshot. Those of one repository mean nothing in
    /// another, and the next one is the first again.
    pub(super) fn forget_all(&mut self) {
        self.taken.clear();
        self.last = 0;
    }

    /// Forgets the snapshots that are older than a week.
    fn forget_old(&mut self) {
        let oldest = self.now() - Duration::days(MAX_SNAPSHOT_AGE_DAYS);
        self.keep(|snapshot| snapshot.taken >= oldest);
    }

    /// Forgets the snapshot with this tree, which Git no longer has.
    fn forget_tree(&mut self, tree: &str) {
        self.keep(|snapshot| snapshot.tree != tree);
    }

    fn keep(&mut self, keep: impl Fn(&TakenSnapshot) -> bool) {
        for taken in self.taken.values_mut() {
            taken.retain(&keep);
        }
        self.taken.retain(|_, taken| !taken.is_empty());
    }

    /// Remembers a snapshot that Git wrote of a worktree, and forgets the
    /// oldest ones of that worktree over the limit.
    fn remember(&mut self, worktree: &Path, snapshot: WorkingTreeSnapshot) -> TakenSnapshot {
        self.forget_old();
        self.last += 1;
        let snapshot = TakenSnapshot {
            number: self.last,
            taken: self.now(),
            tree: snapshot.tree,
            head: snapshot.head,
            omitted: snapshot.omitted.total(),
        };
        let taken = self.taken.entry(worktree.to_path_buf()).or_default();
        taken.push_back(snapshot.clone());
        while taken.len() > MAX_SNAPSHOTS {
            taken.pop_front();
        }
        snapshot
    }

    /// The snapshots of a worktree that are not older than a week, newest
    /// first.
    fn offered(&mut self, worktree: &Path) -> Vec<TakenSnapshot> {
        self.forget_old();
        let taken = self.taken.get(worktree).into_iter().flatten();
        taken.rev().cloned().collect()
    }
}

impl App {
    /// Asks Git to write the working tree of the reviewed worktree as it is
    /// now, to compare later work with. Only this action does so: Runyte
    /// takes no snapshot by itself.
    pub(super) fn take_review_snapshot(&mut self) {
        if !self.reviewing() {
            self.action_failed("open the agent review first");
            return;
        }
        let Some(repository) = self.reviewed_repository().cloned() else {
            self.action_failed("this project has no Git repository");
            return;
        };
        if self.ports.git_service.is_some() {
            if self
                .request_git(GitOperation::ReviewSnapshot { repository })
                .is_some()
            {
                self.status("taking a snapshot of the working tree…");
            }
        } else if let Some(git) = self.ports.git.as_deref() {
            // Synchronous providers are injected by the test facade only.
            match git.snapshot_working_tree(&repository) {
                Ok(snapshot) => self.receive_review_snapshot(repository.workdir(), snapshot),
                Err(error) => self.action_failed(error.to_string()),
            }
        } else {
            self.action_failed("Git is unavailable");
        }
    }

    /// Remembers a snapshot that Git wrote of a worktree and says which one
    /// it is. What the changes tree compares stays as it is.
    ///
    /// The person may review another worktree by the time Git has written
    /// it. The snapshot is then remembered for its own worktree, and the
    /// notice names that one.
    pub(super) fn receive_review_snapshot(
        &mut self,
        worktree: &Path,
        snapshot: WorkingTreeSnapshot,
    ) {
        self.forget_changes_of_another_repository();
        let reasons = snapshot.omitted.reasons();
        let taken = self.review.changes.snapshots.remember(worktree, snapshot);
        let compared = taken.compared();
        let mut notice = format!("took {} ({})", compared.name(), compared.time);
        let reviewed = self
            .reviewed_repository()
            .map(|repository| repository.workdir());
        if reviewed != Some(worktree) {
            notice.push_str(&format!(" of {}", super::review_worktree::name(worktree)));
        }
        if taken.omitted > 0 {
            notice.push_str(&format!(
                "; {} left out and shown as new afterwards: {reasons}",
                files(taken.omitted)
            ));
        }
        self.status(notice);
    }

    /// The snapshots of the reviewed worktree to offer as a comparison,
    /// newest first.
    pub(super) fn offered_review_snapshots(&mut self) -> Vec<TakenSnapshot> {
        self.forget_changes_of_another_repository();
        let Some(worktree) = self
            .reviewed_repository()
            .map(|repository| repository.workdir())
        else {
            return Vec::new();
        };
        let worktree = worktree.to_path_buf();
        self.review.changes.snapshots.offered(&worktree)
    }

    /// Forgets a snapshot whose objects Git has removed.
    pub(super) fn forget_gone_review_snapshot(&mut self, comparison: &ChangesComparison) {
        if let ChangesComparison::SinceSnapshot(snapshot) = comparison {
            self.review.changes.snapshots.forget_tree(&snapshot.tree);
        }
    }
}
