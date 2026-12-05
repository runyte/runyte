// SPDX-License-Identifier: MPL-2.0
//! Owned, bounded repetition of accepted Insert edits.
use super::{App, Mode, Motion, Range, Selection};
use crate::{
    config::IndentStyle,
    text::{Assoc, Change, Transaction},
};

const MAX_COUNT: usize = 10_000;
const MAX_BYTES: usize = 1 << 20;
const MAX_OPERATIONS: usize = 128;
const MAX_COMPLEX_DOCUMENT: usize = 256 << 10;
const MAX_SCAN_WORK: usize = 64 << 10;

#[derive(Clone, Debug)]
pub(super) enum Operation {
    Character(char),
    Text(String),
    Plain(String),
    Literal(String),
    Newline,
    Backspace,
    DeleteWord,
    DeleteForward,
    Indent(bool),
    Tab(IndentStyle),
}

impl Operation {
    fn bytes(&self) -> usize {
        match self {
            Self::Text(text) | Self::Plain(text) | Self::Literal(text) => text.len(),
            Self::Character(ch) => ch.len_utf8(),
            _ => 1,
        }
    }
    fn simple(&self, auto_close: bool) -> bool {
        match self {
            Self::Text(_) | Self::Plain(_) | Self::Literal(_) => true,
            Self::Character(ch) => {
                !auto_close || !matches!(ch, '(' | ')' | '[' | ']' | '{' | '}' | '\'' | '"')
            }
            _ => false,
        }
    }
}

pub(super) struct Session {
    pane: usize,
    destination: super::OpenDestination,
    scope: crate::keymap::BindingScope,
    mode: Option<crate::keymap::mode_graph::ModeId>,
    buffer: usize,
    revision: u64,
    carets: Selection,
    anchors: Vec<usize>,
    count: usize,
    open_line: bool,
    operations: Vec<Operation>,
    bytes: usize,
    operation: Option<Operation>,
}

pub(super) struct ReplayBudget {
    bytes: usize,
    scan_work: usize,
    refused: bool,
}

impl App {
    pub(super) fn start_counted_insert(&mut self, position: &str, count: usize) {
        self.counted_insert = None;
        if count > MAX_COUNT {
            self.action_failed("insert count exceeds 10000");
            return;
        }
        if !self.require_editing_role(Mode::Insert) {
            return;
        }
        if let Some((mode, name)) = self.take_temporary_mode() {
            self.restore_binding_mode(mode, name.as_deref());
        }
        self.note_change_command(crate::command::EditorCommand::InsertCounted);
        self.completion = None;
        self.hover = None;

        match position {
            "before" => self.enter_insert(false),
            "after" => self.enter_insert(true),
            "line-start" => {
                self.motion(Motion::FirstNonWhitespace);
                self.enter_insert(false);
            }
            "line-end" => {
                let buffer = self.active_buffer();
                let selection = self.active().selection.transform(|range| {
                    let row = buffer.offset_to_row(range.head);
                    Range::point(buffer.line_to_offset(row) + buffer.line_len(row))
                });
                self.active_mut().replace_selection(selection);
                self.enter_insert(false);
            }
            "above" | "below" => self.open_line(position == "above"),
            _ => {
                self.action_failed("invalid insert position");
                return;
            }
        }
        if count <= 1 || self.mode != Mode::Insert || self.status_error {
            return;
        }
        self.counted_insert = Some(Session {
            pane: self.active_pane,
            destination: self.active().destination(),
            scope: self.key_binding_scope(),
            mode: self.current_binding_mode(),
            buffer: self.active().buffer,
            revision: self.active_buffer().revision(),
            carets: self.active().selection.clone(),
            anchors: self
                .active()
                .selection
                .ranges()
                .iter()
                .map(|range| range.head)
                .collect(),
            count,
            open_line: matches!(position, "above" | "below"),
            operations: Vec::new(),
            bytes: 0,
            operation: None,
        });
    }

    pub(super) fn check_counted_insert(&mut self) {
        if self.counted_insert.as_ref().is_some_and(|session| {
            session.operation.is_none()
                && (session.pane != self.active_pane
                    || session.destination != self.active().destination()
                    || session.scope != self.key_binding_scope()
                    || session.mode != self.current_binding_mode()
                    || self.unbound_key_policy()
                        != crate::keymap::mode_graph::UnboundKeys::PassToBuffer
                    || session.buffer != self.active().buffer
                    || self.mode != Mode::Insert
                    || session.revision != self.active_buffer().revision()
                    || session.carets != self.active().selection)
        }) {
            self.counted_insert = None;
        }
    }

