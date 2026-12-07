// SPDX-License-Identifier: MPL-2.0

//! What the editor knows of each pane's media viewport.
//!
//! Zoom and selection live in the window, but what a key does depends on them.
//! The editor therefore keeps a copy per pane and path: it predicts the effect
//! of each request as it makes one, so a macro or a program of several steps
//! decides correctly without waiting for the window, and it takes the window's
//! report for everything else, such as a pointer zoom. A report counts only
//! when it includes the latest request made for that pane; an older one would
//! undo a prediction the window has yet to act on.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use super::App;
use crate::media::{ViewAction, ViewReport, ViewRequest, ViewState};

/// Requests kept for a window that has not collected them.
const MAX_REQUESTS: usize = 256;
/// Views kept once their panes show something else. The window keeps as many.
const MAX_HIDDEN_VIEWS: usize = 32;

#[derive(Default)]
pub(super) struct MediaViews {
    /// The last request made, for any pane.
    revision: u64,
    views: HashMap<(usize, PathBuf), MediaView>,
}

#[derive(Clone, Copy, Debug, Default)]
struct MediaView {
    /// The last request made for this view; zero for none.
    revision: u64,
    state: ViewState,
    /// The page `state.selected` describes. Another page has no selection.
    page: usize,
}

impl MediaViews {
    fn state(&self, pane: usize, path: &Path, page: usize) -> ViewState {
        let view = self
            .views
            .get(&(pane, path.to_path_buf()))
            .copied()
            .unwrap_or_default();
        ViewState {
            selected: view.state.selected && view.page == page,
            ..view.state
        }
    }

    /// Records a request's predicted effect and returns its revision.
    fn request(&mut self, pane: usize, path: &Path, page: usize, action: ViewAction) -> u64 {
        self.revision += 1;
        let state = self.state(pane, path, page).after(action);
        self.views.insert(
            (pane, path.to_path_buf()),
            MediaView {
                revision: self.revision,
                state,
                page,
            },
        );
        self.revision
    }

    fn report(&mut self, report: ViewReport) {
        let key = (report.pane, report.path);
        let latest = self.views.get(&key).map_or(0, |view| view.revision);
        if !(latest..=self.revision).contains(&report.revision) {
            return;
        }
        self.views.insert(
            key,
            MediaView {
                revision: latest,
                state: report.state,
                page: report.page,
            },
        );
    }
}

impl App {
    /// Follows an attached frontend's ability to show media. Every attachment
    /// starts from fitted, unselected pages until its window reports otherwise.
    pub fn set_native_media(&mut self, native: bool) {
        self.native_media = native;
        self.media_requests.clear();
        self.media_views.views.clear();
    }

    pub(super) fn media_page(&self) -> usize {
        self.active_buffer()
            .position_of(self.active().selection.primary().head)
            .row
            + 1
    }

    /// The active media page's viewport. Without a window to zoom or select
    /// in, every page is at fit with nothing selected.
    pub(super) fn media_view(&self) -> ViewState {
        match &self.active_buffer().media_path {
            Some(path) if self.native_media => {
                self.media_views
                    .state(self.active_pane, path, self.media_page())
            }
            _ => ViewState::default(),
        }
    }

    /// Asks the window to apply `action` to the active media page.
    pub(super) fn request_media_view(&mut self, action: ViewAction) {
        let Some(path) = self.active_buffer().media_path.clone() else {
            return;
        };
        if !self.native_media || self.media_requests.len() >= MAX_REQUESTS {
            return;
        }
        let (pane, page) = (self.active_pane, self.media_page());
        let revision = self.media_views.request(pane, &path, page, action);
        self.media_requests.push_back(ViewRequest {
            pane,
            path,
            page,
            action,
            revision,
        });
        self.prune_media_views();
    }

    /// Accepts what the window shows in one pane. Nothing drawn depends on it.
    pub fn note_media_view(&mut self, report: ViewReport) {
        let open = self.buffers.iter().enumerate().any(|(id, buffer)| {
            !self.closed_buffers.contains(&id)
                && buffer.media_path.as_deref() == Some(report.path.as_path())
        });
        if !self.native_media
            || !open
            || !self.panes.contains_key(&report.pane)
            || !report.state.reportable()
        {
            return;
        }
        self.media_views.report(report);
        self.prune_media_views();
    }

    fn prune_media_views(&mut self) {
        if self.media_views.views.len() <= MAX_HIDDEN_VIEWS {
            return;
        }
        let (panes, buffers) = (&self.panes, &self.buffers);
        self.media_views.views.retain(|(pane, path), _| {
            panes
                .get(pane)
                .is_some_and(|pane| buffers[pane.buffer].media_path.as_ref() == Some(path))
        });
    }
}
