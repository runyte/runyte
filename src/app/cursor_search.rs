// SPDX-License-Identifier: MPL-2.0
//! Cursor-only search, whose prompt is the motion's operand.
use super::*;
use crate::word_class::WordClass;

impl App {
    pub(super) fn open_cursor_search(&mut self, command: EditorCommand, count: usize) {
        let backward = command == EditorCommand::SearchCursorBackward;
        self.open_continued_prompt(PromptKind::CursorSearch { backward }, command, count);
    }

    pub(super) fn accept_cursor_search(&mut self) -> Result<()> {
        let value = self.command.clone();
        if self.prompt_continuation.is_none() {
            self.finish_prompt();
            self.action_failed("search operand is no longer active");
            return Ok(());
        }
        let Some(continuation) =
            self.take_accepted_prompt("search owner changed; motion cancelled")
        else {
            return Ok(());
        };
        let pattern = if value.is_empty() {
            self.search.pattern.clone()
        } else {
            value
        };
        if pattern.is_empty() || pattern.chars().any(char::is_control) || pattern.len() > 4096 {
            self.refuse_accepted_prompt(
                "search needs a pattern of at most 4096 bytes without control characters",
            );
            return Ok(());
        }
        self.resume_prompt_continuation(continuation, pattern)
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
