// SPDX-License-Identifier: MPL-2.0
//! Named binding identity alongside stage 4's retained editing semantics.
use super::{App, Mode};
use crate::input_grammar::InputGrammar;
use crate::keymap::{
    BindingScope,
    mode_graph::{ModeId, Motions, UnboundKeys},
};

#[derive(Clone, Debug)]
pub(super) struct ActiveMode {
    id: ModeId,
    name: String,
    editing: Mode,
    role_mode: bool,
    scope: BindingScope,
    pane: usize,
    buffer: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TemporaryMode {
    pub(super) mode: Mode,
    name: Option<String>,
    pane: usize,
    destination: super::OpenDestination,
    scope: BindingScope,
}

/// A mode excursion that survives prefixes, operators and prompts until one
/// complete command has finished. Independent of selection-gesture lifetime.
#[derive(Clone, Debug)]
pub(super) struct OneCommandMode {
    origin: TemporaryMode,
    entry: Option<String>,
    started: bool,
    replay_generation: Option<u64>,
    replay_depth: usize,
}

/// Observable editor effects for hook completion, separate from lossy selection history.
#[derive(PartialEq, Eq)]
pub(super) struct BindingEffect {
    pane: usize,
    destination: super::OpenDestination,
    selection: crate::selection::Selection,
    semantics: super::SelectionSemantics,
    terminal: Option<(u64, crate::selection::Selection)>,
    media_requests: usize,
    buffer_revision: u64,
    mode: Option<ModeId>,
    editing_mode: Mode,
    folds: Vec<super::SyntaxFoldRange>,
    maximized: Option<super::MaximizedPane>,
    diffs: Vec<u64>,
    pending_diff: Option<usize>,
    tree_selection: std::path::PathBuf,
    tree_state: (bool, bool, bool, bool),
    input_overlay: bool,
    scope: BindingScope,
    terminal_scroll: Option<usize>,
    layout: crate::layout::Layout,
    scroll: (usize, usize, usize, usize),
}

impl App {
    pub(super) fn binding_effect(&self) -> BindingEffect {
        BindingEffect {
            pane: self.active_pane,
            destination: self.active().destination(),
            selection: self.active().selection.clone(),
            semantics: self.active().selection_semantics,
            terminal: self.active_terminal().and_then(|id| {
                self.terminals
                    .get(id)?
                    .review_selection_state()
                    .map(|(revision, selection)| (revision, selection.clone()))
            }),
            media_requests: self.media_requests.len(),
            buffer_revision: self.active_buffer().revision(),
            mode: self.current_binding_mode(),
            editing_mode: self.mode,
            folds: self.active().folds.collapsed.clone(),
            maximized: self.maximized,
            diffs: self.diffs.iter().map(|diff| diff.id()).collect(),
            pending_diff: self.pending_diff,
            tree_selection: self.directory_tree.selected.clone(),
            tree_state: (
                self.directory_tree.visible,
                self.directory_tree.focused,
                self.directory_tree.selected_expanded(),
                self.directory_tree.legend_visible,
            ),
            input_overlay: self.has_input_overlay(),
            scope: self.key_binding_scope(),
            terminal_scroll: self
                .active_terminal()
                .and_then(|id| self.terminals.get(id))
                .map(|terminal| terminal.scroll()),
            layout: self.layout.clone(),
            scroll: (
                self.active().scroll_row,
                self.active().scroll_wrap,
                self.active().scroll_col,
                self.active().row_prefix_scroll,
            ),
        }
    }

    pub(super) fn temporary_mode_origin(&self) -> TemporaryMode {
        TemporaryMode {
            mode: self.mode,
            name: self.binding_mode_name(),
            pane: self.active_pane,
            destination: self.active().destination(),
            scope: self.key_binding_scope(),
        }
    }

    pub(super) fn enter_one_command_mode(&mut self, name: &str) {
        self.counted_insert = None;
        self.block_insert = None;
        let from_text = self.accepts_text_input();
        let origin = self
            .command_mode
            .as_ref()
            .map(|frame| frame.origin.clone())
            .unwrap_or_else(|| self.temporary_mode_origin());
        self.enter_named_binding_mode(name);
        if !self.status_error && !self.sequence_halted {
            if from_text && self.mode == Mode::Normal && self.active_terminal().is_none() {
                let buffer = self.active_buffer();
                let selection = self.active().selection.transform(|range| {
                    crate::selection::Range::point(buffer.clamp_offset(range.head, false))
                });
                self.active_mut().replace_selection(selection);
            }
            self.submode_return = None;
            self.command_mode = Some(OneCommandMode {
                origin,
                entry: self.binding_mode_name(),
                started: false,
                replay_generation: None,
                replay_depth: 0,
            });
        }
    }

    pub(super) fn begin_one_command_input(&mut self) {
        self.discard_departed_temporary_mode();
        if let Some(frame) = self.command_mode.as_mut()
            && !frame.started
        {
            frame.started = true;
            frame.replay_generation = self
                .macro_replay
                .as_ref()
                .map(|_| self.macro_replay_generation);
            frame.replay_depth = self
                .macro_replay
                .as_ref()
                .map_or(0, |replay| replay.frames.len());
        }
    }

