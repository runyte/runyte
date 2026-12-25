// SPDX-License-Identifier: MPL-2.0
//! `gv` and `gi`: returning to the last Visual area and to where Insert last
//! ended. Both positions live on the buffer and follow its edits.

use super::{App, Mode};
use crate::buffer::VisualMark;
use crate::jumplist::SelectionSemantics;
use crate::selection::{Range, Selection};

impl App {
    pub(super) fn text_selection_surface(&self) -> bool {
        self.active_terminal().is_none()
            && !self.directory_tree.focused
            && !matches!(
                self.key_binding_scope(),
                crate::keymap::BindingScope::Media
                    | crate::keymap::BindingScope::DirectoryTree
                    | crate::keymap::BindingScope::ChangesTree
            )
    }

    /// Remembers the Visual area after each complete input in a Select-role
    /// mode, so the keys that leave Visual cannot overwrite it first.
    pub(super) fn record_visual_mark(&mut self) {
        if self.mode != Mode::Select || !self.text_selection_surface() {
            return;
        }
        let Some(mode) = self.binding_mode_name() else {
            return;
        };
        let (anchor, head, to_end) = match self.block_mark() {
            Some(corners) => corners,
            None => {
                let range = self.active().selection.primary();
                if self.active().selection_semantics().is_half_open() && !range.is_empty() {
                    if range.anchor < range.head {
                        (range.anchor, range.head - 1, false)
                    } else {
                        (range.anchor - 1, range.head, false)
                    }
                } else {
                    (range.anchor, range.head, false)
                }
            }
        };
        let buffer = self.active_buffer();
        let past_end = buffer.offset_to_row(anchor.max(head).min(buffer.len_chars()))
            > super::movement::last_document_row(buffer);
        let mark = VisualMark {
            mode,
            anchor,
            head,
            to_end,
            past_end,
            deleted: false,
        };
        if self.active_buffer().visual_mark().as_ref() != Some(&mark) {
            let buffer = self.active().buffer;
            self.buffers[buffer].set_visual_mark(mark);
        }
    }

    /// Records the Insert or Replace caret before Normal fitting moves it
    /// back, as Vim's `'^` mark does. Only the first exit step of a session
    /// records: a later step sees the caret already fitted.
    pub(super) fn record_insert_mark(&mut self) {
        if !self.accepts_text_input()
            || !std::mem::take(&mut self.insert_mark_pending)
            || !self.text_selection_surface()
        {
            return;
        }
        let head = self.active().selection.primary().head;
        let buffer = self.active().buffer;
        self.buffers[buffer].set_insert_mark(head);
    }

    /// `gv`: the last Visual area of this buffer, in the mode that owned it.
    pub(super) fn select_last_visual(&mut self) {
        if !self.text_selection_surface() {
            self.action_failed("reselecting needs a text buffer");
            return;
        }
        let Some(mark) = self.active_buffer().visual_mark() else {
            self.action_failed("no previous visual selection in this buffer");
            return;
        };
        if mark.deleted {
            self.action_failed("the previous visual selection was deleted");
            return;
        }
        // The row after a final line break is restored when the caret is on it
        // or the area was: there, an edit emptied a last row that had no break.
        let buffer = self.active_buffer();
        let reached = if mark.past_end {
            buffer.last_row()
        } else {
            buffer.offset_to_row(buffer.clamp_offset(self.active().head(), true))
        };
        // The mode that selected the area may not exist for the buffer type
        // shown now; the buffer type's own Select role takes its place.
        if self.named_mode_available(&mark.mode) {
            self.enter_named_binding_mode(&mark.mode);
            if self.status_error {
                return;
            }
        }
        if self.mode != Mode::Select {
            self.enter_named_binding_mode("select");
            if self.status_error || self.mode != Mode::Select {
                return;
            }
        }
        let buffer = self.active_buffer();
        let last = self.last_caret_row(buffer).max(reached);
        let clamp = |offset: usize| {
            if buffer.offset_to_row(offset) > last {
                super::movement::first_non_blank(buffer, last)
            } else {
                buffer.clamp_offset(offset, true)
            }
        };
        let range = Range::new(clamp(mark.anchor), clamp(mark.head));
        // Entering Visual-block began a block at the caret. Without this, an area
        // equal to that block's half-open row would be taken for it.
        self.visual_block = None;
        self.replace_active_selection(Selection::single(range));
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.apply_mode_selection_extent();
        if mark.to_end {
            self.extend_block_to_row_ends();
        }
    }

    /// `gi`: Insert where Insert last ended in this buffer.
    pub(super) fn insert_at_last_insert(&mut self) {
        if !self.text_selection_surface() {
            self.action_failed("inserting needs a text buffer");
            return;
        }
        let Some(offset) = self.active_buffer().insert_mark() else {
            self.action_failed("no previous insert position in this buffer");
            return;
        };
        if !self.require_editing_role(Mode::Insert) {
            return;
        }
        let offset = self.active_buffer().clamp_offset(offset, true);
        self.active_mut()
            .replace_selection(Selection::point(offset));
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.enter_insert(false);
    }
}
