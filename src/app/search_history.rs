// SPDX-License-Identifier: MPL-2.0

//! Search traversal, macros, clipboard actions, undo, and viewport scrolling.

use std::path::Path;

use crate::pasted_image::ImageFormat;

// Application-module dependencies:
use super::MacroReplayIdentity;
use super::{
    App, Assoc, BindingScope, BindingTarget, DEFAULT_MACRO_REGISTER, EditorCommand,
    MACRO_REPLAY_BATCH_INPUTS, MAX_MACRO_REPLAY_ATOMIC_REPETITIONS, MAX_MACRO_REPLAY_DEPTH,
    MAX_MACRO_REPLAY_WORK, MacroReplay, MacroReplayAction, MacroReplayCommand, MacroReplayFrame,
    Mode, Offset, Position, Range, Register, Result, SearchMode, SearchQuery, SearchRegion,
    SearchSelectionPresentation, Selection, SelectionSemantics, Transaction, ViewAlignment,
    buffer_language, move_projected_start_backward, next_offset, next_visible_row, offsets_after,
    offsets_before, previous_offset, previous_visible_row, primary_match, project_visible_rows,
    region_spans, word_bounds,
};
use crate::input::InputEvent;

#[derive(Clone, Copy, Debug)]
pub(super) struct CharacterFind {
    character: char,
    forward: bool,
    till: bool,
    line_local: bool,
}