    pub(super) fn settle_one_command_mode(&mut self) {
        self.discard_departed_temporary_mode();
        let Some(frame) = self.command_mode.as_ref() else {
            return;
        };
        if !frame.started {
            return;
        }
        if self.macro_replay.is_some()
            && frame
                .replay_generation
                .is_some_and(|generation| generation != self.macro_replay_generation)
        {
            self.command_mode = None;
            return;
        }
        if matches!(self.mode, Mode::Command | Mode::Select)
            || self.jump.is_some()
            || self.has_input_overlay()
            || self.grammar.command_in_progress()
            || self.change_register_prefix.is_some()
            || self.macro_replay.as_ref().is_some_and(|replay| {
                !replay.commands.is_empty() || replay.frames.len() > frame.replay_depth
            })
        {
            return;
        }
        let at_entry = self.binding_mode_name() == frame.entry;
        let at_root = self.current_binding_mode()
            == self
                .keymap
                .named_mode_for(self.mode, self.key_binding_scope());
        if !at_entry && !at_root && !matches!(self.mode, Mode::Insert | Mode::Replace) {
            return;
        }
        self.submode_return = None;
        self.finish_one_command_mode();
    }

    pub(super) fn finish_one_command_mode(&mut self) {
        self.discard_departed_temporary_mode();
        if let Some(frame) = self.command_mode.take()
            && !matches!(self.mode, Mode::Insert | Mode::Replace)
        {
            self.restore_binding_mode(frame.origin.mode, frame.origin.name.as_deref());
        }
    }

    pub(super) fn discard_departed_temporary_mode(&mut self) {
        if self.command_mode.as_ref().is_some_and(|frame| {
            frame.origin.pane != self.active_pane
                || frame.origin.destination != self.active().destination()
                || frame.origin.scope != self.key_binding_scope()
        }) {
            self.command_mode = None;
        }

        if self.carried_prefix_owner.as_ref().is_some_and(|origin| {
            origin.pane != self.active_pane
                || origin.destination != self.active().destination()
                || origin.scope != self.key_binding_scope()
        }) {
            self.carried_prefix_owner = None;
            self.grammar.clear_carried_prefixes();
            self.drop_register_prefix();
        }

        if self.submode_return.as_ref().is_some_and(|origin| {
            origin.pane != self.active_pane
                || origin.destination != self.active().destination()
                || origin.scope != self.key_binding_scope()
        }) {
            self.submode_return = None;
            self.grammar.clear_carried_prefixes();
        }
        if self.line_select.as_ref().is_some_and(|origin| {
            origin.pane != self.active_pane
                || origin.destination != self.active().destination()
                || origin.scope != self.key_binding_scope()
        }) {
            self.line_select = None;
        }
    }

    pub(super) fn take_temporary_mode(&mut self) -> Option<(Mode, Option<String>)> {
        self.discard_departed_temporary_mode();
        self.line_select
            .take()
            .map(|origin| (origin.mode, origin.name))
    }

    pub fn current_binding_mode(&self) -> Option<ModeId> {
        let scope = self.key_binding_scope();
        if let Some(active) = &self.binding_mode
            && active.editing == self.mode
            && active.scope == scope
            && active.pane == self.active_pane
            && active.buffer == self.active().buffer
            && self
                .keymap
                .mode_graph()
                .is_some_and(|graph| graph.get(active.id).is_some())
        {
            return Some(active.id);
        }
        self.keymap.named_mode_for(self.mode, scope)
    }

    pub(super) fn remember_binding_mode(&mut self, id: ModeId) {
        let Some(mode) = self.keymap.mode_graph().and_then(|graph| graph.get(id)) else {
            return;
        };
        self.binding_mode = Some(ActiveMode {
            id,
            name: mode.name().into(),
            editing: self.mode,
            role_mode: self
                .keymap
                .named_mode_for(self.mode, self.key_binding_scope())
                == Some(id),
            scope: self.key_binding_scope(),
            pane: self.active_pane,
            buffer: self.active().buffer,
        });
        self.apply_mode_selection_extent();
    }

    pub(super) fn lookup_active_binding(
        &self,
        sequence: &crate::keymap::KeySequence,
    ) -> crate::keymap::Lookup<'_> {
        match self.current_binding_mode() {
            Some(id) => self.keymap.lookup_named(id, sequence),
            None => self
                .keymap
                .lookup_in(self.mode, self.key_binding_scope(), sequence),
        }
    }

    pub(super) fn binding_mode_name(&self) -> Option<String> {
        self.current_binding_mode()
            .and_then(|id| self.keymap.mode_graph()?.get(id))
            .map(|mode| mode.name().to_owned())
    }

    pub(super) fn restore_binding_mode(&mut self, mode: Mode, name: Option<&str>) {
        let (mode, name) = if self.role_available(mode) {
            (mode, name)
        } else {
            (Mode::Normal, None)
        };
        self.reenter_carried_mode(mode, name);
    }

    pub(super) fn leave_failed_submode(&mut self) {
        self.discard_departed_temporary_mode();
        if !self.current_binding_mode().is_some_and(|id| {
            self.keymap
                .mode_graph()
                .is_some_and(|graph| graph.leave_on_failure(id))
        }) {
            return;
        }
        if let Some(origin) = self.submode_return.take() {
            self.reset_program_input();
            self.restore_binding_mode(origin.mode, origin.name.as_deref());
        }
    }

    pub(super) fn cancel_submode(&mut self, key: crate::input::KeyStroke) -> bool {
        if key != crate::input::KeyStroke::plain(crate::input::KeyCode::Escape)
            || !self.grammar.pending_sequence().is_empty()
            || self.grammar.awaiting_character().is_some()
            || self.grammar.pending_count().is_some()
        {
            return false;
        }
        self.discard_departed_temporary_mode();
        let name = self.binding_mode_name();
        let sequence = crate::keymap::KeySequence::from(key);
        if matches!(self.lookup_active_binding(&sequence), crate::keymap::Lookup::Exact(binding) | crate::keymap::Lookup::ExactAndPrefix { exact: binding, .. } if binding.binding_mode.as_deref() == name.as_deref())
        {
            return false;
        }
        let Some(origin) = self.submode_return.take() else {
            return false;
        };
        self.reset_program_input();
        self.restore_binding_mode(origin.mode, origin.name.as_deref());
        true
    }

