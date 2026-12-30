// SPDX-License-Identifier: MPL-2.0

//! Snapshots of the working tree that an agent review compares with.
//!
//! A snapshot is a tree object that Git wrote when the person asked for it.
//! No reference names it. Runyte remembers its ID, for the session and for
//! one repository, so nothing about a snapshot is written to disk by Runyte
//! and nothing of it is read back after a restart.
//!
//! A snapshot that is no longer remembered can still be what the changes
//! tree compares with. It stays so until the person chooses something else
//! or Git has removed its objects.

use super::App;
use crate::git::{ChangesComparison, ComparedSnapshot, GitOperation, WorkingTreeSnapshot};
use chrono::{DateTime, Duration, Local};
use std::collections::VecDeque;

/// The most snapshots that are remembered. One more forgets the oldest.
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

/// The snapshots of one repository that the session remembers.
#[derive(Default)]
pub(super) struct ReviewSnapshots {
    /// Oldest first.
    taken: VecDeque<TakenSnapshot>,
    /// The number of the newest snapshot that was taken.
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

    /// The snapshots that are remembered, oldest first.
    #[cfg(test)]
    pub(super) fn taken(&self) -> impl Iterator<Item = &TakenSnapshot> {
        self.taken.iter()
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
        self.taken.retain(|snapshot| snapshot.taken >= oldest);
    }

    /// Forgets the snapshot with this tree, which Git no longer has.
    fn forget_tree(&mut self, tree: &str) {
        self.taken.retain(|snapshot| snapshot.tree != tree);
    }

    /// Remembers a snapshot that Git wrote, and forgets the oldest ones over
    /// the limit.
    fn remember(&mut self, snapshot: WorkingTreeSnapshot) -> &TakenSnapshot {
        self.forget_old();
        self.last += 1;
        self.taken.push_back(TakenSnapshot {
            number: self.last,
            taken: self.now(),
            tree: snapshot.tree,
            head: snapshot.head,
            omitted: snapshot.omitted.total(),
        });
        while self.taken.len() > MAX_SNAPSHOTS {
            self.taken.pop_front();
        }
        self.taken.back().expect("a snapshot was just remembered")
    }
}

impl App {
    /// Asks Git to write the working tree as it is now, to compare later
    /// work with. Only this action does so: Runyte takes no snapshot by
    /// itself.
    pub(super) fn take_review_snapshot(&mut self) {
        if !self.reviewing() {
            self.action_failed("open the agent review first");
            return;
        }
        let Some(repository) = self.git.repository().cloned() else {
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
                Ok(snapshot) => self.receive_review_snapshot(snapshot),
                Err(error) => self.action_failed(error.to_string()),
            }
        } else {
            self.action_failed("Git is unavailable");
        }
    }

    /// Remembers a snapshot that Git wrote and says which one it is. What
    /// the changes tree compares stays as it is.
    pub(super) fn receive_review_snapshot(&mut self, snapshot: WorkingTreeSnapshot) {
        self.forget_changes_of_another_repository();
        let reasons = snapshot.omitted.reasons();
        let taken = self.review.changes.snapshots.remember(snapshot);
        let compared = taken.compared();
        let mut notice = format!("took {} ({})", compared.name(), compared.time);
        if taken.omitted > 0 {
            notice.push_str(&format!(
                "; {} left out and shown as new afterwards: {reasons}",
                files(taken.omitted)
            ));
        }
        self.status(notice);
    }

    /// The snapshots to offer as a comparison, newest first.
    pub(super) fn offered_review_snapshots(&mut self) -> Vec<TakenSnapshot> {
        self.forget_changes_of_another_repository();
        let snapshots = &mut self.review.changes.snapshots;
        snapshots.forget_old();
        snapshots.taken.iter().rev().cloned().collect()
    }

    /// Forgets a snapshot whose objects Git has removed.
    pub(super) fn forget_gone_review_snapshot(&mut self, comparison: &ChangesComparison) {
        if let ChangesComparison::SinceSnapshot(snapshot) = comparison {
            self.review.changes.snapshots.forget_tree(&snapshot.tree);
        }
    }
}
