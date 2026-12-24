// SPDX-License-Identifier: MPL-2.0
//! Session-wide change recording and bounded, live-keymap repetition.
use std::sync::Arc;

use super::{
    App, EditorCommand, InputEvent, InputGrammar, MAX_MACRO_REPLAY_WORK, MacroReplayIdentity, Mode,
    Result,
};
use crate::command::descriptor::ActionEffect;

#[derive(Clone, Debug)]
pub(super) struct Change {
    inputs: Vec<InputEvent>,
    count: Option<usize>,
    register: char,
    /// Positions in `inputs` of count digits typed in a submode, such as the
    /// 2 of `d2w`.
    submode_count_keys: Vec<usize>,
    /// The change was made through Visual or Select mode.
    selected: bool,
}

impl Change {
    /// This change with every count it was given replaced by one.
    fn with_count(&self, count: usize) -> Self {
        Self {
            inputs: self
                .inputs
                .iter()
                .enumerate()
                .filter(|(position, _)| self.submode_count_keys.binary_search(position).is_err())
                .map(|(_, input)| input.clone())
                .collect(),
            count: Some(count),
            submode_count_keys: Vec::new(),
            ..*self
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct ChangeUnit {
    change: Change,
    /// The unit altered text.
    changed: bool,
    /// The unit ran an editing command, which may have altered nothing.
    ran_edit: bool,
    /// The editing command in progress could not run at all.
    refused_edit: bool,
    /// The unit cancelled a key sequence in a submode, so dropping the count
    /// before the cancelling key would change what that key cancels.
    cancelled_in_submode: bool,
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
            || (self.mode == Mode::Command && self.prompt_continuation.is_none())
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
                    count: self.grammar.next_count(),
                    register: self.selected_register,
                    submode_count_keys: Vec::new(),
                    selected: false,
                },
                changed: false,
                ran_edit: false,
                refused_edit: false,
                cancelled_in_submode: false,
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
            self.end_settled_repeat();
            return;
        }
        let typing = self.accepts_text_input() && self.active_terminal().is_none();
        if let Some(unit) = self.change_unit.as_mut() {
            unit.excluded |= !success;
            // Entering Insert or Replace is a change command even when nothing
            // is typed there; entering a terminal's input is not.
            unit.ran_edit |= typing;
            unit.change.selected |= self.mode == Mode::Select;
        }
        if self.prompt_continuation.is_some() {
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
        if self.change_settled()
            && let Some(unit) = self.change_unit.take()
            && (unit.changed || unit.ran_edit)
            && !unit.excluded
        {
            let mut change = unit.change;
            if unit.cancelled_in_submode {
                change.submode_count_keys.clear();
            }
            let change = Arc::new(change);
            if unit.changed {
                self.last_change = Some(Arc::clone(&change));
            }
            self.last_change_command = Some(change);
        }
    }

    /// Back in Normal mode with nothing pending, where a change ends.
    fn change_settled(&self) -> bool {
        self.modal_change_root()
            && self.grammar.pending_sequence().is_empty()
            && self.grammar.pending_count().is_none()
            && self.grammar.awaiting_character().is_none()
            && self.grammar.program_description().is_none()
            && self
                .macro_replay
                .as_ref()
                .is_none_or(|replay| replay.commands.is_empty())
    }

    /// Ends a repeat whose command did not run as it was recorded. A recording
    /// stops at the first input that settles, so one that settles with inputs
    /// left has failed, and those would run as Normal commands: the text typed
    /// after a `cc` that could not run, for example.
    fn end_settled_repeat(&mut self) {
        if self.prompt_continuation.is_some()
            || self.has_input_overlay()
            || self.mode == Mode::Command
            || !self.change_settled()
        {
            return;
        }
        if let Some(frame) = self
            .macro_replay
            .as_mut()
            .and_then(|replay| replay.frames.last_mut())
            && frame.register == MacroReplayIdentity::RepeatChange
            && frame.next_input > 0
        {
            frame.repetitions_remaining = 0;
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

    /// The input being handled is a count digit.
    pub(super) fn note_change_count_key(&mut self) {
        if self.submode_return.is_some()
            && let Some(unit) = self.change_unit.as_mut()
            && !unit.excluded
            && let Some(position) = unit.change.inputs.len().checked_sub(1)
        {
            unit.change.submode_count_keys.push(position);
        }
    }

    pub(super) fn note_change_sequence_cancelled(&mut self) {
        if self.submode_return.is_some()
            && let Some(unit) = self.change_unit.as_mut()
        {
            unit.cancelled_in_submode = true;
        }
    }

    /// The running editing command found it could not run, as opposed to
    /// running and leaving the text as it was. A command on a Visual selection
    /// always runs, as in Vim.
    pub(super) fn note_change_refused(&mut self) {
        if let Some(unit) = self.change_unit.as_mut() {
            unit.refused_edit = !unit.change.selected;
        }
    }

    /// `command` finished without reporting a failure.
    pub(super) fn note_change_command_ran(&mut self, command: EditorCommand) {
        if let Some(unit) = self.change_unit.as_mut() {
            let refused = std::mem::take(&mut unit.refused_edit);
            unit.ran_edit |= !refused && edits_text(command);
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
        if !self.admits_repeat(EditorCommand::RepeatLastChange) {
            return Ok(());
        }
        let Some(change) = self.last_change.clone() else {
            self.action_failed("no text change to repeat");
            return Ok(());
        };
        self.replay_change(&change, count.or(change.count))
    }

    /// Repeats the last change command, whether or not it changed the text.
    /// A count replaces every count the command was given and stays for later
    /// repeats; a change made through a selection has no count to replace.
    pub(super) fn repeat_last_change_command(&mut self, count: Option<usize>) -> Result<()> {
        if !self.admits_repeat(EditorCommand::RepeatLastChangeCommand) {
            return Ok(());
        }
        let Some(mut change) = self.last_change_command.clone() else {
            self.action_failed("no change to repeat");
            return Ok(());
        };
        if let Some(count) = count
            && !change.selected
        {
            change = Arc::new(change.with_count(count));
            self.last_change_command = Some(Arc::clone(&change));
        }
        self.replay_change(&change, change.count)
    }

    fn admits_repeat(&mut self, command: EditorCommand) -> bool {
        if !crate::keymap::admission::admits_command(self.key_binding_scope(), command) {
            self.action_failed(format!("{} needs a buffer", command.metadata().name));
            return false;
        }
        self.change_unit = None;
        true
    }

    fn replay_change(&mut self, change: &Change, count: Option<usize>) -> Result<()> {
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
            frame.prefix = Some((count, register));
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

/// Whether running `command` is a change on its own, even one that alters no
/// text. Commands that may edit as a side effect, such as saving, or only
/// after a prompt or background result are not.
fn edits_text(command: EditorCommand) -> bool {
    let policy = command.action_policy();
    policy.requires_writable_buffer
        && policy.effects.contains(&ActionEffect::Text)
        && !policy.effects.iter().any(|effect| {
            matches!(
                effect,
                ActionEffect::Background | ActionEffect::Prompt | ActionEffect::File
            )
        })
        && !matches!(command, EditorCommand::Undo | EditorCommand::Redo)
}

#[cfg(test)]
#[path = "tests/repeat_change.rs"]
mod tests;