    pub(super) fn role_available(&self, mode: Mode) -> bool {
        self.keymap.mode_graph().is_none()
            || !matches!(
                mode,
                Mode::Normal | Mode::Select | Mode::Insert | Mode::Replace
            )
            || self
                .keymap
                .named_mode_for(mode, self.key_binding_scope())
                .is_some()
    }

    /// Ownership changes may carry a role the destination does not provide.
    /// Unlike explicit entry, settlement returns to its required Normal role.
    pub(super) fn settle_carried_binding_mode(&mut self) {
        self.discard_departed_temporary_mode();
        if !self.role_available(self.mode) {
            if let Some(source) = self.binding_mode.as_ref()
                && source.buffer != self.active().buffer
                && matches!(
                    self.source_unbound_key_policy(source.editing, Some(&source.name)),
                    UnboundKeys::PassToBuffer | UnboundKeys::Overwrite
                )
            {
                self.commit_edit_checkpoint(source.buffer);
            }
            self.enter_normal_mode();
        }
    }

    pub(super) fn require_editing_role(&mut self, mode: Mode) -> bool {
        if !self.role_available(mode) {
            self.action_failed("editing role is unavailable for this buffer type");
            return false;
        }
        true
    }

    fn retained_mode(&self, name: &str, editing: Mode) -> Option<ModeId> {
        let graph = self.keymap.mode_graph()?;
        let id = graph.id(name)?;
        let scope = self.key_binding_scope();
        let kind = if matches!(scope, BindingScope::Global | BindingScope::Plugin(_)) {
            "text"
        } else {
            scope.name()
        };
        (graph.editing_role(kind, id)?.editing_mode() == editing).then_some(id)
    }

    /// Explicit role entry, including Normal→Normal when leaving a submode.
    pub(super) fn set_editing_role(&mut self, mode: Mode) {
        let from_text = self.accepts_text_input();
        if self.panes.contains_key(&self.active_pane) {
            self.discard_departed_temporary_mode();
        }
        if self.panes.contains_key(&self.active_pane) && !self.require_editing_role(mode) {
            return;
        }
        self.mode = mode;
        if mode != Mode::Command {
            self.prompt_selection = None;
        }
        if crate::keymap::mode_graph::EditingRole::ALL
            .into_iter()
            .any(|role| role.editing_mode() == mode)
        {
            self.submode_return = None;
        }
        self.binding_mode = None;
        if self.panes.contains_key(&self.active_pane)
            && let Some(id) = self.keymap.named_mode_for(mode, self.key_binding_scope())
        {
            self.remember_binding_mode(id);
        }
        // Paths that leave Insert without finishing it drop the copies, so a
        // later, unrelated Insert on the same row cannot replicate.
        if !self.accepts_text_input() {
            self.block_insert = None;
        } else if !from_text {
            self.insert_mark_pending = true;
        }
    }

    pub(super) fn reenter_carried_mode(&mut self, mode: Mode, name: Option<&str>) {
        let target = name
            .and_then(|name| self.retained_mode(name, mode))
            .or_else(|| self.keymap.named_mode_for(mode, self.key_binding_scope()));
        let submode_return = self.submode_return.clone();
        if self.require_editing_role(mode)
            && self.enter_mode_with_properties(mode, target)
            && let Some(id) = target
        {
            self.remember_binding_mode(id);
            if !crate::keymap::mode_graph::EditingRole::ALL
                .into_iter()
                .any(|role| {
                    self.keymap
                        .named_mode_for(role.editing_mode(), self.key_binding_scope())
                        == Some(id)
                })
            {
                self.submode_return = submode_return;
            }
        }
    }

    pub(super) fn input_session_policy(&self) -> UnboundKeys {
        if self.mode == Mode::Command {
            self.source_unbound_key_policy(
                self.prompt_origin_mode,
                self.prompt_origin_binding_mode.as_deref(),
            )
        } else {
            self.unbound_key_policy()
        }
    }

    pub(super) fn finish_input_policy_change(&mut self, previous: UnboundKeys, buffer: usize) {
        if previous != self.input_session_policy() {
            self.commit_edit_checkpoint(buffer);
            self.replace_session = None;
            self.append_insert = None;
            self.dismiss_popups();
        }
    }

    /// Whether `enter_named_binding_mode` would find a mode called `name`
    /// for the active buffer type.
    pub(super) fn named_mode_available(&self, name: &str) -> bool {
        let scope = self.key_binding_scope();
        let kind = if scope == BindingScope::Global || matches!(scope, BindingScope::Plugin(_)) {
            "text"
        } else {
            scope.name()
        };
        self.keymap.mode_graph().is_some_and(|graph| {
            graph
                .entry_mode(kind, name)
                .is_some_and(|id| graph.editing_role(kind, id).is_some())
        })
    }

