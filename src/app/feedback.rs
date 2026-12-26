// SPDX-License-Identifier: MPL-2.0

//! Feedback on selected lines: the one buffer it is written in, and the
//! terminal it is pasted into.
//!
//! [`crate::feedback`] builds the text. This module finds the lines under the
//! selection, shows the buffer where a terminal would be, and chooses the
//! recipient. Pasting never presses Enter: the person reads what arrived in
//! the program and submits it.

use std::path::Path;

use super::{App, Axis, Buffer, BufferKind, GeneratedViewIdentity, TerminalId, TerminalSession};
use crate::{
    feedback::{Quote, append, paste_text, relative_path},
    selection::Selection,
    text::{LineEnding, Transaction},
};

/// What a recipient is called until one is known.
const ASKS: &str = "[feedback] → sending asks which terminal";

/// What is kept about feedback between two uses of it.
#[derive(Default)]
pub(super) struct Feedback {
    /// The buffer, once something was quoted or it was shown. Buffer numbers
    /// are not reused, but the person can close it, and then the next use
    /// makes another.
    buffer: Option<usize>,
    /// The terminal that last received feedback, until its program ends.
    recipient: Option<TerminalId>,
    /// The pane that a split made for the buffer outside the review. Hiding
    /// the buffer closes this pane, and gives any other pane back what it
    /// showed before. Pane numbers are not reused.
    split: Option<usize>,
}

impl App {
    /// Quotes the selected lines into the feedback buffer and goes to the
    /// empty line below them. Where there are no lines of a file to quote, it
    /// only goes to the buffer.
    pub(super) fn quote_for_feedback(&mut self) {
        let reading = !self.directory_tree.focused && self.active_terminal().is_none();
        let private = reading && self.context_buffer_is_private(self.active().buffer);
        let entries = if reading {
            // What the diff shows may be older than what arrived for it.
            self.settle_review_diff();
            let entries = self.selected_entries();
            // The selection stays in its pane, and its mode ends with it.
            if self.motion_extends() {
                self.enter_normal_mode();
            }
            entries
        } else {
            Vec::new()
        };
        let buffer = self.feedback_buffer();
        if !entries.is_empty() {
            let before = self.buffers[buffer].to_string();
            let after = entries
                .iter()
                .fold(before.clone(), |text, entry| append(&text, entry));
            // Only the empty lines at the end are replaced, so one undo takes
            // the quote back and leaves every comment.
            let kept = before.trim_end();
            let change = Transaction::change(
                kept.chars().count(),
                before.chars().count(),
                &after[kept.len()..],
            );
            self.buffers[buffer].commit_undo_group();
            self.apply_to_buffer(buffer, &change);
            // A quote of text that context readers don't get must not reach
            // them through this buffer. It stays private from then on: the
            // quote can come back by an undo after it was sent.
            if private {
                self.mark_context_buffer_private(buffer);
            }
        }
        self.show_feedback_buffer(buffer);
        self.title_feedback_buffer();
        self.status(match entries.len() {
            0 => "feedback · nothing to quote here".to_owned(),
            1 => "quoted the selected lines".to_owned(),
            count => format!("quoted {count} selections"),
        });
    }

    /// Goes to the feedback buffer without quoting anything, or puts it away
    /// when the active pane shows it. The text stays either way.
    pub(super) fn show_or_hide_feedback(&mut self) {
        let reading = !self.directory_tree.focused && self.active_terminal().is_none();
        // The selection stays in its pane, and its mode ends with it.
        if reading && self.motion_extends() {
            self.enter_normal_mode();
        }
        if reading && self.shows_feedback(self.active_pane) {
            self.hide_feedback_buffer();
            return;
        }
        let buffer = self.feedback_buffer();
        self.show_feedback_buffer(buffer);
        self.title_feedback_buffer();
        self.status("feedback");
    }

    /// Puts the feedback buffer in the active pane away. A terminal it covers
    /// comes back as after `:q`. Else a pane that was made for the buffer
    /// closes, and any other pane jumps back to what it showed before.
    fn hide_feedback_buffer(&mut self) {
        let pane = self.active_pane;
        let buffer = self.active().buffer;
        let put_away = self.uncover_terminal(pane, buffer) || self.close_feedback_pane(pane);
        if !put_away {
            // The jump says so itself when the pane has shown nothing else.
            self.jump_in(true, true);
        }
        if !self.shows_feedback(pane) {
            self.status("feedback hidden");
        }
    }

