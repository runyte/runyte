// SPDX-License-Identifier: MPL-2.0

//! Pane preparation, semantic overlay snapshots, and presentation-facing state.

// Application-module dependencies:
#[cfg(any(unix, windows))]
use super::WorkspaceRow;
use super::{
    App, BindingScope, Buffer, BufferKind, CompletionSource, ConfirmationOverlay, ContentAlignment,
    ContentLayout, DiffProjection, DiffSession, FinderMatchSource, FinderMode, FinderTarget,
    FrameGeometry, GeneratedViewIdentity, HelpTopic, ListPurpose, MaximizedView, Mode,
    PICKER_LIST_INTERVAL, PICKER_PROGRESS_INTERVAL, Pane, Path, PickerProgress, Position,
    PreparedPane, PreparedRow, PreparedView, PromptKind, Rect, ResourceKind, Selection,
    SettingType, Side, StashMutation, adjust_horizontal_scroll, adjust_scroll,
    adjust_scroll_wrapped, diff_projection, fold_hiding_row, is_path_separator,
    move_projected_start_backward, project_aligned_rows, project_visible_rows,
    selection_for_launch_position,
};
use crate::keymap::{ActionContext, ContextAction};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How long a paced value published at `published` has left to hold.
fn paced_delay(published: Option<Instant>, interval: Duration, now: Instant) -> Duration {
    published.map_or(Duration::ZERO, |published| {
        interval.saturating_sub(now.saturating_duration_since(published))
    })
}

impl App {
    /// Apply finished comparisons only to the exact revisions and base they
    /// captured. A result for a closed or superseded view is discarded.
    pub fn poll_diff_work(&mut self) -> bool {
        let mut changed = false;
        while let Some(result) = self.diff_worker.try_recv() {
            match result {
                super::diff_work::Result::Git {
                    path,
                    base_id,
                    revision,
                    rows,
                } => {
                    if self.buffers.iter().enumerate().any(|(id, buffer)| {
                        !self.closed_buffers.contains(&id)
                            && buffer.path.as_deref() == Some(path.as_path())
                            && buffer.revision() == revision
                    }) {
                        changed |= self.git.apply_rows(&path, base_id, revision, rows);
                    } else {
                        self.git.cancel_rows(&path, base_id, revision);
                    }
                }
                super::diff_work::Result::Pair {
                    id,
                    revisions,
                    alignment,
                } => {
                    if let Some(session) = self.diffs.iter_mut().find(|session| session.id() == id)
                    {
                        let left = session.side(Side::Left);
                        let right = session.side(Side::Right);
                        if self
                            .panes
                            .get(&left.pane)
                            .is_some_and(|pane| pane.buffer == left.buffer)
                            && self
                                .panes
                                .get(&right.pane)
                                .is_some_and(|pane| pane.buffer == right.buffer)
                            && self.buffers[left.buffer].revision() == revisions.0
                            && self.buffers[right.buffer].revision() == revisions.1
                            && !self.closed_buffers.contains(&left.buffer)
                            && !self.closed_buffers.contains(&right.buffer)
                        {
                            changed |= session.apply_alignment(revisions, alignment);
                        }
                    }
                }
            }
        }
        changed
    }

    pub fn diff_work_pending(&self) -> bool {
        self.git.pending() || self.diffs.iter().any(DiffSession::pending)
    }

    /// Resolve the selected identity at frame time so output cannot stale the
    /// preview or force the list to re-rank. Content matches keep their snippet.
    pub(crate) fn list_terminal_preview(&self) -> Option<crate::terminal::TerminalView> {
        if !self.list.as_ref()?.show_preview {
            return None;
        }
        let id = match self.selected_list_action()? {
            super::ListAction::Destination(super::OpenDestination::Terminal(id)) => id,
            _ => return None,
        };
        self.terminals.get(id).map(|session| session.preview_view())
    }

    pub(crate) fn finder_terminal_preview(&self) -> Option<crate::terminal::TerminalView> {
        if !self.picker.as_ref()?.show_preview {
            return None;
        }
        let finder = self.finder.as_ref()?;
        if finder.mode != FinderMode::Names {
            return None;
        }
        let FinderTarget::Resource(crate::finder::ResourceTarget::Terminal(id)) =
            finder.selected_target(self.picker.as_ref()?)?
        else {
            return None;
        };
        self.terminals.get(id).map(|session| session.preview_view())
    }

    pub fn active(&self) -> &Pane {
        &self.panes[&self.active_pane]
    }

    /// View coordinate of the active pane's primary caret.
    pub fn cursor_position(&self) -> Position {
        self.active().cursor(self.active_buffer())
    }

