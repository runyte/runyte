// SPDX-License-Identifier: MPL-2.0
//! Session-wide change recording and bounded, live-keymap repetition.
use super::{
    App, EditorCommand, InputEvent, InputGrammar, MAX_MACRO_REPLAY_WORK, MacroReplayIdentity, Mode,
    Result,
};

#[derive(Clone, Debug)]
pub(super) struct Change {
    inputs: Vec<InputEvent>,
    count: Option<usize>,
    register: char,
}

#[derive(Clone, Debug)]
pub(super) struct ChangeUnit {
    change: Change,
    changed: bool,
    excluded: bool,
    work: usize,
    started: bool,
}

impl App {
    fn modal_change_root(&self) -> bool {
        self.active_terminal().is_none()
            && !self.directory_tree.focused
            && !matches!(self.key_binding_scope(), crate::keymap::BindingScope::Media)
            && self.uses_modal_input()
            && self.current_binding_mode().is_some_and(|mode| {
                self.keymap
                    .named_mode_for(Mode::Normal, self.key_binding_scope())
                    == Some(mode)
            })
    }

    fn replaying_change(&self) -> bool {
        self.macro_replay.as_ref().is_some_and(|replay| {
            replay
                .frames
                .iter()
                .any(|frame| frame.register == MacroReplayIdentity::RepeatChange)
        })
    }

    pub(super) fn begin_change_input(&mut self, input: &InputEvent) {
        if self.replaying_change() {
            return;
        }
        if self.active_terminal().is_some()
            || self.directory_tree.focused
            || matches!(self.key_binding_scope(), crate::keymap::BindingScope::Media)
            || self.has_input_overlay()
            || (self.mode == Mode::Command && self.prompt_operand.is_none())
        {
            self.exclude_change_unit();
        }
        if self.change_unit.is_none()
            && self.modal_change_root()
            && !self.has_input_overlay()
            && self.grammar.awaiting_character().is_none()
            && self.grammar.pending_sequence().is_empty()
            && matches!(input, InputEvent::Key(_))
        {
            self.change_unit = Some(ChangeUnit {
                change: Change {
                    inputs: Vec::new(),
                    count: self.grammar.pending_count(),
                    register: self.selected_register,
                },
                changed: false,
                excluded: false,
                work: 0,
                started: false,
            });
        }
        if let Some(unit) = self.change_unit.as_mut() {
            if matches!(input, InputEvent::Pointer(_) | InputEvent::ClipboardPaste) {
                unit.excluded = true;
            }
            let work =
                Self::macro_input_work(input, MAX_MACRO_REPLAY_WORK.saturating_sub(unit.work));
            unit.work = unit.work.saturating_add(work);
            if unit.work > MAX_MACRO_REPLAY_WORK {
                unit.excluded = true;
            }
            if !unit.excluded {
                unit.change.inputs.push(input.clone());
            }
        }
    }

    pub(super) fn finish_change_input(&mut self, success: bool) {
        if self.replaying_change() {
            return;
        }
        if let Some(unit) = self.change_unit.as_mut() {
            unit.excluded |= !success;
        }
        if self.prompt_operand.is_some() {
            return;
        }
        if self.has_input_overlay() || self.mode == Mode::Command {
            if let Some(unit) = self.change_unit.as_mut() {
                unit.excluded = true;
            }
            return;
        }
        // Prefixes belong to the next binding, not to its replayed key string.
        if self.change_unit.as_ref().is_some_and(|unit| !unit.started)
            && (self.grammar.awaiting_character() == Some(EditorCommand::SelectRegister)
                || (self.grammar.pending_count().is_some()
                    && self.grammar.pending_sequence().is_empty()
                    && self.grammar.program_description().is_none()))
        {
            self.change_unit = None;
            return;
        }
        if self.modal_change_root()
            && self.grammar.pending_sequence().is_empty()
            && self.grammar.pending_count().is_none()
            && self.grammar.awaiting_character().is_none()
            && self.grammar.program_description().is_none()
            && self
                .macro_replay
                .as_ref()
                .is_none_or(|replay| replay.commands.is_empty())
            && let Some(unit) = self.change_unit.take()
            && unit.changed
            && !unit.excluded
        {
            self.last_change = Some(unit.change);
        }
    }

    pub(super) fn note_change_binding(&mut self) {
        self.change_register_prefix = None;
        if let Some(unit) = self.change_unit.as_mut() {
            unit.started = true;
        }
    }

    pub(super) fn exclude_change_unit(&mut self) {
        if let Some(unit) = self.change_unit.as_mut() {
            unit.excluded = true;
        }
    }

    pub(super) fn note_change_edit(&mut self, changed: bool) {
        if let Some(unit) = self.change_unit.as_mut() {
            if self.capturing_change_input {
                unit.changed |= changed;
            } else {
                unit.excluded = true;
            }
        }
    }

    pub(super) fn note_change_command(&mut self, command: EditorCommand) {
        use EditorCommand::*;
        if matches!(
            command,
            ReplayMacro | ReplayDefaultMacro | ReplayMacroOrLast | ReplayLastMacro
        ) {
            self.change_unit = None;
        } else if matches!(
            command,
            Undo | Redo | ClipboardPaste | ClipboardPasteAfter | ClipboardPasteBefore
        ) && let Some(unit) = self.change_unit.as_mut()
        {
            unit.excluded = true;
        }
    }

    pub(super) fn repeat_last_change(&mut self, count: Option<usize>) -> Result<()> {
        if !crate::keymap::admission::admits_command(
            self.key_binding_scope(),
            EditorCommand::RepeatLastChange,
        ) {
            self.action_failed("repeat-last-change needs a buffer");
            return Ok(());
        }
        self.change_unit = None;
        let Some(change) = self.last_change.clone() else {
            self.action_failed("no text change to repeat");
            return Ok(());
        };
        let register = if self.selected_register == '"' && !self.grammar.step_register_explicit() {
            change.register
        } else {
            self.selected_register
        };
        self.replay_inputs(MacroReplayIdentity::RepeatChange, &change.inputs, 1)?;
        if let Some(replay) = self.macro_replay.as_mut()
            && replay.abort_reason.is_none()
            && let Some(frame) = replay.frames.last_mut()
            && frame.register == MacroReplayIdentity::RepeatChange
        {
            frame.prefix = Some((count.or(change.count), register));
            if self.repeat_undo.is_none() {
                self.repeat_undo = Some(Vec::new());
            }
        }
        Ok(())
    }

    pub(super) fn repeat_owns_buffer(&self, buffer: usize) -> bool {
        self.repeat_undo
            .as_ref()
            .is_some_and(|buffers| buffers.contains(&buffer))
    }
    pub(super) fn prepare_repeat_edit(&mut self, buffer: usize) {
        if !self.capturing_change_input {
            return;
        }
        if let Some(buffers) = self.repeat_undo.as_mut() {
            if !buffers.contains(&buffer) {
                self.buffers[buffer].commit_undo_group();
                buffers.push(buffer);
            }
            self.buffers[buffer].begin_undo_group();
        }
    }
    pub(super) fn finish_repeat_undo(&mut self) {
        for buffer in self.repeat_undo.take().into_iter().flatten() {
            self.buffers[buffer].commit_undo_group();
        }
    }
}

#[cfg(test)]
#[path = "tests/repeat_change.rs"]
mod tests;