    /// Closes the active pane if it was made for the feedback buffer: the
    /// review's area below the diff, or the split outside the review. The
    /// focus returns to the pane it came from. A maximized pane stays, as it
    /// does when the buffer is shown.
    fn close_feedback_pane(&mut self, pane: usize) -> bool {
        let area = self.reviewing() && self.review.terminal_pane == Some(pane);
        let split = self.review.feedback.split == Some(pane);
        let made = area || split;
        let fixed = self.maximized.is_some() && !self.is_floating(pane);
        if !made || fixed || self.is_last_docked_pane(pane) {
            return false;
        }
        // The pane to return to takes the focus first. Closing the active
        // pane would give it to the first pane of the layout.
        let back = self
            .previously_focused_pane
            .filter(|back| *back != pane && self.visible_pane_ids().contains(back));
        if let Some(back) = back {
            self.activate_pane(back);
        }
        let closed = if area {
            self.close_review_terminal_area(pane)
        } else {
            self.remove_pane(pane)
        };
        if !closed {
            self.activate_pane(pane);
            return false;
        }
        if split {
            self.review.feedback.split = None;
        }
        if let Some(terminal) = self.active_terminal() {
            self.settle_terminal_focus(terminal);
        }
        true
    }

    /// One entry for each run of selected rows, in the order of the text.
    fn selected_entries(&self) -> Vec<String> {
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        self.selected_rows()
            .into_iter()
            .filter_map(|(first, last)| {
                if let Some(lines) = self.reviewed_lines(buffer_id, first..=last) {
                    let language = if lines.diff {
                        "diff"
                    } else {
                        self.fence_language(&lines.path)
                    };
                    return Some(self.entry(
                        &lines.path,
                        (lines.first, lines.last),
                        &lines.source,
                        language,
                        &lines.text,
                    ));
                }
                let path = buffer
                    .path
                    .as_deref()
                    .filter(|_| buffer.kind == BufferKind::File)?;
                let (last, text) = file_lines(buffer, first, last)?;
                let source = if buffer.dirty {
                    "unsaved"
                } else {
                    "working tree"
                };
                Some(self.entry(
                    path,
                    (first, last),
                    source,
                    self.fence_language(path),
                    &text,
                ))
            })
            .collect()
    }

    fn entry(
        &self,
        path: &Path,
        (first, last): (usize, usize),
        source: &str,
        language: &str,
        text: &str,
    ) -> String {
        Quote {
            path: &relative_path(&self.project_root, path),
            first,
            last,
            source,
            language,
            text,
        }
        .entry()
    }

