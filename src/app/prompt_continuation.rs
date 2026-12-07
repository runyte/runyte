// SPDX-License-Identifier: MPL-2.0
//! A binding's program waiting for the prompt one of its steps opened.
//!
//! Accepting the prompt runs that step with the typed text and then the rest
//! of the program. Cancelling the prompt, or changing what it was opened over,
//! ends the program there.
use super::*;

pub(super) struct PromptContinuation {
    kind: PromptKind,
    pub command: EditorCommand,
    pub count: usize,
    pane: usize,
    destination: OpenDestination,
    scope: BindingScope,
    buffer_revision: u64,
    selection_revision: u64,
    binding_generation: u64,
    keymap: Arc<Keymap>,
    mode: Mode,
    name: Option<String>,
    submode: Option<binding_modes::TemporaryMode>,
    pub output: Option<GrammarOutput>,
    pub description: Option<String>,
    /// The visual block the prompt was opened from, restored with the mode so
    /// a search moves its corner rather than starting a new block.
    pub block: Option<visual_block::BlockState>,
}

impl App {
    /// Opens the prompt `command` reads its argument from, keeping what its
    /// program needs to go on once the prompt is accepted.
    pub(super) fn open_continued_prompt(
        &mut self,
        kind: PromptKind,
        command: EditorCommand,
        count: usize,
    ) {
        let mode = self.mode;
        let name = self.binding_mode_name();
        let submode = self.submode_return.clone();
        self.open_prompt(kind);
        self.prompt_continuation = Some(PromptContinuation {
            kind,
            command,
            count,
            pane: self.active_pane,
            destination: self.active().destination(),
            scope: self.key_binding_scope(),
            buffer_revision: self.active_buffer().revision(),
            selection_revision: self.active().selection_revision,
            binding_generation: self.active().binding_generation,
            keymap: Arc::clone(&self.keymap),
            mode,
            name,
            submode,
            output: None,
            description: None,
            block: None,
        });
    }

    fn continued_prompt_open(&self, continuation: &PromptContinuation) -> bool {
        self.mode == Mode::Command && self.prompt_kind == continuation.kind
    }

    fn owns_prompt_continuation(&self, continuation: &PromptContinuation) -> bool {
        self.continued_prompt_open(continuation)
            && continuation.pane == self.active_pane
            && continuation.destination == self.active().destination()
            && continuation.scope == self.key_binding_scope()
            && continuation.buffer_revision == self.active_buffer().revision()
            && continuation.selection_revision == self.active().selection_revision
            && continuation.binding_generation == self.active().binding_generation
            && Arc::ptr_eq(&continuation.keymap, &self.keymap)
    }

    /// Closes the prompt and returns to the mode it was opened from.
    fn restore_prompt_mode(&mut self, continuation: &PromptContinuation) {
        self.finish_prompt();
        self.restore_binding_mode(continuation.mode, continuation.name.as_deref());
        self.submode_return = continuation.submode.clone();
        if let Some(state) = continuation.block.clone() {
            self.restore_block(state);
        }
    }

    pub(super) fn discard_prompt_continuation(&mut self) {
        let Some(continuation) = self.prompt_continuation.take() else {
            return;
        };
        if self.owns_prompt_continuation(&continuation) {
            self.restore_prompt_mode(&continuation);
            self.leave_failed_submode();
        } else if self.continued_prompt_open(&continuation) {
            // A stale continuation may not restore a named mode from its old view.
            self.prompt_origin_mode = Mode::Normal;
            self.prompt_origin_binding_mode = None;
            self.grammar.reset();
            let selection = self.prompt_selection.take();
            self.finish_prompt();
            self.set_editing_role(Mode::Normal);
            self.collapse_prompt_selection(selection);
        }
        self.cancel_selection_prompt();
    }

    pub(super) fn cancel_prompt_continuation(&mut self) {
        self.discard_prompt_continuation();
        self.reset_program_input();
    }

    /// Takes the continuation of an accepted prompt and returns to its mode.
    /// Returns `None`, with the program ended, when what the prompt was opened
    /// over has changed.
    pub(super) fn take_accepted_prompt(&mut self, changed: &str) -> Option<PromptContinuation> {
        let continuation = self.prompt_continuation.take()?;
        if !self.owns_prompt_continuation(&continuation) {
            self.prompt_continuation = Some(continuation);
            self.cancel_prompt_continuation();
            self.action_failed(changed);
            return None;
        }
        self.restore_prompt_mode(&continuation);
        Some(continuation)
    }

    /// Ends a program whose prompt was accepted with text its step refuses.
    pub(super) fn refuse_accepted_prompt(&mut self, reason: &str) {
        self.action_failed(reason);
        self.leave_failed_submode();
        self.reset_program_input();
    }

    /// Runs the step that opened the prompt with the accepted text, then the
    /// rest of its program.
    pub(super) fn resume_prompt_continuation(
        &mut self,
        mut continuation: PromptContinuation,
        value: String,
    ) -> Result<()> {
        let invocation = CommandInvocation::from_parts(
            CommandId::Editor(continuation.command),
            InvocationParameters::OptionalText(Some(value)),
            CommandExecutionContext::default()
                .with_count(std::num::NonZeroUsize::new(continuation.count.max(1)).unwrap()),
        )?;
        if let Some(mut output) = continuation.output.take() {
            output.intents.push(EditorIntent::Command(invocation));
            if let Some(input) =
                self.run_editor_program(output, None, continuation.description.as_deref(), true)?
            {
                self.handle_editor_input(input)?;
            }
        } else if continuation.block.is_some() && self.valid_block().is_some() {
            self.run_block_motion(Some(continuation.command), |app| app.execute(invocation))?;
        } else {
            self.execute(invocation)?;
        }
        Ok(())
    }
}