    pub(super) fn enter_named_binding_mode(&mut self, argument: &str) {
        if matches!(argument, "list" | "session-manager") {
            self.action_failed("UI list modes cannot be entered as editor modes");
            return;
        }
        let scope = self.key_binding_scope();
        let kind = if scope == BindingScope::Global || matches!(scope, BindingScope::Plugin(_)) {
            "text"
        } else {
            scope.name()
        };
        let Some(graph) = self.keymap.mode_graph() else {
            if let Some(role) = crate::keymap::mode_graph::EditingRole::named(argument) {
                self.enter_mode_preserving_selection(role.editing_mode());
            } else {
                self.action_failed("unknown binding mode");
            }
            return;
        };
        let Some(id) = (if let Some(role) = crate::keymap::mode_graph::EditingRole::named(argument)
        {
            self.keymap.named_mode_for(role.editing_mode(), scope)
        } else {
            graph.entry_mode(kind, argument)
        }) else {
            self.action_failed("mode or editing role is unavailable for this buffer type");
            return;
        };
        let Some(role) = graph.editing_role(kind, id) else {
            self.action_failed("binding mode is unavailable");
            return;
        };
        let role_root = crate::keymap::mode_graph::EditingRole::ALL
            .into_iter()
            .any(|role| self.keymap.named_mode_for(role.editing_mode(), scope) == Some(id));
        let origin = if role_root {
            None
        } else if self.current_binding_mode() == Some(id) {
            self.submode_return.clone()
        } else {
            Some(self.temporary_mode_origin())
        };
        if self.enter_mode_with_properties(role.editing_mode(), Some(id)) {
            self.submode_return = origin;
            self.carried_prefix_owner = Some(self.temporary_mode_origin());
            self.remember_binding_mode(id);
            self.grammar.reset_prefix();
        }
    }

    pub(super) fn mode_forces_linewise_extent(&self) -> bool {
        self.current_binding_mode().is_some_and(|id| {
            self.keymap.mode_graph().is_some_and(|graph| {
                graph.selection_extent(id) == crate::keymap::mode_graph::SelectionExtent::Linewise
            })
        })
    }

    /// Whether the mode's selections take an empty row's line break.
    pub(super) fn mode_includes_empty_row_break(&self) -> bool {
        self.current_binding_mode().is_some_and(|id| {
            self.keymap
                .mode_graph()
                .is_some_and(|graph| graph.include_empty_row_break(id))
        })
    }

    /// The last row a command may move a caret to. The row shown after a
    /// final line break is left out when the mode stops there.
    pub(super) fn last_caret_row(&self, buffer: &crate::buffer::Buffer) -> usize {
        let stops = self.current_binding_mode().is_some_and(|id| {
            self.keymap
                .mode_graph()
                .is_some_and(|graph| graph.stop_at_final_line_break(id))
        });
        if stops {
            super::movement::last_document_row(buffer)
        } else {
            buffer.last_row()
        }
    }

    /// The panes showing a buffer whose carets an edit must keep off the row
    /// after a final line break, read before the edit. A pane with a caret
    /// there already is left alone, and so is a text whose last row holds no
    /// break: a break that becomes its last one still starts that row.
    pub(super) fn panes_on_text_rows(&self, buffer_id: usize) -> Vec<usize> {
        let buffer = &self.buffers[buffer_id];
        let last = super::movement::last_document_row(buffer);
        if !buffer.text().is_empty() && last == buffer.last_row() {
            return Vec::new();
        }
        self.panes
            .iter()
            .filter(|(_, pane)| {
                pane.buffer == buffer_id
                    && pane
                        .selection
                        .ranges()
                        .iter()
                        .all(|range| !range.is_empty() || buffer.offset_to_row(range.head) <= last)
            })
            .map(|(id, _)| *id)
            .collect()
    }

    /// Moves those panes' carets to the last row when the edit left them on
    /// the one after it.
    pub(super) fn keep_carets_on_text_rows(&mut self, buffer_id: usize, panes: &[usize]) {
        let buffer = &self.buffers[buffer_id];
        let last = self.last_caret_row(buffer);
        for id in panes {
            let Some(pane) = self.panes.get(id).filter(|pane| pane.buffer == buffer_id) else {
                continue;
            };
            let past = |range: &crate::selection::Range| {
                range.is_empty() && buffer.offset_to_row(range.head) > last
            };
            if !pane.selection.ranges().iter().any(past) {
                continue;
            }
            let selection = pane.selection.transform(|range| {
                if past(&range) {
                    crate::selection::Range::point(super::movement::first_non_blank(buffer, last))
                } else {
                    range
                }
            });
            if let Some(pane) = self.panes.get_mut(id) {
                pane.replace_selection(selection);
            }
        }
    }

    pub(super) fn apply_mode_selection_extent(&mut self) {
        self.apply_block_extent();
        if self.mode_forces_linewise_extent()
            && self.active_terminal().is_none()
            && !self.directory_tree.focused
            && !self.active().selection.mode_imposed_linewise()
        {
            let selection = self.active().selection.clone().with_mode_linewise();
            self.active_mut().replace_selection_extent(selection);
        }
    }

    /// Ends the whole-row extent of a linewise mode that has been left, and
    /// keeps its range, as `apply_block_extent` does for a block. Explicit
    /// line selections stay.
    ///
    /// Leaving is settled between inputs and steps rather than on mode entry:
    /// a prompt, the palette or an overlay, and the command it runs, still
    /// read the rows of the mode it was opened from.
    pub(super) fn settle_mode_selection_extent(&mut self) {
        if self.active().selection.mode_imposed_linewise()
            && !matches!(self.mode, Mode::Command | Mode::List)
            && !self.mode_forces_linewise_extent()
            && self.active_terminal().is_none()
            && !self.directory_tree.focused
            && !self.has_input_overlay()
        {
            let selection = self.active().selection.clone().without_mode_linewise();
            self.active_mut().replace_selection_extent(selection);
        }
    }

    pub fn motion_policy(&self) -> Motions {
        let Some((graph, id)) = self.keymap.mode_graph().zip(self.current_binding_mode()) else {
            // Legacy maps used by fixtures have no named property graph.
            return match self.mode {
                Mode::Select => Motions::Extend,
                Mode::Normal if self.config.editor.selecting_motions => Motions::Select,
                _ => Motions::Move,
            };
        };
        for id in graph.chain(id) {
            let mode = graph.get(id).expect("same graph");
            if graph.motion_shorthand_applies(mode.name()) {
                return if self.config.editor.selecting_motions {
                    Motions::Select
                } else {
                    Motions::Move
                };
            }
            if let Some(motions) = mode.authored().motions {
                return motions;
            }
        }
        Motions::Move
    }