    /// What a code block of this file is marked as. Empty when unknown.
    fn fence_language(&self, path: &Path) -> &'static str {
        self.registry
            .language_for_path(path)
            .map_or("", |language| self.registry.language_name(language))
    }

    /// The rows the selections of the active pane cover, as runs that don't
    /// touch.
    fn selected_rows(&self) -> Vec<(usize, usize)> {
        let buffer = self.active_buffer();
        let mut rows = self
            .operative_spans()
            .into_iter()
            .map(|(from, to)| {
                // A span ends before `to`, and a caret has an empty one.
                let last = to.saturating_sub(1).max(from);
                (buffer.offset_to_row(from), buffer.offset_to_row(last))
            })
            .collect::<Vec<_>>();
        rows.sort_unstable();
        let mut runs = Vec::<(usize, usize)>::new();
        for (first, last) in rows {
            match runs.last_mut() {
                Some(run) if first <= run.1 + 1 => run.1 = run.1.max(last),
                _ => runs.push((first, last)),
            }
        }
        runs
    }

    /// Whether a buffer is the one feedback is written in.
    pub(super) fn is_feedback_buffer(&self, buffer: usize) -> bool {
        !self.closed_buffers.contains(&buffer)
            && self
                .buffers
                .get(buffer)
                .is_some_and(Buffer::is_agent_feedback)
    }

    fn existing_feedback_buffer(&self) -> Option<usize> {
        self.review
            .feedback
            .buffer
            .filter(|buffer| self.is_feedback_buffer(*buffer))
    }

    fn feedback_buffer(&mut self) -> usize {
        if let Some(buffer) = self.existing_feedback_buffer() {
            return buffer;
        }
        let mut buffer = Buffer::virtual_text_identified(
            GeneratedViewIdentity::AgentFeedback,
            self.feedback_title(),
            "",
        );
        // Quoted lines are joined by line feeds, whatever their file has.
        buffer.decide_line_ending(LineEnding::Lf);
        self.buffers.push(buffer);
        self.syntax.push(None);
        let buffer = self.buffers.len() - 1;
        self.review.feedback.buffer = Some(buffer);
        buffer
    }

    /// Whether a pane shows the feedback buffer and not a terminal over it.
    pub(super) fn shows_feedback(&self, pane: usize) -> bool {
        self.panes
            .get(&pane)
            .is_some_and(|pane| pane.terminal.is_none() && self.is_feedback_buffer(pane.buffer))
    }

    /// Goes to the feedback buffer with the caret on its last line: where it
    /// is on the screen, else in the place of the review's terminal, else in a
    /// split.
    fn show_feedback_buffer(&mut self, buffer: usize) {
        let shown = self
            .visible_pane_ids()
            .into_iter()
            .find(|pane| self.shows_feedback(*pane));
        let pane = shown.unwrap_or_else(|| {
            let pane = if self.reviewing() {
                self.review_feedback_area()
            } else {
                // A maximized pane can't be split. The buffer is shown in it,
                // and the way back is the one from any other buffer.
                if self.split(Axis::Vertical, None).is_ok() {
                    self.review.feedback.split = Some(self.active_pane);
                } else {
                    self.push_jump();
                }
                self.active_pane
            };
            // The pane owes the terminal it showed a return, as for a file
            // that a program opened over its terminal.
            let covered = self.terminal_of_pane(pane);
            let pane_state = self.panes.get_mut(&pane).expect("pane exists");
            pane_state.retarget(buffer);
            pane_state.covered_terminal = covered.map(|terminal| (buffer, terminal));
            pane
        });
        self.activate_pane(pane);
        let text = self.buffers[buffer].text();
        let end = text.clamp_offset(text.len_chars(), false);
        let pane = self.active_mut();
        pane.replace_selection(Selection::point(end));
        pane.scroll_col = 0;
        pane.preserve_scroll = false;
    }

    /// Pastes the feedback into its recipient, or asks for one.
    pub(super) fn send_feedback(&mut self) {
        if self.feedback_text().is_none() {
            self.action_failed("there is no feedback to send");
            return;
        }
        match self.feedback_recipient() {
            Some(terminal) => self.send_feedback_to(terminal),
            None => self.open_feedback_recipient_list(),
        }
    }

    /// The buffer and what would be pasted from it, if that is anything.
    fn feedback_text(&self) -> Option<(usize, String)> {
        let buffer = self.existing_feedback_buffer()?;
        let text = paste_text(&self.buffers[buffer].to_string());
        (!text.is_empty()).then_some((buffer, text))
    }

    /// Pastes the feedback into a terminal and does not press Enter. Then the
    /// buffer is empty, and the terminal is shown and focused. After a
    /// failure the text stays where it is.
    pub(super) fn send_feedback_to(&mut self, terminal: TerminalId) {
        let Some((buffer, text)) = self.feedback_text() else {
            self.action_failed("there is no feedback to send");
            return;
        };
        let Some(session) = self.terminals.get_mut(terminal) else {
            self.action_failed("that terminal is gone");
            return;
        };
        let name = recipient_name(session);
        if !session.live() {
            self.action_failed(format!("the program of {name} has exited"));
            return;
        }
        if text.contains('\n') && !session.bracketed_paste() {
            self.action_failed(format!(
                "{name} has not turned on bracketed paste, so it would take every line break \
                 as Enter; feedback of more than one line is not sent to it"
            ));
            return;
        }
        if !session.send_text(&text) {
            self.action_failed("terminal input queue is full or the paste exceeds 1 MiB");
            return;
        }
        self.review.feedback.recipient = Some(terminal);
        // One change of its own, so that one undo brings the text back.
        self.buffers[buffer].commit_undo_group();
        let all = self.buffers[buffer].len_chars();
        self.apply_to_buffer(buffer, &Transaction::delete(0, all));
        self.return_to_terminal(terminal);
        self.title_feedback_buffer();
        self.status(format!(
            "pasted the feedback into {name} · Enter is not pressed"
        ));
    }

    /// Shows the terminal that received the feedback and focuses it: where it
    /// is on the screen, else over the feedback buffer, else where a terminal
    /// is shown otherwise.
    fn return_to_terminal(&mut self, terminal: TerminalId) {
        let visible = self.visible_pane_ids();
        let shown = visible
            .iter()
            .copied()
            .find(|pane| self.terminal_of_pane(*pane) == Some(terminal));
        let written = visible
            .iter()
            .copied()
            .find(|pane| self.shows_feedback(*pane));
        match (shown, written) {
            (Some(pane), _) => self.activate_pane(pane),
            (None, Some(pane)) => {
                self.move_terminal_to_pane(terminal, pane);
                self.activate_pane(pane);
            }
            (None, None) if self.reviewing() => {
                self.maximized = None;
                self.show_review_terminal(terminal, true);
                if let Some(pane) = self
                    .arranged_pane_ids()
                    .into_iter()
                    .find(|pane| self.terminal_of_pane(*pane) == Some(terminal))
                {
                    self.activate_pane(pane);
                }
            }
            (None, None) => self.show_terminal(terminal),
        }
        if self.active_terminal() == Some(terminal) {
            self.settle_terminal_focus(terminal);
        }
    }

    /// The terminal feedback goes to without asking: the one the review
    /// shows, else the one that received feedback last.
    fn feedback_recipient(&self) -> Option<TerminalId> {
        let running = |terminal: &TerminalId| {
            self.terminals
                .get(*terminal)
                .is_some_and(TerminalSession::live)
        };
        self.review_terminal()
            .filter(running)
            .or_else(|| self.review.feedback.recipient.filter(running))
    }

    /// The terminal that last received feedback, if its program runs.
    pub(super) fn remembered_feedback_recipient(&self) -> Option<TerminalId> {
        self.review.feedback.recipient.filter(|terminal| {
            self.terminals
                .get(*terminal)
                .is_some_and(TerminalSession::live)
        })
    }

    /// Forgets a recipient whose program has ended.
    pub(super) fn forget_feedback_recipient(&mut self, terminal: TerminalId) {
        if self.review.feedback.recipient == Some(terminal) {
            self.review.feedback.recipient = None;
        }
    }

    fn feedback_title(&self) -> String {
        self.feedback_recipient()
            .and_then(|terminal| self.terminals.get(terminal))
            .map_or_else(
                || ASKS.to_owned(),
                |session| format!("[feedback] → {}", recipient_name(session)),
            )
    }

    /// Keeps the recipient in the title of the feedback buffer. It changes
    /// with the terminal the review shows and when a program ends.
    pub(super) fn title_feedback_buffer(&mut self) {
        let Some(buffer) = self.existing_feedback_buffer() else {
            return;
        };
        let title = self.feedback_title();
        if self.buffers[buffer].display_name() != title {
            self.buffers[buffer].rename_virtual(title);
        }
    }
}

/// A terminal as a person names it: its number, while its program runs, and
/// its name.
fn recipient_name(session: &TerminalSession) -> String {
    match session.number() {
        Some(number) => format!("#{number} {}", session.name()),
        None => session.name(),
    }
}

/// The lines of rows `first..=last`, each ending in a line feed, and the last
/// of those rows that is a line. The row after the last line break is none.
fn file_lines(buffer: &Buffer, first: usize, last: usize) -> Option<(usize, String)> {
    let after_break = buffer.len_lines() > 1 && buffer.line_len(buffer.last_row()) == 0;
    let lines = buffer.len_lines() - usize::from(after_break);
    let last = last.min(lines.checked_sub(1)?);
    if buffer.len_chars() == 0 || first > last {
        return None;
    }
    let text = (first..=last)
        .flat_map(|row| [buffer.line_string(row), "\n".to_owned()])
        .collect();
    Some((last, text))
}