    pub(super) fn take_pending_launch_selection(&mut self, buffer: usize) -> Option<Selection> {
        let document = &self.buffers[buffer];
        if document.media_path.as_ref().is_some_and(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        }) && document.text().len_lines() == 1
            && document.text().line_string(0) == "Page 1"
        {
            // The initial PDF projection has no page count yet. Clamping here
            // would discard any requested page beyond the placeholder.
            return None;
        }
        let position = self.launch_positions.remove(&buffer)?;
        Some(selection_for_launch_position(
            &self.buffers[buffer],
            position,
        ))
    }

    pub(super) fn apply_pending_launch_position(&mut self, buffer: usize) {
        if let Some(selection) = self.take_pending_launch_selection(buffer) {
            self.active_mut().replace_selection(selection);
        }
    }

    /// The live diff a pane is one side of, if it is.
    pub fn diff_session(&self, pane_id: usize) -> Option<&DiffSession> {
        self.diffs.iter().find(|session| session.has_pane(pane_id))
    }

    /// How a pane projects its rows when it is one side of a live diff.
    ///
    /// Every consumer of the row projection goes through this, so what is
    /// drawn, what a click resolves to, where a jump label sits, and where
    /// `H`/`M`/`L` land are all the same rows.
    pub(super) fn diff_projection(&self, pane_id: usize) -> Option<DiffProjection<'_>> {
        diff_projection(&self.diffs, pane_id)
    }

    /// Effective wrapping for this pane, including the rendered Markdown override.
    ///
    /// Alignment is line-based, so a wrapped line takes a different number of
    /// screen rows on each side and the two views drift apart while still
    /// being correctly aligned. A diff pane therefore does not wrap.
    pub(super) fn pane_soft_wrap(&self, pane_id: usize) -> bool {
        let buffer = self
            .panes
            .get(&pane_id)
            .and_then(|pane| self.buffers.get(pane.buffer));
        // A document whose lines are long enough to make wrapping the frame's
        // dominant cost is shown unwrapped instead. Wrapping is measured per
        // logical line, so one minified line is one pass over the whole file
        // for every frame it is on screen.
        let viable = buffer.is_none_or(Buffer::soft_wrap_viable);
        let markdown_override = self.config.editor.always_wrap_rendered_markdown
            && buffer.is_some_and(|buffer| buffer.markdown_render_source().is_some());
        (self.config.editor.soft_wrap || markdown_override)
            && self.diff_session(pane_id).is_none()
            // Media projections use one logical row per page; wrapping would
            // turn next-page motions into movement within the same page.
            && buffer.is_none_or(|buffer| buffer.media_path.is_none())
            && viable
    }

    /// Requests current alignment for each live diff and settles where both
    /// sides start. Large comparisons may keep provisional row geometry until
    /// their exact alignment arrives from the worker.
    ///
    /// Run before any pane is projected, because a pane's rows depend on the
    /// alignment and on the aligned start its session agreed on.
    fn prepare_diffs(&mut self) {
        // A session whose panes or buffers have gone is over. Closing a pane
        // or a buffer is not a diff operation, so this is where that shows up
        // rather than in every command that can close one.
        self.diffs.retain(|session| {
            [Side::Left, Side::Right].into_iter().all(|side| {
                let side = session.side(side);
                self.panes
                    .get(&side.pane)
                    .is_some_and(|pane| pane.buffer == side.buffer)
            })
        });

        for index in 0..self.diffs.len() {
            let left = self.diffs[index].side(Side::Left);
            let right = self.diffs[index].side(Side::Right);
            let revisions = (
                self.buffers[left.buffer].revision(),
                self.buffers[right.buffer].revision(),
            );
            if self.diffs[index].needs_update(revisions) {
                if self.buffers[left.buffer]
                    .len_bytes()
                    .max(self.buffers[right.buffer].len_bytes())
                    > super::diff_work::ASYNC_DIFF_THRESHOLD
                {
                    let lines = (
                        DiffSession::visible_lines(self.buffers[left.buffer].text()),
                        DiffSession::visible_lines(self.buffers[right.buffer].text()),
                    );
                    if self.diffs[index].request_update(revisions, lines) {
                        self.diff_worker.submit(super::diff_work::Request::Pair {
                            id: self.diffs[index].id(),
                            revisions,
                            left: self.buffers[left.buffer].text().clone(),
                            right: self.buffers[right.buffer].text().clone(),
                        });
                    }
                    continue;
                }
                let left = self.buffers[left.buffer].to_string();
                let right = self.buffers[right.buffer].to_string();
                self.diffs[index].update(revisions, &left, &right);
            }
        }
    }

    /// Puts both sides of every comparison on the same aligned row.
    ///
    /// This runs after the panes have been projected rather than before,
    /// because the leader's scroll is not settled until its own caret has been
    /// accounted for. Both sides are then re-projected from the position they
    /// agreed on, so neither side is ever a frame behind the other.
    fn settle_diff_scroll(&mut self, prepared: &mut [PreparedPane]) {
        for index in 0..self.diffs.len() {
            // The active pane leads and the other follows. When neither is
            // active the leader is the left side, so a session that nobody is
            // looking at still has one definite position.
            let leader = self.diffs[index]
                .side_of_pane(self.active_pane)
                .unwrap_or(Side::Left);
            let leader_pane = self.diffs[index].side(leader).pane;
            let Some(scroll_row) = prepared
                .iter()
                .find(|pane| pane.pane_id == leader_pane && pane.drawable)
                .map(|pane| pane.scroll_row)
            else {
                continue;
            };
            let aligned = self.diffs[index]
                .alignment()
                .aligned_row(leader, scroll_row);
            self.diffs[index].set_aligned_start(aligned);

            for side in [Side::Left, Side::Right] {
                let target = self.diffs[index].side(side);
                let row = self.diffs[index].row_at_or_above(side, aligned);
                if let Some(pane) = self.panes.get_mut(&target.pane) {
                    pane.scroll_row = row;
                    pane.scroll_wrap = 0;
                    pane.scroll_col = 0;
                }
                let Some(entry) = prepared
                    .iter_mut()
                    .find(|pane| pane.pane_id == target.pane && pane.drawable)
                else {
                    continue;
                };
                entry.scroll_row = row;
                entry.scroll_wrap = 0;
                entry.scroll_col = 0;
                entry.rows = project_aligned_rows(
                    &self.buffers[target.buffer],
                    DiffProjection {
                        alignment: self.diffs[index].alignment(),
                        side,
                        start: aligned,
                    },
                    entry.body_height,
                );
            }
        }
    }

    /// Advances the counts the picker and finder headers show.
    ///
    /// The headers read this rather than the live corpus, so their numbers
    /// change on their own clock instead of on whatever a background scan or
    /// the reader's own typing happened to deliver into this frame. Nothing
    /// releases the interval early: a scan that stops between two frames is
    /// exact one interval later, and [`App::picker_pacing_delay`] is what
    /// tells an event loop to come back for it.
    fn pace_picker_progress(&mut self) {
        let Some((matches, candidates)) = self.live_picker_progress() else {
            self.picker_progress = None;
            return;
        };
        let published = Instant::now();
        let publish = match self.picker_progress {
            None => true,
            Some(held) if held.matches == matches && held.candidates == candidates => false,
            Some(held) => {
                published.saturating_duration_since(held.published) >= PICKER_PROGRESS_INTERVAL
            }
        };
        if publish {
            self.picker_progress = Some(PickerProgress {
                matches,
                candidates,
                published,
            });
        }
    }

    /// What an open picker has matched right now, out of how many candidates.
    fn live_picker_progress(&self) -> Option<(usize, usize)> {
        let picker = self.picker.as_ref()?;
        let finder = self.finder.as_ref();
        Some((
            finder.map_or(picker.matches.len(), |finder| finder.matches.len()),
            picker.entries.len()
                + finder.map_or(0, |finder| match finder.mode {
                    FinderMode::Names => finder.items.len(),
                    FinderMode::Contents => finder.content_item_count(),
                }),
        ))
    }

    /// How long until paced picker state may next change on its own.
    ///
    /// The clocks come due without an event to carry them: a ranked answer
    /// waiting for the rows to age out, header counts the work has left
    /// behind, and a content query owed the re-scan its corpus cannot
    /// answer. An event loop that draws nothing in between has no other
    /// reason to wake, so it asks here and sleeps for the nearest of them.
    pub fn picker_pacing_delay(&self, now: Instant) -> Option<Duration> {
        let rows = self
            .held_rank
            .is_some()
            .then(|| paced_delay(self.picker_rows_published, PICKER_LIST_INTERVAL, now));
        let counts = self
            .live_picker_progress()
            .filter(|live| {
                self.picker_progress
                    .is_none_or(|held| (held.matches, held.candidates) != *live)
            })
            .map(|_| {
                paced_delay(
                    self.picker_progress.map(|held| held.published),
                    PICKER_PROGRESS_INTERVAL,
                    now,
                )
            });
        let rescan = self
            .content_rescan_due
            .map(|due| due.saturating_duration_since(now));
        rows.into_iter().chain(counts).chain(rescan).min()
    }

    /// What the picker and finder headers say they have found, and out of how
    /// many candidates. Both are the paced values, not the live corpus.
    pub fn picker_progress_counts(&self) -> (usize, usize) {
        self.picker_progress
            .map_or((0, 0), |held| (held.matches, held.candidates))
    }

    /// Tile decoration is measured independently of Zen's content centering.
    pub(super) fn pane_chrome(&self, pane: usize, area: Rect) -> (bool, bool, Rect) {
        let compact = self.config.editor.pane_style == crate::config::PaneStyle::Compact
            && !self.is_floating(pane);
        let left = self
            .areas
            .iter()
            .filter(|(id, _)| !self.is_floating(**id))
            .map(|(_, r)| r.x)
            .min()
            .unwrap_or(area.x);
        let separator = compact && area.x > left;
        let inset = if compact { u16::from(separator) } else { 1 };
        let body = Rect {
            x: area.x.saturating_add(inset),
            y: area.y.saturating_add(1),
            width: area.width.saturating_sub(if compact { inset } else { 2 }),
            height: area.height.saturating_sub(if compact { 1 } else { 2 }),
        };
        (compact, separator, body)
    }

    /// Prepares layout, gutter, wrapping, and scroll state before rendering.
    ///
    /// This is the only frame lifecycle step allowed to mutate view state.
    /// Rendering consumes the returned owned values and an immutable `App`.
    pub fn prepare_view(&mut self, geometry: FrameGeometry) -> PreparedView {
        self.poll_diff_work();
        self.settle_background_notifications();
        if !self.plugins.deferred_presentation {
            self.plugins.presented_views = self.plugin_view_presentation();
        }
        let (geometry, session_strip) = self.prepare_session_strip(geometry);
        self.validate_resize_preview(Some(geometry.editor));
        self.validate_placement_preview(geometry.editor);
        self.advance_resize_fade(Instant::now());
        self.pace_picker_progress();
        self.flush_lsp_replies();
        self.sync_word_index();
        let pane_ids_to_reveal = self.panes.keys().copied().collect::<Vec<_>>();
        for pane_id in pane_ids_to_reveal {
            self.reveal_pane_selection_from_folds(pane_id);
        }
        self.prepare_diffs();
        let visible_git = self
            .panes
            .values()
            .filter_map(|pane| self.buffers[pane.buffer].path.clone())
            .collect::<HashSet<_>>();
        self.git.retain_pending(&visible_git);
        self.diff_worker
            .retain(visible_git, self.diffs.iter().map(DiffSession::id));
        self.refresh_search_preview();
        self.directory_tree.poll();
        self.merge_ui.editor_area = Some(geometry.editor);
        self.reflow_merge_review();
        self.areas.clear();
        self.floating.editor = geometry.editor;
        let tree_area = if self.directory_tree.visible
            && self.maximized.is_none()
            && geometry.editor.width >= 36
        {
            let width = self.tree_width(geometry.editor.width);
            Some(Rect {
                x: geometry.editor.x,
                y: geometry.editor.y,
                width,
                height: geometry.editor.height,
            })
        } else {
            if geometry.editor.width < 36 {
                self.leave_directory_tree();
            }
            None
        };
        self.directory_tree_geometry = tree_area.map(|area| (area, geometry.editor));
        let mut tree_rows = Vec::new();
        if let Some(area) = tree_area {
            let rows = self.directory_tree.rows();
            let height = self.tree_body_height(area);
            self.directory_tree.viewport_rows = height;
            if let Some(selected) = rows
                .iter()
                .position(|row| row.path == self.directory_tree.selected)
            {
                if selected < self.directory_tree.scroll {
                    self.directory_tree.scroll = selected;
                } else if selected >= self.directory_tree.scroll.saturating_add(height) {
                    self.directory_tree.scroll = (selected + 1).saturating_sub(height.max(1));
                }
            }
            self.directory_tree.scroll = self
                .directory_tree
                .scroll
                .min(rows.len().saturating_sub(height));
            tree_rows = rows
                .into_iter()
                .skip(self.directory_tree.scroll)
                .take(height)
                .map(|row| row.path)
                .collect();
        }
        let pane_area = if let Some(tree) = tree_area {
            Rect {
                x: geometry.editor.x.saturating_add(tree.width),
                y: geometry.editor.y,
                width: geometry.editor.width.saturating_sub(tree.width),
                height: geometry.editor.height,
            }
        } else {
            geometry.editor
        };
        if let Some(maximized) = self
            .maximized
            .filter(|maximized| self.panes.contains_key(&maximized.pane))
        {
            self.areas.insert(maximized.pane, geometry.editor);
        } else {
            self.layout.rectangles(pane_area, &mut self.areas);
        }
        for float in &self.floating.panes {
            if float.visible {
                self.areas.insert(
                    float.pane,
                    if float.maximized.is_some() {
                        geometry.editor
                    } else {
                        super::floating::clamp(float.bounds, geometry.editor)
                    },
                );
            }
        }
        self.resize_revision_comparisons();
        let pane_ids = self.visible_pane_ids();
        let mut prepared = Vec::with_capacity(pane_ids.len());

        for pane_id in pane_ids {
            let area = self.areas[&pane_id];
            let buffer_id = self.panes[&pane_id].buffer;
            // A terminal whose session has gone is not a terminal any more.
            // Resolving it here keeps every later question — geometry, title,
            // key routing — reading one answer.
            let terminal = self.panes[&pane_id]
                .terminal
                .filter(|id| self.terminals.get(*id).is_some());
            self.panes.get_mut(&pane_id).unwrap().terminal = terminal;
            let (compact, left_separator, body) = self.pane_chrome(pane_id, area);
            if body.width == 0 || body.height == 0 {
                let pane = &self.panes[&pane_id];
                prepared.push(PreparedPane {
                    compact,
                    left_separator,
                    pane_id,
                    area,
                    body: Rect::default(),
                    buffer_id,
                    terminal,
                    drawable: false,
                    body_width: 0,
                    body_height: 0,
                    line_digits: 0,
                    signs: false,
                    changes: false,
                    gutter_width: 0,
                    text_width: 0,
                    row_prefix_width: 0,
                    row_prefix_scroll: 0,
                    content_indent: 0,
                    scroll_row: pane.scroll_row,
                    scroll_wrap: pane.scroll_wrap,
                    scroll_col: pane.scroll_col,
                    wrap_width: pane.wrap_width,
                    rows: Vec::new(),
                });
                continue;
            }

            let body_width = body.width as usize;
            let body_height = body.height as usize;
            if let Some(id) = terminal {
                // The terminal body is its screen and input coordinate space.
                // Centre that whole rectangle in Zen so both frontends and
                // pointer handling use the same origin as the resized child.
                let body = if self.maximized_view(pane_id) == Some(MaximizedView::Zen) {
                    let layout = ContentLayout::viewport(self.config.editor.zen_width);
                    Rect {
                        x: body.x + layout.indent(body_width) as u16,
                        width: layout.width(body_width) as u16,
                        ..body
                    }
                } else {
                    body
                };
                let body_width = usize::from(body.width);
                let resized = self
                    .terminals
                    .get_mut(id)
                    .is_some_and(|session| session.resize(body_width, body_height));
                if resized {
                    if let Some(session) = self.terminals.get_mut(id) {
                        session
                            .focus_review_selection(body_height, self.config.editor.scroll_offset);
                    }
                    // Narrowing truncates every retained line in place, so
                    // what the finder read from this session may no longer be
                    // what the session holds.
                    self.note_terminal_finder_change(id);
                }
                prepared.push(PreparedPane {
                    compact,
                    left_separator,
                    pane_id,
                    area,
                    body,
                    buffer_id,
                    terminal,
                    drawable: true,
                    body_width,
                    body_height,
                    line_digits: 0,
                    signs: false,
                    changes: false,
                    gutter_width: 0,
                    text_width: body_width,
                    row_prefix_width: 0,
                    row_prefix_scroll: 0,
                    content_indent: 0,
                    scroll_row: 0,
                    scroll_wrap: 0,
                    scroll_col: 0,
                    wrap_width: body_width.max(1),
                    rows: Vec::new(),
                });
                continue;
            }
            let line_digits = self.buffers[buffer_id].len_lines().max(1).to_string().len();
            let signs = self.buffers[buffer_id]
                .path
                .as_deref()
                .is_some_and(|path| !self.diagnostics.for_path(path).is_empty());
            // Marks are brought up to date before the width that reserves room
            // for them is decided, and the column stays for as long as the
            // file has a staged text — a gutter that appeared and vanished as
            // lines were edited would shift the whole pane sideways.
            self.update_git_marks(buffer_id);
            let folds = self.resolved_folds(pane_id);
            // A diff pane always enables change symbols, because the
            // comparison is what they are there to show whether or not the
            // file has a staged text behind it.
            let changes = self.git_tracks(buffer_id) || self.diff_session(pane_id).is_some();
            // The wrap arrow, fold triangle, and change symbol normally share
            // one indicator cell. A folded anchor that is itself changed
            // needs both of the latter, so that pane receives one additional
            // cell rather than hiding either claim.
            let split_fold_change = self.config.editor.line_numbers
                && folds
                    .iter()
                    .any(|fold| self.git_change(buffer_id, fold.anchor_row).is_some());
            let gutter_width = if self.config.editor.line_numbers {
                // Change symbols reuse the indicator cell between the line
                // number and separator unless a changed fold anchor needs a
                // second one. The final cell remains a margin.
                line_digits + 3 + usize::from(signs) + usize::from(split_fold_change)
            } else {
                usize::from(signs) + usize::from(changes)
            };
            // A centred page takes its margin out of the text column before
            // anything else is measured against it, so wrapping, clipping, and
            // hint placement all work in the width the text actually has.
            let layout = if self.maximized_view(pane_id) == Some(MaximizedView::Zen) {
                ContentLayout::viewport(self.config.editor.zen_width)
            } else {
                self.buffers[buffer_id].content_layout()
            };
            let content_indent = layout.indent(body_width.saturating_sub(gutter_width));
            let text_width = layout.width(body_width.saturating_sub(gutter_width));
            let row_prefix_total_width = self.buffers[buffer_id].row_prefix_width();
            let row_prefix_scroll = {
                let pane = self.panes.get_mut(&pane_id).unwrap();
                pane.row_prefix_scroll = pane.row_prefix_scroll.min(row_prefix_total_width);
                pane.row_prefix_scroll
            };
            let row_prefix_width = row_prefix_total_width
                .saturating_sub(row_prefix_scroll)
                .min(text_width.saturating_sub(1));
            let document_text_width = text_width.saturating_sub(row_prefix_width).max(1);
            // An open search prompt scrolls to the match it would select, not
            // to the caret the selection still holds.
            let cursor = self.search_preview_head(pane_id, buffer_id).map_or_else(
                || self.shown_cursor(pane_id),
                |head| self.buffers[buffer_id].position_of(head),
            );
            let soft_wrap = self.pane_soft_wrap(pane_id);
            let scroll_offset = self.config.editor.scroll_offset;
            let tab_width = self.indentation_for(buffer_id).tab_width;
            // Resolved before the pane is borrowed mutably, and against the
            // sessions alone so the two borrows stay disjoint.
            let diff = diff_projection(&self.diffs, pane_id);
            let buffer = &self.buffers[buffer_id];
            let pane = self.panes.get_mut(&pane_id).unwrap();
            pane.wrap_width = document_text_width;
            // Effective wrapping is per pane: config edits affect every pane,
            // while diff panes and documents ineligible for wrapping stay put.
            let wrap_changed = pane
                .prepared_soft_wrap
                .is_some_and(|previous| previous != soft_wrap);
            pane.prepared_soft_wrap = Some(soft_wrap);
            let reset =
                pane.horizontal_reset.take() == Some((pane.buffer, pane.binding_generation));
            if wrap_changed || reset {
                pane.scroll_col = 0;
                pane.horizontal_check = None;
            }
            if soft_wrap && folds.is_empty() {
                adjust_scroll_wrapped(
                    pane,
                    buffer,
                    cursor,
                    body_height,
                    document_text_width,
                    scroll_offset,
                    tab_width,
                );
            } else if soft_wrap {
                // The generic wrapper measures every logical row between the
                // viewport and caret. A collapsed range can make that gap
                // enormous, so folded panes use only the bounded projection
                // below.
                pane.scroll_row = pane.scroll_row.min(buffer.last_row());
                let start_count = crate::wrap::line_segments(
                    buffer,
                    pane.scroll_row,
                    document_text_width,
                    tab_width,
                )
                .len();
                pane.scroll_wrap = pane.scroll_wrap.min(start_count.saturating_sub(1));
                pane.scroll_col = 0;
            } else {
                pane.scroll_wrap = 0;
                adjust_scroll(pane, cursor, body_height, scroll_offset);
                adjust_horizontal_scroll(pane, buffer, cursor, document_text_width, tab_width);
            }
            if let Some(fold) = fold_hiding_row(&folds, pane.scroll_row) {
                pane.scroll_row = fold.anchor_row;
                pane.scroll_wrap = 0;
            }
            let cursor_segment = if soft_wrap {
                crate::wrap::line_segment_index(
                    buffer,
                    cursor.row,
                    cursor.col,
                    document_text_width,
                    tab_width,
                )
            } else {
                0
            };
            if !pane.preserve_scroll {
                let visible = project_visible_rows(
                    buffer,
                    &folds,
                    pane.scroll_row,
                    pane.scroll_wrap,
                    body_height,
                    document_text_width,
                    tab_width,
                    soft_wrap,
                    diff,
                );
                let cursor_screen_row = visible.iter().position(|row| {
                    row.document_row == Some(cursor.row)
                        && row.segment.is_none_or(|segment| {
                            crate::wrap::segment_contains(
                                buffer,
                                cursor.row,
                                segment,
                                cursor.col,
                                document_text_width,
                                tab_width,
                            )
                        })
                });
                let margin = scroll_offset.min(body_height / 2);
                let desired = match cursor_screen_row {
                    Some(index) if index < margin => Some(margin),
                    Some(index) if index >= body_height.saturating_sub(margin) => {
                        Some(body_height.saturating_sub(margin + 1))
                    }
                    None => Some(margin),
                    _ => None,
                };
                if let Some(amount) = desired {
                    (pane.scroll_row, pane.scroll_wrap) = move_projected_start_backward(
                        buffer,
                        &folds,
                        cursor.row,
                        cursor_segment,
                        amount,
                        document_text_width,
                        tab_width,
                        soft_wrap,
                    );
                }
            }
            let mut rows = project_visible_rows(
                buffer,
                &folds,
                pane.scroll_row,
                pane.scroll_wrap,
                body_height,
                document_text_width,
                tab_width,
                soft_wrap,
                diff,
            );
            // A page that asks to be centred down the pane is projected from
            // its own first row instead: if the whole of it fits there is
            // nothing off-screen to scroll to, so it is held at the top and
            // the leftover height is split above and below it. A page too tall
            // to fit is left where the scroll position put it, and scrolls
            // like anything else.
            if layout.centers_vertically() {
                let whole = project_visible_rows(
                    buffer,
                    &folds,
                    0,
                    0,
                    body_height + 1,
                    document_text_width,
                    tab_width,
                    soft_wrap,
                    diff,
                );
                if whole.len() <= body_height {
                    // Vertical only: a page can be short enough to hold still
                    // and still be wider than the pane, and scrolling sideways
                    // is the only way to read the rest of it.
                    pane.scroll_row = 0;
                    pane.scroll_wrap = 0;
                    let above = layout.top(whole.len(), body_height);
                    rows = std::iter::repeat_n(PreparedRow::padding(), above)
                        .chain(whole)
                        .collect();
                    rows.resize(body_height, PreparedRow::padding());
                }
            }
            prepared.push(PreparedPane {
                compact,
                left_separator,
                pane_id,
                area,
                body,
                buffer_id,
                terminal,
                drawable: true,
                body_width,
                body_height,
                line_digits,
                signs,
                changes,
                gutter_width,
                text_width,
                row_prefix_width,
                row_prefix_scroll,
                content_indent,
                scroll_row: pane.scroll_row,
                scroll_wrap: pane.scroll_wrap,
                scroll_col: pane.scroll_col,
                wrap_width: pane.wrap_width,
                rows,
            });
        }

        self.settle_diff_scroll(&mut prepared);
        self.note_plugin_viewports(&prepared);
        PreparedView {
            session_strip,
            geometry,
            tree_area,
            tree_rows,
            panes: prepared,
        }
    }

    pub fn active_buffer(&self) -> &Buffer {
        &self.buffers[self.active().buffer]
    }

    /// Directory requested by `:quit-here`, if that command passed the normal
    /// quit safety checks.
    pub fn quit_directory(&self) -> Option<&Path> {
        self.quit_directory.as_deref()
    }

    /// Enables `:quit-here` after the launcher has supplied a cwd handoff
    /// channel. Without this, exiting would silently behave like plain quit.
    pub fn enable_quit_directory_handoff(&mut self) {
        self.set_quit_directory_handoff(true);
    }

    /// Tracks whether whoever owns the terminal can receive a chosen directory.
    ///
    /// A persistent host outlives its clients and each one may or may not have
    /// been launched through the shell wrapper, so this follows the attached
    /// client rather than the host's own invocation.
    pub fn set_quit_directory_handoff(&mut self, enabled: bool) {
        self.quit_directory_handoff = enabled;
    }

    /// Effective list spellings, preferring authored primary bindings over
    /// compatibility aliases. A surviving alias is shown when primaries were
    /// removed, so the label never claims an available action is unbound.
    pub(crate) fn list_action_keys(&self, command: crate::command::EditorCommand) -> String {
        use crate::keymap::{BindingRole, BindingTarget};
        let target = BindingTarget::Editor(command);
        // Both a key's own row and the one it resolves to now have to do it:
        // an entry whose condition does not hold resolves to nothing.
        let rows = |does: &dyn Fn(&crate::keymap::Binding) -> bool| {
            self.keymap
                .bindings_for_scope(Mode::List, self.list_binding_scope())
                .filter(|binding| {
                    does(binding)
                        && self
                            .list_sequence_binding(&binding.sequence)
                            .is_some_and(does)
                })
                .collect::<Vec<_>>()
        };
        let mut bindings = rows(&|binding| self.list_binding_action(binding) == Some(target));
        if !bindings
            .iter()
            .any(|binding| binding.role == BindingRole::Primary)
        {
            // Better a key that does more besides than an alias.
            let more = rows(&|binding| {
                binding.role == BindingRole::Primary
                    && self.list_binding_first_action(binding) == Some(target)
            });
            if !more.is_empty() {
                bindings = more;
            } else if bindings.is_empty() {
                // And one that does it at other times than none.
                bindings = rows(&|binding| binding.can_start_with(command));
            }
        }
        let primary = bindings
            .iter()
            .filter(|binding| binding.role == BindingRole::Primary)
            .map(|binding| binding.sequence.to_string())
            .collect::<Vec<_>>();
        if !primary.is_empty() {
            primary.join("/")
        } else {
            bindings.first().map_or_else(
                || "unbound".to_owned(),
                |binding| binding.sequence.to_string(),
            )
        }
    }

    pub(crate) fn list_close_keys(&self) -> Option<String> {
        let keys = self.list_action_keys(crate::command::EditorCommand::ListClose);
        (!self.plugin_manager_actions_open() || keys != "unbound").then_some(keys)
    }

    pub(crate) fn list_scroll_keys(&self) -> String {
        use crate::{
            command::EditorCommand,
            input::{KeyCode, KeyStroke},
            keymap::BindingTarget,
        };
        [
            (KeyCode::Up, EditorCommand::ListPrevious, "↑"),
            (KeyCode::Down, EditorCommand::ListNext, "↓"),
        ]
        .into_iter()
        .map(|(key, action, label)| {
            if self
                .list_binding_for(KeyStroke::plain(key))
                .is_some_and(|binding| {
                    self.list_binding_action(binding) == Some(BindingTarget::Editor(action))
                })
            {
                label.to_owned()
            } else {
                self.list_action_keys(action)
            }
        })
        .collect::<Vec<_>>()
        .join("/")
    }

    /// Direct session views own input before ordinary list bindings.
    pub(crate) fn session_navigation_actions(&self) -> Option<Vec<crate::snapshot::OverlayAction>> {
        use crate::{
            keymap::ui::{Action, Owner},
            snapshot::OverlayAction,
        };
        let owner = self.session_navigation_ui_owner()?;
        let picker = self.list.as_ref()?;
        let label = |action| self.keymap.ui().label(owner, action);
        let mut actions = Vec::new();
        if picker.purpose != crate::picker::ListPurpose::Report {
            if let Some(action) = &picker.primary_action {
                actions.push(OverlayAction::new(label(Action::Accept), action));
            }
            if owner == Owner::SessionDirectory {
                actions.push(OverlayAction::new(
                    label(Action::EnterDirectory),
                    "browse directory",
                ));
            }
        }
        actions.push(OverlayAction::new(
            label(Action::Cancel),
            if owner == Owner::SessionInventory {
                "back"
            } else {
                "cancel"
            },
        ));
        Some(actions)
    }

    /// The keys the open list's legend names, in the order it names them.
    ///
    /// Read from the same registry `handle_list_key` dispatches through, so
    /// the legend cannot advertise a key the list does not answer. Only keys
    /// that act on the list as it stands are named: a key that would refuse
    /// here is worse than one left out, and the legend is short enough to be
    /// read at a glance only while it says nothing else.
    pub fn list_legend(&self) -> Vec<crate::snapshot::OverlayAction> {
        use crate::command::{ColonCommand, EditorCommand};
        use crate::keymap::{BindingAvailability, BindingRole, BindingTarget};

        let Some(picker) = self.list.as_ref().filter(|list| list.has_key_legend()) else {
            return Vec::new();
        };
        if let Some(owner) = self.session_navigation_ui_owner() {
            use crate::keymap::ui::Action;
            if picker.purpose == crate::picker::ListPurpose::Report {
                return Vec::new();
            }
            return [
                (Action::Next, Action::Previous, "move"),
                (Action::PageDown, Action::PageUp, "page"),
                (Action::First, Action::Last, "first/last"),
            ]
            .into_iter()
            .map(|(first, second, label)| {
                crate::snapshot::OverlayAction::new(
                    format!(
                        "{}/{}",
                        self.keymap.ui().label(owner, first),
                        self.keymap.ui().label(owner, second)
                    ),
                    label,
                )
            })
            .collect();
        }
        let scope = self.list_binding_scope();
        let capabilities = self.command_capabilities();
        let filtering = !picker.filter.is_empty();
        let mut legend: Vec<(String, &'static str)> = Vec::new();
        #[cfg(any(unix, windows))]
        if self.persistent_session && self.session_number_shortcut_is_armed() {
            legend.push(("1-9".to_owned(), "attach"));
        }
        // A key that does more besides is named for its first action, unless a
        // key does only that.
        let alone = self
            .keymap
            .bindings_for_scope(Mode::List, scope)
            .filter(|binding| binding.role == BindingRole::Primary)
            .filter_map(|binding| self.list_binding_action(binding))
            .collect::<std::collections::HashSet<_>>();
        let named = |binding: &crate::keymap::Binding| {
            self.list_binding_action(binding).or_else(|| {
                self.list_binding_first_action(binding)
                    .filter(|target| !alone.contains(target))
            })
        };
        for binding in self.keymap.bindings_for_scope(Mode::List, scope) {
            let Some(target) = named(binding) else {
                continue;
            };
            if self
                .list_binding_for(binding.sequence.as_slice()[0])
                .and_then(named)
                != Some(target)
                || binding.role != BindingRole::Primary
                || binding.availability != BindingAvailability::Implemented
                || target.id().platform_unavailable().is_some()
                || target.id().capability().is_some_and(|capability| {
                    !capabilities
                        .capability_availability(capability)
                        .is_available()
                })
            {
                continue;
            }
            let label = match target {
                BindingTarget::Editor(EditorCommand::ListNext | EditorCommand::ListPrevious) => {
                    "move"
                }
                BindingTarget::Editor(EditorCommand::ListPageDown | EditorCommand::ListPageUp) => {
                    "page"
                }
                BindingTarget::Editor(EditorCommand::ListFirst | EditorCommand::ListLast) => {
                    "first/last"
                }
                BindingTarget::Editor(EditorCommand::ListTogglePreview) if picker.has_preview() => {
                    "preview"
                }
                BindingTarget::Editor(EditorCommand::ListCloseTarget)
                    if self.list_close_label().is_some() =>
                {
                    self.list_close_label().unwrap()
                }
                BindingTarget::Editor(EditorCommand::ListClearFilter) if filtering => {
                    "clear filter"
                }
                BindingTarget::Editor(EditorCommand::OpenSessionDirectory) => "open directory…",
                BindingTarget::Editor(EditorCommand::OpenSessionDestinations)
                    if self.selected_session_is_running() =>
                {
                    "destinations"
                }
                BindingTarget::Colon(ColonCommand::GitWorktrees) => "worktrees",
                // The title already names Esc, and a key this list does not
                // act on in its current state has nothing to say.
                _ => continue,
            };
            let spelling = binding.sequence.to_string();
            match legend.iter_mut().find(|(_, existing)| *existing == label) {
                Some((keys, _)) => {
                    keys.push('/');
                    keys.push_str(&spelling);
                }
                None => legend.push((spelling, label)),
            }
        }
        legend
            .into_iter()
            .map(|(keys, label)| crate::snapshot::OverlayAction::new(keys, label))
            .collect()
    }

    /// Whether the session manager's selected row is a running session.
    fn selected_session_is_running(&self) -> bool {
        #[cfg(any(unix, windows))]
        if let Some(super::ListAction::Workspace(index)) = self.selected_list_action() {
            return self
                .workspace_rows
                .get(index)
                .is_some_and(|row| row.running);
        }
        false
    }

    pub fn key_binding_scope(&self) -> BindingScope {
        if let Some(scope) = self.merge_scope() {
            return scope;
        }
        if self.directory_tree.focused {
            return BindingScope::DirectoryTree;
        }
        // A terminal pane's buffer is the document behind it, not what the
        // keys are acting on. Reading its scope would give a pane showing a
        // shell the bindings of whatever explorer or Git view it will go back
        // to, which is the one wrong answer available here.
        if self.active_terminal().is_some() {
            return BindingScope::Terminal;
        }
        if self.active_buffer().media_path.is_some() {
            return if self.active().shows_pdf_pages() {
                BindingScope::PdfPages
            } else {
                BindingScope::Media
            };
        }
        if let Some(GeneratedViewIdentity::Plugin { owner, view }) =
            self.active_buffer().generated_view_identity()
            && self
                .plugins
                .instances
                .get(owner)
                .is_some_and(|instance| instance.application.views.contains_key(view))
        {
            return BindingScope::Plugin(*owner);
        }
        if matches!(
            self.active_buffer().generated_view_identity(),
            Some(GeneratedViewIdentity::GitComparison { .. })
        ) {
            BindingScope::GitComparison
        } else if matches!(
            self.active_buffer().generated_view_identity(),
            Some(GeneratedViewIdentity::GitRevisionFile { .. })
        ) {
            BindingScope::GitRevisionDiff
        } else if self.active_buffer().is_directory() || self.active_buffer().is_drive_list() {
            // The drive list is where the explorer's parent key leads from a
            // drive root, so the keys that brought the person there go on
            // working: Enter opens a row and the parent key reports the root.
            BindingScope::Directory
        } else if self.active_buffer().is_settings() {
            BindingScope::Settings
        } else if self.active_buffer().is_git_status() {
            BindingScope::GitStatus
        } else if self.active_buffer().is_git_branches() {
            BindingScope::GitBranches
        } else if self.active_buffer().is_git_worktrees() {
            BindingScope::GitWorktrees
        } else if self.active_buffer().is_git_network() {
            BindingScope::GitNetwork
        } else if self.active_buffer().is_git_log() {
            BindingScope::GitLog
        } else if self.active_buffer().is_git_blame() {
            BindingScope::GitBlame
        } else if self.active_buffer().is_git_stash() {
            BindingScope::GitStash
        } else if self.active_buffer().is_workspace_search() {
            BindingScope::WorkspaceSearch
        } else if self.active_buffer().is_help() || self.active_buffer().is_manual() {
            BindingScope::Help
        } else if self.active_buffer().is_commit_message() {
            BindingScope::CommitMessage
        } else if self.active_buffer().is_diff() {
            BindingScope::Diff
        } else if self.active_buffer().markdown_render_source().is_some()
            || self.is_markdown_document(self.active().buffer)
        {
            // Last, and deliberately: every generated view above owns its keys
            // outright, and a Markdown document only adds one to the ordinary
            // set. A `.md` file opened as a Git diff or an explorer row is that
            // view first.
            BindingScope::Markdown
        } else {
            BindingScope::Global
        }
    }

    /// The document-preview part of help. Its keys describe the rendered page
    /// a preview shows, so they are listed only while one is open in this
    /// pane; elsewhere they would contradict the view's own keys. Views that
    /// can open a preview name the command instead, so it stays discoverable.
    fn document_preview_help(&self) -> String {
        let scope = self.key_binding_scope();
        if self.document_previews.contains_key(&self.active_pane) {
            return self.keymap().native_preview_help_named(
                self.mode,
                scope,
                self.current_binding_mode(),
            );
        }
        if matches!(
            scope,
            BindingScope::Media
                | BindingScope::PdfPages
                | BindingScope::Terminal
                | BindingScope::DirectoryTree
        ) {
            return String::new();
        }
        format!(
            "\nNative document preview\n\n  :preview renders this buffer, or its selected text, as a document in this\n  pane. {} inside the preview lists its keys.\n",
            self.binding_label(crate::command::EditorCommand::ShowHelp)
        )
    }

    /// Renders help for the active view into the shared help buffer and
    /// focuses it.
    ///
    /// The text is a snapshot of the view help was opened from, so it is
    /// rendered before the pane retargets: once the help buffer is active, the
    /// scope would describe help itself.
    ///
    /// Help does not depend on the mode, so every route in reaches the same
    /// document and the palette's own mode cannot leak into the answer.
    pub(super) fn open_help(&mut self) {
        let topic = if self.directory_tree.focused {
            HelpTopic::DirectoryTree
        } else if self.active_terminal().is_some() {
            HelpTopic::Terminal
        } else if self.active_buffer().is_notifications() {
            HelpTopic::Notifications
        } else {
            HelpTopic::for_context(self.key_binding_scope())
        };
        let plugin = self.plugin_help_page();
        let document = crate::help::render_document_with_descriptions(
            topic,
            self.grammar.kind(),
            self.key_binding_scope(),
            self.keymap(),
            self.active_buffer().is_read_only(),
            plugin.as_ref(),
            self,
        );
        let mut text = document.text().to_owned();
        if let Some(id) = self.current_binding_mode()
            && Some(id)
                != self
                    .keymap
                    .named_mode_for(self.mode, self.key_binding_scope())
        {
            let name = self
                .keymap
                .mode_graph()
                .and_then(|graph| graph.get(id))
                .expect("active mode")
                .name();
            text.push_str(&format!("\nActive binding mode: {name}\n\n"));
            for binding in self.keymap.bindings_for_named_mode(id) {
                if binding.admitted_in(self.key_binding_scope()) {
                    text.push_str(&format!(
                        "  {}  {}\n",
                        binding.sequence, binding.description
                    ));
                }
            }
        }
        if self.native_media {
            text.push_str(&self.native_window_bindings().help());
            text.push_str(&self.document_preview_help());
        }
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_help()).then_some(index)
        });
        let buffer = match existing {
            Some(existing) => {
                self.buffers[existing].replace_virtual_text(&text);
                existing
            }
            None => {
                self.buffers.push(Buffer::help(&text));
                self.syntax.push(None);
                self.buffers.len() - 1
            }
        };
        self.generated_highlights
            .insert(buffer, document.spans().to_vec());
        self.generated_highlights_revision = self.generated_highlights_revision.wrapping_add(1);
        self.push_jump();
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(0));
        pane.scroll_row = 0;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
        self.set_editing_role(Mode::Normal);
    }

    /// The semantic spans a generated page such as help was rendered with.
    ///
    /// Only tests outside this module need it: frontends receive the same
    /// spans through snapshots, clipped to what is on screen.
    #[cfg(all(test, unix))]
    pub(crate) fn generated_highlights(&self, buffer: usize) -> &[crate::syntax::Span] {
        self.generated_highlights
            .get(&buffer)
            .map_or(&[], Vec::as_slice)
    }

    /// Opens the general manual and optionally places its requested section at
    /// the top of the active pane. It is a different reusable buffer from
    /// contextual view help, so consulting one never overwrites the other.
    pub(super) fn open_manual(&mut self, requested: Option<&str>) {
        if requested == Some("macros") {
            self.open_macro_list();
            return;
        }
        let topic = match requested.map(crate::manual::ManualTopic::resolve) {
            Some(Some(topic)) => Some(topic),
            Some(None) => {
                self.action_failed(format!(
                    "unknown help topic: {}; available topics: {}",
                    requested.unwrap(),
                    crate::manual::available_topics()
                ));
                return;
            }
            None => None,
        };
        let document = crate::manual::render_document_for(self.keymap());
        let buffer = self.open_virtual_page(
            GeneratedViewIdentity::Manual,
            "[help]".to_owned(),
            document.text(),
            ContentAlignment::default(),
        );
        self.generated_highlights
            .insert(buffer, document.spans().to_vec());
        self.generated_highlights_revision = self.generated_highlights_revision.wrapping_add(1);
        let offset = topic.map_or(0, |topic| {
            crate::manual::topic_offset(document.text(), topic)
        });
        let row = self.buffers[buffer].offset_to_row(offset);
        let pane = self.active_mut();
        pane.replace_selection(Selection::point(offset));
        pane.scroll_row = row;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
    }

    /// Opens the small product front page as an ordinary read-only buffer,
    /// centred in whatever pane it lands in.
    pub(super) fn open_about(&mut self) {
        let document = crate::about::render_document_for(self.keymap());
        let buffer = self.open_virtual_page(
            GeneratedViewIdentity::About,
            "[about]".to_owned(),
            document.text(),
            ContentAlignment::CENTERED,
        );
        self.generated_highlights
            .insert(buffer, document.spans().to_vec());
        self.generated_highlights_revision = self.generated_highlights_revision.wrapping_add(1);
    }

    /// Dismiss only the capture the frontend actually displayed.
    pub fn dismiss_document_preview(&mut self, pane: usize, generation: u64) -> bool {
        if !self
            .document_previews
            .get(&pane)
            .is_some_and(|capture| capture.generation == generation)
        {
            return false;
        }
        self.document_previews.remove(&pane);
        self.visible_pane_snapshots.borrow_mut().clear();
        true
    }

    /// Capture selected text, or the complete buffer, for the native preview.
    pub(super) fn preview_document(&mut self) {
        if !self.native_media {
            self.action_failed(crate::cli::edition::PREVIEW_WINDOW);
            return;
        }
        let source = self.active().buffer;
        if self.active().terminal.is_some() || self.buffers[source].media_path.is_some() {
            self.action_failed(":preview requires a text buffer");
            return;
        }
        let spans = self
            .operative_spans()
            .into_iter()
            .zip(self.active().selection.ranges())
            .filter_map(|(span, range)| {
                (!range.is_empty() || self.active().selection.mode_imposed_linewise())
                    .then_some(span)
            })
            .collect::<Vec<_>>();
        let (text, selection_only) =
            match crate::document_preview::capture(&self.buffers[source], &spans) {
                Ok(capture) => capture,
                Err(error) => {
                    self.action_failed(error);
                    return;
                }
            };
        let mut language = super::buffer_language(&self.buffers[source], &self.registry)
            .map(|id| self.registry.language_name(id).to_owned())
            .unwrap_or_else(|| {
                if self.scratch_reads_as_markdown(source) {
                    "markdown"
                } else {
                    "text"
                }
                .into()
            });
        if language == "xml"
            && self.buffers[source]
                .path
                .as_ref()
                .is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")))
        {
            language = "svg".into();
        }
        self.preview_generation = self.preview_generation.wrapping_add(1);
        // Retain at most eight captures; engine state belongs exclusively to the frontend.
        if self.document_previews.len() >= crate::document_preview::MAX_CAPTURES
            && !self.document_previews.contains_key(&self.active_pane)
            && let Some(oldest) = self
                .document_previews
                .iter()
                .min_by_key(|(_, p)| p.generation)
                .map(|(id, _)| *id)
        {
            self.document_previews.remove(&oldest);
        }
        self.document_previews.insert(
            self.active_pane,
            crate::document_preview::DocumentPreview {
                generation: self.preview_generation,
                source,
                text,
                selection_only,
                language,
                path: self.buffers[source].path.clone(),
            },
        );
        self.visible_pane_snapshots.borrow_mut().clear();
        self.status(
            "Preview: Escape returns to source; drag selects; Ctrl-Shift-c copies; wheel scrolls",
        );
    }

    /// Shows the active Markdown document as formatted text, or returns from
    /// such a page to the document it was rendered from.
    ///
    /// The rendered page is a generated read-only buffer rather than a mode the
    /// document is in. Nothing about the document changes while it is being
    /// read, both are open at once, and the page keeps every ordinary key:
    /// search, splits, selections, and yank all work on the text that is
    /// actually on screen, which is the whole reason the markers are gone from
    /// it rather than merely hidden.
    pub(super) fn toggle_markdown_render(&mut self) {
        let active = self.active().buffer;
        if let Some(source) = self.buffers[active].markdown_render_source() {
            if self.closed_buffers.contains(&source) {
                self.action_failed("the rendered document is no longer open");
                return;
            }
            let offset = self
                .active()
                .markdown_origin
                .as_ref()
                .filter(|origin| {
                    origin.source == source
                        && origin.page_offset == self.active().head()
                        && origin.page_revision == self.buffers[active].revision()
                })
                .map(|origin| origin.source_offset)
                .unwrap_or_else(|| {
                    self.markdown_positions
                        .get(&active)
                        .map_or(0, |positions| positions.to_source(self.active().head()))
                })
                .min(self.buffers[source].len_chars());
            self.switch_buffer(source);
            self.active_mut()
                .replace_selection(Selection::point(offset));
            return;
        }
        if !self.is_markdown_document(active) {
            self.action_failed("not a Markdown document");
            return;
        }
        self.show_markdown_page();
    }

    /// Renders the active Markdown document and shows its page in the active
    /// pane, with the caret on the text the source caret was on.
    fn show_markdown_page(&mut self) {
        let active = self.active().buffer;
        // The page is rendered from the buffer rather than from the file, so it
        // shows the work in progress rather than the last thing saved.
        let rendered = crate::markdown::render(&self.buffers[active].to_string());
        let source_offset = self.active().head();
        let offset = rendered.positions.to_page(source_offset);
        // Another pane can be reading the page this regenerates.
        let existing = self.buffers.iter().enumerate().find_map(|(page, buffer)| {
            (!self.closed_buffers.contains(&page)
                && buffer.markdown_render_source() == Some(active))
            .then_some(page)
        });
        let readers = existing.map(|page| self.markdown_page_readers(page));
        // Named the way every other generated view is: the pane title says
        // what the page is, and a file's directory is not part of that. A
        // pathless buffer is named by its display name with the brackets
        // stripped, so the scratchpad's page reads `[rendered scratch]`
        // rather than nesting one bracketed name inside another.
        let name = self.buffers[active]
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || {
                    self.buffers[active]
                        .display_name()
                        .trim_matches(['[', ']'])
                        .to_owned()
                },
                |name| name.to_string_lossy().into_owned(),
            );
        let name = format!("[rendered {name}]");
        let buffer = self.open_virtual_page(
            GeneratedViewIdentity::MarkdownRender {
                source_buffer: active,
            },
            name,
            rendered.text(),
            ContentAlignment::default(),
        );
        self.install_markdown_render(buffer, rendered);
        if let Some(readers) = readers {
            self.restore_markdown_page_readers(buffer, readers);
        }
        let revision = self.buffers[buffer].revision();
        self.active_mut().markdown_origin = Some(super::MarkdownOrigin {
            source: active,
            source_offset,
            page_offset: offset,
            page_revision: revision,
        });
        self.active_mut()
            .replace_selection(Selection::point(offset));
        self.active_mut().preserve_scroll = false;
        let message = self.key_text(crate::key_spelling::actionable::MARKDOWN_SOURCE);
        self.status(message);
    }

    /// Attaches what rendering produced besides the text to the page holding
    /// it: the colour spans, the table geometry, and the map back to the
    /// source. The tables are keyed to the page's current revision, so this
    /// runs after the text is in place, and the source is unchanged since it
    /// was rendered.
    fn install_markdown_render(
        &mut self,
        page: usize,
        rendered: crate::markdown::RenderedMarkdown,
    ) {
        self.generated_highlights
            .insert(page, rendered.spans().to_vec());
        self.generated_highlights_revision = self.generated_highlights_revision.wrapping_add(1);
        let revision = self.buffers[page].revision();
        self.buffers[page].wrap_cache.tables =
            crate::table_layout::Tables::new(revision, rendered.tables);
        self.markdown_positions.insert(page, rendered.positions);
        self.note_markdown_rendered_from(page);
    }

    fn note_markdown_rendered_from(&mut self, page: usize) {
        if let Some(source) = self.buffers[page].markdown_render_source() {
            self.markdown_rendered_from
                .insert(page, self.buffers[source].revision());
        }
    }

    /// Where each pane showing `page` is, as a source offset. A source offset
    /// survives regenerating the page, which a page offset does not.
    fn markdown_page_readers(&self, page: usize) -> Vec<(usize, usize)> {
        let Some(positions) = self.markdown_positions.get(&page) else {
            return Vec::new();
        };
        self.panes
            .iter()
            .filter(|(_, pane)| pane.buffer == page)
            .map(|(id, pane)| (*id, positions.to_source(pane.head())))
            .collect()
    }

    fn restore_markdown_page_readers(&mut self, page: usize, readers: Vec<(usize, usize)>) {
        let Some(positions) = self.markdown_positions.get(&page) else {
            return;
        };
        for (id, source_offset) in readers {
            let offset = positions.to_page(source_offset);
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.replace_selection(Selection::point(offset));
                pane.preserve_scroll = false;
            }
        }
    }

    /// Brings a rendered page up to date with its document when a pane
    /// arrives at it from history or the buffer list rather than through `?`.
    ///
    /// A page is otherwise rendered only when it is asked for, so arriving at
    /// it after an edit would show text the document no longer has. Panes
    /// already reading it keep their place through the source offset their
    /// caret corresponds to.
    pub(super) fn refresh_markdown_page(&mut self, page: usize) {
        let Some(source) = self.buffers[page].markdown_render_source() else {
            return;
        };
        if self.closed_buffers.contains(&source)
            || self.markdown_rendered_from.get(&page) == Some(&self.buffers[source].revision())
        {
            return;
        }
        let rendered = crate::markdown::render(&self.buffers[source].to_string());
        if self.buffers[page].to_string() == rendered.text() {
            // The same text can still carry different emphasis. Freshly
            // rendered positions are exact where mapped ones are nearest, and
            // replacing them leaves drawing alone.
            if self
                .generated_highlights
                .get(&page)
                .is_some_and(|spans| spans.as_slice() == rendered.spans())
            {
                self.markdown_positions.insert(page, rendered.positions);
                self.note_markdown_rendered_from(page);
            } else {
                self.install_markdown_render(page, rendered);
            }
            return;
        }
        let readers = self.markdown_page_readers(page);
        self.buffers[page].replace_virtual_text(rendered.text());
        self.install_markdown_render(page, rendered);
        self.restore_markdown_page_readers(page, readers);
    }

    /// The rendered page this pane showed more recently than `source` itself.
    ///
    /// The pane's buffer history already orders everything it has shown, so
    /// it answers which of the two it last left without a second record that
    /// could disagree with it. Closing the page removes it from that history,
    /// which is what makes closing it a return to the source.
    fn remembered_markdown_page(&self, source: usize) -> Option<usize> {
        self.active()
            .buffer_history
            .iter()
            .rev()
            .find_map(|&shown| {
                if shown == source {
                    Some(None)
                } else if !self.closed_buffers.contains(&shown)
                    && self.buffers[shown].markdown_render_source() == Some(source)
                {
                    Some(Some(shown))
                } else {
                    None
                }
            })
            .flatten()
    }

    /// Shows the rendered page of the document the active pane has just
    /// opened by name, when that page is how the pane last showed it.
    ///
    /// `was_showing` is the buffer the pane held before opening, so asking
    /// for the source a pane is already showing leaves it there.
    pub(super) fn resume_markdown_page(&mut self, was_showing: usize) {
        let source = self.active().buffer;
        if source == was_showing
            || self.active().terminal.is_some()
            || self.remembered_markdown_page(source).is_none()
            || !self.is_markdown_document(source)
        {
            return;
        }
        // The source was passed through on the way to the page rather than
        // visited, so jumping back and the previous destination lead to where
        // the person came from. The buffer history keeps it, so closing the
        // page falls back to its document.
        let pane = self.active();
        let jumps = pane.jumps.clone();
        let destinations = pane.destination_history.clone();
        self.show_markdown_page();
        let pane = self.active_mut();
        pane.jumps = jumps;
        pane.destination_history = destinations;
    }

    /// Whether a buffer holds a Markdown document Runyte can render.
    pub(super) fn is_markdown_document(&self, buffer: usize) -> bool {
        super::buffer_language(&self.buffers[buffer], &self.registry)
            .is_some_and(|language| self.registry.language_name(language) == "markdown")
            || self.scratch_reads_as_markdown(buffer)
    }

    /// Whether a scratchpad that names no language is read as Markdown.
    ///
    /// A scratchpad has no path to name a language with, but is where notes
    /// and drafts are written, so `editor.scratch_markdown` reads text that
    /// says nothing about itself as Markdown. Text that does identify a
    /// language, through the first-line `buffer_language` metadata the
    /// registry already reads, has one and is not this case.
    ///
    /// Reflow and rendering ask the same question here, so a scratchpad whose
    /// lists survive `Space p r` is also one `?` will render.
    pub(super) fn scratch_reads_as_markdown(&self, buffer: usize) -> bool {
        self.config.editor.scratch_markdown
            && self.buffers[buffer].kind == BufferKind::Scratch
            && super::buffer_language(&self.buffers[buffer], &self.registry).is_none()
    }

    /// Whether a modal overlay owns the next key before normal/select dispatch.
    ///
    /// The terminal event loop uses the same boundary as `handle_key` so a key
    /// that closes an overlay cannot also produce a normal-mode key hint.
    pub fn has_input_overlay(&self) -> bool {
        self.describe_key.is_some()
            || self.pane_resize.is_some()
            || self.placement_preview.is_some()
            || self.plugins.input.is_some()
            || self.has_native_input_overlay()
    }

    pub(crate) fn plugin_view_presentation(
        &self,
    ) -> std::collections::BTreeMap<usize, (usize, u64)> {
        if self.plugins.instances.is_empty() {
            return Default::default();
        }
        let visible = self.visible_pane_ids();
        self.panes
            .iter()
            .filter(|(id, pane)| visible.contains(id) && pane.terminal.is_none())
            .filter_map(|(&pane_id, pane)| {
                self.plugins.instances.values().find_map(|instance| {
                    instance
                        .application
                        .views
                        .values()
                        .find(|view| view.buffer == pane.buffer)
                        .map(|view| (pane_id, (view.buffer, view.revision)))
                })
            })
            .collect()
    }

    /// Whether this input can commit a native decision. Editing a form and
    /// moving its selection remain queueable while an asynchronous frontend
    /// catches up; accepting the decision requires its current painted frame.
    pub fn input_requires_presented_approval(&self, input: &crate::input::InputEvent) -> bool {
        use crate::input::{InputEvent, KeyCode};
        // A pane preview reads every key first; what is beneath decides
        // nothing until it closes.
        if self.pane_resize.is_some() || self.placement_preview.is_some() {
            return false;
        }

        let pending = self.context_overlay_active()
            || self.plugins.input.is_some()
            || self.plugins.provider_reload.is_some()
            || self.plugins.provider_overwrite.is_some()
            || self.fs_confirmation.is_some()
            || self.directory_tree_delete.is_some()
            || self.merge_ui.review.is_some()
            || self.list_close.is_some()
            || self.confirmation_overlay().is_some()
            || self
                .terminal_action_menu
                .as_ref()
                .is_some_and(|menu| menu.close_armed)
            || self
                .session_action_menu
                .as_ref()
                .is_some_and(|menu| menu.force_armed)
            || (self.list.is_some()
                && self
                    .list_actions
                    .iter()
                    .any(|action| matches!(action, super::ListAction::LspTrust { .. })));
        if !pending {
            return false;
        }
        let InputEvent::Key(key) = input else {
            return matches!(input, InputEvent::Pointer(_));
        };
        if self.context_overlay_active() {
            return self.context_input_requires_presented_approval(*key);
        }
        if let Some(owner) = self.provider_ui_owner() {
            // Only physical input approves these, so every key of a sequence
            // waits for its frame, a prefix's included.
            return self.provider_accept_key(*key) || self.control_key_in_sequence(owner, *key);
        }
        if self.plugins.input.is_some() {
            // A plugin control that takes sequences holds every key of one
            // to its frame, as the provider decisions do.
            return self.macro_replay.is_none()
                && (self.plugin_input_requires_presented_approval(*key)
                    || self.plugin_key_in_sequence(*key));
        }
        if self.merge_review_reads_keys() {
            return matches!(
                self.merge_input_route(*key),
                crate::keymap::ui::MergeInput::Scoped { .. }
            );
        }
        if self.list_layer_input_active()
            && self.list_input_action(*key)
                == Some(super::language_workflows::ListInputAction::ReturnToManager)
        {
            return false;
        }
        if let Some(accepts) = self.armed_menu_accepts(*key) {
            return accepts;
        }
        if self.list_input_active()
            && self
                .list_actions
                .iter()
                .any(|action| matches!(action, super::ListAction::LspTrust { .. }))
        {
            return self
                .list_key_binding(*key)
                .is_some_and(|binding| binding.runs(crate::command::EditorCommand::ListAccept));
        }
        if let Some(accepts) = self.confirmation_accepts(*key) {
            return accepts;
        }
        if key.code == KeyCode::Escape {
            return false;
        }
        key.code == KeyCode::Enter
            || (self.context_overlay_active() && key.code == KeyCode::Char('x'))
    }

    /// Whether `key` would accept the decision it reaches now. A key the system
    /// repeats accepts none of these, while a macro may. The decisions that
    /// refuse both check that themselves.
    pub(super) fn key_accepts_decision(&self, key: crate::input::KeyStroke) -> bool {
        // A pane preview reads every key first, and accepting it approves
        // nothing (`Owner::approves`).
        if self.pane_resize.is_some() || self.placement_preview.is_some() {
            return false;
        }
        self.armed_menu_accepts(key)
            .or_else(|| self.confirmation_accepts(key))
            .unwrap_or_else(|| self.merge_review_key_approves(key) || self.list_key_decides(key))
    }

    /// Whether `key` accepts the open confirmation, if one reads it.
    fn confirmation_accepts(&self, key: crate::input::KeyStroke) -> Option<bool> {
        use crate::keymap::ui::{Action, Owner};
        Some(match self.confirmation_ui_owner()? {
            Owner::TreeDestination => false,
            Owner::ListClose => self.control_action(Owner::ListClose, key) == Some(Action::Accept),
            Owner::TreeDelete => self.tree_delete_choice(key) == Some(true),
            Owner::FilesystemConfirmation => {
                self.confirmation_action(key) == Some(Action::Accept)
                    || self.filesystem_permanent_choice(key)
            }
            _ => self.confirmation_action(key) == Some(Action::Accept),
        })
    }

    /// Whether `key` confirms the menu's action, if that has asked for a
    /// second press.
    fn armed_menu_accepts(&self, key: crate::input::KeyStroke) -> Option<bool> {
        let owner = self.armed_menu_owner()?;
        Some(self.control_action(owner, key) == Some(crate::keymap::ui::Action::Accept))
    }

    /// The menu reading keys, if its action has asked for a second press.
    fn armed_menu_owner(&self) -> Option<crate::keymap::ui::Owner> {
        if !self.list_layer_input_active() {
            return None;
        }
        self.list_menu_ui_owner()
            .filter(|owner| self.menu_armed(*owner))
    }

    pub(crate) fn has_native_input_overlay(&self) -> bool {
        self.pane_resize.is_some()
            || self.placement_preview.is_some()
            || self.context_overlay_active()
            || self.plugins.provider_reload.is_some()
            || self.plugins.provider_overwrite.is_some()
            || self.picker.is_some()
            || self.fs_confirmation.is_some()
            || self.directory_tree_delete.is_some()
            || self.directory_tree_destination.is_some()
            || self.directory_reload_confirmation.is_some()
            || self.file_reload_confirmation.is_some()
            || self.list_close.is_some()
            || self.buffer_discard_confirmation.is_some()
            || self.git_discard_confirmation.is_some()
            || self.git_stash_confirmation.is_some()
            || self.merge_ui.review.is_some()
            || self.git_branch_switch.is_some()
            || self.git_branch_deletion.is_some()
            || self.git_pull_rebase.is_some()
            || self.git_worktree_removal.is_some()
            || self.list.is_some()
            || self.context_action_menu.is_some()
            || self.program_action_menu.is_some()
            || self.session_action_menu.is_some()
            || self.terminal_action_menu.is_some()
            || self.path_popup.is_some()
            || self.path_action_menu.is_some()
    }

    pub(crate) fn setting_choices_open(&self) -> bool {
        self.settings_view.is_some()
    }

    pub(crate) fn filesystem_confirmation_actions(&self) -> Vec<crate::snapshot::OverlayAction> {
        use crate::keymap::ui::{Action, Owner};
        use crate::snapshot::OverlayAction;
        if self.confirmation_ui_owner() != Some(Owner::FilesystemConfirmation) {
            return vec![];
        }
        let label = |action| {
            self.keymap.ui().compact_label_with_variables(
                Owner::FilesystemConfirmation,
                action,
                1,
                self.control_leader_applies(Owner::FilesystemConfirmation),
            )
        };
        let previous = label(Action::Previous);
        let next = label(Action::Next);
        let navigation = if previous == "Up" && next == "Down" {
            "↑/↓".into()
        } else {
            format!("{previous}/{next}")
        };
        let mut actions = vec![OverlayAction::new(
            label(Action::Accept),
            "apply with trash",
        )];
        let permanent = label(Action::AcceptPermanent);
        if permanent != "unbound" {
            actions.push(OverlayAction::new(
                permanent,
                "apply with permanent deletion",
            ));
        }
        actions.push(OverlayAction::new(navigation, "review operations"));
        actions.push(OverlayAction::new(label(Action::Cancel), "cancel"));
        actions
    }

    pub(super) fn status_confirmation(&mut self) {
        if let Some(confirmation) = self.confirmation_overlay() {
            self.status(confirmation.message);
        }
    }

    pub(super) fn confirmation_keys(&self) -> (String, String) {
        use crate::keymap::ui::{Action, Owner};
        let owner = self.confirmation_ui_owner().unwrap_or(Owner::Confirmation);
        let label = |action| {
            self.keymap.ui().compact_label_with_variables(
                owner,
                action,
                1,
                self.control_leader_applies(owner),
            )
        };
        let cancel = label(Action::Cancel);
        (
            label(Action::Accept),
            if cancel == "Esc" {
                "Escape".into()
            } else {
                cancel
            },
        )
    }

    pub(super) fn confirmation_message(&self, message: &str) -> String {
        let (accept, cancel) = self.confirmation_keys();
        format!("{message}\n{accept} confirms.\n{cancel} cancels.")
    }

    /// Describes the one pending yes/no decision without borrowing the status
    /// line. Service feedback and action echoes may change while a decision is
    /// open; its popup must continue to name the exact operation Enter accepts.
    fn confirmation_overlay(&self) -> Option<ConfirmationOverlay> {
        let (accept_key, cancel_key) = self.confirmation_keys();
        if let Some(confirmation) = &self.plugins.provider_overwrite
            && self.provider_ui_owner() == Some(crate::keymap::ui::Owner::ProviderOverwrite)
        {
            return Some(ConfirmationOverlay {
                title: "Overwrite remote document",
                accept: "overwrite remote document",
                message: confirmation.message(
                    &self.keymap.ui().compact_label(
                        crate::keymap::ui::Owner::ProviderOverwrite,
                        crate::keymap::ui::Action::Accept,
                        1,
                    ),
                    &{
                        let label = self.keymap.ui().compact_label(
                            crate::keymap::ui::Owner::ProviderOverwrite,
                            crate::keymap::ui::Action::Cancel,
                            1,
                        );
                        if label == "Esc" {
                            "Escape".into()
                        } else {
                            label
                        }
                    },
                ),
                input: None,
            });
        }
        if self.context_overlay_active()
            || self.plugins.input.is_some()
            || self.plugins.provider_reload.is_some()
            || self.session_inventory_open()
            || self.session_directory_chooser_open()
            || self.merge_ui.review.is_some()
            || self.directory_tree_delete.is_some()
            || self.directory_tree_destination.is_some()
            || self.fs_confirmation.is_some()
        {
            return None;
        }
        if let Some(confirmation) = &self.directory_reload_confirmation {
            return Some(ConfirmationOverlay {
                title: "Discard directory edits",
                accept: if confirmation.destination.is_some() {
                    "discard and open"
                } else {
                    "discard and refresh"
                },
                message: confirmation.message(&accept_key, &cancel_key),
                input: None,
            });
        }
        if let Some(confirmation) = &self.file_reload_confirmation {
            return Some(ConfirmationOverlay {
                title: "Reload file",
                accept: "reload and discard",
                message: confirmation.message(
                    self.buffers[confirmation.buffer]
                        .external_file_status()
                        .is_stale(),
                    self.keymap(),
                    &accept_key,
                    &cancel_key,
                ),
                input: None,
            });
        }
        if let Some(confirmation) = &self.git_discard_confirmation {
            return Some(ConfirmationOverlay {
                title: "Discard Git changes",
                accept: "discard changes",
                message: confirmation.message(&accept_key, &cancel_key),
                input: None,
            });
        }
        if let Some(confirmation) = &self.git_stash_confirmation {
            let (title, accept) = match &confirmation.mutation {
                StashMutation::Create { .. } => ("Create stash", "create stash"),
                StashMutation::Apply { .. } => ("Apply stash", "apply stash"),
                StashMutation::Drop { .. } => ("Drop stash", "drop stash"),
            };
            return Some(ConfirmationOverlay {
                title,
                accept,
                message: self.confirmation_message(&confirmation.message),
                input: None,
            });
        }
        if let Some(confirmation) = &self.git_branch_switch {
            return Some(ConfirmationOverlay {
                title: "Switch branch",
                accept: "switch branches",
                message: confirmation.action.message(&cancel_key),
                input: Some((confirmation.input.clone(), confirmation.cursor)),
            });
        }
        if let Some(confirmation) = &self.git_branch_deletion {
            return Some(ConfirmationOverlay {
                title: "Delete branch",
                accept: "delete branch",
                message: confirmation.message(&accept_key, &cancel_key),
                input: confirmation
                    .typed()
                    .then(|| (confirmation.input.clone(), confirmation.cursor)),
            });
        }
        if let Some(confirmation) = &self.git_pull_rebase {
            return Some(ConfirmationOverlay {
                title: "Replay commits",
                accept: "replay commits",
                message: confirmation.message(&accept_key, &cancel_key),
                input: None,
            });
        }
        if let Some(confirmation) = &self.git_worktree_removal {
            return Some(ConfirmationOverlay {
                title: "Remove worktree",
                accept: "remove worktree",
                message: confirmation.message(&accept_key, &cancel_key),
                input: confirmation
                    .typed()
                    .then(|| (confirmation.input.clone(), confirmation.cursor)),
            });
        }
        if let Some(buffer) = self.buffer_discard_confirmation {
            let name = self
                .buffers
                .get(buffer)
                .map_or_else(|| "buffer".to_owned(), Buffer::display_name);
            return Some(ConfirmationOverlay {
                title: "Discard buffer changes",
                accept: "discard changes",
                message: self.confirmation_message(&format!("Discard changes to {name}?")),
                input: None,
            });
        }
        let armed = self.armed_menu_owner();
        if let Some(menu) = &self.terminal_action_menu
            && armed == Some(crate::keymap::ui::Owner::TerminalActions)
            && menu.selected_action() == Some(super::TerminalAction::ForceKill)
            && let Some(session) = self.terminals.get(menu.id).filter(|session| session.live())
        {
            return Some(ConfirmationOverlay {
                title: "Force kill terminal",
                accept: "force kill",
                message: format!(
                    "Force kill {}{} and discard its retained output?\nThe terminal process group will be killed. Unsaved work in the program will be lost.\n{} confirms.\n{} cancels.",
                    session.display_name(),
                    session
                        .number()
                        .map_or_else(String::new, |number| format!(" (#{number})")),
                    self.keymap.ui().label(
                        crate::keymap::ui::Owner::TerminalActions,
                        crate::keymap::ui::Action::Accept
                    ),
                    self.keymap
                        .ui()
                        .dismissal_label(crate::keymap::ui::Owner::TerminalActions),
                ),
                input: None,
            });
        }
        #[cfg(any(unix, windows))]
        if let Some(menu) = &self.session_action_menu
            && armed == Some(crate::keymap::ui::Owner::SessionActions)
            && menu.selected_action() == Some(super::SessionAction::ForceClose)
            && let Ok(Some(index)) = self.workspace_row_index(&menu.selection)
            && let Some(row) = self.workspace_rows.get(index).filter(|row| row.running)
        {
            use crate::keymap::ui::{Action, Owner};
            let ui = self.keymap.ui();
            return Some(ConfirmationOverlay {
                title: "Force close session",
                accept: "force close",
                message: format!(
                    "Force close {} ({})?\nThis discards its unsaved buffers, ends its live terminals, and drops commands waiting for an edit.\n{} confirms.\n{} cancels.",
                    row.display_name(),
                    row.project_root.display(),
                    ui.label(Owner::SessionActions, Action::Accept),
                    ui.dismissal_label(Owner::SessionActions),
                ),
                input: None,
            });
        }
        None
    }

    pub(crate) fn native_prompt_input_rejected(&self) -> bool {
        self.rejected_prompt_input().is_some()
    }

    /// Why the open text input refused what was last sent to it.
    fn rejected_prompt_input(&self) -> Option<&'static str> {
        self.prompt_input_error
            .filter(|_| self.has_single_line_text_input())
    }

    /// Whether an open merge review is the overlay that keys and text go to.
    /// Drawing and dispatch both ask this, so the two cannot disagree. The
    /// overlays named here come before it, and it comes before all others.
    ///
    /// Four things without an overlay also take keys first, and keep them from
    /// the review: a pane resize or placement preview, which replaces the whole
    /// frame, and a macro replay or describe-key capture, which leaves the
    /// review on screen. A plugin's question closes once a review has opened.
    pub(crate) fn merge_review_reads_keys(&self) -> bool {
        self.merge_ui.review.is_some()
            && !self.context_overlay_active()
            && !self.session_inventory_open()
            && !self.session_directory_chooser_open()
    }

    /// Captures every application overlay without leaking live application
    /// state to a frontend. The rows are bounded so a client snapshot cannot
    /// grow with an unbounded result set.
    pub fn overlay_snapshots(&self) -> Vec<crate::snapshot::OverlaySnapshot> {
        use crate::snapshot::{
            OverlayAction, OverlayIdentity, OverlayInput, OverlayKind, OverlayLayout,
            OverlayPreview, OverlayPurpose, OverlayRow, OverlaySnapshot,
        };

        const ROW_LIMIT: usize = 512;
        fn bounded(
            kind: OverlayKind,
            title: impl Into<String>,
            query: impl Into<String>,
            rows: Vec<OverlayRow>,
            selected: Option<usize>,
            message: Option<String>,
        ) -> OverlaySnapshot {
            let total_rows = rows.len();
            let row_offset = selected
                .map(|selected| selected.saturating_sub(ROW_LIMIT / 2))
                .unwrap_or_default()
                .min(total_rows.saturating_sub(ROW_LIMIT));
            let rows = rows
                .into_iter()
                .skip(row_offset)
                .take(ROW_LIMIT)
                .collect::<Vec<_>>();
            let (purpose, input, layout, actions) = match kind {
                OverlayKind::GitMergeReview => (
                    OverlayPurpose::Confirmation,
                    OverlayInput::None,
                    OverlayLayout::GitMergeReview,
                    vec![],
                ),
                OverlayKind::FilesystemConfirmation => (
                    OverlayPurpose::Confirmation,
                    OverlayInput::None,
                    OverlayLayout::Standard,
                    vec![
                        OverlayAction::new("Enter", "apply with trash"),
                        OverlayAction::new("P", "apply with permanent deletion"),
                        OverlayAction::new("↑/↓", "review operations"),
                        OverlayAction::new("Esc", "cancel"),
                    ],
                ),
                OverlayKind::FilePicker => (
                    OverlayPurpose::Picker,
                    OverlayInput::Filter,
                    OverlayLayout::Preview,
                    vec![
                        OverlayAction::new("Enter", "open"),
                        OverlayAction::new("Ctrl-t", "toggle preview"),
                        OverlayAction::new("Esc", "cancel"),
                    ],
                ),
                OverlayKind::ResultList => (
                    OverlayPurpose::Picker,
                    OverlayInput::Filter,
                    OverlayLayout::Standard,
                    vec![OverlayAction::new("Esc", "cancel")],
                ),
                OverlayKind::BufferActions | OverlayKind::ProgramActions => (
                    OverlayPurpose::Choice,
                    OverlayInput::None,
                    OverlayLayout::Standard,
                    vec![
                        OverlayAction::new("Enter", "run"),
                        OverlayAction::new("Esc", "cancel"),
                    ],
                ),
                OverlayKind::Confirmation => (
                    OverlayPurpose::Confirmation,
                    OverlayInput::None,
                    OverlayLayout::Standard,
                    vec![
                        OverlayAction::new("Enter", "confirm"),
                        OverlayAction::new("Esc", "cancel"),
                    ],
                ),
                // A completing prompt keeps the interaction line, so the
                // palette and the program hints publish no input of their
                // own. Saying `Text` here drew the typed value a second time
                // inside the box an attached client renders.
                OverlayKind::CommandPalette => (
                    OverlayPurpose::CommandPalette,
                    OverlayInput::None,
                    OverlayLayout::Standard,
                    vec![
                        OverlayAction::new("Enter", "accept"),
                        OverlayAction::new("Esc", "cancel"),
                    ],
                ),
                OverlayKind::PathCompletion => (
                    OverlayPurpose::Context,
                    OverlayInput::None,
                    OverlayLayout::Bottom,
                    vec![
                        OverlayAction::new("↑/↓", "select"),
                        OverlayAction::new("Tab", "complete"),
                    ],
                ),
                OverlayKind::ProgramHints => (
                    OverlayPurpose::Picker,
                    OverlayInput::None,
                    OverlayLayout::Standard,
                    vec![
                        OverlayAction::new("Enter", "open"),
                        OverlayAction::new("Tab", "actions"),
                        OverlayAction::new("Esc", "cancel"),
                    ],
                ),
                OverlayKind::Path | OverlayKind::PathActions => (
                    OverlayPurpose::Info,
                    OverlayInput::None,
                    OverlayLayout::Standard,
                    Vec::new(), // Filled from the effective owning UI map below.
                ),
                OverlayKind::Prompt => (
                    OverlayPurpose::Input,
                    OverlayInput::Text,
                    OverlayLayout::Setting,
                    vec![
                        OverlayAction::new("Enter", "save"),
                        OverlayAction::new("Esc", "cancel"),
                    ],
                ),
                OverlayKind::Completion => (
                    OverlayPurpose::Context,
                    OverlayInput::None,
                    OverlayLayout::Anchored,
                    Vec::new(),
                ),
                OverlayKind::Signature | OverlayKind::Hover => (
                    OverlayPurpose::Context,
                    OverlayInput::None,
                    OverlayLayout::Anchored,
                    vec![OverlayAction::new("any key", "dismiss")],
                ),
                OverlayKind::KeyHints => (
                    OverlayPurpose::Context,
                    OverlayInput::None,
                    OverlayLayout::Bottom,
                    vec![OverlayAction::new("Esc", "dismiss")],
                ),
            };
            OverlaySnapshot {
                kind,
                purpose,
                input,
                layout,
                legend: Vec::new(),
                actions,
                title: title.into(),
                query: query.into(),
                query_placeholder: String::new(),
                column_header: None,
                selected: selected
                    .filter(|selected| *selected < total_rows)
                    .map(|selected| selected - row_offset),
                scroll_anchor: selected.filter(|selected| *selected < total_rows),
                row_offset,
                rows,
                message,
                omitted_rows: total_rows.saturating_sub(ROW_LIMIT),
                total_rows,
                query_cursor: None,
                show_preview: false,
                preview_title: None,
                preview: None,
            }
        }
        fn row(
            identity: impl Into<OverlayIdentity>,
            label: impl Into<String>,
            detail: impl Into<String>,
        ) -> OverlayRow {
            OverlayRow {
                heading: false,
                identity: identity.into(),
                label: label.into(),
                detail: detail.into(),
                trailing_detail: String::new(),
                available: true,
                dimmed: false,
                muted: Vec::new(),
                emphasis: Vec::new(),
                detail_emphasis: Vec::new(),
                tints: Vec::new(),
                elide_from: None,
            }
        }
        /// Footer for path hints while Enter would finish an unfinished
        /// path rather than submit it.
        fn enter_completes_path_actions() -> Vec<OverlayAction> {
            vec![
                OverlayAction::new("↑/↓", "select"),
                OverlayAction::new("Tab/Enter", "complete"),
            ]
        }
        /// Rows for a completing prompt's path assistance.
        ///
        /// A row shows the entry's own name, because the base it sits under
        /// is already on the interaction line one row below; repeating that
        /// base on every row said the same thing as many times as there were
        /// entries. The identity keeps the complete spelling, so what Tab
        /// inserts does not change with what the row shows.
        fn path_hint_rows(hints: &[crate::app::PathHint]) -> Vec<OverlayRow> {
            hints
                .iter()
                .map(|hint| {
                    // The resolved path is worth a column only where it says
                    // something the typed spelling does not: where `~` or a
                    // relative prefix was expanded. Against an absolute
                    // spelling it is the row's own name with the base back in
                    // front of it, which is what the row stopped showing.
                    let resolved = if Path::new(&hint.detail)
                        == Path::new(hint.value.trim_end_matches(is_path_separator))
                    {
                        String::new()
                    } else {
                        format!(" · {}", hint.detail)
                    };
                    row(
                        hint.value.clone(),
                        hint.name.clone(),
                        format!(
                            "{}{resolved}",
                            if hint.is_directory {
                                "directory"
                            } else {
                                "file"
                            }
                        ),
                    )
                })
                .collect()
        }

        if let Some(overlay) = self.context_overlay() {
            return vec![overlay];
        }
        let mut overlays = Vec::new();
        if let Some(mut review) = self.merge_review_snapshot() {
            // Nothing may cover the review a key would answer.
            if self.merge_review_reads_keys() {
                if let Some(message) = self.rejected_prompt_input() {
                    explain_rejected_input(&mut review, message);
                }
                return vec![review];
            }
            overlays.push(review);
        }
        if let Some(reload) = &self.plugins.provider_reload {
            let mut overlay = bounded(
                OverlayKind::ResultList,
                "Reload remote document",
                "",
                vec![
                    row(
                        "reload",
                        "Reload remote text",
                        "Replace local text as one undoable change",
                    ),
                    row(
                        "keep",
                        "Keep local edits and use remote baseline",
                        "Keep local text; future saves use the remote version",
                    ),
                    row(
                        "cancel",
                        "Cancel",
                        "Keep the current text and accepted baseline",
                    ),
                ],
                Some(reload.selected),
                Some(format!(
                    "Choose how to reload {}. No remote write is performed.",
                    reload.label
                )),
            );
            overlay.purpose = OverlayPurpose::Choice;
            overlay.input = OverlayInput::None;
            use crate::keymap::ui::{Action, Owner};
            let label = |action| {
                self.keymap
                    .ui()
                    .compact_label(Owner::ProviderReload, action, 2)
            };
            let select =
                if label(Action::Previous) == "Up/BackTab" && label(Action::Next) == "Down/Tab" {
                    "↑/↓ or Tab".into()
                } else {
                    format!("{}/{}", label(Action::Previous), label(Action::Next))
                };
            overlay.actions = vec![
                OverlayAction::new(select, "select"),
                OverlayAction::new(label(Action::Accept), "choose"),
                OverlayAction::new(
                    self.keymap
                        .ui()
                        .compact_label(Owner::ProviderReload, Action::Cancel, 1),
                    "cancel",
                ),
            ];
            overlays.push(overlay);
        }
        if let Some(confirmation) = &self.fs_confirmation
            && self.confirmation_ui_owner()
                == Some(crate::keymap::ui::Owner::FilesystemConfirmation)
        {
            let mut overlay = bounded(
                OverlayKind::FilesystemConfirmation,
                format!(
                    "Filesystem plan{} · {}",
                    if self.running_as_root() {
                        " · as root"
                    } else {
                        ""
                    },
                    confirmation.plan.root().display()
                ),
                "",
                confirmation
                    .plan
                    .lines()
                    .into_iter()
                    .enumerate()
                    .map(|(index, line)| row(index, line, ""))
                    .collect(),
                Some(confirmation.selected),
                None,
            );
            overlay.actions = self.filesystem_confirmation_actions();
            overlay.message = Some(
                overlay
                    .actions
                    .iter()
                    .filter(|a| a.label != "review operations")
                    .map(|a| {
                        format!(
                            "{} {}",
                            a.key_hint,
                            match a.label.as_str() {
                                "apply with trash" => "apply",
                                "apply with permanent deletion" => "permanently delete",
                                _ => "cancel",
                            }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
            overlays.push(overlay);
        }
        if let Some(picker) = &self.picker {
            use crate::keymap::ui::Action;
            let owner = self.picker_ui_owner();
            let label = |action| {
                self.keymap
                    .ui()
                    .label_with_variables(owner, action, picker.query.is_empty())
            };
            if let Some(finder) = &self.finder {
                // The header carries paced counts instead of saying whether a
                // scan is running: a word that appears and goes on every
                // keystroke is a blink rather than something to read.
                let (found, candidates) = self.picker_progress_counts();
                let finder_status = if let Some(error) = picker.error.as_ref() {
                    Some(format!("Scan failed: {error}"))
                } else {
                    let mut parts = Vec::new();
                    if picker.skipped > 0 {
                        parts.push(format!("{} skipped", picker.skipped));
                    }
                    if picker.limited || finder.limited {
                        parts.push("result limit reached".to_owned());
                    }
                    (!parts.is_empty()).then(|| parts.join(" · "))
                };
                let total_rows = finder.matches.len();
                let row_offset = finder
                    .selected
                    .saturating_sub(ROW_LIMIT / 2)
                    .min(total_rows.saturating_sub(ROW_LIMIT));
                let mut snapshot = bounded(
                    OverlayKind::FilePicker,
                    format!(
                        "Finder · {}{} · {found}/{candidates} matched",
                        finder.mode.title(),
                        picker
                            .scope_label(&self.project_root)
                            .map_or(String::new(), |scope| format!(" · {scope}"))
                    ),
                    picker.query.clone(),
                    finder
                        .matches
                        .iter()
                        .skip(row_offset)
                        .take(ROW_LIMIT)
                        .filter_map(|found| match found.source {
                            FinderMatchSource::File(entry) => {
                                let entry = finder.file_entry(picker, entry)?;
                                let identity = format!(
                                    "{}:{}",
                                    entry.path.display(),
                                    entry.row.map_or(0, |row| row + 1)
                                );
                                let mut row = row(identity, entry.label(), "");
                                row.emphasis = entry.match_positions_in_label(&found.emphasis);
                                Some(row)
                            }
                            FinderMatchSource::Resource(item) => {
                                let item = finder.items.get(item)?;
                                let identity = format!("resource:{:?}", item.target);
                                let mut row =
                                    row(identity, item.label.clone(), item.detail.clone());
                                row.emphasis = found.emphasis.clone();
                                row.detail_emphasis = found.detail_emphasis.clone();
                                Some(row)
                            }
                        })
                        .collect(),
                    (!finder.matches.is_empty()).then_some(finder.selected - row_offset),
                    finder_status,
                );
                snapshot.row_offset = row_offset;
                snapshot.total_rows = total_rows;
                snapshot.omitted_rows = total_rows.saturating_sub(ROW_LIMIT);
                snapshot.scroll_anchor = (!finder.matches.is_empty()).then_some(finder.selected);
                snapshot.query_cursor = Some(picker.query_cursor);
                snapshot.query_placeholder = finder.mode.query_placeholder().to_owned();
                snapshot.layout = OverlayLayout::Preview;
                snapshot.actions = if picker.ranking && !self.held_rank_releases_rows() {
                    Vec::new()
                } else {
                    vec![OverlayAction::new(label(Action::Accept), "open")]
                };
                if matches!(finder.selected_target(picker), Some(FinderTarget::File(_))) {
                    snapshot.actions.push(OverlayAction::new(
                        label(Action::SplitHorizontal),
                        "open file horizontally",
                    ));
                    snapshot.actions.push(OverlayAction::new(
                        label(Action::SplitVertical),
                        "open file vertically",
                    ));
                }
                snapshot.actions.push(OverlayAction::new(
                    label(Action::ToggleMode),
                    if finder.mode == crate::finder::FinderMode::Names {
                        "contents"
                    } else {
                        "names"
                    },
                ));
                snapshot.actions.push(OverlayAction::new(
                    label(Action::TogglePreview),
                    "toggle preview",
                ));
                snapshot
                    .actions
                    .push(OverlayAction::new(label(Action::Cancel), "cancel"));
                snapshot.show_preview = picker.show_preview;
                if let Some(item) = finder.selected_item() {
                    snapshot.preview_title = Some(match item.kind {
                        ResourceKind::Buffer => "Contents".to_owned(),
                        ResourceKind::Terminal => "Output".to_owned(),
                    });
                    snapshot.preview = Some(self.finder_terminal_preview().map_or_else(
                        || file_overlay_preview(finder.selected_preview()),
                        OverlayPreview::Terminal,
                    ));
                } else {
                    snapshot.preview_title = Some("Preview".to_owned());
                    snapshot.preview = Some(file_overlay_preview(picker.preview.as_ref()));
                }
                overlays.push(snapshot);
            } else {
                let total_rows = picker.matches.len();
                let row_offset = picker
                    .selected
                    .saturating_sub(ROW_LIMIT / 2)
                    .min(total_rows.saturating_sub(ROW_LIMIT));
                let (found, candidates) = self.picker_progress_counts();
                let mut snapshot = bounded(
                    OverlayKind::FilePicker,
                    if self.finder.is_some() {
                        format!(
                            "Finder · Files · {} · {found}/{candidates} matched",
                            picker.root.display()
                        )
                    } else {
                        format!(
                            "{} · {} · {found}/{candidates} matched",
                            picker.kind.title(),
                            picker.root.display()
                        )
                    },
                    picker.query.clone(),
                    picker
                        .matches
                        .iter()
                        .skip(row_offset)
                        .take(ROW_LIMIT)
                        .filter_map(|found| picker.view(found.entry).map(|entry| (found, entry)))
                        .map(|(found, entry)| {
                            let label = entry.label();
                            let identity = format!(
                                "{}:{}",
                                entry.path.display(),
                                entry.row.map_or(0, |row| row + 1)
                            );
                            let mut row = row(identity, label, "");
                            row.emphasis = entry.match_positions_in_label(&found.positions);
                            row
                        })
                        .collect(),
                    (!picker.matches.is_empty()).then_some(picker.selected - row_offset),
                    picker.error.clone(),
                );
                snapshot.actions = vec![
                    OverlayAction::new(label(Action::Accept), "open"),
                    OverlayAction::new(label(Action::TogglePreview), "toggle preview"),
                    OverlayAction::new(label(Action::Cancel), "cancel"),
                ];
                snapshot.row_offset = row_offset;
                snapshot.total_rows = total_rows;
                snapshot.omitted_rows = total_rows.saturating_sub(ROW_LIMIT);
                snapshot.scroll_anchor = (!picker.matches.is_empty()).then_some(picker.selected);
                snapshot.query_cursor = Some(picker.query_cursor);
                snapshot.query_placeholder = picker.kind.query_placeholder().to_owned();
                snapshot.show_preview = picker.show_preview;
                snapshot.preview_title = Some("Preview".to_owned());
                snapshot.preview = Some(file_overlay_preview(picker.preview.as_ref()));
                if picker.ranking && !self.held_rank_releases_rows() {
                    snapshot.actions = vec![
                        OverlayAction::new(label(Action::TogglePreview), "toggle preview"),
                        OverlayAction::new(label(Action::Cancel), "cancel"),
                    ];
                }
                if self.finder.is_some() {
                    snapshot.actions.insert(
                        1,
                        OverlayAction::new(label(Action::ToggleMode), "buffers + terminals"),
                    );
                }
                overlays.push(snapshot);
            }
        }
        if let Some(picker) = &self.list {
            use crate::command::EditorCommand;
            let visible = picker.visible_indices();
            let report = picker.purpose == ListPurpose::Report;
            let report_offset = picker.report_offset.min(visible.len().saturating_sub(1));
            let displayed = picker.display_rows();
            let total_rows = displayed.len();
            let selected = (!report).then(|| picker.selected_display_index()).flatten();
            let row_offset = if report {
                report_offset
            } else {
                selected
                    .unwrap_or_default()
                    .saturating_sub(ROW_LIMIT / 2)
                    .min(total_rows.saturating_sub(ROW_LIMIT))
            };
            // Select the window before cloning strings or calculating fuzzy
            // emphasis: offscreen rows need only their lightweight identities.
            let rows = displayed
                .into_iter()
                .enumerate()
                .skip(row_offset)
                .take(ROW_LIMIT)
                .map(|(position, display)| {
                    let crate::picker::ListDisplayRow::Item(item) = display else {
                        let crate::picker::ListDisplayRow::Section(label) = display else {
                            unreachable!()
                        };
                        let mut heading = row(usize::MAX - position, label, "");
                        heading.heading = true;
                        return heading;
                    };
                    let mut row = row(item.index, item.label.clone(), item.detail.clone());
                    row.trailing_detail = item.trailing_detail.clone();
                    row.dimmed = item.is_dimmed();
                    row.tints = item.tints.clone();
                    row.elide_from = item.elide_from;
                    if picker.has_preview() || item.resource().is_some() {
                        row.emphasis = picker.item_label_emphasis(item);
                        row.detail_emphasis = picker.item_detail_emphasis(item);
                    }
                    row
                })
                .collect::<Vec<_>>();
            let mut snapshot = bounded(
                OverlayKind::ResultList,
                picker.title.clone(),
                picker.filter.clone(),
                rows,
                selected.map(|selected| selected - row_offset),
                None,
            );
            snapshot.row_offset = row_offset;
            snapshot.total_rows = total_rows;
            snapshot.omitted_rows = total_rows.saturating_sub(snapshot.rows.len());
            snapshot.scroll_anchor = selected;
            if self
                .list_actions
                .iter()
                .any(|action| matches!(action, super::ListAction::LspTrust { .. }))
            {
                // The execution warning must remain visible when a narrow
                // pane cannot show the optional preview column.
                snapshot.message = Some(match &self.lsp_trust_error {
                    Some(error) => {
                        let summary = error.split(':').next().unwrap_or(error);
                        format!("{summary}\nLSP may execute project code")
                    }
                    None => "LSP may execute project code".to_owned(),
                });
            }
            snapshot.purpose = match picker.purpose {
                ListPurpose::Picker => OverlayPurpose::Picker,
                ListPurpose::Choice => OverlayPurpose::Choice,
                ListPurpose::Manager => OverlayPurpose::Manager,
                ListPurpose::Report => OverlayPurpose::Report,
            };
            if picker.purpose == ListPurpose::Report {
                snapshot.selected = None;
                snapshot.scroll_anchor = (total_rows > 0).then_some(report_offset);
                snapshot.row_offset = report_offset;
                snapshot.total_rows = total_rows;
                snapshot.omitted_rows = total_rows.saturating_sub(snapshot.rows.len());
            }
            snapshot.input = if picker.accepts_filter_input() {
                OverlayInput::Filter
            } else {
                OverlayInput::None
            };
            snapshot.query_placeholder = picker.query_placeholder().to_owned();
            snapshot.column_header =
                picker
                    .column_header
                    .as_ref()
                    .map(|header| crate::snapshot::OverlayColumnHeader {
                        label: header.label.clone(),
                        detail: header.detail.clone(),
                        trailing_detail: header.trailing_detail.clone(),
                    });
            snapshot.layout = if self.settings_view.is_some() {
                OverlayLayout::SettingChoice
            } else if picker.has_preview() {
                OverlayLayout::Preview
            } else {
                OverlayLayout::Standard
            };
            if let Some(actions) = self.session_navigation_actions() {
                snapshot.actions = actions;
                snapshot.legend = self.list_legend();
            } else {
                snapshot.actions.clear();
                if picker.has_tags() {
                    snapshot.actions.push(OverlayAction::new(
                        self.list_action_keys(EditorCommand::ListOpenActions),
                        picker.tag_label(),
                    ));
                }
                if let Some(action) = &picker.primary_action {
                    snapshot.actions.push(OverlayAction::new(
                        self.list_action_keys(EditorCommand::ListAccept),
                        action,
                    ));
                }
                if let Some((key, action)) = &picker.secondary_action {
                    snapshot.actions.push(OverlayAction::new(
                        if key == "Tab" {
                            self.list_action_keys(EditorCommand::ListOpenActions)
                        } else {
                            key.clone()
                        },
                        action,
                    ));
                }
                if let Some(keys) = self.plugin_manager_return_keys() {
                    snapshot.actions.push(OverlayAction::new(keys, "back"));
                }
                if picker.purpose == ListPurpose::Report {
                    snapshot
                        .actions
                        .push(OverlayAction::new(self.list_scroll_keys(), "scroll"));
                    if let Some(keys) = self.list_close_keys() {
                        snapshot.actions.push(OverlayAction::new(keys, "dismiss"));
                    }
                } else if picker.has_key_legend() {
                    // Everything past the keys needed to use the list at all is
                    // the legend's to name.
                    if let Some(keys) = self.list_close_keys() {
                        snapshot.actions.push(OverlayAction::new(keys, "close"));
                    }
                    snapshot.legend = self.list_legend();
                } else {
                    if picker.has_preview() {
                        snapshot.actions.push(OverlayAction::new(
                            self.list_action_keys(EditorCommand::ListTogglePreview),
                            "toggle preview",
                        ));
                    }
                    if let Some(keys) = self.list_close_keys() {
                        snapshot.actions.push(OverlayAction::new(keys, "cancel"));
                    }
                }
            }
            if picker.has_preview() {
                snapshot.show_preview = picker.show_preview;
                snapshot.preview_title = picker.preview_title().map(str::to_owned);
                snapshot.preview = self
                    .list_terminal_preview()
                    .map(OverlayPreview::Terminal)
                    .or_else(|| {
                        picker
                            .selected_preview()
                            .map(|preview| OverlayPreview::MatchedText {
                                lines: preview.split('\n').map(str::to_owned).collect(),
                                emphasis: picker.selected_preview_emphasis(),
                            })
                    });
            }
            overlays.push(snapshot);
        }
        if let Some(menu) = &self.context_action_menu {
            let mut snapshot = bounded(
                OverlayKind::BufferActions,
                format!("Actions · {}", self.active_buffer().display_name()),
                "",
                context_action_rows(&menu.actions, &self.command_capabilities(), |key| {
                    self.control_lookup(crate::keymap::ui::Owner::ContextActions, key)
                        .is_some()
                }),
                Some(menu.selected),
                None,
            );
            snapshot.actions = menu_action_hints(
                self.keymap.ui(),
                crate::keymap::ui::Owner::ContextActions,
                "run",
                "cancel",
            );
            overlays.push(snapshot);
        }
        if let Some(popup) = &self.path_popup {
            let (kind, rows, selected) = match &self.path_action_menu {
                Some(menu) => (
                    OverlayKind::PathActions,
                    menu.actions
                        .iter()
                        .map(|action| {
                            // The key its table gives the target, if any.
                            let key = self
                                .keymap
                                .ui()
                                .shortest_spelling(
                                    crate::keymap::ui::Owner::PathActions,
                                    action.action(),
                                )
                                .unwrap_or_default();
                            row(action.identity(), key, action.label())
                        })
                        .collect(),
                    Some(menu.selected),
                ),
                None => (OverlayKind::Path, Vec::new(), None),
            };
            let mut snapshot = bounded(kind, "Path", "", rows, selected, Some(popup.path.clone()));
            use crate::keymap::ui::{Action, Owner};
            snapshot.actions = if self.path_action_menu.is_some() {
                menu_action_hints(self.keymap.ui(), Owner::PathActions, "copy", "back")
            } else {
                vec![
                    OverlayAction::new(
                        self.keymap.ui().label(Owner::Path, Action::OpenActions),
                        "actions",
                    ),
                    OverlayAction::new(
                        self.keymap.ui().label(Owner::Path, Action::Cancel),
                        "close",
                    ),
                ]
            };
            overlays.push(snapshot);
        }
        if let Some(menu) = &self.buffer_action_menu {
            let mut snapshot = bounded(
                OverlayKind::BufferActions,
                self.buffers
                    .get(menu.buffer)
                    .map_or_else(|| "Buffer actions".to_owned(), Buffer::display_name),
                "",
                menu.actions
                    .iter()
                    .map(|action| row(action.label(), action.label(), ""))
                    .collect(),
                Some(menu.selected),
                None,
            );
            snapshot.actions = menu_action_hints(
                self.keymap.ui(),
                crate::keymap::ui::Owner::BufferActions,
                "choose",
                "back",
            );
            overlays.push(snapshot);
        }
        #[cfg(any(unix, windows))]
        if let Some(menu) = &self.session_action_menu {
            let capabilities = self.command_capabilities();
            let mut rows = Vec::new();
            let mut selected = None;
            for (index, action) in menu.actions.iter().enumerate() {
                let mut result = row(
                    action.label().to_ascii_lowercase(),
                    action.label(),
                    action.description(),
                );
                if let Some(target) = action.manager_target() {
                    // The row actions end where the manager's own begin; a
                    // heading keeps the two from reading as one list about
                    // the selected session.
                    if !rows
                        .iter()
                        .any(|row: &crate::snapshot::OverlayRow| row.heading)
                    {
                        let mut heading = row("manager", "Manager", "");
                        heading.heading = true;
                        rows.push(heading);
                    }
                    if let Some(binding) = self
                        .keymap
                        .bindings_for_scope(Mode::List, BindingScope::SessionManager)
                        .find(|binding| self.list_binding_action(binding) == Some(target))
                    {
                        result.trailing_detail = binding.sequence.to_string();
                    }
                    let unavailable = target
                        .id()
                        .platform_unavailable()
                        .map(str::to_owned)
                        .or_else(|| {
                            let capability = target.id().capability()?;
                            capabilities
                                .capability_availability(capability)
                                .reason()
                                .map(str::to_owned)
                        });
                    if let Some(reason) = unavailable {
                        result.available = false;
                        result.detail = reason;
                    }
                }
                if index == menu.selected {
                    selected = Some(rows.len());
                }
                rows.push(result);
            }
            let mut snapshot = bounded(
                OverlayKind::BufferActions,
                self.workspace_row_index(&menu.selection)
                    .ok()
                    .flatten()
                    .and_then(|index| self.workspace_rows.get(index))
                    .map_or_else(|| "Session actions".to_owned(), WorkspaceRow::display_name),
                "",
                rows,
                selected,
                None,
            );
            snapshot.actions = menu_action_hints(
                self.keymap.ui(),
                crate::keymap::ui::Owner::SessionActions,
                "choose",
                "back",
            );
            overlays.push(snapshot);
        }
        if let Some(menu) = &self.terminal_action_menu {
            let mut snapshot = bounded(
                OverlayKind::BufferActions,
                self.terminals.get(menu.id).map_or_else(
                    || "Terminal actions".to_owned(),
                    |session| format!("Terminal actions · {}", session.display_name()),
                ),
                "",
                menu.actions
                    .iter()
                    .map(|action| {
                        let mut result = row(
                            action.label().to_ascii_lowercase(),
                            action.label(),
                            action.description(),
                        );
                        if *action == super::TerminalAction::Show && self.navigator_open() {
                            result.label = "Bring into active pane".to_owned();
                        }
                        if *action == super::TerminalAction::ForceKill
                            && !self
                                .terminals
                                .get(menu.id)
                                .is_some_and(|session| session.live())
                        {
                            result.available = false;
                            result.detail = "Terminal is no longer running".to_owned();
                        }
                        if *action == super::TerminalAction::CloseExited
                            && !self.terminals.iter().any(|terminal| !terminal.live())
                        {
                            result.available = false;
                            result.detail = "No exited terminals to close".to_owned();
                        }
                        if *action == super::TerminalAction::OpenSessionDirectory {
                            let reason = if !self.persistent_session {
                                Some("Needs mux mode")
                            } else if self
                                .terminals
                                .get(menu.id)
                                .and_then(|terminal| terminal.reported_directory())
                                .is_none()
                            {
                                Some("Terminal has not reported a validated directory (OSC 7)")
                            } else {
                                None
                            };
                            if let Some(reason) = reason {
                                result.available = false;
                                result.detail = reason.to_owned();
                            }
                        }
                        result
                    })
                    .collect(),
                Some(menu.selected),
                None,
            );
            snapshot.actions = menu_action_hints(
                self.keymap.ui(),
                crate::keymap::ui::Owner::TerminalActions,
                "choose",
                "back",
            );
            overlays.push(snapshot);
        }

        if let Some(close) = &self.list_close {
            let mut overlay = bounded(
                OverlayKind::BufferActions,
                close.title(),
                "",
                close
                    .labels()
                    .iter()
                    .map(|label| row("", *label, ""))
                    .collect(),
                Some(close.selected),
                Some(close.message.clone()),
            );
            overlay.actions = menu_action_hints(
                self.keymap.ui(),
                crate::keymap::ui::Owner::ListClose,
                "choose",
                "cancel",
            );
            overlays.push(overlay);
        }
        if let Some(confirmation) = self.confirmation_overlay() {
            let typed_input = confirmation.input.clone();
            let mut overlay = bounded(
                OverlayKind::Confirmation,
                confirmation.title,
                typed_input
                    .as_ref()
                    .map_or_else(String::new, |(input, _)| input.clone()),
                Vec::new(),
                None,
                Some(confirmation.message),
            );
            overlay.actions = vec![
                OverlayAction::new(
                    "Enter",
                    if typed_input.is_some() {
                        "confirm exact text"
                    } else {
                        confirmation.accept
                    },
                ),
                OverlayAction::new("Esc", "cancel"),
            ];
            if self.provider_ui_owner() == Some(crate::keymap::ui::Owner::ProviderOverwrite) {
                use crate::keymap::ui::{Action, Owner};
                overlay.actions = vec![
                    OverlayAction::new(
                        self.keymap
                            .ui()
                            .compact_label(Owner::ProviderOverwrite, Action::Accept, 1),
                        confirmation.accept,
                    ),
                    OverlayAction::new(
                        self.keymap
                            .ui()
                            .compact_label(Owner::ProviderOverwrite, Action::Cancel, 1),
                        "cancel",
                    ),
                ];
            }
            if let Some(owner) = self.confirmation_ui_owner() {
                use crate::keymap::ui::Action;
                let label = |action| {
                    self.keymap.ui().compact_label_with_variables(
                        owner,
                        action,
                        1,
                        self.control_leader_applies(owner),
                    )
                };
                overlay.actions = vec![
                    OverlayAction::new(
                        label(Action::Accept),
                        if typed_input.is_some() {
                            "confirm exact text"
                        } else {
                            confirmation.accept
                        },
                    ),
                    OverlayAction::new(label(Action::Cancel), "cancel"),
                ];
            }
            if let Some(owner) = self.armed_menu_owner() {
                let ui = self.keymap.ui();
                overlay.actions = vec![
                    OverlayAction::new(
                        ui.label(owner, crate::keymap::ui::Action::Accept),
                        confirmation.accept,
                    ),
                    OverlayAction::new(ui.dismissal_label(owner), "cancel"),
                ];
            }
            if let Some((_, cursor)) = typed_input {
                overlay.input = OverlayInput::Text;
                overlay.query_cursor = Some(cursor);
            }
            overlays.push(overlay);
        }

        if self.mode == Mode::Command {
            use crate::keymap::ui::Action;
            let owner = self.prompt_ui_owner();
            let label = |action| self.keymap.ui().label(owner, action);
            let accept = label(Action::Accept);
            let cancel = label(Action::Cancel);
            let overlay_start = overlays.len();
            if self.prompt_kind == PromptKind::Command {
                if let Some(hints) = self.matching_plugin_hints() {
                    let command = self.command.split_once(char::is_whitespace).unwrap().0;
                    overlays.push(bounded(
                        OverlayKind::CommandPalette,
                        format!("Choose plugin for :{command}"),
                        "",
                        hints
                            .iter()
                            .map(|entry| {
                                row(
                                    entry.configured_id.clone(),
                                    entry.configured_id.clone(),
                                    entry.phase.label(),
                                )
                            })
                            .collect(),
                        (!hints.is_empty()).then_some(self.command_selection),
                        hints
                            .is_empty()
                            .then(|| "No matching configured plugins".to_owned()),
                    ));
                } else if let Some(hints) = self.matching_path_hints() {
                    // One title serves every path-argument command by naming
                    // the one being completed, rather than a title per
                    // command or a bare "Paths" that says nothing about what
                    // the rows would answer.
                    let command = self
                        .command
                        .split_once(char::is_whitespace)
                        .map_or("", |(name, _)| name);
                    let mut overlay = bounded(
                        OverlayKind::PathCompletion,
                        format!("Choose path for :{command}"),
                        "",
                        path_hint_rows(&hints),
                        (!hints.is_empty()).then_some(self.command_selection),
                        hints.is_empty().then(|| "No matching paths".to_owned()),
                    );
                    if self.palette_enter_accepts_path_hint(&hints) {
                        overlay.actions = enter_completes_path_actions();
                    }
                    overlays.push(overlay);
                } else {
                    let matches = self.matching_commands();
                    overlays.push(bounded(
                        OverlayKind::CommandPalette,
                        if self.command.trim_start().starts_with(':') {
                            "Plugin commands"
                        } else {
                            "Commands"
                        },
                        "",
                        matches
                            .iter()
                            .map(|matched| {
                                let category = matched.category.label();
                                let label = format!("[{category}] :{}", matched.usage());
                                let command_start = category.chars().count() + 3;
                                let aliases = matched.other_names().join(", ");
                                // Every row offered can run here, so no row
                                // speaks of availability; and a command with
                                // no other spellings says nothing about them.
                                let detail = if aliases.is_empty() {
                                    matched.spec.description.to_owned()
                                } else {
                                    format!("{} · aliases: {aliases}", matched.spec.description)
                                };
                                let mut row = row(matched.spec.name, label, detail);
                                row.muted = (0..command_start).collect();
                                row.emphasis = (command_start..row.label.chars().count()).collect();
                                row
                            })
                            .collect(),
                        self.selected_command_row(&matches),
                        None,
                    ));
                }
            } else if self.prompt_kind == PromptKind::FinderPath
                || self.prompt_kind
                    == PromptKind::DirectoryTreeAction(super::TreePromptAction::Move)
            {
                if let Some(hints) = self.finder_path_hints() {
                    let mut overlay = bounded(
                        OverlayKind::PathCompletion,
                        if self.prompt_kind == PromptKind::FinderPath {
                            "Choose path for finder"
                        } else {
                            "Choose move destination"
                        },
                        "",
                        path_hint_rows(&hints),
                        (!hints.is_empty())
                            .then_some(self.command_selection.min(hints.len().saturating_sub(1))),
                        hints.is_empty().then(|| "No matching paths".to_owned()),
                    );
                    if self.prompt_kind == PromptKind::FinderPath
                        && self.finder_enter_accepts_path_hint(&hints)
                    {
                        overlay.actions = enter_completes_path_actions();
                    }
                    overlays.push(overlay);
                }
            } else if self.prompt_kind == PromptKind::ExternalProgram {
                let choices = self.matching_program_choices();
                overlays.push(bounded(
                    OverlayKind::ProgramHints,
                    format!(
                        "Open with · {accept} open · {} actions",
                        label(Action::OpenActions)
                    ),
                    "",
                    choices
                        .iter()
                        .map(|choice| {
                            let detail = match (choice.is_default, choice.system) {
                                (true, true) => "default · system opener",
                                (true, false) => "default",
                                (false, true) => "system opener",
                                (false, false) => "",
                            };
                            row(choice.program.clone(), choice.program.clone(), detail)
                        })
                        .collect(),
                    (!choices.is_empty())
                        .then_some(self.command_selection.min(choices.len().saturating_sub(1))),
                    self.external_target
                        .as_ref()
                        .map(|path| path.to_string_lossy().into_owned()),
                ));
                if let Some(menu) = &self.program_action_menu {
                    let mut snapshot = bounded(
                        OverlayKind::ProgramActions,
                        format!("{} actions", menu.choice.program),
                        "",
                        menu.actions
                            .iter()
                            .map(|action| row(action.label(), action.label(), ""))
                            .collect(),
                        Some(menu.selected),
                        None,
                    );
                    snapshot.actions = menu_action_hints(
                        self.keymap.ui(),
                        crate::keymap::ui::Owner::ProgramActions,
                        "run",
                        "back",
                    );
                    overlays.push(snapshot);
                }
            } else if let PromptKind::IndentationValue(setting)
            | PromptKind::IndentationPattern(setting) = self.prompt_kind
            {
                let (title, detail) = if let Some(scope) = &self.indentation_prompt_scope {
                    (
                        format!(
                            "{} · {} · integer 1–16 · {accept} save · {cancel} cancel",
                            setting.descriptor().title,
                            scope.label()
                        ),
                        self.indentation_prompt_hint.clone().unwrap_or_default(),
                    )
                } else {
                    (format!("File pattern · {accept} continue · {cancel} cancel"), "Workspace-relative / paths; * and ? match within a directory; ** crosses directories; basename patterns match at any depth. Later matching rules win.".into())
                };
                let message = if self.status_error {
                    format!("{detail} · {}", self.status)
                } else {
                    detail
                };
                let mut snapshot = bounded(
                    OverlayKind::Prompt,
                    title,
                    self.command.clone(),
                    Vec::new(),
                    None,
                    Some(message),
                );
                snapshot.query_cursor = Some(self.command_cursor);
                overlays.push(snapshot);
            } else if matches!(self.prompt_kind, PromptKind::SettingValue(_)) {
                let title = match self.prompt_kind {
                    PromptKind::SettingValue(setting) => match setting.descriptor().value_type {
                        SettingType::Integer { minimum, maximum } => format!(
                            "{} · integer {minimum}–{maximum} · {accept} save · {cancel} cancel",
                            setting.descriptor().key
                        ),
                        SettingType::Text => {
                            format!(
                                "{} · {accept} save · {cancel} cancel",
                                setting.descriptor().key
                            )
                        }
                        SettingType::KeyPreset
                        | SettingType::Boolean
                        | SettingType::Theme
                        | SettingType::SessionStrip
                        | SettingType::RunMode
                        | SettingType::PaneStyle
                        | SettingType::ExplorerSort => setting.descriptor().key.to_owned(),
                        SettingType::Indent => setting.descriptor().key.to_owned(),
                    },
                    _ => format!("{:?}", self.prompt_kind),
                };
                let message = matches!(self.prompt_kind, PromptKind::SettingValue(_))
                    .then(|| self.status_error.then(|| self.status.clone()))
                    .flatten();
                let mut snapshot = bounded(
                    OverlayKind::Prompt,
                    title,
                    self.command.clone(),
                    Vec::new(),
                    None,
                    message,
                );
                snapshot.query_cursor = Some(self.command_cursor);
                overlays.push(snapshot);
            }
            for overlay in &mut overlays[overlay_start..] {
                match overlay.kind {
                    OverlayKind::CommandPalette
                    | OverlayKind::ProgramHints
                    | OverlayKind::Prompt => {
                        for action in &mut overlay.actions {
                            action.key_hint = match action.key_hint.as_str() {
                                "Enter" => accept.clone(),
                                "Esc" => cancel.clone(),
                                "Tab" if overlay.kind == OverlayKind::ProgramHints => {
                                    label(Action::OpenActions)
                                }
                                _ => action.key_hint.clone(),
                            };
                        }
                    }
                    OverlayKind::PathCompletion => {
                        let enter_completes =
                            overlay.actions.iter().any(|a| a.key_hint == "Tab/Enter");
                        overlay.actions = vec![
                            OverlayAction::new(
                                format!("{}/{}", label(Action::Previous), label(Action::Next)),
                                "select",
                            ),
                            OverlayAction::new(
                                if enter_completes {
                                    format!("{}/{accept}", label(Action::Complete))
                                } else {
                                    label(Action::Complete)
                                },
                                "complete",
                            ),
                        ];
                    }
                    _ => {}
                }
            }
        }
        if let Some(message) = self.rejected_prompt_input() {
            if let Some(overlay) = overlays.last_mut() {
                explain_rejected_input(overlay, message);
            } else {
                // Search and rename prompts normally own only the interaction
                // line. Feedback must not replace their editable text.
                let mut overlay = bounded(
                    OverlayKind::Prompt,
                    "Input rejected",
                    "",
                    Vec::new(),
                    None,
                    Some(message.into()),
                );
                overlay.purpose = OverlayPurpose::Context;
                overlay.input = OverlayInput::None;
                overlay.layout = OverlayLayout::Bottom;
                overlay.actions.clear();
                overlays.push(overlay);
            }
        }
        if let Some(completion) = &self.completion {
            let visible = completion.visible_indices();
            if !visible.is_empty() {
                let total_rows = visible.len();
                let row_offset = completion
                    .selected
                    .saturating_sub(ROW_LIMIT / 2)
                    .min(total_rows.saturating_sub(ROW_LIMIT));
                let title = match completion.source {
                    CompletionSource::Language => "LSP Complete",
                    CompletionSource::Path | CompletionSource::Word => "Complete",
                };
                let mut snapshot = bounded(
                    OverlayKind::Completion,
                    title,
                    completion.filter.clone(),
                    visible
                        .iter()
                        .skip(row_offset)
                        .take(ROW_LIMIT)
                        .filter_map(|index| completion.items.get(*index))
                        .map(|item| {
                            row(
                                item.label.clone(),
                                item.label.clone(),
                                format!("{} · {}", item.kind, item.detail),
                            )
                        })
                        .collect(),
                    Some(completion.selected.saturating_sub(row_offset)),
                    None,
                );
                snapshot.row_offset = row_offset;
                snapshot.total_rows = total_rows;
                snapshot.omitted_rows = total_rows.saturating_sub(snapshot.rows.len());
                snapshot.scroll_anchor =
                    (completion.selected < total_rows).then_some(completion.selected);
                // Every source can open on its own — Word for any
                // three-character prefix, Language after `.`/`:`, Path after
                // `/` — so only Tab accepts; Enter is reserved for its usual
                // newline everywhere.
                snapshot.actions = vec![
                    OverlayAction::new(
                        format!(
                            "{}, {}",
                            self.keymap.ui().label(
                                crate::keymap::ui::Owner::Completion,
                                crate::keymap::ui::Action::Previous
                            ),
                            self.keymap.ui().label(
                                crate::keymap::ui::Owner::Completion,
                                crate::keymap::ui::Action::Next
                            )
                        ),
                        "navigate",
                    ),
                    OverlayAction::new(
                        self.keymap.ui().label(
                            crate::keymap::ui::Owner::Completion,
                            crate::keymap::ui::Action::Accept,
                        ),
                        "accept",
                    ),
                    OverlayAction::new(
                        self.keymap.ui().label(
                            crate::keymap::ui::Owner::Completion,
                            crate::keymap::ui::Action::CancelOrContinue,
                        ),
                        "dismiss",
                    ),
                ];
                overlays.push(snapshot);
            }
        }
        if let Some(signature) = &self.signature {
            overlays.push(bounded(
                OverlayKind::Signature,
                "Signature",
                "",
                signature
                    .signatures
                    .iter()
                    .enumerate()
                    .map(|(index, signature)| {
                        let mut row = row(
                            index,
                            signature.label.clone(),
                            signature.documentation.clone(),
                        );
                        if let Some((start, end)) = signature.active_parameter
                            && (end as usize) <= signature.label.len()
                            && signature.label.is_char_boundary(start as usize)
                            && signature.label.is_char_boundary(end as usize)
                        {
                            let start = signature.label[..start as usize].chars().count();
                            let end = signature.label[..end as usize].chars().count();
                            row.emphasis.extend(start..end);
                        }
                        row
                    })
                    .collect(),
                None,
                None,
            ));
        }
        if let Some(hover) = &self.hover {
            let mut snapshot = bounded(
                OverlayKind::Hover,
                "Documentation",
                "",
                hover
                    .lines
                    .iter()
                    .enumerate()
                    .map(|(index, line)| row(index, line.clone(), ""))
                    .collect(),
                None,
                None,
            );
            snapshot.rows.truncate(self.hover_visible_rows());
            snapshot.omitted_rows = snapshot.total_rows.saturating_sub(snapshot.rows.len());
            snapshot.actions = if snapshot.omitted_rows > 0 {
                vec![
                    OverlayAction::new(self.hover_accept_label(), "open complete documentation"),
                    OverlayAction::new("other key", "dismiss and continue"),
                ]
            } else {
                vec![OverlayAction::new("any key", "dismiss and continue")]
            };
            overlays.push(snapshot);
        }
        if let Some(surface) = &self.plugins.input {
            use crate::keymap::ui::{Action, Owner};
            let owner = self.plugin_input_ui_owner().unwrap();
            let path_hints = self.plugin_path_hints();
            let has_hints = owner == Owner::PluginForm && !path_hints.is_empty();
            let partial = has_hints
                && matches!(&surface.values[surface.selected], crate::plugin::interaction::Value::Text(value) if self.plugin_enter_accepts_path_hint(value));
            let label = |action| self.plugin_input_key_label(owner, action, has_hints, partial);
            let navigation = || {
                let previous = label(Action::Previous);
                let next = label(Action::Next);
                if previous == "Up" && next == "Down" {
                    "↑/↓".into()
                } else {
                    format!("{previous}/{next}")
                }
            };
            let mut snapshot = bounded(
                OverlayKind::Prompt,
                &surface.title,
                surface.display(surface.selected),
                surface
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(i, f)| row(i, &f.label, surface.display(i)))
                    .collect(),
                Some(surface.selected),
                surface
                    .error
                    .map(super::plugin_interaction::InputError::feedback)
                    .or_else(|| {
                        let cancel = label(Action::Cancel);
                        surface.validation_feedback(
                            &label(Action::Accept),
                            if cancel == "Esc" { "Escape" } else { &cancel },
                        )
                    }),
            );
            snapshot.layout = OverlayLayout::Standard;
            snapshot.query_cursor = Some(surface.cursor);
            snapshot.query_placeholder = surface.fields[surface.selected].label.clone();
            snapshot.actions = vec![OverlayAction::new(label(Action::Accept), "submit")];
            if surface.fields.len() > 1 {
                snapshot.actions.push(OverlayAction::new(
                    if label(Action::Next) == "Tab" && label(Action::Previous) == "Up" {
                        "Tab/↑/↓".into()
                    } else {
                        format!("{}/{}", label(Action::Next), label(Action::Previous))
                    },
                    "field",
                ));
            } else if matches!(
                surface.fields[0].kind,
                crate::plugin::interaction::Kind::Text | crate::plugin::interaction::Kind::Secret
            ) {
                // A single text field is the editing line itself, not a list
                // containing another copy of its label and value.
                snapshot.rows.clear();
                snapshot.total_rows = 0;
                snapshot.selected = None;
                snapshot.scroll_anchor = None;
            }
            if matches!(
                surface.fields[surface.selected].kind,
                crate::plugin::interaction::Kind::Choice
                    | crate::plugin::interaction::Kind::Boolean
            ) {
                snapshot.actions.push(OverlayAction::new(
                    if label(Action::MoveLeft) == "Left"
                        && label(Action::MoveRight) == "Right"
                        && label(Action::ToggleSelection) == "Space"
                    {
                        "←/→/Space".into()
                    } else {
                        format!(
                            "{}/{}/{}",
                            label(Action::MoveLeft),
                            label(Action::MoveRight),
                            label(Action::ToggleSelection)
                        )
                    },
                    "choice",
                ));
            }
            snapshot
                .actions
                .push(OverlayAction::new(label(Action::Cancel), "cancel"));
            if surface.fields[surface.selected].completion.is_some() {
                let hints = &path_hints;
                if snapshot.message.is_none() {
                    snapshot.message = Some(
                        "Local path · relative to workspace · type a directory or filename prefix"
                            .into(),
                    );
                }
                if !hints.is_empty() {
                    snapshot.rows = path_hint_rows(hints);
                    snapshot.total_rows = hints.len();
                    snapshot.selected = Some(surface.completion_selected.min(hints.len() - 1));
                    snapshot.scroll_anchor = snapshot.selected;
                    let completion_label = |action| {
                        self.plugin_input_key_label(
                            Owner::PluginPathCompletion,
                            action,
                            true,
                            partial,
                        )
                    };
                    let mut completes = [
                        completion_label(Action::Accept),
                        completion_label(Action::AcceptOrContinue),
                    ]
                    .into_iter()
                    .filter(|key| key != "unbound")
                    .collect::<Vec<_>>();
                    completes.dedup();
                    let complete = if completes.is_empty() {
                        "unbound".into()
                    } else {
                        completes.join("/")
                    };
                    let previous = completion_label(Action::Previous);
                    let next = completion_label(Action::Next);
                    snapshot.actions = vec![
                        OverlayAction::new(complete, "complete"),
                        OverlayAction::new(
                            if previous == "Up" && next == "Down" {
                                "↑/↓".into()
                            } else {
                                format!("{previous}/{next}")
                            },
                            "path",
                        ),
                        OverlayAction::new(label(Action::Next), "field"),
                    ];
                    let submit = label(Action::Accept);
                    if submit != "unbound" {
                        snapshot.actions.push(OverlayAction::new(submit, "submit"));
                    }
                    snapshot
                        .actions
                        .push(OverlayAction::new(label(Action::Cancel), "cancel"));
                }
            }
            if surface.confirmation {
                snapshot.purpose = OverlayPurpose::Confirmation;
                snapshot.input = OverlayInput::None;
                snapshot.message = Some(surface.fields[0].label.clone());
                snapshot.rows.clear();
                snapshot.total_rows = 0;
                snapshot.selected = None;
                snapshot.scroll_anchor = None;
                snapshot.query.clear();
                snapshot.query_cursor = None;
                snapshot.query_placeholder.clear();
                snapshot.actions = vec![
                    OverlayAction::new(label(Action::Accept), "confirm"),
                    OverlayAction::new(label(Action::Cancel), "cancel"),
                ];
            }
            if let Some(picker) = &surface.picker {
                snapshot.purpose = OverlayPurpose::Picker;
                snapshot.input = OverlayInput::Filter;
                let indices = picker.visible_indices();
                snapshot.rows = indices
                    .iter()
                    .map(|i| row(*i, &picker.items[*i].label, ""))
                    .collect();
                snapshot.total_rows = indices.len();
                snapshot.omitted_rows = 0;
                snapshot.row_offset = 0;
                snapshot.selected = (!indices.is_empty()).then_some(picker.selected);
                snapshot.scroll_anchor = snapshot.selected;
                snapshot.query = picker.filter.clone();
                snapshot.query_cursor = Some(picker.filter.chars().count());
                snapshot.query_placeholder = "Type to filter".into();
                snapshot.actions = vec![
                    OverlayAction::new(label(Action::Accept), "choose"),
                    OverlayAction::new(navigation(), "select"),
                    OverlayAction::new(label(Action::Cancel), "cancel"),
                ];
            }
            overlays.push(snapshot);
        }
        // The keys that continue a prefix pending at a list, over the list.
        if let Some(hints) = self.list_prefix_hints() {
            overlays.push(hints);
        }
        overlays
    }

    /// The key hints for the prefix pending at the open list: the keys of
    /// its list table that continue it, with their menu titles. The key
    /// hints a frontend keeps follow the editor, not a list, so the list's
    /// come from here.
    pub(crate) fn list_prefix_hints(&self) -> Option<crate::snapshot::OverlaySnapshot> {
        use crate::key_hints::{KeyHintState, key_hint_description, key_hint_keys};
        use crate::snapshot::{
            OverlayAction, OverlayIdentity, OverlayInput, OverlayKind, OverlayLayout,
            OverlayPurpose, OverlayRow, OverlaySnapshot,
        };
        const ROW_LIMIT: usize = 512;
        let keys = self.live_list_pending()?;
        let mut state = KeyHintState::default();
        for key in keys {
            state.push(*key);
        }
        let scope = self.list_binding_scope();
        let named = self.keymap.named_mode_for(Mode::List, scope);
        let capabilities = self.command_capabilities();
        let mut hints = state.rows_named(&self.keymap, Mode::List, scope, named);
        // A continuation whose `when:` doesn't hold now would not run.
        hints.retain(|hint| {
            self.list_sequence_binding(&hint.sequence).is_some()
                || self.list_sequence_pending(&hint.sequence)
        });
        for hint in &mut hints {
            hint.apply_capabilities(&capabilities);
        }
        if hints.is_empty() {
            return None;
        }
        let total_rows = hints.len();
        let rows = hints
            .into_iter()
            .take(ROW_LIMIT)
            .map(|hint| OverlayRow {
                heading: false,
                identity: OverlayIdentity::Text(hint.sequence.to_string()),
                label: key_hint_keys(&hint),
                detail: key_hint_description(&hint),
                trailing_detail: String::new(),
                available: hint.availability.is_implemented() && hint.unavailable_reason.is_none(),
                dimmed: false,
                muted: Vec::new(),
                emphasis: Vec::new(),
                detail_emphasis: Vec::new(),
                tints: Vec::new(),
                elide_from: None,
            })
            .collect::<Vec<_>>();
        Some(OverlaySnapshot {
            kind: OverlayKind::KeyHints,
            purpose: OverlayPurpose::Context,
            input: OverlayInput::None,
            layout: OverlayLayout::Bottom,
            legend: Vec::new(),
            actions: vec![OverlayAction::new("Esc", "drop the keys")],
            title: match self.list_prefix_title(keys) {
                Some(title) => format!("Keys: {} … {title}", state.display_pending()),
                None => format!("Keys: {} …", state.display_pending()),
            },
            query: String::new(),
            query_placeholder: String::new(),
            column_header: None,
            rows,
            selected: None,
            scroll_anchor: Some(0),
            row_offset: 0,
            message: None,
            omitted_rows: total_rows.saturating_sub(ROW_LIMIT),
            total_rows,
            query_cursor: None,
            show_preview: false,
            preview_title: None,
            preview: None,
        })
    }
}

/// One reading of a file preview as an overlay preview.
///
/// Buffers and terminals produce the same value a file on disk does, so the
/// finder's live resources and its scanned files reach a frontend describing
/// their content, and their matched text, in one vocabulary.
fn file_overlay_preview(
    preview: Option<&crate::file_picker::FilePreview>,
) -> crate::snapshot::OverlayPreview {
    use crate::file_picker::FilePreview;
    use crate::snapshot::OverlayPreview;

    match preview {
        Some(FilePreview::Text(lines) | FilePreview::Directory(lines)) => {
            OverlayPreview::Text(lines.clone())
        }
        Some(FilePreview::Snippet(snippet)) => OverlayPreview::Snippet {
            lines: snippet.lines.clone(),
            start_row: snippet.start_row,
            focus_row: snippet.focus_row,
            emphasis: snippet.emphasis.clone(),
        },
        Some(FilePreview::Binary) => OverlayPreview::Binary,
        Some(FilePreview::Unreadable(error)) => OverlayPreview::Unavailable(error.clone()),
        None => OverlayPreview::Empty,
    }
}

/// The action menu's rows, laid out as four columns that line up down the
/// menu: the mnemonic, the word for the action, how much of the buffer it
/// acts on, and the sentence explaining it.
///
/// The widths come from the actions actually on offer rather than from a
/// fixed table, so a scope whose actions are all one context does not pay for
/// a column the reader never sees vary. The mnemonic stays the row label,
/// which is what carries the accent, and the remaining three columns are the
/// detail.
fn context_action_rows(
    actions: &[ContextAction],
    capabilities: &crate::service_health::AppCapabilitySnapshot,
    bound: impl Fn(crate::input::KeyStroke) -> bool,
) -> Vec<crate::snapshot::OverlayRow> {
    use crate::snapshot::OverlayRow;

    fn context_label(action: &ContextAction) -> &'static str {
        match action.context {
            ActionContext::Row => "row",
            ActionContext::Buffer => "buffer",
        }
    }

    let name_width = actions
        .iter()
        .map(|action| action.name.chars().count())
        .max()
        .unwrap_or_default();
    let context_width = actions
        .iter()
        .map(|action| context_label(action).chars().count())
        .max()
        .unwrap_or_default();
    actions
        .iter()
        .map(|action| {
            let name = action.name;
            let context = context_label(action);
            let availability = action
                .target
                .id()
                .capability()
                .map(|capability| capabilities.capability_availability(capability));
            let reason = availability
                .as_ref()
                .and_then(|availability| availability.reason());
            OverlayRow {
                heading: false,
                identity: action.mnemonic.label().into(),
                label: if bound(action.mnemonic) {
                    String::new()
                } else {
                    action.mnemonic.label()
                },
                detail: format!(
                    "{name:name_width$}  {context:context_width$}  {}",
                    action.description
                ),
                trailing_detail: reason.unwrap_or_default().to_owned(),
                available: reason.is_none(),
                dimmed: reason.is_some(),
                muted: Vec::new(),
                emphasis: Vec::new(),
                detail_emphasis: Vec::new(),
                tints: Vec::new(),
                elide_from: None,
            }
        })
        .collect()
}

/// Puts why input was refused above what the overlay already says.
fn explain_rejected_input(overlay: &mut crate::snapshot::OverlaySnapshot, reason: &str) {
    overlay.message = Some(match overlay.message.take() {
        Some(previous) if previous != reason => format!("{reason}\n{previous}"),
        _ => reason.into(),
    });
}

fn menu_action_hints(
    bindings: &crate::keymap::ui::Bindings,
    owner: crate::keymap::ui::Owner,
    accept: &str,
    cancel: &str,
) -> Vec<crate::snapshot::OverlayAction> {
    use crate::{keymap::ui::Action, snapshot::OverlayAction};
    vec![
        OverlayAction::new(
            format!(
                "{}/{}",
                bindings.label(owner, Action::Next),
                bindings.label(owner, Action::Previous)
            ),
            "select",
        ),
        OverlayAction::new(
            if matches!(
                owner,
                crate::keymap::ui::Owner::ContextActions | crate::keymap::ui::Owner::PathActions
            ) {
                format!("mnemonic/{}", bindings.label(owner, Action::Accept))
            } else {
                bindings.label(owner, Action::Accept)
            },
            accept,
        ),
        OverlayAction::new(bindings.dismissal_label(owner), cancel),
    ]
}
