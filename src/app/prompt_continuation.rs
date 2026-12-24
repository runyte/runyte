// SPDX-License-Identifier: MPL-2.0
//! A binding's program waiting for the prompt one of its steps opened.
//!
//! Accepting the prompt runs that step with the typed text and then the rest
//! of the program. Cancelling the prompt, or changing what it was opened over,
//! ends the program there.
use super::*;

/// What a prompt was opened over, and what its step then acts on.
#[derive(Eq, PartialEq)]
enum PromptOwner {
    Text {
        buffer_revision: u64,
        selection_revision: u64,
    },
    /// The review a terminal prompt was opened from. Over live output there is
    /// none, and the program's output may go on arriving.
    Terminal(Option<(u64, Selection)>),
    Tree {
        root: PathBuf,
        selected: PathBuf,
    },
}

pub(super) struct PromptContinuation {
    kind: PromptKind,
    pub command: EditorCommand,
    pub count: usize,
    pane: usize,
    destination: OpenDestination,
    scope: BindingScope,
    owner: PromptOwner,
    binding_generation: u64,
    keymap: Arc<Keymap>,
    mode: Mode,
    name: Option<String>,
    submode: Option<binding_modes::TemporaryMode>,
    pub output: Option<GrammarOutput>,
    pub description: Option<String>,
    /// A buffer the program had edited was saved or edited by something else.
    pub interrupted: bool,
    /// The visual block the prompt was opened from, restored with the mode so
    /// a search moves its corner rather than starting a new block.
    pub block: Option<visual_block::BlockState>,
}

impl App {
    /// Opens the prompt of a program's step. The program waits for it when it
    /// has steps left to run, and otherwise ends here.
    pub(super) fn open_step_prompt(&mut self, command: EditorCommand, kind: PromptKind) {
        if !self.executing_program || !self.grammar.steps_remain() {
            self.open_prompt(kind);
            return;
        }
        let block = self.valid_block().cloned();
        self.open_continued_prompt(kind, command, 1);
        // Left in place, the block would end as it does for any other prompt,
        // with its rows replaced by one range.
        if let Some(continuation) = self.prompt_continuation.as_mut()
            && block.is_some()
        {
            continuation.block = block;
            self.visual_block = None;
        }
    }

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
            owner: self.prompt_owner(),
            binding_generation: self.active().binding_generation,
            keymap: Arc::clone(&self.keymap),
            mode,
            name,
            submode,
            output: None,
            description: None,
            interrupted: false,
            block: None,
        });
    }

    fn continued_prompt_open(&self, continuation: &PromptContinuation) -> bool {
        self.mode == Mode::Command && self.prompt_kind == continuation.kind
    }

    fn prompt_owner(&self) -> PromptOwner {
        if self.directory_tree.focused {
            return PromptOwner::Tree {
                root: self.directory_tree.root.clone(),
                selected: self.directory_tree.selected.clone(),
            };
        }
        if let Some(id) = self.active_terminal() {
            let review = self
                .terminals
                .get(id)
                .and_then(TerminalSession::review_selection_state);
            return PromptOwner::Terminal(
                review.map(|(generation, selection)| (generation, selection.clone())),
            );
        }
        PromptOwner::Text {
            buffer_revision: self.active_buffer().revision(),
            selection_revision: self.active().selection_revision,
        }
    }

    fn owns_prompt_continuation(&self, continuation: &PromptContinuation) -> bool {
        self.continued_prompt_open(continuation)
            && !continuation.interrupted
            && continuation.pane == self.active_pane
            && continuation.destination == self.active().destination()
            && continuation.scope == self.key_binding_scope()
            && (continuation.owner == PromptOwner::Terminal(None)
                || continuation.owner == self.prompt_owner())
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

    /// Ends a program whose prompt nobody accepted or cancelled. What was typed
    /// of it is no change `.` could repeat: the rest would run as commands.
    pub(super) fn discard_prompt_continuation(&mut self) {
        if self.prompt_continuation.is_some() {
            self.change_unit = None;
            self.close_continued_prompt();
        }
    }

    fn close_continued_prompt(&mut self) {
        let Some(continuation) = self.prompt_continuation.take() else {
            return;
        };
        if self.owns_prompt_continuation(&continuation) {
            if matches!(continuation.kind, PromptKind::CursorSearch { .. }) {
                self.restore_prompt_mode(&continuation);
            } else {
                // Without its program, this is an ordinary prompt.
                if continuation.block.is_some() {
                    self.visual_block = continuation.block;
                }
                self.close_prompt();
            }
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
        self.close_continued_prompt();
        self.reset_program_input();
    }

    /// Takes the continuation of an accepted prompt and returns to its mode.
    /// Returns `None`, with the program ended, when what the prompt was opened
    /// over has changed.
    pub(super) fn take_accepted_prompt(&mut self, changed: &str) -> Option<PromptContinuation> {
        let continuation = self.prompt_continuation.take()?;
        if !self.owns_prompt_continuation(&continuation) {
            self.prompt_continuation = Some(continuation);
            self.reset_program_input();
            self.action_failed(changed);
            return None;
        }
        // Taken so that closing the prompt does not scroll back to where it
        // opened. The step keeps the view it previewed if it finds something.
        self.accepted_search_preview = self.take_search_preview();
        self.restore_prompt_mode(&continuation);
        Some(continuation)
    }

    /// Accepts the prompt a step opened with [`Self::open_step_prompt`].
    pub(super) fn accept_step_prompt(&mut self, value: String) -> Result<()> {
        let Some(continuation) = self.take_accepted_prompt(
            "binding cancelled: its pane or buffer changed while its prompt was open",
        ) else {
            return Ok(());
        };
        let refusal = match continuation.kind {
            PromptKind::Search(_) if value.is_empty() => Err("search pattern is empty"),
            PromptKind::TerminalSearch(_) if value.is_empty() => {
                Err("terminal search pattern is empty")
            }
            // Nothing typed at the tree's prompt repeats its last search.
            PromptKind::DirectoryTreeSearch if value.is_empty() => Ok(()),
            PromptKind::FilterSelections { .. } if value.is_empty() => {
                Err("filter pattern is empty")
            }
            _ => continuation
                .command
                .supplied_argument()
                .map_or(Ok(()), |argument| argument.validate(&value)),
        };
        let result = match refusal {
            Ok(()) => self.resume_prompt_continuation(continuation, value),
            Err(reason) => {
                self.refuse_accepted_prompt(reason);
                Ok(())
            }
        };
        // Still here when no search ran.
        let preview = self.accepted_search_preview.take();
        self.finish_search_preview(preview, false);
        result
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
        let (command, parameters) =
            if continuation.kind == PromptKind::DirectoryTreeSearch && value.is_empty() {
                (
                    EditorCommand::DirectoryTreeSearchNext,
                    InvocationParameters::None,
                )
            } else {
                (
                    continuation.command,
                    InvocationParameters::OptionalText(Some(value)),
                )
            };
        let invocation = CommandInvocation::from_parts(
            CommandId::Editor(command),
            parameters,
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
