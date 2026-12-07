// SPDX-License-Identifier: MPL-2.0
//! Cursor-only search and owned prompt operands for suspended motion programs.
use super::*;
use crate::word_class::WordClass;

pub(super) struct PromptOperand {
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
    command: EditorCommand,
    count: usize,
    pub output: Option<GrammarOutput>,
    pub description: Option<String>,
    /// The visual block a `/` or `?` started from, restored with the mode so
    /// the search moves its corner rather than starting a new block.
    pub block: Option<visual_block::BlockState>,
}

impl App {
    pub(super) fn open_cursor_search(&mut self, command: EditorCommand, count: usize) {
        let mode = self.mode;
        let name = self.binding_mode_name();
        let submode = self.submode_return.clone();
        self.open_prompt(PromptKind::CursorSearch {
            backward: command == EditorCommand::SearchCursorBackward,
        });
        self.prompt_operand = Some(PromptOperand {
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
            command,
            count,
            output: None,
            description: None,
            block: None,
        });
    }

    fn owns_prompt_operand(&self, operand: &PromptOperand) -> bool {
        self.mode == Mode::Command
            && matches!(self.prompt_kind, PromptKind::CursorSearch { .. })
            && operand.pane == self.active_pane
            && operand.destination == self.active().destination()
            && operand.scope == self.key_binding_scope()
            && operand.buffer_revision == self.active_buffer().revision()
            && operand.selection_revision == self.active().selection_revision
            && operand.binding_generation == self.active().binding_generation
            && Arc::ptr_eq(&operand.keymap, &self.keymap)
    }

    fn restore_prompt_operand(&mut self, operand: &PromptOperand) {
        self.finish_prompt();
        self.restore_binding_mode(operand.mode, operand.name.as_deref());
        self.submode_return = operand.submode.clone();
        if let Some(state) = operand.block.clone() {
            self.restore_block(state);
        }
    }