    pub(crate) fn accepts_text_input(&self) -> bool {
        matches!(
            self.unbound_key_policy(),
            UnboundKeys::PassToBuffer | UnboundKeys::Overwrite
        )
    }

    pub(super) fn overwrites_text_input(&self) -> bool {
        self.unbound_key_policy() == UnboundKeys::Overwrite
    }

    pub fn mode_display_name(&self) -> &str {
        if matches!(self.mode, Mode::Command | Mode::List) {
            return self.mode.label();
        }
        self.current_binding_mode()
            .and_then(|id| self.keymap.mode_graph()?.get(id))
            .map(|mode| mode.display_name())
            .unwrap_or_else(|| self.mode.label())
    }

    pub(super) fn source_binding_mode(&self, mode: Mode, name: Option<&str>) -> Option<ModeId> {
        name.and_then(|name| self.keymap.mode_graph()?.id(name))
            .or_else(|| {
                if mode == self.mode {
                    self.current_binding_mode()
                } else {
                    self.keymap.named_mode_for(mode, self.key_binding_scope())
                }
            })
    }

    pub(super) fn source_unbound_key_policy(&self, mode: Mode, name: Option<&str>) -> UnboundKeys {
        self.source_binding_mode(mode, name)
            .and_then(|id| self.keymap.mode_graph()?.get(id))
            .map(|mode| mode.unbound_keys())
            .unwrap_or_else(|| {
                if self.keymap.mode_graph().is_some() {
                    UnboundKeys::Report
                } else {
                    match mode {
                        Mode::Insert => UnboundKeys::PassToBuffer,
                        Mode::Replace => UnboundKeys::Overwrite,
                        _ => UnboundKeys::Report,
                    }
                }
            })
    }

    pub fn unbound_key_policy(&self) -> UnboundKeys {
        self.source_unbound_key_policy(self.mode, None)
    }

    pub(super) fn uses_modal_input(&self) -> bool {
        !matches!(self.mode, Mode::Command | Mode::List) && !self.accepts_text_input()
    }

    /// Re-resolve by name after reload; old graph IDs cannot be reused.
    pub(super) fn rebind_named_mode(&mut self) {
        self.counted_insert = None;
        self.block_insert = None;
        self.command_mode = None;
        self.grammar.clear_carried_prefixes();
        self.settle_carried_binding_mode();
        let retained = self
            .binding_mode
            .as_ref()
            .filter(|active| {
                !active.role_mode
                    && active.editing == self.mode
                    && active.pane == self.active_pane
                    && active.buffer == self.active().buffer
                    && active.scope == self.key_binding_scope()
            })
            .map(|active| active.name.clone());
        self.binding_mode = None;
        let retained_id = retained
            .as_deref()
            .and_then(|name| self.retained_mode(name, self.mode));
        if retained_id.is_none_or(|id| {
            crate::keymap::mode_graph::EditingRole::ALL
                .into_iter()
                .any(|role| {
                    self.keymap
                        .named_mode_for(role.editing_mode(), self.key_binding_scope())
                        == Some(id)
                })
        }) {
            self.submode_return = None;
        }
        if let Some(id) = retained_id.or_else(|| {
            self.keymap
                .named_mode_for(self.mode, self.key_binding_scope())
        }) {
            self.remember_binding_mode(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config,
        input::{InputEvent, KeyStroke},
        keymap::KeySequence,
    };

    fn app() -> App {
        let config: Config = serde_yaml::from_str("editor: {scratch_markdown: false}\nkey-tables:\n  first: {inherits: text-normal, bind: {'F6 Down': move-right}}\n  second: {inherits: text-normal, bind: {'F6 x': move-left}}\nbuffer-types:\n  text: first\n").unwrap();
        let mut app = App::new(config, None).unwrap();
        app.insert_text("abc");
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(0));
        app
    }

    #[test]
    fn inactive_pane_preserves_mode_linewise_projection() {
        let config: Config = serde_yaml::from_str(
            "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal: {selection-extent: linewise}\n",
        )
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        app.insert_text("one\ntwo\n");
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(1));
        app.set_editing_role(Mode::Normal);
        let source = app.active_pane;
        let expected: Vec<_> = app
            .plugin_selection_spans(source)
            .into_iter()
            .map(|s| (s.from, s.to))
            .collect();
        assert_eq!(expected, vec![(0, 3)]);
        app.split(crate::layout::Axis::Vertical, None).unwrap();
        assert_ne!(app.active_pane, source);
        assert_eq!(
            app.plugin_selection_spans(source)
                .into_iter()
                .map(|s| (s.from, s.to))
                .collect::<Vec<_>>(),
            expected
        );
        app.activate_pane(source);
        assert!(app.active().selection.mode_imposed_linewise());
        assert_eq!(
            app.active().selection.primary(),
            crate::selection::Range::point(1)
        );
    }

