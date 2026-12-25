// SPDX-License-Identifier: MPL-2.0
//! Collapsing the selection a cancelled prompt was opened over, in a mode with
//! `collapse-on-prompt-cancel`.

use super::{App, OpenDestination};
use crate::keymap::BindingScope;
use crate::selection::Selection;

/// Where a prompt was opened. The caret is worked out from the selection there
/// when the prompt is cancelled, so it follows edits made in the meantime.
#[derive(Debug)]
pub(super) struct PromptSelection {
    pane: usize,
    destination: OpenDestination,
    binding_generation: u64,
    linewise: bool,
    /// The buffer's revision and the block's top-left corner. The block itself
    /// ends when the prompt opens.
    block: Option<(u64, usize)>,
}

impl App {
    /// Read before a prompt replaces the current mode.
    pub(super) fn capture_prompt_selection(&self) -> Option<PromptSelection> {
        let id = self.current_binding_mode()?;
        if !self.keymap.mode_graph()?.collapse_on_prompt_cancel(id)
            || matches!(
                self.key_binding_scope(),
                BindingScope::Media | BindingScope::DirectoryTree | BindingScope::ChangesTree
            )
        {
            return None;
        }
        Some(PromptSelection {
            pane: self.active_pane,
            destination: self.active().destination(),
            binding_generation: self.active().binding_generation,
            linewise: self.mode_forces_linewise_extent(),
            block: self
                .block_corner()
                .map(|corner| (self.active_buffer().revision(), corner)),
        })
    }

    /// Leaves a caret where a cancelled prompt was opened, unless its pane has
    /// gone or shows something else.
    pub(super) fn collapse_prompt_selection(&mut self, prompt: Option<PromptSelection>) {
        let Some(prompt) = prompt else {
            return;
        };
        let Some(pane) = self.panes.get(&prompt.pane).filter(|pane| {
            pane.destination() == prompt.destination
                && pane.binding_generation == prompt.binding_generation
        }) else {
            return;
        };
        let buffer = match prompt.destination {
            OpenDestination::Buffer(buffer) => &self.buffers[buffer],
            OpenDestination::Terminal(terminal) => {
                if let Some(session) = self.terminals.get_mut(terminal) {
                    session.keep_primary_review_selection();
                    session.collapse_review_selection();
                }
                return;
            }
        };
        let range = pane.selection.primary();
        let row = |offset: usize| buffer.offset_to_row(offset.min(buffer.len_chars()));
        let caret = match prompt.block {
            Some((revision, corner)) if revision == buffer.revision() => corner,
            // As in Vim, only a caret on a row above the anchor's keeps its column.
            _ if prompt.linewise && row(range.head) >= row(range.anchor) => {
                buffer.line_to_offset(row(range.from()))
            }
            _ => range.from(),
        };
        let caret = buffer.clamp_offset(caret, false);
        self.line_select = None;
        let pane = self.panes.get_mut(&prompt.pane).expect("checked above");
        pane.replace_selection(Selection::point(caret));
        pane.mark_selection_semantics(crate::jumplist::SelectionSemantics::Runyte);
        pane.preserve_scroll = false;
        self.reveal_pane_selection_from_folds(prompt.pane);
    }
}