    pub(super) fn with_counted_insert_operation(
        &mut self,
        operation: Operation,
        run: impl FnOnce(&mut Self),
    ) {
        self.check_counted_insert();
        let operation = match operation {
            Operation::Character(ch)
                if ch.is_ascii()
                    && Operation::Character(ch).simple(self.config.editor.auto_close) =>
            {
                Operation::Plain(ch.to_string())
            }
            Operation::Text(text) if text.is_ascii() => Operation::Plain(text),
            other => other,
        };
        let capture = self
            .counted_insert
            .as_ref()
            .is_some_and(|session| session.operation.is_none());
        if capture {
            let session = self.counted_insert.as_mut().unwrap();
            let merge = matches!(operation, Operation::Plain(_))
                && matches!(session.operations.last(), Some(Operation::Plain(_)));
            if (session.operations.len() >= MAX_OPERATIONS && !merge)
                || session.bytes.saturating_add(operation.bytes()) > MAX_BYTES
            {
                self.counted_insert = None;
                self.status("insert repetition cancelled: recording limit reached");
            } else {
                session.operation = Some(operation);
            }
        }
        run(self);
        if capture {
            let carets = self.active().selection.clone();
            if self.status_error {
                self.counted_insert = None;
            }
            if let Some(session) = self.counted_insert.as_mut() {
                if session.anchors.len() != carets.len() {
                    self.counted_insert = None;
                } else if let Some(operation) = session.operation.take() {
                    session.bytes += operation.bytes();
                    match (session.operations.last_mut(), operation) {
                        (Some(Operation::Plain(previous)), Operation::Plain(next)) => {
                            previous.push_str(&next)
                        }
                        (_, operation) => session.operations.push(operation),
                    }
                    session.carets = carets;
                }
            }
        }
    }

    /// Check before any buffer mutation or its observable side effects.
    pub(super) fn admit_counted_insert_edit(
        &mut self,
        buffer: usize,
        transaction: &Transaction,
    ) -> bool {
        if let Some(budget) = self.counted_insert_replay.as_mut() {
            let bytes = transaction
                .changes()
                .iter()
                .try_fold(0usize, |total, change| total.checked_add(change.text.len()));
            if budget.refused
                || bytes.is_none_or(|bytes| budget.bytes.saturating_add(bytes) > MAX_BYTES)
            {
                budget.refused = true;
                return false;
            }
            budget.bytes += bytes.unwrap();
        }
        if let Some(session) = self.counted_insert.as_ref() {
            if session.buffer != buffer {
                return true;
            }
            let valid = session.operation.as_ref().is_some_and(|operation| {
                if matches!(operation, Operation::Indent(_)) {
                    return true;
                }
                // Both transaction changes and owned ranges are ordered. Each
                // range is visited at most once, even with many carets.
                let mut ranges = session
                    .anchors
                    .iter()
                    .zip(session.carets.ranges())
                    .peekable();
                transaction.changes().iter().all(|change| {
                    while ranges
                        .peek()
                        .is_some_and(|(_, range)| range.head < change.to)
                    {
                        ranges.next();
                    }
                    ranges.peek().is_some_and(|(anchor, range)| {
                        change.from >= **anchor && change.to <= range.head
                    })
                })
            });
            if !valid {
                self.counted_insert = None;
            }
        }
        true
    }

    pub(super) fn map_counted_insert_edit(&mut self, buffer: usize, transaction: &Transaction) {
        if let Some(session) = self
            .counted_insert
            .as_mut()
            .filter(|session| session.buffer == buffer)
        {
            let assoc = if matches!(session.operation, Some(Operation::Indent(_))) {
                Assoc::After
            } else {
                Assoc::Before
            };
            for anchor in &mut session.anchors {
                *anchor = transaction.map_offset(*anchor, assoc);
            }
            session.carets = session.carets.map(transaction);
            session.revision = self.buffers[buffer].revision();
        }
    }