impl App {
    pub(super) fn resolve_motion_exclusivity(
        &self,
        option: Option<crate::keymap::program::Exclusivity>,
        command: crate::command::CommandId,
    ) -> bool {
        use crate::command::descriptor::MotionDirection;
        use crate::keymap::program::Exclusivity;
        match option {
            Some(Exclusivity::Exclusive) => true,
            Some(Exclusivity::Backward) => {
                let crate::command::CommandId::Editor(command) = command else {
                    return false;
                };
                match command.motion_direction() {
                    Some(MotionDirection::Forward) => false,
                    Some(MotionDirection::Backward) => true,
                    Some(MotionDirection::LastFind) => {
                        self.last_character_find.is_some_and(|find| !find.forward)
                    }
                    Some(MotionDirection::ReverseLastFind) => {
                        self.last_character_find.is_some_and(|find| find.forward)
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }

    pub(super) fn repeat_character_find(&mut self, reverse: bool, count: usize) {
        let Some(mut find) = self.last_character_find else {
            self.action_failed("no character find to repeat");
            return;
        };
        find.forward ^= reverse;
        self.run_character_find(find, count, true);
    }

    pub(super) fn find_character_on_line(
        &mut self,
        character: char,
        forward: bool,
        till: bool,
        count: usize,
    ) {
        let find = CharacterFind {
            character,
            forward,
            till,
            line_local: true,
        };
        self.last_character_find = Some(find);
        self.run_character_find(find, count, false);
    }

    fn run_character_find(&mut self, find: CharacterFind, count: usize, repeated: bool) {
        let buffer = self.active_buffer();
        let extend = self.motion_extends();
        let mut missed = false;
        let mut matched = false;
        let selection = self.active().selection.transform(|range| {
            let row = buffer.offset_to_row(range.head);
            let start = buffer.line_to_offset(row);
            let end = start + buffer.line_len(row);
            let destination = |offset| {
                if find.till && !find.line_local {
                    if find.forward {
                        previous_offset(buffer, offset).unwrap_or(range.head)
                    } else {
                        next_offset(buffer, offset).unwrap_or(range.head)
                    }
                } else if find.till {
                    if find.forward {
                        buffer.previous_grapheme(offset)
                    } else {
                        buffer.next_grapheme(offset)
                    }
                } else {
                    offset
                }
            };
            let accepts = |offset: &usize| {
                buffer.char_at(*offset) == Some(find.character)
                    && !(repeated
                        && count.max(1) == 1
                        && find.till
                        && destination(*offset) == range.head)
            };
            // Count delimiters, then adjust the final match once. Repeating
            // till skips its adjacent delimiter rather than finding it again.
            let found = if find.forward && find.line_local {
                let mut position = buffer.next_grapheme(range.head).min(end);
                crate::grapheme::clusters(buffer.text().rope().slice(position..end).chars())
                    .map(|cluster| {
                        let offset = position;
                        position += cluster.chars;
                        offset
                    })
                    .filter(accepts)
                    .nth(count.max(1) - 1)
            } else if find.line_local {
                std::iter::successors(
                    (range.head > start).then(|| buffer.previous_grapheme(range.head)),
                    |offset| (*offset > start).then(|| buffer.previous_grapheme(*offset)),
                )
                .filter(accepts)
                .nth(count.max(1) - 1)
            } else if find.forward {
                offsets_after(buffer, range.head)
                    .filter(accepts)
                    .nth(count.max(1) - 1)
            } else {
                offsets_before(buffer, range.head)
                    .filter(accepts)
                    .nth(count.max(1) - 1)
            };
            let Some(target) = found.map(destination) else {
                missed = true;
                return range;
            };
            matched = true;
            if extend {
                range.extend_to(target)
            } else {
                Range::point(target)
            }
        });
        if missed {
            self.action_failed(format!("character not found: {}", find.character));
            return;
        }
        if !matched {
            return;
        }
        let exclusive = self.step_exclusive && extend;
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.mark_selection_semantics(if exclusive {
            SelectionSemantics::ExclusiveMotion
        } else {
            SelectionSemantics::Runyte
        });
        pane.preserve_scroll = false;
        // An adjacent forward till target can leave the caret stationary yet
        // successfully select the current character for an operator.
        self.grammar.note_binding_effect();
    }

    /// The keys a command is reached by, for a message that has to name one.
    pub(super) fn binding_label(&self, command: EditorCommand) -> String {
        self.keymap
            .bindings_for_scope(Mode::Normal, BindingScope::Global)
            .find(|binding| binding.target == BindingTarget::Editor(command))
            .map_or_else(
                || format!(":{}", command.metadata().name),
                |binding| binding.sequence.to_string(),
            )
    }

    pub(super) fn clipboard_yank(&mut self) {
        let register = self.yank_value(self.active().selection.is_linewise());
        match self.ports.clipboard().write(&register.text) {
            Ok(()) => self.status("yanked to system clipboard"),
            Err(error) => {
                self.error_from("Clipboard", "Clipboard operation failed", error.to_string())
            }
        }
    }

    pub(super) fn clipboard_paste_count(
        &mut self,
        before: bool,
        linewise_extent: bool,
        count: usize,
    ) {
        match self.ports.clipboard().read() {
            Ok(text) if text.is_empty() => {
                self.status("system clipboard is empty");
                self.sequence_halted = true;
            }
            Ok(text) => {
                let linewise = text.ends_with('\n');
                let Some(register) = self.counted_register(
                    Register {
                        text,
                        linewise,
                        directory: None,
                        block: None,
                        literal_returns: false,
                    },
                    count,
                ) else {
                    return;
                };
                self.paste_register(
                    &register,
                    if before {
                        super::editing::Paste::BeforeOrReplace
                    } else {
                        super::editing::Paste::AfterOrReplace
                    },
                    linewise_extent,
                );
            }
            Err(error) => {
                self.error_from("Clipboard", "Clipboard operation failed", error.to_string());
            }
        }
    }

    /// Pastes whatever the system clipboard holds, preferring an image.
    ///
    /// This command brings a picture into a document. A
    /// terminal cannot draw one, so the image is stored in the workspace and
    /// the document is given a numbered Markdown reference to it; the rendered
    /// page then shows that reference as its description alone.
    ///
    /// A clipboard holding no image, or one this platform has no helper to
    /// hand an image over with, falls through to the ordinary system-clipboard
    /// text paste. Both bound keys use this command, so the clipboard format
    /// does not require choosing a different command before pasting.
    pub(super) fn clipboard_paste_any(&mut self, linewise_extent: bool) {
        self.sequence_halted = false;
        match self.ports.clipboard().read_image() {
            Ok(Some(bytes)) => self.paste_clipboard_image(&bytes),
            Ok(None) => {
                self.clipboard_paste_count(false, linewise_extent, 1);
            }
            Err(error) => {
                self.error_from("Clipboard", "Clipboard operation failed", error.to_string())
            }
        }
    }

    /// Stores a clipboard image in the workspace and writes its reference.
    ///
    /// The refusals come before the write: a buffer that will not take the
    /// reference must not leave a file behind in `.runyte` that nothing points
    /// at.
    fn paste_clipboard_image(&mut self, bytes: &[u8]) {
        if let Some(reason) = self.active_buffer().read_only_reason() {
            self.action_failed(reason);
            return;
        }
        if self.active_buffer().is_directory() {
            self.action_failed("a directory listing does not hold images");
            return;
        }
        // Pasted images live in the workspace state directory, which a plain
        // session never creates.
        if self.is_editor_mode() {
            self.mark_unavailable(format!(
                "pasting an image {}",
                crate::service_health::EDITOR_MODE_REASON
            ));
            return;
        }
        let Some(format) = ImageFormat::detect(bytes) else {
            self.action_failed("the system clipboard image is in an unrecognised format");
            return;
        };
        let stored = match crate::pasted_image::store(&self.state_root, bytes, format) {
            Ok(path) => path,
            Err(error) => {
                self.error_from(
                    "Clipboard",
                    "Cannot store the pasted image",
                    error.to_string(),
                );
                return;
            }
        };
        let target = self.image_reference_target(&stored);
        let number = crate::pasted_image::next_number(self.active_buffer().lines());
        let reference = crate::pasted_image::reference(number, &target);
        // Insert and Replace put the reference where the caret is, exactly as
        // typing it would. The modal modes go through the register paste so
        // that a bare caret pastes after itself and a selection is replaced,
        // which is what every other paste in this editor does.
        if self.accepts_text_input() {
            self.insert_text(&reference);
        } else {
            self.paste_register(
                &Register {
                    text: reference,
                    linewise: false,
                    directory: None,
                    block: None,
                    literal_returns: false,
                },
                super::editing::Paste::AfterOrReplace,
                false,
            );
        }
        self.status(format!("pasted Image {number} as {target}"));
    }

    /// How a stored image is spelled in the document that refers to it.
    ///
    /// Project-relative rather than relative to the document: a scratchpad has
    /// no directory of its own for a link to be relative to, and these
    /// documents are written to be handed to tools that resolve paths from the
    /// workspace root. A state root configured outside the project has no
    /// relative spelling and keeps its absolute one, so both spellings go
    /// through the same normalisation rather than only the one that is usually
    /// taken.
    fn image_reference_target(&self, stored: &Path) -> String {
        let path = stored
            .strip_prefix(&self.project_root)
            .unwrap_or(stored)
            .to_string_lossy();
        // Windows separators use Markdown's slash spelling; on Unix a
        // backslash belongs to the filename and must survive link decoding.
        #[cfg(windows)]
        let path = path.replace('\\', "/");
        crate::pasted_image::destination(&path)
    }

    /// Start-only operation; the default key owns the recording toggle.
    pub(super) fn record_default_macro(&mut self) {
        self.start_macro_recording(DEFAULT_MACRO_REGISTER);
    }

    pub(super) fn start_macro_recording(&mut self, register: char) {
        if register.is_control() {
            self.action_failed("macro register must be printable");
            return;
        }
        if let Some(active) = self.recording_macro {
            self.action_failed(format!(
                "already recording macro @{active}; {} stops it",
                self.macro_stop_hint()
            ));
            return;
        }
        self.macros.insert(register, Vec::new());
        self.macro_staging.clear();
        self.recording_macro = Some(register);
        self.status(format!(
            "recording macro @{register}; {} stops",
            self.macro_stop_hint()
        ));
    }

    fn macro_stop_hint(&self) -> String {
        self.key_text(crate::key_spelling::actionable::MACRO_RECORD)
    }

    pub(super) fn stop_macro_recording(&mut self) {
        self.macro_staging.clear();
        let Some(register) = self.recording_macro.take() else {
            self.status("no macro is being recorded");
            return;
        };
        self.last_recorded_macro = Some(register);
        let length = self.macros.get(&register).map_or(0, Vec::len);
        self.status(format!("recorded macro @{register}; {length} input(s)"));
    }

    pub(super) fn replay_last_macro(&mut self, count: usize) -> Result<()> {
        let Some(register) = self.last_replayed_macro else {
            self.action_failed("no macro has been replayed");
            return Ok(());
        };
        self.replay_macro(register, count)
    }

    pub(super) fn replay_macro(&mut self, register: char, count: usize) -> Result<()> {
        let Some(inputs) = self.macros.remove(&register) else {
            self.action_failed(if register == DEFAULT_MACRO_REGISTER {
                format!(
                    "no default macro recorded; {} records one",
                    self.key_text(crate::key_spelling::actionable::MACRO_RECORD)
                )
            } else {
                format!("macro @{register} is empty")
            });
            return Ok(());
        };

        let result = self.replay_inputs(MacroReplayIdentity::Recorded(register), &inputs, count);
        self.macros.insert(register, inputs);
        result
    }

    pub(super) fn replay_configured_macro(
        &mut self,
        binding: crate::keymap::macros::Binding,
        count: usize,
    ) -> Result<()> {
        use crate::keymap::macros::Binding;
        let identity = MacroReplayIdentity::Configured(binding.clone());
        let keys = match binding {
            Binding::Named(name) => {
                let Some(definition) = self.keymap.macros.get(&name) else {
                    self.action_failed(format!("unknown macro {name:?}"));
                    return Ok(());
                };
                definition.keys.clone()
            }
            Binding::Inline(keys) => keys,
        };
        let inputs = keys.into_iter().map(InputEvent::Key).collect::<Vec<_>>();
        self.replay_inputs(identity, &inputs, count)
    }

    pub(super) fn replay_inputs(
        &mut self,
        register: MacroReplayIdentity,
        inputs: &[InputEvent],
        count: usize,
    ) -> Result<()> {
        if let Some(replay) = self.macro_replay.as_mut() {
            if let Some(cycle_start) = replay
                .frames
                .iter()
                .position(|frame| frame.register == register)
            {
                let mut chain = replay.frames[cycle_start..]
                    .iter()
                    .map(|frame| format!("@{}", frame.register))
                    .collect::<Vec<_>>();
                chain.push(format!("@{register}"));
                replay.abort_reason = Some(format!(
                    "recursive macro replay stopped: {}",
                    chain.join(" -> ")
                ));
                return Ok(());
            }
            if replay.frames.len() >= MAX_MACRO_REPLAY_DEPTH {
                replay.abort_reason = Some(format!(
                    "macro replay stopped at the {MAX_MACRO_REPLAY_DEPTH}-level nesting limit"
                ));
                return Ok(());
            }
        }

        // Validate one snapshot before cloning it. The scan itself stops just
        // past the remaining budget, so rejecting a huge recording cannot do
        // huge work or copy input that this replay can never reach.
        let remaining_work = self
            .macro_replay
            .as_ref()
            .map_or(MAX_MACRO_REPLAY_WORK, |replay| replay.remaining_work);
        let snapshot_work = inputs
            .iter()
            .try_fold(0usize, |work, input| {
                let next =
                    work.saturating_add(Self::macro_input_work(input, remaining_work - work));
                (next <= remaining_work).then_some(next)
            })
            .unwrap_or_else(|| remaining_work.saturating_add(1));
        if snapshot_work > remaining_work {
            let processed = self
                .macro_replay
                .as_ref()
                .map_or(0, |replay| replay.processed_work);
            let reason = Self::macro_replay_limit_reason(processed);
            if let Some(replay) = self.macro_replay.as_mut() {
                replay.abort_reason = Some(reason);
            } else {
                self.action_failed(reason);
            }
            return Ok(());
        }

        // Only an admitted recorded replay changes the remembered register.
        // Recording, configured macros, failed admission and dot leave it alone.
        if let MacroReplayIdentity::Recorded(register) = &register {
            self.last_replayed_macro = Some(*register);
        }
        let frame = MacroReplayFrame {
            register: register.clone(),
            inputs: inputs.to_vec(),
            repetitions_remaining: count,
            next_input: 0,
            prefix: None,
        };
        if let Some(replay) = self.macro_replay.as_mut() {
            replay.frames.push(frame);
            return Ok(());
        }

        self.macro_replay_generation = self.macro_replay_generation.wrapping_add(1);
        self.macro_replay = Some(MacroReplay {
            root_register: register,
            frames: vec![frame],
            commands: Vec::new(),
            remaining_work: MAX_MACRO_REPLAY_WORK,
            processed_work: 0,
            abort_reason: None,
            last_action_error: false,
        });
        self.macro_replay_progress_status();
        Ok(())
    }

    /// Whether a frontend should schedule another cooperative playback slice.
    pub fn macro_replay_pending(&self) -> bool {
        self.macro_replay.is_some()
    }

    /// Advances one bounded slice and returns whether replay state changed.
    pub fn advance_macro_replay(&mut self) -> Result<bool> {
        if self.macro_replay.is_none() {
            return Ok(false);
        }

        let slice_start_work = self
            .macro_replay
            .as_ref()
            .map_or(0, |replay| replay.processed_work);
        loop {
            if self.macro_replay.as_ref().is_some_and(|replay| {
                replay.processed_work.saturating_sub(slice_start_work) >= MACRO_REPLAY_BATCH_INPUTS
            }) {
                break;
            }
            if let Some(reason) = self
                .macro_replay
                .as_mut()
                .and_then(|replay| replay.abort_reason.take())
            {
                self.abort_macro_replay(reason);
                return Ok(true);
            }

            let action = self.next_macro_replay_action();
            if let Some(reason) = self
                .macro_replay
                .as_mut()
                .and_then(|replay| replay.abort_reason.take())
            {
                self.abort_macro_replay(reason);
                return Ok(true);
            }
            let Some((action, work)) = action else {
                let finished = self.finish_macro_replay_if_exhausted();
                debug_assert!(finished);
                return Ok(true);
            };

            if let Some(replay) = self.macro_replay.as_mut() {
                replay.remaining_work -= work;
                replay.processed_work += work;
            }
            let outcome = match action {
                MacroReplayAction::Input(input) => self.handle_replayed_input(input),
                MacroReplayAction::Command(invocation, owner, finished) => {
                    self.program_undo = owner;
                    let previous = self.executing_program;
                    self.executing_program = self.program_undo.is_some();
                    self.capturing_change_input = true;
                    let result = self.execute(invocation).map(|_| ());
                    self.capturing_change_input = false;
                    self.executing_program = previous;
                    self.record_visual_mark();
                    if finished || result.is_err() || self.status_error || self.sequence_halted {
                        self.finish_program_undo(
                            result.is_ok() && !self.status_error && !self.sequence_halted,
                        );
                        if !finished && let Some(replay) = self.macro_replay.as_mut() {
                            replay.commands.pop();
                            self.finish_program_selection_history();
                        }
                    } else if let Some(command) = self
                        .macro_replay
                        .as_mut()
                        .and_then(|r| r.commands.last_mut())
                    {
                        command.program_undo = self.program_undo.take();
                    }
                    result
                }
            };
            self.settle_one_command_mode();
            self.finish_change_input(outcome.is_ok());
            if let Err(error) = outcome {
                self.finish_repeat_undo();
                self.finish_deferred_program_undo();
                self.macro_replay = None;
                self.command_mode = None;
                self.reset_program_input();
                return Err(error);
            }
            if let Some(replay) = self.macro_replay.as_mut() {
                replay.last_action_error = self.status_error;
            }
            if self.should_quit || self.workspace_switch.is_some() {
                self.finish_repeat_undo();
                self.finish_deferred_program_undo();
                self.macro_replay = None;
                self.command_mode = None;
                self.reset_program_input();
                return Ok(true);
            }
        }

        if self.finish_macro_replay_if_exhausted() {
            return Ok(true);
        }
        if self
            .macro_replay
            .as_ref()
            .is_some_and(|replay| !replay.last_action_error)
        {
            self.macro_replay_progress_status();
        }
        Ok(true)
    }

    /// Drops exhausted top frames without consuming the caller's next action.
    fn prune_exhausted_macro_frames(&mut self) {
        loop {
            let exhausted = self.macro_replay.as_ref().is_some_and(|replay| {
                replay.commands.is_empty()
                    && replay.frames.last().is_some_and(|frame| {
                        frame.inputs.is_empty() || frame.repetitions_remaining == 0
                    })
            });
            if !exhausted {
                break;
            }
            let repeated = self
                .macro_replay
                .as_mut()
                .unwrap()
                .frames
                .pop()
                .is_some_and(|frame| frame.register == MacroReplayIdentity::RepeatChange);
            if repeated {
                self.finish_repeat_undo();
            }
            // Return before fetching the caller's next text or command.
            self.settle_one_command_mode();
        }
    }

    fn finish_macro_replay_if_exhausted(&mut self) -> bool {
        self.prune_exhausted_macro_frames();
        if self
            .macro_replay
            .as_ref()
            .is_none_or(|replay| !replay.commands.is_empty() || !replay.frames.is_empty())
        {
            return false;
        }
        let replay = self
            .macro_replay
            .take()
            .expect("exhausted macro replay was just inspected");
        if !replay.last_action_error {
            self.status(format!(
                "replayed macro @{}; {} work unit(s)",
                replay.root_register, replay.processed_work
            ));
        }
        self.settle_one_command_mode();
        true
    }

    fn next_macro_replay_action(&mut self) -> Option<(MacroReplayAction, usize)> {
        self.prune_exhausted_macro_frames();
        let replay = self.macro_replay.as_mut()?;
        if let Some(command) = replay.commands.last_mut() {
            if replay.remaining_work == 0 {
                replay.abort_reason = Some(Self::macro_replay_limit_reason(replay.processed_work));
                return None;
            }
            let invocation = command.invocation.clone();
            let owner = command.program_undo.take();
            command.repetitions_remaining -= 1;
            let finished = command.repetitions_remaining == 0;
            if command.repetitions_remaining == 0 {
                replay.commands.pop();
            }
            return Some((MacroReplayAction::Command(invocation, owner, finished), 1));
        }
        let frame = replay.frames.last_mut()?;
        if let Some((count, register)) = frame.prefix.take() {
            self.grammar.set_repeat_count(count);
            self.selected_register = register;
            self.change_register_prefix = Some(register);
        }
        let work = Self::macro_input_work(&frame.inputs[frame.next_input], replay.remaining_work);
        if work > replay.remaining_work {
            replay.abort_reason = Some(Self::macro_replay_limit_reason(replay.processed_work));
            return None;
        }
        let input = frame.inputs[frame.next_input].clone();
        frame.next_input += 1;
        if frame.next_input == frame.inputs.len() {
            frame.next_input = 0;
            frame.repetitions_remaining -= 1;
        }
        Some((MacroReplayAction::Input(input), work))
    }

    pub(super) fn macro_input_work(input: &super::InputEvent, remaining_work: usize) -> usize {
        match input {
            super::InputEvent::Text(text) => text
                .chars()
                .take(remaining_work.saturating_add(1))
                .count()
                .max(1),
            super::InputEvent::Key(_)
            | super::InputEvent::ClipboardPaste
            | super::InputEvent::Pointer(_) => 1,
        }
    }

    fn macro_replay_limit_reason(processed_work: usize) -> String {
        format!(
            "macro replay stopped after {processed_work} work unit(s); \
             {MAX_MACRO_REPLAY_WORK}-unit safety limit reached"
        )
    }

    /// Charges semantic repetitions resolved from already-charged raw input.
    /// Returning false leaves the intent unapplied and makes the whole root
    /// replay abort at the next scheduler boundary.
    pub(super) fn macro_replay_aborted(&self) -> bool {
        self.macro_replay
            .as_ref()
            .is_some_and(|replay| replay.abort_reason.is_some())
    }

    pub(super) fn reserve_macro_replay_range_work(&mut self, repetitions: usize) -> bool {
        self.reserve_macro_replay_program_work(&[repetitions])
    }

    pub(super) fn reserve_macro_replay_program_work(&mut self, repetitions: &[usize]) -> bool {
        let Some(replay) = self.macro_replay.as_mut() else {
            return true;
        };
        if repetitions
            .iter()
            .any(|&n| n > MAX_MACRO_REPLAY_ATOMIC_REPETITIONS)
        {
            replay.abort_reason = Some(format!(
                "macro replay stopped after {} work unit(s); counted range exceeds the \
                 {MAX_MACRO_REPLAY_ATOMIC_REPETITIONS}-repetition per-action limit",
                replay.processed_work
            ));
            return false;
        }
        let work = repetitions
            .iter()
            .fold(0usize, |total, n| total.saturating_add(n.saturating_sub(1)));
        if work > replay.remaining_work {
            replay.abort_reason = Some(Self::macro_replay_limit_reason(replay.processed_work));
            return false;
        }
        replay.remaining_work -= work;
        replay.processed_work += work;
        true
    }

    pub(super) fn defer_macro_command(
        &mut self,
        invocation: super::CommandInvocation,
        repetitions: usize,
    ) {
        if repetitions == 0 {
            return;
        }
        let replay = self
            .macro_replay
            .as_mut()
            .expect("only replayed input defers counted macro commands");
        replay.commands.push(MacroReplayCommand {
            invocation,
            repetitions_remaining: repetitions,
            program_undo: None,
        });
    }

    pub(super) fn macro_replay_progress_status(&mut self) {
        let Some(replay) = self.macro_replay.as_ref() else {
            return;
        };
        let register = replay.root_register.clone();
        let processed = replay.processed_work;
        let cancel = self.keymap.ui().label(
            crate::keymap::ui::Owner::MacroReplay,
            crate::keymap::ui::Action::Cancel,
        );
        self.status(format!(
            "replaying macro @{register}; {processed} work unit(s) · {cancel} cancels"
        ));
    }

    /// Cancels generated input but keeps actions that already completed.
    pub fn cancel_macro_replay(&mut self) -> bool {
        self.finish_repeat_undo();
        self.change_unit = None;
        self.finish_deferred_program_undo();
        let Some(replay) = self.macro_replay.take() else {
            return false;
        };
        self.reset_program_input();
        self.finish_one_command_mode();
        self.status(format!(
            "macro replay @{} cancelled after {} work unit(s)",
            replay.root_register, replay.processed_work
        ));
        true
    }

    fn abort_macro_replay(&mut self, reason: String) {
        self.finish_repeat_undo();
        self.change_unit = None;
        self.finish_deferred_program_undo();
        self.macro_replay = None;
        self.reset_program_input();
        self.finish_one_command_mode();
        self.action_failed(reason);
    }

    pub(super) fn undo(&mut self) {
        self.step_history(false);
    }

    pub(super) fn redo(&mut self) {
        self.step_history(true);
    }

    fn step_history(&mut self, redo: bool) {
        self.last_undo = None;
        let buffer_id = self.active().buffer;
        self.commit_edit_checkpoint(buffer_id);
        let diff_before = self
            .diffs
            .iter()
            .any(|session| session.has_buffer(buffer_id))
            .then(|| self.buffers[buffer_id].text().clone());
        let language_before = buffer_language(&self.buffers[buffer_id], &self.registry);
        let panes = self.panes_on_text_rows(buffer_id);
        let transactions = if redo {
            self.buffers[buffer_id].redo_with_transactions()
        } else {
            self.buffers[buffer_id].undo_with_transactions()
        };
        let Some(transactions) = transactions else {
            self.status(if redo {
                "nothing to redo"
            } else {
                "nothing to undo"
            });
            return;
        };
        if let Some(before) = diff_before.as_ref() {
            let after = self.buffers[buffer_id].text();
            for session in &mut self.diffs {
                session.note_history(buffer_id, before, after, &transactions);
            }
        }
        self.map_transaction_views(buffer_id, &transactions);
        self.resync_replaced_buffer(buffer_id, language_before);
        self.normalize_buffer(buffer_id);
        self.keep_carets_on_text_rows(buffer_id, &panes);
        self.last_undo = changed_span(&transactions).map(|changed| LastUndo {
            pane: self.active_pane,
            buffer: buffer_id,
            revision: self.buffers[buffer_id].revision(),
            changed,
            redo,
        });
        self.status(if redo { "redo" } else { "undo" });
        self.report_new_registry_errors();
    }

    /// Moves to where the change just undone or redone began, as Vim does: to
    /// the place its edits started, or when that is not beside what changed,
    /// to the first row that did.
    pub(super) fn move_to_undone_change(&mut self) {
        let last = self.last_undo.take();
        let buffer = self.active_buffer();
        let Some(last) = last.filter(|last| {
            last.pane == self.active_pane
                && last.buffer == self.active().buffer
                && last.revision == buffer.revision()
        }) else {
            return;
        };
        let rows = buffer.offset_to_row(last.changed.0)..=buffer.offset_to_row(last.changed.1);
        // A caret already after a final line break can stay there.
        let last_row = self
            .last_caret_row(buffer)
            .max(buffer.offset_to_row(self.active().selection.primary().head));
        let first = *rows.start();
        let near = |row: usize| row + 1 >= first && row <= *rows.end() + 1 && row <= last_row;
        let at = |position: Position| {
            let column = position.col.min(buffer.line_len(position.row));
            Range::point(buffer.clamp_offset(buffer.line_to_offset(position.row) + column, false))
        };
        let carets = self.active().selection.ranges().len();
        let selection = match buffer.last_edit_start(last.redo) {
            // Several carets go back only together.
            Some(start) if carets > 1 => {
                if carets != start.positions.len()
                    || start.positions.iter().any(|start| start.row > last_row)
                {
                    return;
                }
                let positions = start.positions.iter().copied();
                Selection::new(positions.map(at).collect(), start.primary)
            }
            None if carets > 1 => return,
            Some(start) if near(start.positions[start.primary].row) => {
                Selection::single(at(start.positions[start.primary]))
            }
            _ => Selection::point(super::movement::first_non_blank(
                buffer,
                first.min(last_row),
            )),
        };
        self.active_mut().preserve_scroll = false;
        self.active_mut().replace_selection(selection);
        self.reveal_active_selection_from_folds();
    }

    /// Keeps pane selections and remembered jumps attached to their logical
    /// text while an edit or history checkpoint applies transactions.
    pub(super) fn map_transaction_views(&mut self, buffer_id: usize, transactions: &[Transaction]) {
        for transaction in transactions {
            for (page, positions) in &mut self.markdown_positions {
                if self.buffers[*page].markdown_render_source() == Some(buffer_id) {
                    positions.map_source(transaction);
                }
            }
            for pane in self.panes.values_mut() {
                // Every pane's history can hold this buffer, not just the
                // panes currently showing it.
                pane.jumps.map(buffer_id, transaction);
                if let Some(origin) = &mut pane.markdown_origin
                    && origin.source == buffer_id
                {
                    origin.source_offset =
                        transaction.map_offset(origin.source_offset, crate::text::Assoc::After);
                }
                if pane.buffer == buffer_id {
                    // Mapping changes coordinates, not the operation that
                    // created them, so each pane keeps its selection model.
                    pane.selection = pane.selection.map(transaction);
                    pane.preserve_scroll = false;
                }
            }
            // A scoped search must follow its region through edits for the same
            // reason a selection must: the offsets it stored describe text, not
            // positions, and `n` would otherwise wrap over the wrong span.
            if let Some(region) = &mut self.search.region
                && region.buffer == buffer_id
            {
                for span in &mut region.spans {
                    *span = span.map(transaction);
                }
            }
        }
    }

    /// The text the primary selection or the word under the caret stands for,
    /// which `*` searches for in both grammars.
    fn selection_search_pattern(&mut self) -> Option<String> {
        let buffer = self.active_buffer();
        let primary = self.active().selection.primary();
        let pattern = if primary.is_empty() && !self.active().selection.mode_imposed_linewise() {
            let (from, to) = word_bounds(buffer, primary.head);
            buffer.slice(from, to)
        } else {
            let (from, to) = self.inclusive_operative_range(&primary);
            buffer.slice(from, to)
        };
        if pattern.is_empty() || pattern.contains('\n') {
            self.action_failed("search selection must be non-empty and on one line");
            return None;
        }
        Some(pattern)
    }

    /// The pattern `*` would search for, without the search: the selection and
    /// mode are left alone, so a bound sequence decides what to do with it,
    /// such as `[search-set-from-selection, search-next]` to step to the next
    /// occurrence of the word under the caret.
    pub(super) fn set_search_from_selection(&mut self) {
        let Some(pattern) = self.selection_search_pattern() else {
            self.sequence_halted = true;
            return;
        };
        self.search = SearchQuery {
            pattern,
            mode: SearchMode::Sensitive,
            region: None,
            whole_word: None,
        };
        self.status(format!("search: {}", self.search.pattern));
    }

    pub(super) fn repeat_search(&mut self, reverse: bool) {
        self.repeat_search_count(reverse, 1);
    }

    pub(super) fn repeat_search_count(&mut self, reverse: bool, count: usize) {
        if self.search.pattern.is_empty() {
            self.action_failed("no previous search");
            return;
        }
        self.step_search(!reverse, count, false);
    }

    pub(super) fn extend_search(&mut self, reverse: bool) {
        if self.search.pattern.is_empty() {
            self.action_failed("no previous search");
            return;
        }
        self.step_search(!reverse, 1, true);
    }

    /// Every match of the committed query, in buffer order.
    ///
    /// A region from another buffer is ignored rather than honoured: the spans
    /// mean nothing there, and silently searching a stale region would be worse
    /// than searching the whole file.
    pub(super) fn search_matches(&self) -> Result<Vec<Range>, regex::Error> {
        let buffer = self.active_buffer();
        let spans = self
            .search
            .region
            .as_ref()
            .filter(|region| region.buffer == self.active().buffer)
            .map(|region| region_spans(buffer, region));
        self.search.matches(buffer, spans.as_deref())
    }

    /// The spans a search started now would be confined to.
    ///
    /// A bare caret is a one-character range in this grammar, so requiring two
    /// characters is what separates "I selected something" from "my cursor is
    /// sitting somewhere". Successive searches narrow, by design: `x x x` then
    /// `s` then `/` walks from three lines to the matches inside them.
    pub(super) fn scoping_region(&self) -> Option<SearchRegion> {
        self.pane_scoping_region(self.active_pane)
    }

    /// [`Self::scoping_region`] for any pane, so a search preview can follow
    /// the pane it opened over.
    pub(super) fn pane_scoping_region(&self, pane_id: usize) -> Option<SearchRegion> {
        let pane = &self.panes[&pane_id];
        let buffer = &self.buffers[pane.buffer];
        let linewise = pane.selection.mode_imposed_linewise();
        let spans: Vec<Range> = pane
            .selection
            .ranges()
            .iter()
            .filter_map(|range| {
                let (from, to) = super::movement::selection_span(
                    buffer,
                    range,
                    pane.selection_semantics(),
                    linewise,
                );
                (linewise || to.saturating_sub(from) >= 2).then_some(if linewise {
                    Range::new(from, to)
                } else {
                    *range
                })
            })
            .collect();
        (!spans.is_empty()).then_some(SearchRegion {
            buffer: pane.buffer,
            spans,
            semantics: if linewise {
                SelectionSemantics::HalfOpen
            } else {
                pane.selection_semantics()
            },
        })
    }

    /// Runs a search and selects every match, leaving one cursor per match at
    /// the match's first character.
    ///
    /// The query is only committed when it finds something, so a typo does not
    /// cost the working `n`/`N` the person already had. Returns whether it
    /// did.
    pub(super) fn commit_search(&mut self, query: SearchQuery) -> bool {
        let previous = std::mem::replace(&mut self.search, query);
        let matches = match self.search_matches() {
            Ok(matches) => matches,
            Err(error) => {
                let pattern = std::mem::replace(&mut self.search, previous);
                self.action_failed(format!(
                    "invalid regular expression: {error} in {}",
                    pattern.pattern
                ));
                return false;
            }
        };
        if matches.is_empty() {
            let pattern = std::mem::replace(&mut self.search, previous);
            self.search_info(format!("pattern not found: {}", pattern.pattern));
            return false;
        }
        self.install_all_search_matches(matches);
        self.set_editing_role(Mode::Select);
        true
    }

    /// Select the committed query's matches without choosing an editor mode.
    pub(super) fn search_select_all_matches(&mut self) -> bool {
        if self.search.pattern.is_empty() {
            self.action_failed("no previous search");
            return false;
        }
        let matches = match self.search_matches() {
            Ok(matches) => matches,
            Err(error) => {
                self.action_failed(format!("invalid regular expression: {error}"));
                return false;
            }
        };
        if matches.is_empty() {
            self.search_info(format!("pattern not found: {}", self.search.pattern));
            self.sequence_halted = true;
            return false;
        }
        self.install_all_search_matches(matches);
        true
    }

    fn install_all_search_matches(&mut self, matches: Vec<Range>) {
        let primary = primary_match(&matches, self.active().selection.primary().from());
        let count = matches.len();
        self.push_jump();
        let pane = self.active_mut();
        pane.replace_selection(Selection::new(matches, primary));
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
        pane.preserve_scroll = false;
        let presentation = SearchSelectionPresentation {
            pane: self.active_pane,
            revision: self.active().selection_revision,
        };
        self.search_selection = Some(presentation);
        self.status(format!(
            "match {}/{count} (all selected): {}",
            primary + 1,
            self.search.pattern
        ));
    }

    /// `n` and `N`: select only the next or previous search match.
    ///
    /// A committed search initially selects every match for a direct batch
    /// edit. Cycling signals a single-match intent, so it reduces that
    /// multi-selection while retaining the query and its region for later
    /// repeats. A search over three selected lines can therefore never wrap
    /// out of them.
    fn step_search(&mut self, forward: bool, count: usize, extend: bool) {
        let matches = match self.search_matches() {
            Ok(matches) => matches,
            Err(error) => {
                self.action_failed(format!("invalid regular expression: {error}"));
                return;
            }
        };
        if matches.is_empty() {
            self.search_info(format!("pattern not found: {}", self.search.pattern));
            self.sequence_halted = true;
            return;
        }
        let current = self.active().selection.primary().from();
        let first = if forward {
            matches
                .iter()
                .position(|range| range.from() > current)
                .unwrap_or(0)
        } else {
            matches
                .iter()
                .rposition(|range| range.from() < current)
                .unwrap_or(matches.len() - 1)
        };
        let distance = count.saturating_sub(1) % matches.len();
        let index = if forward {
            (first + distance) % matches.len()
        } else {
            (first + matches.len() - distance) % matches.len()
        };
        let total = matches.len();
        let selection = if extend {
            let existing = if self.active().selection_semantics().is_half_open() {
                self.half_open_to_inclusive(self.active().selection.clone())
            } else {
                self.active().selection.clone()
            };
            let mut ranges = existing.ranges().to_vec();
            let primary = ranges.len();
            ranges.push(matches[index]);
            Selection::new(ranges, primary)
        } else {
            Selection::single(matches[index])
        };
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
        pane.preserve_scroll = false;
        let presentation = SearchSelectionPresentation {
            pane: self.active_pane,
            revision: self.active().selection_revision,
        };
        self.search_selection = Some(presentation);
        self.status(format!(
            "match {}/{total}: {}",
            index + 1,
            self.search.pattern
        ));
    }

    pub(super) fn find_character(&mut self, character: char, forward: bool, till: bool) {
        self.last_character_find = Some(CharacterFind {
            character,
            forward,
            till,
            line_local: false,
        });
        let buffer = self.active_buffer();
        let extend = self.motion_extends();
        let mut missed = false;
        let mut matched = false;
        let selection = self.active().selection.transform(|range| {
            let found = if forward {
                offsets_after(buffer, range.head)
                    .find(|offset| buffer.char_at(*offset) == Some(character))
            } else {
                offsets_before(buffer, range.head)
                    .find(|offset| buffer.char_at(*offset) == Some(character))
            };
            let Some(mut target) = found else {
                missed = true;
                return range;
            };
            matched = true;
            if till {
                target = if forward {
                    previous_offset(buffer, target).unwrap_or(range.head)
                } else {
                    next_offset(buffer, target).unwrap_or(range.head)
                };
            }
            if extend {
                range.extend_to(target)
            } else {
                Range::point(target)
            }
        });
        if missed {
            self.action_failed(format!("character not found: {character}"));
        }
        if !matched {
            return;
        }
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.preserve_scroll = false;
    }

    /// `f`, `t`, `F`, and `T` under `editor.selecting_motions`: selects from
    /// the character under each caret through the found character, or up to
    /// it for `t` and `T`, as Helix's find motions do. Like the caret-moving
    /// finds, it takes no count.
    pub(super) fn select_to_character(&mut self, character: char, forward: bool, till: bool) {
        self.last_character_find = Some(CharacterFind {
            character,
            forward,
            till,
            line_local: false,
        });
        let buffer = self.active_buffer();
        let mut missed = false;
        let mut matched = false;
        let selection = self.active().selection.transform(|range| {
            let found = if forward {
                offsets_after(buffer, range.head)
                    .find(|offset| buffer.char_at(*offset) == Some(character))
            } else {
                offsets_before(buffer, range.head)
                    .find(|offset| buffer.char_at(*offset) == Some(character))
            };
            let Some(mut target) = found else {
                missed = true;
                return range;
            };
            // Stepping back from the match skips line terminators, so from a
            // caret on an empty row it could land behind the caret; a till
            // never selects in the direction opposite to its search.
            matched = true;
            if till {
                target = if forward {
                    previous_offset(buffer, target).map_or(range.head, |at| at.max(range.head))
                } else {
                    next_offset(buffer, target).map_or(range.head, |at| at.min(range.head))
                };
            }
            Range::new(range.head, target)
        });
        if missed {
            self.action_failed(format!("character not found: {character}"));
        }
        if !matched {
            return;
        }
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.preserve_scroll = false;
    }

    pub(super) fn viewport_height(&self) -> usize {
        self.areas
            .get(&self.active_pane)
            .map_or(20, |area| {
                usize::from(self.pane_chrome(self.active_pane, *area).2.height)
            })
            .max(1)
    }

    fn viewport_width(&self) -> usize {
        self.areas
            .get(&self.active_pane)
            .map_or(80, |area| {
                usize::from(self.pane_chrome(self.active_pane, *area).2.width)
            })
            .max(1)
    }

    pub(super) fn align_view(&mut self, alignment: ViewAlignment) {
        let cursor = self.cursor_position();
        let height = self.viewport_height();
        let pane_id = self.active_pane;
        let width = self.panes[&pane_id].wrap_width.max(1);
        let buffer_id = self.panes[&pane_id].buffer;
        let soft_wrap = self.pane_soft_wrap(pane_id);
        let folds = self.resolved_folds(pane_id);
        {
            let segment = if soft_wrap {
                crate::wrap::line_segment_index(
                    &self.buffers[buffer_id],
                    cursor.row,
                    cursor.col,
                    width,
                    self.indentation_for(buffer_id).tab_width,
                )
            } else {
                0
            };
            let amount = match alignment {
                ViewAlignment::Top => 0,
                ViewAlignment::Center => height / 2,
                ViewAlignment::Bottom => height.saturating_sub(1),
            };
            let (row, segment) = move_projected_start_backward(
                &self.buffers[buffer_id],
                &folds,
                cursor.row,
                segment,
                amount,
                width,
                self.indentation_for(buffer_id).tab_width,
                soft_wrap,
            );
            let pane = self.active_mut();
            pane.scroll_row = row;
            pane.scroll_wrap = segment;
            pane.scroll_col = 0;
            pane.preserve_scroll = true;
        }
    }

    pub(super) fn align_view_middle(&mut self) {
        let cursor_col = self.cursor_position().col;
        let width = self.viewport_width();
        self.active_mut().scroll_col = cursor_col.saturating_sub(width / 2);
    }

    pub(super) fn scroll_view(&mut self, direction: i32) {
        let last_row = {
            let pane = self.active();
            let buffer = &self.buffers[pane.buffer];
            self.last_caret_row(buffer)
                .max(buffer.offset_to_row(pane.head()))
        };
        self.scroll_pane_within(self.active_pane, direction, last_row);
        // Keyboard view scrolling keeps the primary caret inside the scroll
        // margin. Wheel scrolling deliberately leaves selections untouched.
        let pane = self.active();
        let buffer = &self.buffers[pane.buffer];
        let height = self.viewport_height();
        let margin = self
            .config
            .editor
            .scroll_offset
            .min(height.saturating_sub(1) / 2);
        let width = pane.wrap_width.max(1);
        let tab_width = self.indentation_for(pane.buffer).tab_width;
        let rows = project_visible_rows(
            buffer,
            &self.resolved_folds(self.active_pane),
            pane.scroll_row,
            pane.scroll_wrap,
            height,
            width,
            tab_width,
            self.pane_soft_wrap(self.active_pane),
            self.diff_projection(self.active_pane).map(|mut diff| {
                // Scroll state leads the shared diff alignment until the next
                // prepared frame settles both panes.
                diff.start = diff.alignment.aligned_row(diff.side, pane.scroll_row);
                diff
            }),
        );
        let boundary = if direction > 0 {
            margin.min(rows.len().saturating_sub(1))
        } else {
            height
                .saturating_sub(margin + 1)
                .min(rows.len().saturating_sub(1))
        };
        // Diff filler and rendered table rules have no document caret.
        let targets = rows
            .iter()
            .enumerate()
            .filter_map(|(index, visual)| {
                let row = visual.document_row.filter(|row| *row <= last_row)?;
                if let Some(table) = visual.segment.and_then(|segment| segment.table)
                    && crate::wrap::table_layout(buffer, row, width, tab_width)
                        .is_some_and(|layout| layout.is_separator(table))
                {
                    return None;
                }
                let col = visual.segment.map_or(0, |segment| segment.start);
                Some((
                    index,
                    buffer.clamp_offset(buffer.line_to_offset(row) + col, false),
                ))
            })
            .collect::<Vec<_>>();
        let target = if direction > 0 {
            targets
                .iter()
                .find(|(index, _)| *index >= boundary)
                .or_else(|| targets.last())
        } else {
            targets
                .iter()
                .rev()
                .find(|(index, _)| *index <= boundary)
                .or_else(|| targets.first())
        };
        let Some(&(target_row, target)) = target else {
            return;
        };
        let primary = pane.selection.primary();
        let cursor = buffer.position_of(primary.head);
        let cursor_row = rows.iter().position(|visual| {
            visual.document_row == Some(cursor.row)
                && visual.segment.is_none_or(|segment| {
                    crate::wrap::segment_contains(
                        buffer, cursor.row, segment, cursor.col, width, tab_width,
                    )
                })
        });
        let outside = cursor_row.map_or_else(
            || (direction > 0 && primary.head < target) || (direction < 0 && primary.head > target),
            |row| {
                if direction > 0 {
                    row < target_row
                } else {
                    row > target_row
                }
            },
        );
        if outside {
            let anchor = if self.motion_policy() == crate::keymap::mode_graph::Motions::Extend {
                primary.anchor
            } else {
                target
            };
            let selection = pane.selection.with_primary(Range::new(anchor, target));
            self.active_mut().replace_selection(selection);
        }
    }

    pub(super) fn scroll_pane(&mut self, pane_id: usize, direction: i32) {
        let last_row = self.buffers[self.panes[&pane_id].buffer].last_row();
        self.scroll_pane_within(pane_id, direction, last_row);
    }

    /// Scrolls one step, bringing no row below `last_row` to the top.
    fn scroll_pane_within(&mut self, pane_id: usize, direction: i32, last_row: usize) {
        let buffer_id = self.panes[&pane_id].buffer;
        let width = self.panes[&pane_id].wrap_width.max(1);
        let row = self.panes[&pane_id].scroll_row;
        // A viewport already past that row does not move back up.
        let last_row = last_row.max(row.min(self.buffers[buffer_id].last_row()));
        let segment = self.panes[&pane_id].scroll_wrap;
        let soft_wrap = self.pane_soft_wrap(pane_id);
        let folds = self.resolved_folds(pane_id);
        if soft_wrap {
            let segment_count = crate::wrap::line_segments(
                &self.buffers[buffer_id],
                row,
                width,
                self.indentation_for(buffer_id).tab_width,
            )
            .len();
            let previous_row = previous_visible_row(&folds, row);
            let previous_segment = (row > 0).then(|| {
                crate::wrap::line_segments(
                    &self.buffers[buffer_id],
                    previous_row,
                    width,
                    self.indentation_for(buffer_id).tab_width,
                )
                .len()
                .saturating_sub(1)
            });
            let pane = self.panes.get_mut(&pane_id).unwrap();
            if direction < 0 {
                if segment > 0 {
                    pane.scroll_wrap -= 1;
                } else if row > 0 {
                    pane.scroll_row = previous_row;
                    pane.scroll_wrap = previous_segment.unwrap_or(0);
                }
            } else if segment + 1 < segment_count {
                pane.scroll_wrap += 1;
            } else if row < last_row {
                pane.scroll_row = next_visible_row(&folds, row, last_row);
                pane.scroll_wrap = 0;
            }
            pane.scroll_col = 0;
            pane.preserve_scroll = true;
            return;
        }
        let pane = self.panes.get_mut(&pane_id).unwrap();
        if direction < 0 {
            pane.scroll_row = previous_visible_row(&folds, pane.scroll_row);
        } else {
            pane.scroll_row = next_visible_row(&folds, pane.scroll_row, last_row);
        }
        pane.preserve_scroll = true;
    }
}

/// The last undo or redo, for `move-to-undone-change`.
#[derive(Clone, Copy, Debug)]
pub(super) struct LastUndo {
    pane: usize,
    buffer: usize,
    revision: u64,
    /// The first and last offset of what it changed.
    changed: (Offset, Offset),
    redo: bool,
}

/// The span of everything `transactions` changed, in the text they leave.
fn changed_span(transactions: &[Transaction]) -> Option<(Offset, Offset)> {
    let mut span: Option<(Offset, Offset)> = None;
    for transaction in transactions {
        let (Some(first), Some(last)) =
            (transaction.changes().first(), transaction.changes().last())
        else {
            continue;
        };
        let (from, to) = span.map_or((first.from, last.to), |(from, to)| {
            (from.min(first.from), to.max(last.to))
        });
        span = Some((
            transaction.map_offset(from, Assoc::Before),
            transaction.map_offset(to, Assoc::After),
        ));
    }
    span
}