    pub(super) fn discard_prompt_operand(&mut self) {
        let Some(operand) = self.prompt_operand.take() else {
            return;
        };
        if self.owns_prompt_operand(&operand) {
            self.restore_prompt_operand(&operand);
            self.leave_failed_submode();
        } else if self.mode == Mode::Command
            && matches!(self.prompt_kind, PromptKind::CursorSearch { .. })
        {
            // A stale operand may not restore a named mode from its old view.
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

    pub(super) fn cancel_prompt_operand(&mut self) {
        self.discard_prompt_operand();
        self.reset_program_input();
    }

    pub(super) fn accept_cursor_search(&mut self) -> Result<()> {
        let value = self.command.clone();
        let Some(mut operand) = self.prompt_operand.take() else {
            self.finish_prompt();
            self.action_failed("search operand is no longer active");
            return Ok(());
        };
        if !self.owns_prompt_operand(&operand) {
            self.prompt_operand = Some(operand);
            self.cancel_prompt_operand();
            self.action_failed("search owner changed; motion cancelled");
            return Ok(());
        }
        self.restore_prompt_operand(&operand);
        let pattern = if value.is_empty() {
            self.search.pattern.clone()
        } else {
            value
        };
        if pattern.is_empty() || pattern.chars().any(char::is_control) || pattern.len() > 4096 {
            self.action_failed(
                "search needs a pattern of at most 4096 bytes without control characters",
            );
            self.leave_failed_submode();
            self.reset_program_input();
            return Ok(());
        }
        let invocation = CommandInvocation::from_parts(
            CommandId::Editor(operand.command),
            InvocationParameters::OptionalText(Some(pattern)),
            CommandExecutionContext::default()
                .with_count(std::num::NonZeroUsize::new(operand.count.max(1)).unwrap()),
        )?;
        if let Some(mut output) = operand.output.take() {
            output.intents.push(EditorIntent::Command(invocation));
            if let Some(input) =
                self.run_editor_program(output, None, operand.description.as_deref(), true)?
            {
                self.handle_editor_input(input)?;
            }
        } else if operand.block.is_some() && self.valid_block().is_some() {
            self.run_block_motion(Some(operand.command), |app| app.execute(invocation))?;
        } else {
            self.execute(invocation)?;
        }
        Ok(())
    }

    pub(super) fn commit_cursor_search(&mut self, pattern: &str, backward: bool, count: usize) {
        let query = SearchQuery {
            pattern: pattern.into(),
            mode: SearchMode::Regex,
            region: None,
            // An empty prompt accepts the last pattern again, whole words too.
            whole_word: (pattern == self.search.pattern)
                .then(|| self.search.whole_word.clone())
                .flatten(),
        };
        if self
            .move_cursor_search(&query, backward, count, None)
            .is_some()
        {
            self.search = query;
            self.cursor_search_backward = backward;
        }
    }

    pub(super) fn search_cursor_word(&mut self, backward: bool, count: usize) {
        let buffer = self.active_buffer();
        let head = self.active().selection.primary().head;
        let row = buffer.offset_to_row(head);
        let end = buffer.line_to_offset(row) + buffer.line_len(row);
        // An emoji is a keyword too, as it is to Vim.
        let keyword = (head..end).find(|offset| {
            class_at(buffer, *offset)
                .is_some_and(|class| !class.is_blank() && class != WordClass::Punctuation)
        });
        let candidate = keyword.or_else(|| {
            (head..end).find(|offset| {
                buffer
                    .char_at(*offset)
                    .is_some_and(|ch| !ch.is_whitespace())
            })
        });
        let Some(candidate) = candidate else {
            self.action_failed("no word at or after the caret on this line");
            return;
        };
        let (start, end) = word_bounds(buffer, candidate);
        let word = buffer.slice(start, end);
        if word.is_empty() || word.chars().all(char::is_whitespace) {
            self.action_failed("no word at the caret");
            return;
        }
        let escaped = regex::escape(&word);
        let (pattern, whole_word) = if keyword.is_some() {
            (format!(r"\b{escaped}\b"), Some(word))
        } else {
            (escaped, None)
        };
        let query = SearchQuery {
            pattern,
            mode: SearchMode::Regex,
            region: None,
            whole_word,
        };
        if self
            .move_cursor_search(&query, backward, count, Some(start))
            .is_some()
        {
            self.search = query;
            self.cursor_search_backward = backward;
        }
    }

    pub(super) fn repeat_cursor_search(&mut self, reverse: bool, count: usize) {
        if self.search.pattern.is_empty() {
            self.action_failed("no previous search");
            return;
        }
        let query = self.search.clone();
        self.move_cursor_search(&query, self.cursor_search_backward ^ reverse, count, None);
    }

    fn move_cursor_search(
        &mut self,
        query: &SearchQuery,
        backward: bool,
        count: usize,
        primary_origin: Option<usize>,
    ) -> Option<bool> {
        let buffer = self.active_buffer();
        let mut matches = match query.matches(buffer, None) {
            Ok(matches) if !matches.is_empty() => matches,
            Ok(_) => {
                self.action_failed(format!("pattern not found: {}", query.pattern));
                return Some(false);
            }
            Err(error) => {
                self.action_failed(format!("invalid regular expression: {error}"));
                return None;
            }
        };
        for found in &mut matches {
            let mut offset = found.from();
            if offset == buffer.len_chars()
                && offset > 0
                && buffer.line_len(buffer.offset_to_row(offset)) == 0
            {
                offset = buffer.previous_grapheme(offset);
            }
            *found = Range::point(buffer.clamp_offset(offset, false));
        }
        matches.dedup();
        let extend = self.motion_extends();
        let primary = self.active().selection.primary();
        let selection = self.active().selection.transform(|range| {
            let origin = if range == primary {
                primary_origin.unwrap_or(range.head)
            } else {
                range.head
            };
            let first = if backward {
                matches
                    .partition_point(|found| found.from() < origin)
                    .checked_sub(1)
                    .unwrap_or(matches.len() - 1)
            } else {
                matches.partition_point(|found| found.from() <= origin) % matches.len()
            };
            let distance = count.saturating_sub(1) % matches.len();
            let index = if backward {
                (first + matches.len() - distance) % matches.len()
            } else {
                (first + distance) % matches.len()
            };
            let target = buffer.clamp_offset(matches[index].from(), false);
            if extend {
                range.extend_to(target)
            } else {
                Range::point(target)
            }
        });
        if selection.ranges() == self.active().selection.ranges() {
            return Some(false);
        }
        self.push_jump();
        let exclusive = extend && self.step_exclusive;
        let pane = self.active_mut();
        pane.replace_selection(selection);
        pane.mark_selection_semantics(if exclusive {
            SelectionSemantics::ExclusiveMotion
        } else {
            SelectionSemantics::Runyte
        });
        pane.preserve_scroll = false;
        self.search_selection = None;
        self.status(format!("search: {}", query.pattern));
        Some(true)
    }
}