    fn repeat_simple_insert(&mut self, session: &Session) -> bool {
        if !session
            .operations
            .iter()
            .all(|operation| operation.simple(self.config.editor.auto_close))
        {
            return false;
        }
        let inserted_chars: usize = session
            .operations
            .iter()
            .map(|operation| match operation {
                Operation::Character(_) => 1,
                Operation::Text(text) | Operation::Plain(text) | Operation::Literal(text) => {
                    text.chars().count()
                }
                _ => 0,
            })
            .sum();
        let buffer = self.active_buffer();
        let mut changes = Vec::new();
        let mut total = 0usize;
        for (&anchor, range) in session.anchors.iter().zip(session.carets.ranges()) {
            if anchor > range.head || range.head - anchor != inserted_chars {
                return false;
            }
            let body = buffer.text().rope().slice(anchor..range.head);
            if body.len_bytes() > MAX_BYTES {
                self.status("insert repetition exceeds 1 MiB; first copy retained");
                return true;
            }
            let body = body.to_string();
            let unit = if session.open_line {
                let row = buffer.offset_to_row(range.head);
                let start = buffer.line_to_offset(row);
                if body.contains('\n') || range.head != start + buffer.line_len(row) {
                    return false;
                }
                let indent = buffer.text().rope().slice(start..anchor);
                if indent.len_bytes() > MAX_BYTES {
                    self.status("insert repetition exceeds 1 MiB; first copy retained");
                    return true;
                }
                let indent = indent.to_string();
                format!(
                    "{}{indent}{body}",
                    super::editing::preferred_line_ending(buffer, row)
                )
            } else {
                body
            };
            let Some(bytes) = unit
                .len()
                .checked_mul(session.count - 1)
                .and_then(|bytes| total.checked_add(bytes))
            else {
                return false;
            };
            total = bytes;
            if total > MAX_BYTES {
                self.status("insert repetition exceeds 1 MiB; first copy retained");
                return true;
            }
            if !unit.is_empty() {
                changes.push(Change::new(
                    range.head,
                    range.head,
                    unit.repeat(session.count - 1),
                ));
            }
        }
        if !changes.is_empty() {
            self.edit(Transaction::new(changes));
        }
        true
    }

    pub(super) fn counted_insert_replay_refused(&self) -> bool {
        self.counted_insert_replay
            .as_ref()
            .is_some_and(|budget| budget.refused)
    }

    fn charge_counted_insert_work(&mut self, payload: usize) -> bool {
        let work = self
            .active_buffer()
            .len_chars()
            .saturating_add(payload)
            .saturating_mul(self.active().selection.len());
        let oversized = self.active_buffer().len_bytes() > MAX_COMPLEX_DOCUMENT;
        let Some(budget) = self.counted_insert_replay.as_mut() else {
            return true;
        };
        budget.scan_work = budget.scan_work.saturating_add(work);
        if oversized || budget.scan_work > MAX_SCAN_WORK {
            budget.refused = true;
        }
        !budget.refused
    }

    pub(super) fn finish_counted_insert(&mut self) {
        self.check_counted_insert();
        let Some(session) = self.counted_insert.take() else {
            return;
        };
        if self.repeat_simple_insert(&session) {
            return;
        }
        let work = (session.operations.len() + usize::from(session.open_line))
            .saturating_mul(session.count - 1)
            .saturating_mul(session.carets.len());
        if work > MAX_OPERATIONS
            || self.active_buffer().len_bytes() > MAX_COMPLEX_DOCUMENT
            || work.saturating_mul(
                self.active_buffer()
                    .len_chars()
                    .saturating_add(session.bytes),
            ) > MAX_SCAN_WORK
        {
            self.status("insert repetition exceeds bounded edit work; first copy retained");
            return;
        }
        self.counted_insert_replay = Some(ReplayBudget {
            bytes: 0,
            scan_work: 0,
            refused: false,
        });
        'repeat: for repetition in 2..=session.count {
            if self.active_buffer().len_bytes() > MAX_COMPLEX_DOCUMENT {
                self.status(format!(
                    "insert repetition stopped during copy {repetition}; accepted edits retained"
                ));
                break;
            }
            if session.open_line {
                if !self.charge_counted_insert_work(0) {
                    self.status(format!("insert repetition stopped during copy {repetition}; accepted edits retained"));
                    break;
                }
                self.open_line(false);
            }
            for operation in &session.operations {
                if !self.charge_counted_insert_work(operation.bytes())
                    || self
                        .counted_insert_replay
                        .as_ref()
                        .is_some_and(|budget| budget.refused)
                {
                    self.status(format!("insert repetition stopped during copy {repetition}; accepted edits retained"));
                    break 'repeat;
                }
                match operation {
                    Operation::Character(ch) => self.insert_typed_character(*ch),
                    Operation::Text(text) | Operation::Plain(text) => self.insert_text(text),
                    Operation::Literal(text) => self.insert_literal_at_carets(text),
                    Operation::Newline => self.edit_newline(),
                    Operation::Backspace => self.edit_backspace(),
                    Operation::DeleteWord => self.delete_word_backward(),
                    Operation::DeleteForward => self.edit_delete(),
                    Operation::Indent(unindent) => self.indent(*unindent),
                    Operation::Tab(style) => self.insert_indentation(*style),
                }
                if self.status_error
                    || self
                        .counted_insert_replay
                        .as_ref()
                        .is_some_and(|budget| budget.refused)
                {
                    self.status(format!("insert repetition stopped during copy {repetition}; accepted edits retained"));
                    break 'repeat;
                }
            }
        }
        self.counted_insert_replay = None;
    }
}