    #[test]
    fn linewise_mode_property_applies_at_role_restore_and_reload_boundaries() {
        let config: Config = serde_yaml::from_str(
            "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal: {selection-extent: linewise}\n",
        )
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        assert!(app.active().selection.is_linewise());
        app.insert_text("one\ntwo\n");
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(1));
        app.set_editing_role(Mode::Normal);
        assert!(app.active().selection.is_linewise());
        let name = app.binding_mode_name();
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(1));
        app.restore_binding_mode(Mode::Normal, name.as_deref());
        assert!(app.active().selection.is_linewise());
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(1));
        app.rebind_named_mode();
        assert!(app.active().selection.is_linewise());
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(1));
        app.handle_key(KeyStroke::char('d')).unwrap();
        assert_eq!(
            app.active_buffer()
                .slice(0, app.active_buffer().len_chars()),
            "two\n"
        );
    }

    /// Two rows selected from offset 1 to 5 in a linewise mode.
    fn linewise_app() -> App {
        let config: Config = serde_yaml::from_str(
            r#"
editor: {scratch_markdown: false}
key-tables:
  text-normal:
    bind:
      F6: {action: mode-enter, arg: rows}
  rows:
    inherits: text-select
    selection-extent: linewise
    bind:
      F7: {action: mode-enter, arg: select}
      F8: [{action: mode-enter, arg: normal}, yank]
      F9: [yank, {action: mode-enter, arg: normal}]
"#,
        )
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        app.insert_text("one\ntwo\nthree\n");
        press(&mut app, "F6");
        app.replace_active_selection(crate::selection::Selection::single(
            crate::selection::Range::new(1, 5),
        ));
        assert_eq!(app.binding_mode_name().as_deref(), Some("rows"));
        assert!(app.active().selection.mode_imposed_linewise());
        app
    }

    fn press(app: &mut App, keys: &str) {
        for key in KeySequence::parse(keys).unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*key)).unwrap();
        }
    }

    #[test]
    fn leaving_a_linewise_mode_keeps_its_range_and_drops_its_rows() {
        // Escape cancels the submode, which has no binding of its own for it.
        for (keys, mode) in [("F7", Mode::Select), ("Esc", Mode::Normal)] {
            let mut app = linewise_app();
            press(&mut app, keys);
            assert_eq!(app.mode, mode, "{keys}");
            let selection = &app.active().selection;
            assert!(!selection.is_linewise(), "{keys}");
            assert_eq!(selection.primary(), crate::selection::Range::new(1, 5));
            press(&mut app, "d");
            assert_eq!(
                app.active_buffer()
                    .slice(0, app.active_buffer().len_chars()),
                "oo\nthree\n",
                "{keys}"
            );
        }
    }

    #[test]
    fn steps_see_the_rows_until_the_program_leaves_the_linewise_mode() {
        for (keys, text, linewise) in [("F8", "ne\ntw", false), ("F9", "one\ntwo\n", true)] {
            let mut app = linewise_app();
            press(&mut app, keys);
            assert_eq!(app.mode, Mode::Normal, "{keys}");
            let register = &app.registers[&'"'];
            assert_eq!(register.text, text, "{keys}");
            assert_eq!(register.linewise, linewise, "{keys}");
        }
    }

    #[test]
    fn leaving_a_linewise_mode_keeps_an_explicit_line_selection() {
        let mut app = linewise_app();
        app.execute_editor_command(crate::command::EditorCommand::SelectLine)
            .unwrap();
        press(&mut app, "F7");
        assert_eq!(app.mode, Mode::Select);
        let selection = &app.active().selection;
        assert!(selection.is_linewise());
        assert!(!selection.mode_imposed_linewise());
    }

    #[test]
    fn a_prompt_and_its_command_still_get_the_rows() {
        let mut app = linewise_app();
        press(&mut app, ":");
        assert_eq!(app.mode, Mode::Command);
        assert!(app.active().selection.mode_imposed_linewise());
        press(&mut app, "p i p e Space c a t Enter");
        let request = app.pipe.request.as_ref().expect("a pipe request");
        assert_eq!(request.inputs, ["one\ntwo"]);
        press(&mut app, "F12");
        assert_eq!(app.mode, Mode::Normal);
        assert!(!app.active().selection.is_linewise());

        // An overlay leaves the mode alone, and the rows with it.
        let mut app = linewise_app();
        press(&mut app, "Space b b");
        assert!(app.has_input_overlay());
        assert!(app.active().selection.mode_imposed_linewise());
        press(&mut app, "Esc");
        assert!(!app.has_input_overlay());
        assert_eq!(app.binding_mode_name().as_deref(), Some("rows"));
        assert!(app.active().selection.mode_imposed_linewise());
    }

    #[test]
    fn rows_follow_the_mode_across_panes() {
        let mut app = linewise_app();
        let source = app.active_pane;
        app.split(crate::layout::Axis::Vertical, None).unwrap();
        for pane in [app.active_pane, source] {
            app.activate_pane(pane);
            press(&mut app, "F12");
            assert_eq!(
                app.active().selection.mode_imposed_linewise(),
                app.mode_forces_linewise_extent(),
            );
        }
        assert_eq!(
            app.active().selection.primary(),
            crate::selection::Range::new(1, 5)
        );
    }

    #[test]
    fn public_named_conditions_and_temporary_programs_execute() {
        let config: Config = serde_yaml::from_str(
            r#"
editor: {scratch_markdown: false}
key-tables:
  custom-normal:
    inherits: text-normal
    bind:
      F6:
        - {action: mode-enter, arg: custom-select}
        - {if: {mode: select}, then: [move-right], else: [move-left]}
        - {if: {mode: custom-select}, then: [move-right], else: [move-left]}
      F7:
        - {action: mode-enter, arg: select, temporary: true}
        - {if: {mode: select}, then: [yank], else: []}
      F8: [{action: mode-enter, arg: insert}, insert-newline]
  custom-select: {inherits: text-select}
buffer-types:
  text: {normal: custom-normal, select: text-select, insert: text-insert, replace: text-replace}
"#,
        )
        .unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let mut app = App::new(config, None).unwrap();
        app.insert_text("abcd");
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(0));
        let press = |app: &mut App, number| {
            app.handle_input(InputEvent::Key(KeyStroke::plain(
                crate::input::KeyCode::Function(number),
            )))
            .unwrap()
        };
        press(&mut app, 6);
        assert_eq!(app.mode, Mode::Select);
        assert_eq!(app.binding_mode_name().as_deref(), Some("custom-select"));
        assert_eq!(app.active().selection.primary().head, 2);
        app.enter_named_binding_mode("normal");
        press(&mut app, 7);
        assert_eq!(app.mode, Mode::Select);
        assert!(
            app.line_select.is_none(),
            "yank consumes the temporary gesture"
        );
        app.enter_named_binding_mode("normal");
        press(&mut app, 8);
        assert_eq!(app.mode, Mode::Insert);
        assert!(
            app.active_buffer()
                .slice(0, app.active_buffer().len_chars())
                .contains('\n')
        );
    }

    #[test]
    fn temporary_line_mode_restores_the_named_invocation_mode() {
        let mut app = app();
        app.enter_named_binding_mode("second");
        for key in KeySequence::parse("x x").unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*key)).unwrap();
        }
        assert_eq!(app.mode, Mode::Select);
        assert!(app.active().selection.is_linewise());
        for key in KeySequence::parse("j").unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*key)).unwrap();
        }
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.binding_mode_name().as_deref(), Some("second"));
        assert!(!app.active().selection.is_linewise());
    }

    #[test]
    fn named_modes_dispatch_and_explicit_role_entry_leaves_submode() {
        let mut app = app();
        assert_eq!(app.binding_mode_name().as_deref(), Some("first"));
        app.enter_named_binding_mode("second");
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.binding_mode_name().as_deref(), Some("second"));
        app.enter_named_binding_mode("normal");
        assert_eq!(app.binding_mode_name().as_deref(), Some("first"));
        for key in KeySequence::parse("F6 Down").unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*key)).unwrap();
        }
        assert_eq!(app.active().selection.primary().head, 1);
        assert_eq!(app.binding_mode_name().as_deref(), Some("first"));
    }

    #[test]
    fn hints_reset_between_same_semantics_modes_and_preserve_bound_arrows() {
        use crate::input::KeyCode;
        use crate::key_hints::{HintEventResult, KeyHintState};
        let mut app = app();
        let mut hints = KeyHintState::default();
        let prefix = KeyStroke::plain(KeyCode::Function(6));
        hints.observe_named(
            prefix,
            app.mode,
            app.key_binding_scope(),
            app.current_binding_mode(),
            app.keymap(),
        );
        assert!(
            !hints
                .rows_named(
                    app.keymap(),
                    app.mode,
                    app.key_binding_scope(),
                    app.current_binding_mode()
                )
                .is_empty()
        );
        assert_eq!(
            hints.observe_named(
                KeyStroke::plain(KeyCode::Down),
                app.mode,
                app.key_binding_scope(),
                app.current_binding_mode(),
                app.keymap()
            ),
            HintEventResult::Forward
        );
        hints.observe_named(
            prefix,
            app.mode,
            app.key_binding_scope(),
            app.current_binding_mode(),
            app.keymap(),
        );
        app.enter_named_binding_mode("second");
        assert!(
            hints
                .rows_named(
                    app.keymap(),
                    app.mode,
                    app.key_binding_scope(),
                    app.current_binding_mode()
                )
                .is_empty()
        );
        hints.observe_named(
            KeyStroke::char('x'),
            app.mode,
            app.key_binding_scope(),
            app.current_binding_mode(),
            app.keymap(),
        );
        assert!(!hints.is_pending());
        assert!(hints.message().is_none());
    }

    #[test]
    fn reload_rebinds_names_and_missing_role_stops_entry() {
        let mut app = app();
        app.enter_named_binding_mode("second");
        let previous = app.current_binding_mode();
        let rebuilt = crate::keymap::configured::compile_configuration(
            &app.config,
            crate::keymap::default_keymap(),
        );
        app.set_keymap(rebuilt.keymap);
        assert_ne!(previous, app.current_binding_mode());
        assert_eq!(app.binding_mode_name().as_deref(), Some("second"));
        let config: Config = serde_yaml::from_str(
            "editor: {scratch_markdown: false}\nbuffer-types:\n  text: {normal: text-normal, insert: null, replace: null}\nkeys:\n  preset: null\nkey-tables:\n  common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-normal: {bind: {F5: open-command-palette}}\n",
        )
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        app.enter_named_binding_mode("insert");
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.status_error);
    }
    #[test]
    fn missing_roles_reject_bindings_and_refuse_direct_entry_before_editing() {
        let config: Config = serde_yaml::from_str(
            "editor: {scratch_markdown: false}\nbuffer-types:\n  text: {normal: text-normal, insert: null, replace: null}\nkeys:\n  preset: null\nkey-tables:\n  common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-normal:\n    bind:\n      F5: open-command-palette\n      i: {action: mode-enter, arg: insert}\n      R: {action: mode-enter, arg: replace}\n      v: {action: mode-enter, arg: select}\n      o: open-line-below\n      F6: open-line-below\n      F7: append-after\n",
        ).unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert_eq!(compiled.errors.len(), 6, "{:?}", compiled.errors);
        use crate::command::EditorCommand as C;
        for (keys, command) in [
            (
                "i",
                crate::command::CommandInvocation::mode_entry(Mode::Insert),
            ),
            (
                "R",
                crate::command::CommandInvocation::mode_entry(Mode::Replace),
            ),
            (
                "v",
                crate::command::CommandInvocation::mode_entry(Mode::Select),
            ),
            (
                "o",
                crate::command::CommandInvocation::editor(C::OpenLineBelow, Default::default())
                    .unwrap(),
            ),
            (
                "F6",
                crate::command::CommandInvocation::editor(C::OpenLineBelow, Default::default())
                    .unwrap(),
            ),
            (
                "F7",
                crate::command::CommandInvocation::editor(C::AppendAfter, Default::default())
                    .unwrap(),
            ),
        ] {
            assert!(matches!(
                compiled
                    .keymap
                    .lookup(Mode::Normal, &KeySequence::parse(keys).unwrap()),
                crate::keymap::Lookup::NoMatch
            ));
            let mut app = App::new(config.clone(), None).unwrap();
            app.insert_text("abc");
            app.active_mut()
                .replace_selection(crate::selection::Selection::point(0));
            app.execute(command).unwrap();
            assert_eq!(app.mode, Mode::Normal, "{keys}");
            assert_eq!(
                app.active_buffer()
                    .slice(0, app.active_buffer().len_chars()),
                "abc",
                "{keys}"
            );
            assert_eq!(app.active().selection.primary().head, 0, "{keys}");
            assert!(app.status_error, "{keys}: {}", app.status);
        }
    }

    #[test]
    fn reload_drops_submode_when_its_editing_role_changes() {
        let mut app = app();
        app.enter_named_binding_mode("second");
        let config: Config = serde_yaml::from_str(
            "key-tables:\n  first: {inherits: text-normal}\n  second: {inherits: text-insert}\nbuffer-types:\n  text: first\n",
        ).unwrap();
        let rebuilt = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert!(rebuilt.errors.is_empty(), "{:?}", rebuilt.errors);
        app.set_keymap(rebuilt.keymap);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.binding_mode_name().as_deref(), Some("first"));
    }
    #[test]
    fn named_unbound_policy_controls_physical_keys_and_pasted_text() {
        for (policy, expected) in [
            ("report", "abc"),
            ("pass-to-buffer", "Zabc"),
            ("overwrite", "Zbc"),
        ] {
            for paste in [false, true] {
                let config: Config = serde_yaml::from_str(&format!(
                    "editor: {{scratch_markdown: false}}\nkey-tables:\n  scribe: {{unbound-keys: {policy}, bind: {{':': open-command-palette}}}}\nbuffer-types:\n  text: scribe\n",
                )).unwrap();
                let mut app = App::new(config, None).unwrap();
                app.insert_text("abc");
                app.active_mut()
                    .replace_selection(crate::selection::Selection::point(0));
                let event = if paste {
                    InputEvent::Text("Z".into())
                } else {
                    InputEvent::Key(KeyStroke::char('Z'))
                };
                app.handle_input(event).unwrap();
                assert_eq!(
                    app.active_buffer()
                        .slice(0, app.active_buffer().len_chars()),
                    expected,
                    "{policy} paste={paste}"
                );
            }
        }
    }

    #[test]
    fn synchronous_theme_refresh_preserves_remaining_program_steps() {
        let path =
            std::env::temp_dir().join(format!("runyte-mode-theme-{}.yaml", std::process::id()));
        let config: Config = serde_yaml::from_str(
            "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal:\n    bind:\n      F6: [{action: theme, arg: dark}, move-right]\n",
        ).unwrap();
        let mut app = App::new(config, None).unwrap();
        app.note_loaded_config(&path);
        app.insert_text("abc");
        app.active_mut()
            .replace_selection(crate::selection::Selection::point(0));
        app.handle_input(InputEvent::Key(KeyStroke::plain(
            crate::input::KeyCode::Function(6),
        )))
        .unwrap();
        assert_eq!(app.active().selection.primary().head, 1, "{}", app.status);
        assert!(!app.status_error, "{}", app.status);
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn reload_and_restore_missing_active_role_fall_back_to_normal() {
        let mut app = app();
        app.enter_named_binding_mode("insert");
        assert_eq!(app.mode, Mode::Insert);
        let config: Config =
            serde_yaml::from_str("buffer-types: {text: {normal: text-normal, insert: null, replace: null}}\nkeys: {preset: null}\nkey-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {bind: {F5: open-command-palette}}}").unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        app.set_keymap(compiled.keymap);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
        app.set_editing_role(Mode::Command);
        app.restore_binding_mode(Mode::Insert, Some("text-insert"));
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.binding_mode_name().as_deref(), Some("text-normal"));
    }

    #[test]
    fn keyboard_pane_focus_settles_a_missing_destination_role() {
        let path =
            std::env::temp_dir().join(format!("runyte-mode-focus-{}.md", std::process::id()));
        std::fs::write(&path, "markdown").unwrap();
        let config: Config = serde_yaml::from_str(
            "editor: {scratch_markdown: false}\nkey-tables: {review-markdown: {bind: {\":\": open-command-palette}}}\nbuffer-types: {markdown: {normal: review-markdown, insert: null, replace: null}}",
        )
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        let source = app.active_pane;
        app.split(crate::layout::Axis::Vertical, Some(path.clone()))
            .unwrap();
        let destination = app.active_pane;
        assert_eq!(app.key_binding_scope(), BindingScope::Markdown);
        app.activate_pane(source);
        app.enter_named_binding_mode("insert");
        // Directional focus reads pane geometry, so lay the panes out first.
        app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
            0, 0, 100, 32,
        )));
        for key in KeySequence::parse("Ctrl-w j").unwrap().as_slice() {
            app.handle_input(InputEvent::Key(*key)).unwrap();
        }
        assert_eq!(app.active_pane, destination);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.binding_mode_name().as_deref(), Some("review-markdown"));
        app.handle_input(InputEvent::Key(KeyStroke::char(':')))
            .unwrap();
        assert_eq!(app.mode, Mode::Command);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
#[path = "tests/submodes.rs"]
mod submode_tests;
