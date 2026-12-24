// SPDX-License-Identifier: MPL-2.0

//! The window's half of the media view boundary: the editor's requests on
//! their way in, and reports of what they and the pointer did on their way
//! out. The editor decides what a key does from the last report it accepted,
//! so every report names the last request it includes.

use super::FrameData;
use runyte::media::{ViewReport, ViewRequest};
use std::{collections::VecDeque, path::Path};

const MAX_QUEUED: usize = 256;

pub(super) struct Pending {
    pub attachment: u64,
    pub frame: runyte::workspace::FrameId,
    pub request: ViewRequest,
}

#[derive(Default)]
pub(super) struct Requests {
    pub(super) pending: VecDeque<Pending>,
    /// The last request received in this attachment, queued or not.
    received: u64,
}

impl Requests {
    pub fn push(&mut self, pending: Pending) {
        self.received = pending.request.revision;
        if self.pending.len() < MAX_QUEUED {
            self.pending.push_back(pending);
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Semantic replies can overtake coalesced visuals. Keep each action until
    /// its target frame (or a newer complete replacement) is available to GPUI.
    pub fn ready(&mut self, frame: Option<&FrameData>, attachment: u64) -> Vec<ViewRequest> {
        let mut ready = Vec::new();
        for _ in 0..self.pending.len() {
            let request = self.pending.pop_front().unwrap();
            if request.attachment != attachment {
                continue;
            }
            if frame.is_some_and(|frame| {
                frame.attachment == attachment && frame.id.is_some_and(|id| id >= request.frame)
            }) {
                ready.push(request.request);
            } else {
                self.pending.push_back(request);
            }
        }
        ready
    }

    /// Returns requests waiting for a page to load, ahead of any newer ones.
    pub fn defer(&mut self, waiting: Vec<Pending>) {
        for pending in waiting.into_iter().rev() {
            if self.pending.len() < MAX_QUEUED {
                self.pending.push_front(pending);
            }
        }
    }

    /// The last request already applied to this view. Requests for one view
    /// are applied in order, so nothing at or below it is still queued.
    pub fn applied(&self, pane: usize, path: &Path) -> u64 {
        self.pending
            .iter()
            .map(|pending| &pending.request)
            .filter(|request| request.pane == pane && request.path == path)
            .map(|request| request.revision.saturating_sub(1))
            .min()
            .unwrap_or(self.received)
    }
}

/// What the editor was last told about the media panes on screen. A pane that
/// leaves the screen is forgotten, so it is reported afresh on its return.
#[derive(Default)]
pub(super) struct Reported {
    attachment: u64,
    views: Vec<ViewReport>,
}

impl Reported {
    pub fn is_empty(&self) -> bool {
        self.views.is_empty()
    }

    /// The views that differ from what this attachment was told.
    pub fn update(&mut self, attachment: u64, views: Vec<ViewReport>) -> Vec<ViewReport> {
        if self.attachment != attachment {
            self.views.clear();
            self.attachment = attachment;
        }
        let previous = std::mem::replace(&mut self.views, views);
        self.views
            .iter()
            .filter(|view| !previous.contains(view))
            .cloned()
            .collect()
    }
}

/// Queues a report for the editor, replacing one it has not collected.
pub(super) fn queue_report(
    queue: &mut Vec<(u64, ViewReport)>,
    attachment: u64,
    report: ViewReport,
) {
    queue.retain(|(_, old)| old.pane != report.pane || old.path != report.path);
    if queue.len() < MAX_QUEUED {
        queue.push((attachment, report));
    }
}

#[cfg(test)]
#[path = "tests/media_views.rs"]
mod tests;
