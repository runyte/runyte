// SPDX-License-Identifier: MPL-2.0

//! Non-blocking language-service coordination and language-backed result lists.

// Application-module dependencies:
use super::{
    ActionEntry, App, Assoc, BTreeMap, Buffer, BufferAction, BufferKind, Change, ChangeSync,
    Completion, CompletionSource, CompletionState, ContextAction, ContextActionMenu, DocumentEdit,
    DocumentState, Encoding, FailureClass, HashMap, HashSet, HoverState, KeyCode, KeyStroke,
    ListAction, ListPicker, ListPurpose, LspCommand, LspEvent, LspHandle, LspRange, Mode,
    Modifiers, Offset, PATH_COMPLETION_ITEM_LIMIT_PER_ROOT, Path, PathActionMenu, PathBuf,
    PathClipboardTarget, PathPopup, PendingRequest, PickerItem, PromptKind, Range, Register,
    RequestKind, Response, Result, SPECIAL_BUFFER_RETENTION_LIMIT, SearchMode, Selection,
    SelectionSemantics, ServerId, ServerState, SignatureContext, SignatureState, TerminalAction,
    TerminalActionMenu, TerminalSession, Text, TextDocumentContentChangeEvent, TrackedRequest,
    Transaction, WORD_COMPLETION_ITEM_LIMIT, WorkspaceMatch, WorkspaceSearchEvent,
    WorkspaceSearchRequest, WorkspaceSearchService, WorkspaceSearchSnapshot, WorkspaceSearchTarget,
    buffer_language, checked_lsp_range, display_path, edit_summary, from_lsp_position,
    from_lsp_range, identifier_bounds, inside_server_ending, is_word_completion_character,
    language_completion_prefix_start, open_or_new, path_token_before, push_matching_words,
    response_name, row_is_not_before, to_lsp_position, word_token_before,
    workspace_edit_path_identity,
};
#[cfg(any(unix, windows))]
use super::{SessionAction, SessionActionMenu};
#[cfg(any(unix, windows))]
use crate::command::ColonCommand;
use crate::command::EditorCommand;
use crate::keymap::{Binding, BindingScope, BindingTarget};

/// Resolved list ownership, including transparent return handlers. Carry the
/// actual registry key so authority and execution share leader provenance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ListInputAction<'a> {
    ReturnToManager,
    Binding {
        binding: &'a Binding,
        registry_key: KeyStroke,
    },
    ConsumedLeader,
}

impl<'a> ListInputAction<'a> {
    fn binding(self) -> Option<&'a Binding> {
        match self {
            Self::Binding { binding, .. } => Some(binding),
            _ => None,
        }
    }
}

/// Whether a list action acts on the selected row, so that a row the selection
/// fell back to must not receive it.
fn acts_on_list_selection(target: BindingTarget) -> bool {
    matches!(
        target,
        BindingTarget::Editor(
            EditorCommand::ListAccept
                | EditorCommand::ListOpenActions
                | EditorCommand::ListCloseTarget
        )
    )
}

/// Whether a list binding only moves the selection.
#[cfg(windows)]
fn is_list_movement(target: BindingTarget) -> bool {
    matches!(
        target,
        BindingTarget::Editor(
            EditorCommand::ListNext
                | EditorCommand::ListPrevious
                | EditorCommand::ListPageDown
                | EditorCommand::ListPageUp
                | EditorCommand::ListFirst
                | EditorCommand::ListLast
        )
    )
}

#[derive(Debug)]
enum DocumentEditFailure {
    MissingTarget,
    OutsideWorkspace {
        path: PathBuf,
        root: PathBuf,
    },
    ResolvePath {
        path: PathBuf,
        error: String,
    },
    ConflictingVersions {
        path: PathBuf,
        left: i32,
        right: i32,
    },
    ChangedSinceRequest {
        path: PathBuf,
    },
    OpenedSinceRequest {
        path: PathBuf,
    },
    VersionChanged {
        path: PathBuf,
        expected: i32,
    },
    ReadOnly {
        path: PathBuf,
    },
    OpenFile {
        error: String,
    },
    InvalidRange {
        path: PathBuf,
    },
    OverlappingEdits {
        path: PathBuf,
    },
}

impl DocumentEditFailure {
    const fn class(&self) -> FailureClass {
        match self {
            Self::OutsideWorkspace { .. }
            | Self::ChangedSinceRequest { .. }
            | Self::OpenedSinceRequest { .. }
            | Self::VersionChanged { .. }
            | Self::ReadOnly { .. } => FailureClass::Protective,
            Self::MissingTarget
            | Self::ResolvePath { .. }
            | Self::ConflictingVersions { .. }
            | Self::OpenFile { .. }
            | Self::InvalidRange { .. }
            | Self::OverlappingEdits { .. } => FailureClass::Fault,
        }
    }
}

impl std::fmt::Display for DocumentEditFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingTarget => {
                formatter.write_str("the language server did not say which file to change")
            }
            Self::OutsideWorkspace { path, root } => write!(
                formatter,
                "{} refused: it is outside {}",
                display_path(path),
                display_path(root)
            ),
            Self::ResolvePath { path, error } => {
                write!(formatter, "cannot resolve {}: {error}", display_path(path))
            }
            Self::ConflictingVersions { path, left, right } => write!(
                formatter,
                "{} has conflicting language-server versions {left} and {right}",
                display_path(path)
            ),
            Self::ChangedSinceRequest { path } => write!(
                formatter,
                "{} changed, closed, or moved since the language-server request",
                display_path(path)
            ),
            Self::OpenedSinceRequest { path } => write!(
                formatter,
                "{} opened since the language-server request",
                display_path(path)
            ),
            Self::VersionChanged { path, expected } => write!(
                formatter,
                "{} changed since language-server version {expected}",
                display_path(path)
            ),
            Self::ReadOnly { path } => write!(formatter, "{} is read-only", display_path(path)),
            Self::OpenFile { error } => formatter.write_str(error),
            Self::InvalidRange { path } => write!(
                formatter,
                "{} has an invalid language-server edit range",
                display_path(path)
            ),
            Self::OverlappingEdits { path } => write!(
                formatter,
                "{} has overlapping language-server edits",
                display_path(path)
            ),
        }
    }
}

impl std::error::Error for DocumentEditFailure {}

// -- Language servers ------------------------------------------------------
//
// Every method here is non-blocking. Requests are queued with a token and
// forgotten; responses arrive later as `LspEvent`s and are matched back
// against `lsp_requests`. Nothing in this section waits on a server, which is
// the Phase 2 gate. The only filesystem reads are those that find a
// document's server root: a few marker lookups on the editor thread, done
// once per directory and language and then remembered.

/// How many directories' server roots are remembered before starting over.
const LSP_ROOT_CACHE_LIMIT: usize = 1024;

impl App {
    /// Connects the editor to a running language-server manager.
    ///
    /// Separate from `App::new` because spawning the manager needs a Tokio
    /// runtime, and the editor must remain constructible without one.
    pub fn attach_lsp(&mut self, handle: LspHandle) {
        handle.set_allowed(self.lsp_workspace_allowed);
        self.ports.attach_lsp(handle);
        for buffer_id in 0..self.buffers.len() {
            self.lsp_touch(buffer_id);
        }
    }

    /// The language name a buffer maps to, which is the same question asked by
    /// syntax highlighting: one buffer, one language.
    pub(super) fn language_of(&self, buffer_id: usize) -> Option<String> {
        let buffer = self.buffers.get(buffer_id)?;
        let language = buffer_language(buffer, &self.registry)?;
        Some(self.registry.language_name(language).to_owned())
    }

    /// The server a buffer's document belongs to: its language's server at
    /// the root of the project the file sits in, which one workspace may
    /// hold several of.
    pub(super) fn lsp_server_of(&self, buffer_id: usize) -> Option<ServerId> {
        let language = self.language_of(buffer_id)?;
        let path = self.buffers.get(buffer_id)?.path.as_deref()?;
        Some(self.lsp_server_for(language, path))
    }

    fn lsp_server_for(&self, language: String, path: &Path) -> ServerId {
        let key = (language, path.parent().unwrap_or(path).to_path_buf());
        if let Some(root) = self.lsp_roots.borrow().get(&key) {
            return ServerId::new(key.0, root.clone());
        }
        let root = crate::lsp::root::server_root(
            &key.0,
            self.config.lsp.servers.get(&key.0),
            path,
            &self.project_root,
        );
        let mut roots = self.lsp_roots.borrow_mut();
        // Each entry is one directory a document was opened from; the bound
        // only stops a long session from keeping every one of them.
        if roots.len() >= LSP_ROOT_CACHE_LIMIT {
            roots.clear();
        }
        roots.insert(key.clone(), root.clone());
        ServerId::new(key.0, root)
    }

    /// Forgets every remembered server root, so the next document opened
    /// finds its root again from the files now on disk.
    pub(super) fn forget_lsp_roots(&mut self) {
        self.lsp_roots.get_mut().clear();
    }

    /// Makes sure a buffer's server is starting, and opens the document once
    /// the handshake has settled.
    pub(super) fn lsp_touch(&mut self, buffer_id: usize) -> bool {
        if !self.lsp_workspace_allowed
            || !self.ports.has_lsp()
            || self.closed_buffers.contains(&buffer_id)
            || self
                .buffers
                .get(buffer_id)
                .is_some_and(|buffer| buffer.provider().is_some())
        {
            return false;
        }
        let desired = self.lsp_server_of(buffer_id).zip(
            self.buffers
                .get(buffer_id)
                .and_then(|buffer| buffer.path.clone()),
        );
        let current_matches = self.lsp_documents.get(&buffer_id).is_some_and(|document| {
            desired
                .as_ref()
                .is_some_and(|(server, path)| document.server == *server && document.path == *path)
        });
        if self.lsp_documents.contains_key(&buffer_id) && !current_matches {
            self.retire_lsp_buffer(buffer_id);
        }
        let Some((server, path)) = desired else {
            return false;
        };
        if !self.lsp_servers.contains_key(&server) {
            self.lsp_send(LspCommand::Ensure { server });
            return false;
        }
        if current_matches {
            if self.lsp_documents[&buffer_id].desynced {
                let document = self.lsp_documents[&buffer_id].clone();
                if self.lsp_servers[&document.server].sync.change != ChangeSync::None {
                    let accepted = self.lsp_send(LspCommand::Change {
                        server: document.server,
                        path: document.path,
                        version: document.version,
                        changes: vec![TextDocumentContentChangeEvent {
                            range: None,
                            range_length: None,
                            text: self.buffers[buffer_id].to_string(),
                        }],
                    });
                    if accepted {
                        self.lsp_documents.get_mut(&buffer_id).unwrap().desynced = false;
                    }
                }
            }
            return self
                .lsp_documents
                .get(&buffer_id)
                .is_some_and(|document| !document.desynced);
        }
        let sync = self.lsp_servers[&server].sync;
        let opened = !sync.open_close
            || self.lsp_send(LspCommand::Open {
                server: server.clone(),
                path: path.clone(),
                version: 1,
                text: self.buffers[buffer_id].to_string(),
            });
        if opened {
            self.lsp_documents.insert(
                buffer_id,
                DocumentState {
                    server,
                    path,
                    version: 1,
                    desynced: false,
                },
            );
        }
        opened
    }

    /// Closes one server-owned document and invalidates everything derived
    /// from that buffer/language pairing. A later `lsp_touch` may immediately
    /// open the same buffer under a new path or inferred language.
    pub(super) fn retire_lsp_buffer(&mut self, buffer_id: usize) {
        if let Some(document) = self.lsp_documents.remove(&buffer_id) {
            self.diagnostics.clear_path(&document.path);
            self.lsp_send(LspCommand::Close {
                server: document.server,
                path: document.path,
            });
        } else if let Some(path) = self
            .buffers
            .get(buffer_id)
            .and_then(|buffer| buffer.path.as_deref())
        {
            self.diagnostics.clear_path(path);
        }
        let retired: Vec<u64> = self
            .lsp_requests
            .iter()
            .filter_map(|(token, request)| (request.buffer == buffer_id).then_some(*token))
            .collect();
        for token in retired {
            self.cancel_lsp_request(token);
        }
        if self
            .completion
            .as_ref()
            .is_some_and(|completion| completion.buffer == buffer_id)
        {
            self.completion = None;
        }
        if self.active().buffer == buffer_id {
            self.signature = None;
            self.hover = None;
        }
    }

    pub(super) fn lsp_send(&mut self, command: LspCommand) -> bool {
        if !self.lsp_workspace_allowed {
            self.mark_unavailable(
                "LSP is disabled for this workspace; use :lsp-trust to change permission",
            );
            return false;
        }
        self.flush_lsp_replies();
        match self.ports.send_lsp(command) {
            Some(true) => true,
            Some(false) => {
                self.error_from(
                    "LSP",
                    "Language server operation failed",
                    "language server manager is not accepting work",
                );
                self.unavailable_revision = self.unavailable_revision.wrapping_add(1);
                false
            }
            None => false,
        }
    }

    pub(super) fn flush_lsp_replies(&mut self) {
        while let Some(command) = self.pending_lsp_replies.front().cloned() {
            match self.ports.send_lsp(command) {
                Some(true) => {
                    self.pending_lsp_replies.pop_front();
                }
                Some(false) => break,
                None => {
                    self.pending_lsp_replies.clear();
                    break;
                }
            }
        }
    }

    fn lsp_reply(&mut self, command: LspCommand) {
        self.flush_lsp_replies();
        if self.ports.send_lsp(command.clone()) == Some(true) {
            return;
        }
        if self.pending_lsp_replies.len() < crate::lsp::EVENT_CAPACITY {
            self.pending_lsp_replies.push_back(command);
        } else {
            self.error_from(
                "LSP",
                "Language server operation failed",
                "language server reply queue is full",
            );
        }
    }

    fn cancel_lsp_request(&mut self, token: u64) {
        let Some(request) = self.lsp_requests.get_mut(&token) else {
            return;
        };
        request.cancelled = true;
        if self.lsp_send(LspCommand::Cancel { token }) {
            self.lsp_requests.remove(&token);
        }
    }

    /// Reports a document edit to the server that owns it.
    ///
    /// `before` is the text the transaction's offsets were computed against,
    /// which is the only thing the server's coordinates can be derived from.
    pub(super) fn lsp_change(
        &mut self,
        buffer_id: usize,
        before: &Text,
        transaction: &Transaction,
    ) -> bool {
        let Some(document) = self.lsp_documents.get(&buffer_id) else {
            return true;
        };
        let server_id = document.server.clone();
        let Some(server) = self.lsp_servers.get(&server_id) else {
            return false;
        };
        let (encoding, change_sync) = (server.encoding, server.sync.change);
        let Some(path) = self.buffers[buffer_id].path.clone() else {
            return false;
        };
        let (version, desynced) = {
            let document = self.lsp_documents.get_mut(&buffer_id).unwrap();
            let Some(version) = document.version.checked_add(1) else {
                document.desynced = true;
                return false;
            };
            document.version = version;
            (version, document.desynced)
        };
        if change_sync == ChangeSync::None {
            return false;
        }
        // A change bounded by the middle of what servers read as one line
        // ending has no range to send.
        let expressible = transaction.changes().iter().all(|change| {
            !inside_server_ending(before, change.from) && !inside_server_ending(before, change.to)
        });
        let changes = if change_sync == ChangeSync::Incremental && !desynced && expressible {
            // Descending order, so each range still describes the document the
            // transaction was built against: the server applies content
            // changes in sequence, and an earlier one would shift a later one.
            transaction
                .changes()
                .iter()
                .rev()
                .map(|change| TextDocumentContentChangeEvent {
                    range: Some(LspRange::new(
                        to_lsp_position(before, change.from, encoding),
                        to_lsp_position(before, change.to, encoding),
                    )),
                    range_length: None,
                    text: change.text.clone(),
                })
                .collect()
        } else {
            vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: self.buffers[buffer_id].to_string(),
            }]
        };
        let accepted = self.lsp_send(LspCommand::Change {
            server: server_id,
            path,
            version,
            changes,
        });
        let document = self.lsp_documents.get_mut(&buffer_id).unwrap();
        document.desynced = !accepted;
        accepted
    }

    /// Resynchronizes a whole document.
    ///
    /// Undo and redo move text without producing a transaction the caller can
    /// hand onwards, so the server is given the new text outright rather than
    /// a delta it could not be derived from.
    pub(super) fn lsp_resync(&mut self, buffer_id: usize) {
        let Some(document) = self.lsp_documents.get(&buffer_id) else {
            return;
        };
        let server = document.server.clone();
        let change_sync = self
            .lsp_servers
            .get(&server)
            .map_or(ChangeSync::None, |server| server.sync.change);
        let Some(version) = document.version.checked_add(1) else {
            self.lsp_documents.get_mut(&buffer_id).unwrap().desynced = true;
            return;
        };
        self.lsp_documents.get_mut(&buffer_id).unwrap().version = version;
        if change_sync == ChangeSync::None {
            return;
        }
        let Some(path) = self.buffers[buffer_id].path.clone() else {
            return;
        };
        let text = self.buffers[buffer_id].to_string();
        let accepted = self.lsp_send(LspCommand::Change {
            server,
            path,
            version,
            changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text,
            }],
        });
        let document = self.lsp_documents.get_mut(&buffer_id).unwrap();
        document.desynced = !accepted;
    }

    pub(super) fn lsp_save(&mut self, buffer_id: usize) {
        if !self.lsp_touch(buffer_id) {
            return;
        }
        let Some(document) = self.lsp_documents.get(&buffer_id) else {
            return;
        };
        let server = document.server.clone();
        let Some(path) = self.buffers[buffer_id].path.clone() else {
            return;
        };
        let text = self.buffers[buffer_id].to_string();
        self.lsp_send(LspCommand::Save { server, path, text });
    }

    fn encoding_for(&self, server: &ServerId) -> Encoding {
        self.lsp_servers
            .get(server)
            .map_or(Encoding::default(), |server| server.encoding)
    }

    pub(super) fn lsp_document_guards(&self) -> HashMap<PathBuf, (usize, u64)> {
        self.lsp_documents
            .keys()
            .filter_map(|buffer_id| {
                let buffer = self.buffers.get(*buffer_id)?;
                let path = buffer.path.as_deref()?;
                let identity = workspace_edit_path_identity(path).ok()?;
                Some((identity, (*buffer_id, buffer.revision())))
            })
            .collect()
    }

    fn lsp_document_guards_are_current(&self, guards: &HashMap<PathBuf, (usize, u64)>) -> bool {
        guards.iter().all(|(identity, (buffer_id, revision))| {
            !self.closed_buffers.contains(buffer_id)
                && self.buffers.get(*buffer_id).is_some_and(|buffer| {
                    buffer.revision() == *revision
                        && buffer.path.as_deref().is_some_and(|path| {
                            workspace_edit_path_identity(path)
                                .is_ok_and(|current| current == *identity)
                        })
                })
        })
    }

    /// Queues a request about the active buffer.
    ///
    /// Returns quietly after a status message when there is no server, no
    /// language, or no path — degrading to no-LSP behavior is the normal case,
    /// not an error worth interrupting an edit for.
    fn lsp_request(&mut self, kind: RequestKind, pending: PendingRequest) {
        let buffer_id = self.active().buffer;
        let revision = self.buffers[buffer_id].revision();
        self.lsp_request_from(buffer_id, revision, kind, pending);
    }

    /// Queues a request whose provenance was captured before a picker or
    /// another asynchronous UI step. The active pane may have changed in the
    /// meantime, but the eventual response still belongs to this buffer and
    /// revision.
    fn lsp_request_from(
        &mut self,
        buffer_id: usize,
        revision: u64,
        kind: RequestKind,
        pending: PendingRequest,
    ) {
        let _ = self.try_lsp_request_from(buffer_id, revision, kind, pending);
    }

    /// Queues a request and reports whether it was accepted by the manager.
    /// Explicit completion uses the result to avoid installing a session that
    /// can never receive candidates.
    fn try_lsp_request_from(
        &mut self,
        buffer_id: usize,
        revision: u64,
        kind: RequestKind,
        pending: PendingRequest,
    ) -> bool {
        let label = kind.label();
        if !self.ports.has_lsp() {
            self.action_failed(format!("{label} needs a language server"));
            return false;
        }
        let Some(language) = self.language_of(buffer_id) else {
            self.action_failed(format!("{label} needs a known language"));
            return false;
        };
        let Some(path) = self.buffers[buffer_id].path.clone() else {
            self.action_failed(format!("{label} needs a saved file"));
            return false;
        };
        let server = self.lsp_server_for(language.clone(), &path);
        let Some((supported, generation)) = self
            .lsp_servers
            .get(&server)
            .map(|state| (state.capabilities.supports(&kind), state.generation))
        else {
            self.lsp_send(LspCommand::Ensure { server });
            self.action_failed(format!("{language} language server is not ready yet"));
            return false;
        };
        // A capability the server never advertised is never asked for: the
        // answer would be `Method not found`, indistinguishable at that point
        // from a real protocol violation, and every trigger character typed
        // near an unsupported request would otherwise cost a round trip that
        // always refuses.
        if !supported {
            self.mark_unsupported(format!(
                "the {language} language server does not support {label}"
            ));
            return false;
        }
        if !self.lsp_touch(buffer_id) {
            self.action_failed(format!("{label} needs a synchronized document"));
            return false;
        }
        let documents = matches!(
            &pending,
            PendingRequest::Edits { .. } | PendingRequest::CodeActions
        )
        .then(|| self.lsp_document_guards())
        .unwrap_or_default();
        if let Some(group) = pending.transient_group() {
            let superseded: Vec<u64> = self
                .lsp_requests
                .iter()
                .filter_map(|(token, request)| {
                    (request.buffer == buffer_id
                        && request.pending.transient_group() == Some(group))
                    .then_some(*token)
                })
                .collect();
            for token in superseded {
                self.cancel_lsp_request(token);
            }
        }
        let token = self.next_lsp_token;
        let Some(next_token) = token.checked_add(1) else {
            self.error_from(
                "LSP",
                "Language server operation failed",
                "language-server request identity space is exhausted",
            );
            return false;
        };
        let command = LspCommand::Request {
            token,
            server: server.clone(),
            path,
            kind: Box::new(kind),
        };
        if self.lsp_send(command) {
            self.next_lsp_token = next_token;
            self.lsp_requests.insert(
                token,
                TrackedRequest::new(buffer_id, revision, pending)
                    .with_documents(documents)
                    .with_server(server, generation)
                    .with_action(self.active_action_id),
            );
            true
        } else {
            false
        }
    }

    fn action_command_supported(
        &self,
        server: &ServerId,
        generation: u64,
        command: &crate::lsp::ServerCommand,
    ) -> bool {
        self.lsp_servers.get(server).is_some_and(|server| {
            server.generation == generation
                && server
                    .capabilities
                    .supports(&RequestKind::ExecuteCommand(Box::new(command.clone())))
        })
    }

    fn send_action_command(
        &mut self,
        buffer: usize,
        server: ServerId,
        generation: u64,
        command: crate::lsp::ServerCommand,
    ) {
        if !self.action_command_supported(&server, generation, &command) {
            self.mark_unsupported(format!(
                "the {} language server did not advertise command {}",
                server.language, command.command
            ));
            return;
        }
        let Some(path) = self
            .buffers
            .get(buffer)
            .and_then(|buffer| buffer.path.clone())
        else {
            self.action_failed("command needs a saved file");
            return;
        };
        let token = self.next_lsp_token;
        let Some(next_token) = token.checked_add(1) else {
            self.error_from(
                "LSP",
                "Language server operation failed",
                "language-server request identity space is exhausted",
            );
            return;
        };
        if self.lsp_send(LspCommand::Request {
            token,
            server: server.clone(),
            path,
            kind: Box::new(RequestKind::ExecuteCommand(Box::new(command))),
        }) {
            self.next_lsp_token = next_token;
            self.lsp_requests.insert(
                token,
                TrackedRequest::new(
                    buffer,
                    self.buffers[buffer].revision(),
                    PendingRequest::Edits {
                        label: "ran",
                        path: PathBuf::new(),
                    },
                )
                .with_documents(self.lsp_document_guards())
                .with_server(server, generation)
                .with_action(self.active_action_id),
            );
        }
    }

    /// The primary caret, in the coordinates the active buffer's server uses.
    pub(super) fn lsp_cursor(&self) -> crate::lsp::LspPosition {
        let buffer_id = self.active().buffer;
        let encoding = self
            .lsp_server_of(buffer_id)
            .map_or(Encoding::default(), |server| self.encoding_for(&server));
        to_lsp_position(
            self.buffers[buffer_id].text(),
            self.active().head(),
            encoding,
        )
    }

    pub(super) fn lsp_goto(&mut self, kind: RequestKind) {
        let label = kind.label();
        self.lsp_request(kind, PendingRequest::Goto { label });
    }

    pub(super) fn lsp_hover(&mut self) {
        let position = self.lsp_cursor();
        self.lsp_request(RequestKind::Hover(position), PendingRequest::Hover);
    }

    pub(super) fn lsp_completion(&mut self) {
        let _ = self.request_lsp_completion(None);
    }

    fn request_lsp_completion(&mut self, explicit_session: Option<u64>) -> bool {
        let buffer_id = self.active().buffer;
        let head = self.active().head();
        let anchor = language_completion_prefix_start(&self.buffers[buffer_id], head);
        let position = self.lsp_cursor();
        let revision = self.buffers[buffer_id].revision();
        self.try_lsp_request_from(
            buffer_id,
            revision,
            RequestKind::Completion(position),
            PendingRequest::Completion {
                buffer: buffer_id,
                anchor,
                explicit_session,
            },
        )
    }

    pub(super) fn start_explicit_lsp_completion(&mut self) {
        let session = self.next_completion_session;
        if !self.request_lsp_completion(Some(session)) {
            return;
        }
        self.next_completion_session += 1;
        let buffer = self.active().buffer;
        let head = self.active().head();
        let anchor = language_completion_prefix_start(&self.buffers[buffer], head);
        self.completion = Some(CompletionState {
            items: Vec::new(),
            selected: 0,
            buffer,
            anchor,
            filter: self.buffers[buffer].slice(anchor, head),
            source: CompletionSource::Language,
            explicit_session: Some(session),
        });
    }

    pub(super) fn explicit_completion_session(&self) -> Option<u64> {
        self.completion.as_ref().and_then(|completion| {
            (completion.source == CompletionSource::Language)
                .then_some(completion.explicit_session)
                .flatten()
        })
    }

    pub(super) fn refresh_explicit_completion_filter(&mut self) {
        let Some(session) = self.explicit_completion_session() else {
            return;
        };
        let buffer = self.active().buffer;
        let head = self.active().head();
        let anchor = language_completion_prefix_start(&self.buffers[buffer], head);
        let previous_anchor = self.completion.as_ref().map(|state| state.anchor);
        if previous_anchor != Some(anchor) {
            self.restart_explicit_lsp_completion(session);
            return;
        }
        let filter = self.buffers[buffer].slice(anchor, head);
        if let Some(state) = self.completion.as_mut() {
            state.filter = filter;
            state.selected = 0;
        }
    }

    pub(super) fn restart_explicit_lsp_completion(&mut self, old_session: u64) {
        if self.explicit_completion_session() != Some(old_session) {
            return;
        }
        self.completion = None;
        self.start_explicit_lsp_completion();
    }

    /// Offers entries below a filesystem path that has just gained `/`.
    ///
    /// Relative paths are intentionally tried against both useful editor
    /// contexts: the active file's directory and the stable project root.
    /// The same spelling is shown once even when both directories contain it.
    pub(super) fn path_completion(&mut self) {
        let buffer = self.active().buffer;
        let head = self.active().head();
        let token = path_token_before(&self.buffers[buffer], head);
        let Some(slash_at) = token.rfind(super::is_path_separator) else {
            return;
        };
        let (directory_part, fragment) = token.split_at(slash_at + 1);
        let separator = directory_part.chars().next_back().unwrap();
        #[cfg(windows)]
        let native_directory = directory_part.replace('/', "\\");
        #[cfg(windows)]
        let requested = Path::new(&native_directory);
        #[cfg(not(windows))]
        let requested = Path::new(directory_part);
        let mut directories = Vec::new();
        if requested.is_absolute() {
            directories.push(requested.to_path_buf());
        } else {
            if let Some(directory) = self.buffer_directory(buffer) {
                directories.push(directory.join(requested));
            }
            if !self.is_editor_mode() {
                directories.push(self.project_root.join(requested));
            }
        }

        let mut visited = HashSet::new();
        let mut candidates = BTreeMap::<String, Completion>::new();
        // The typed fragment narrows the listing here rather than only in
        // `visible_indices`, so that the bound below is spent on names the
        // person could still be typing. Both filter without regard to case,
        // and the popup's own filter is the one a person sees, so this one
        // folds names exactly as that one does.
        let wanted = fragment.to_lowercase();
        for directory in directories {
            let Ok(directory) = directory.canonicalize() else {
                continue;
            };
            if !directory.is_dir() || !visited.insert(directory.clone()) {
                continue;
            }
            let Some(entries) = self.path_listings.borrow_mut().read(&directory) else {
                continue;
            };
            let detail = display_path(&directory);
            let mut kept = BTreeMap::<String, Completion>::new();
            for entry in entries.iter() {
                if !entry.name.to_lowercase().starts_with(&wanted) {
                    continue;
                }
                let is_directory = entry.is_directory;
                // Once the bound is full, only a name that sorts before the
                // last row kept can change the answer.
                if kept.len() >= PATH_COMPLETION_ITEM_LIMIT_PER_ROOT
                    && kept.last_key_value().is_some_and(|(last, _)| {
                        row_is_not_before(&entry.name, is_directory, separator, last)
                    })
                {
                    continue;
                }
                let label = if is_directory {
                    format!("{}{separator}", entry.name)
                } else {
                    entry.name.clone()
                };
                kept.insert(
                    label.clone(),
                    Completion {
                        label: label.clone(),
                        filter_text: None,
                        sort_text: None,
                        detail: detail.clone(),
                        kind: if is_directory { "directory" } else { "file" },
                        insert: label,
                        edit: None,
                        additional: Vec::new(),
                    },
                );
                // Dropping the largest label keeps the smallest ones, so a
                // directory too large to offer whole is cut at a place the
                // person can predict instead of wherever the filesystem
                // happened to return entries.
                if kept.len() > PATH_COMPLETION_ITEM_LIMIT_PER_ROOT {
                    kept.pop_last();
                }
            }
            for (label, candidate) in kept {
                candidates.entry(label).or_insert(candidate);
            }
        }

        if candidates.is_empty() {
            self.completion = None;
            return;
        }
        self.completion = Some(CompletionState {
            items: candidates.into_values().collect(),
            selected: 0,
            buffer,
            anchor: head - fragment.chars().count(),
            filter: fragment.to_owned(),
            source: CompletionSource::Path,
            explicit_session: None,
        });
    }

    /// Offers words already seen elsewhere in the workspace once the typed
    /// prefix reaches `editor.word_completion_minimum`.
    ///
    /// Never opens over an active Language or Path completion: those already
    /// showing takes precedence, and a later Language response is still free
    /// to replace a Word popup (`show_completion` only protects Path).
    pub(super) fn word_completion(&mut self, character: char) {
        if !is_word_completion_character(character) || self.completion.is_some() {
            return;
        }
        if !self.config.editor.word_completion {
            return;
        }
        let Some(handle) = self.ports.word_index() else {
            return;
        };
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        if buffer.is_read_only() || buffer.is_directory() {
            return;
        }
        let head = self.active().head();
        let token = word_token_before(buffer, head);
        let query_len = token.chars().count();
        if query_len < self.config.editor.word_completion_minimum {
            return;
        }
        let query = token.to_lowercase();
        let snapshot = handle.current();
        let mut seen = HashSet::new();
        seen.insert(query.clone());
        let mut items = Vec::new();
        if let Some(own) = snapshot.buffer_words(buffer_id) {
            push_matching_words(&mut items, &mut seen, own.entries(), &query);
        }
        let mut others: Vec<_> = snapshot.other_buffers(buffer_id).collect();
        others.sort_by_key(|(id, _)| *id);
        for (_, words) in others {
            push_matching_words(&mut items, &mut seen, words.entries(), &query);
        }
        if items.is_empty() {
            return;
        }
        items.truncate(WORD_COMPLETION_ITEM_LIMIT);
        self.completion = Some(CompletionState {
            items,
            selected: 0,
            buffer: buffer_id,
            anchor: head - query_len,
            filter: token,
            source: CompletionSource::Word,
            explicit_session: None,
        });
    }

    pub(super) fn lsp_signature(&mut self, context: SignatureContext) {
        if !self.ports.has_lsp() {
            return;
        }
        let position = self.lsp_cursor();
        self.lsp_request(
            RequestKind::SignatureHelp { position, context },
            PendingRequest::Signature,
        );
    }

    pub(super) fn lsp_document_symbols(&mut self) {
        let path = self.active_buffer().path.clone().unwrap_or_default();
        self.lsp_request(
            RequestKind::DocumentSymbols,
            PendingRequest::Symbols {
                title: "Document symbols",
                path,
            },
        );
    }

    pub(super) fn lsp_workspace_symbols(&mut self) {
        self.lsp_request(
            // An empty query asks for everything the server is willing to
            // offer; the picker's own filter narrows it without a round trip.
            RequestKind::WorkspaceSymbols(String::new()),
            PendingRequest::Symbols {
                title: "Workspace symbols",
                path: PathBuf::new(),
            },
        );
    }

    pub(super) fn lsp_code_actions(&mut self) {
        let buffer_id = self.active().buffer;
        let Some(server) = self.lsp_server_of(buffer_id) else {
            self.action_failed("code actions need a known language");
            return;
        };
        let encoding = self.encoding_for(&server);
        let text = self.buffers[buffer_id].text();
        let range = self.active().selection.primary();
        let (from, to) = self.inclusive_operative_range(&range);
        let lsp_range = LspRange::new(
            to_lsp_position(text, from, encoding),
            to_lsp_position(text, to, encoding),
        );
        // Only diagnostics overlapping the selection are relevant context, and
        // sending the whole file's worth would make quick fixes for unrelated
        // errors show up here.
        let diagnostics = self.buffers[buffer_id]
            .path
            .as_deref()
            .map(|path| {
                self.diagnostics
                    .for_path(path)
                    .iter()
                    .filter(|diagnostic| {
                        diagnostic.range.start <= lsp_range.end
                            && diagnostic.range.end >= lsp_range.start
                    })
                    .map(|diagnostic| diagnostic.raw.clone())
                    .collect()
            })
            .unwrap_or_default();
        self.lsp_request(
            RequestKind::CodeActions {
                range: lsp_range,
                diagnostics,
            },
            PendingRequest::CodeActions,
        );
    }

    pub(super) fn lsp_format(&mut self) {
        let path = self.active_buffer().path.clone().unwrap_or_default();
        self.lsp_request(
            RequestKind::Format {
                tab_size: self.active_indentation().tab_width.max(1) as u32,
                insert_spaces: self.active_indentation().style
                    == crate::config::IndentStyle::Spaces,
            },
            PendingRequest::Edits {
                label: "formatted",
                path,
            },
        );
    }

    /// Opens the rename prompt, seeded with the name under the caret so the
    /// common case is one keystroke away from a name that already exists.
    pub(super) fn lsp_rename_prompt(&mut self) {
        if !self.has_language_server() {
            self.action_failed("rename needs a language server");
            return;
        }
        let buffer = self.active_buffer();
        let (from, to) = identifier_bounds(buffer, self.active().head());
        let current = buffer.slice(from, to);
        self.open_prompt(PromptKind::Rename);
        self.command = current;
        self.command_cursor = self.command.chars().count();
    }

    pub(super) fn lsp_rename(&mut self, new_name: String) {
        let position = self.lsp_cursor();
        let path = self.active_buffer().path.clone().unwrap_or_default();
        self.lsp_request(
            RequestKind::Rename { position, new_name },
            PendingRequest::Edits {
                label: "renamed",
                path,
            },
        );
    }

    /// Opens the diagnostics picker. Needs no request: diagnostics are pushed
    /// by the server and already in the store.
    pub(super) fn open_diagnostics_picker(&mut self) {
        let entries: Vec<(PathBuf, crate::lsp::Diagnostic)> = self
            .diagnostics
            .all()
            .into_iter()
            .map(|(path, diagnostic)| (path.to_path_buf(), diagnostic.clone()))
            .collect();
        if entries.is_empty() {
            self.status("no diagnostics");
            return;
        }
        let mut items = Vec::with_capacity(entries.len());
        let mut actions = Vec::with_capacity(entries.len());
        for (index, (path, diagnostic)) in entries.into_iter().enumerate() {
            let encoding = self
                .lsp_documents
                .values()
                .find(|document| document.path == path)
                .map(|document| self.encoding_for(&document.server))
                .unwrap_or_default();
            items.push(PickerItem::new(
                format!("{}:{}", display_path(&path), diagnostic.row() + 1),
                diagnostic.label(),
                index,
            ));
            actions.push(ListAction::Jump(crate::lsp::Location {
                path,
                range: diagnostic.range,
                encoding,
            }));
        }
        self.list_actions = actions;
        self.list = Some(ListPicker::new("Diagnostics", items).with_primary_action("jump"));
    }

    pub(crate) fn open_buffer_picker(&mut self) {
        self.open_destination_list(super::DestinationScope::Buffers);
    }

    pub(super) fn buffer_is_discoverable(&self, index: usize) -> bool {
        if self.closed_buffers.contains(&index) {
            return false;
        }
        if self.context_buffer_is_private(index) {
            return false;
        }
        let Some(buffer) = self.buffers.get(index) else {
            return false;
        };
        let displayed = self
            .panes
            .values()
            .any(|pane| pane.terminal.is_none() && pane.buffer == index);
        if buffer.is_empty_clean_scratch() && !displayed {
            return false;
        }
        true
    }

    pub fn attach_workspace_search(&mut self, service: WorkspaceSearchService) {
        self.workspace_search = Some(service);
    }

    pub(super) fn open_global_search(&mut self, pattern: &str, mode: SearchMode) {
        let _privacy_batch = self.context_privacy_batch();
        let matcher = match mode.compile(pattern) {
            Ok(matcher) => matcher,
            Err(error) => {
                self.action_failed(format!("invalid regular expression: {error}"));
                return;
            }
        };
        let id = self.next_workspace_search_id;
        self.next_workspace_search_id = self.next_workspace_search_id.wrapping_add(1).max(1);
        let root = self.search_root();
        let open_buffers = self
            .buffers
            .iter()
            .enumerate()
            .filter(|(buffer_id, _)| !self.closed_buffers.contains(buffer_id))
            .filter(|(buffer_id, _)| !self.context_buffer_is_private(*buffer_id))
            .filter_map(|(_, buffer)| {
                let path = buffer.path.as_ref()?;
                (!buffer.is_directory() && path.starts_with(&root)).then(|| {
                    WorkspaceSearchSnapshot {
                        path: path.clone(),
                        text: buffer.text().clone(),
                    }
                })
            })
            .collect();
        let directory = self.is_editor_mode().then(|| root.clone());
        let excluded = (root == self.project_root)
            .then(|| self.home_scan_exclusion())
            .flatten();
        let (private_paths, private_identities, private_file_inventory_exhausted) =
            self.private_context_buffer_exclusions();
        let request = WorkspaceSearchRequest {
            id,
            root,
            matcher,
            show_hidden: self.config.editor.show_hidden_files,
            open_buffers,
            contained: self.is_editor_mode() || self.home_workspace,
            excluded,
            private_root: self.private_context_root(),
            private_paths,
            private_identities,
            private_file_inventory_exhausted,
        };
        self.pending_workspace_search = Some(super::PendingWorkspaceSearch {
            id,
            pattern: pattern.to_owned(),
            mode,
            started_at: std::time::Instant::now(),
            directory,
            action: self.active_action_id,
        });
        if let Some(service) = self.workspace_search.as_ref() {
            if let Err(error) = service.search(request) {
                self.pending_workspace_search = None;
                self.error_from("Runyte", "Workspace search failed", error);
                return;
            }
            self.status("searching workspace in the background");
            return;
        }
        match crate::workspace_search::perform(request, || false) {
            Ok(Some((matches, limited))) => {
                self.apply_workspace_search_event(WorkspaceSearchEvent::Completed {
                    id,
                    matches,
                    limited,
                })
            }
            Ok(None) => {
                self.pending_workspace_search = None;
            }
            Err(error) => self.apply_workspace_search_event(WorkspaceSearchEvent::Failed {
                id,
                message: error.to_string(),
            }),
        }
    }

    pub fn apply_workspace_search_event(&mut self, event: WorkspaceSearchEvent) {
        let id = match &event {
            WorkspaceSearchEvent::Completed { id, .. }
            | WorkspaceSearchEvent::Failed { id, .. } => *id,
        };
        if self
            .pending_workspace_search
            .as_ref()
            .map(|pending| pending.id)
            != Some(id)
        {
            return;
        }
        let pending = self
            .pending_workspace_search
            .take()
            .expect("the matching workspace search is pending");
        self.apply_late_answer(pending.action, |app| match event {
            WorkspaceSearchEvent::Completed {
                matches, limited, ..
            } => app.finish_global_search(
                &pending.pattern,
                pending.mode,
                pending.directory.as_deref(),
                matches,
                limited,
            ),
            WorkspaceSearchEvent::Failed { message, .. } => {
                app.error_from("Runyte", "Workspace search failed", message);
            }
        });
    }

    fn finish_global_search(
        &mut self,
        pattern: &str,
        mode: SearchMode,
        directory: Option<&Path>,
        matches: Vec<WorkspaceMatch>,
        limited: bool,
    ) {
        let result_count = matches.len();
        let relative_to = directory.unwrap_or(&self.project_root).to_path_buf();

        let mut lines = vec![format!("Query: {pattern}")];
        if let Some(directory) = directory {
            lines.push(format!("Directory: {}", directory.display()));
        }
        lines.extend([
            format!(
                "Mode: {} · {} result{} · query-time snapshot{}",
                if mode == SearchMode::Regex {
                    "regular expression"
                } else if mode == SearchMode::Sensitive {
                    "case-sensitive literal"
                } else {
                    "case-insensitive literal"
                },
                matches.len(),
                if matches.len() == 1 { "" } else { "s" },
                if limited {
                    " · result limit reached"
                } else {
                    ""
                }
            ),
            if directory.is_some() {
                "Rerun the search to refresh these results.".to_owned()
            } else {
                "Rerun the workspace search to refresh these results.".to_owned()
            },
            String::new(),
        ]);
        let mut rows = vec![None; lines.len()];
        for found in matches {
            let relative = found.path.strip_prefix(&relative_to).unwrap_or(&found.path);
            let relative = relative
                .display()
                .to_string()
                .replace('\r', "\\r")
                .replace('\n', "\\n");
            lines.push(format!(
                "{}:{}:{}  {}",
                relative,
                found.row + 1,
                found.column + 1,
                found.preview
            ));
            rows.push(Some(WorkspaceSearchTarget {
                path: found.path,
                row: found.row,
                column: found.column,
                length: found.length,
            }));
        }
        let text = lines.join("\n");
        let mode_label = mode.qualifier().trim().to_owned();
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index) && buffer.is_workspace_search()).then_some(index)
        });
        let buffer = if let Some(existing) = existing {
            let preserved = self
                .panes
                .iter()
                .filter(|(_, pane)| pane.buffer == existing)
                .map(|(pane_id, pane)| {
                    let row = self.buffers[existing].offset_to_row(pane.head());
                    (
                        *pane_id,
                        self.buffers[existing]
                            .workspace_search_target_at(row)
                            .cloned(),
                    )
                })
                .collect::<Vec<_>>();
            self.buffers[existing]
                .replace_workspace_search(pattern, mode_label, &text, rows, limited);
            for (pane_id, target) in preserved {
                let row = target
                    .as_ref()
                    .and_then(|target| {
                        (0..self.buffers[existing].len_lines()).find(|row| {
                            self.buffers[existing].workspace_search_target_at(*row) == Some(target)
                        })
                    })
                    .unwrap_or(0);
                let offset = self.buffers[existing].line_to_offset(row);
                if let Some(pane) = self.panes.get_mut(&pane_id) {
                    pane.replace_selection(Selection::point(offset));
                    pane.preserve_scroll = false;
                }
            }
            existing
        } else {
            self.buffers.push(Buffer::workspace_search(
                pattern, mode_label, &text, rows, limited,
            ));
            self.syntax.push(None);
            self.buffers.len() - 1
        };
        self.list = None;
        self.push_jump();
        let first_result = (0..self.buffers[buffer].len_lines())
            .find(|row| {
                self.buffers[buffer]
                    .workspace_search_target_at(*row)
                    .is_some()
            })
            .unwrap_or(0);
        let offset = self.buffers[buffer].line_to_offset(first_result);
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(offset));
        pane.preserve_scroll = false;
        self.set_editing_role(Mode::Normal);
        self.status(format!(
            "{}: {} result{}{}",
            directory.map_or_else(
                || "workspace search".to_owned(),
                |directory| format!("search in {}", directory.display())
            ),
            result_count,
            if result_count == 1 { "" } else { "s" },
            if limited { " (limit reached)" } else { "" }
        ));
    }

    /// Drops everything the editor holds from one server process that went
    /// away: its handshake, its documents, its diagnostics and replies, and
    /// any popup or action list it produced. Servers of the same language at
    /// other roots keep theirs.
    fn forget_lsp_server(&mut self, server: &ServerId) {
        self.lsp_servers.remove(server);
        self.pending_lsp_replies.retain(|command| {
            !matches!(command, LspCommand::EditApplied { server: pending, .. } if pending == server)
        });
        // The buffers it served are read from its documents, not from where
        // each buffer's root now lies: a restart or reload has just
        // forgotten the remembered roots, so a buffer may already belong to
        // another root while this server's popups are still showing.
        let served = self
            .lsp_documents
            .iter()
            .filter(|(_, document)| document.server == *server)
            .map(|(buffer, _)| *buffer)
            .collect::<HashSet<_>>();
        self.lsp_documents
            .retain(|_, document| document.server != *server);
        self.diagnostics.clear_server(server);
        let served_or_owned = |app: &Self, buffer: usize| {
            served.contains(&buffer) || app.lsp_server_of(buffer).as_ref() == Some(server)
        };
        if self
            .completion
            .as_ref()
            .is_some_and(|completion| served_or_owned(self, completion.buffer))
        {
            self.completion = None;
        }
        if served_or_owned(self, self.active().buffer) {
            self.signature = None;
            self.hover = None;
        }
        if self
            .lsp_action_source
            .as_ref()
            .is_some_and(|source| source.server == *server)
        {
            let action_list_visible = self
                .list_actions
                .iter()
                .any(|action| matches!(action, ListAction::CodeAction(_)));
            self.lsp_action_source = None;
            self.lsp_actions.clear();
            if action_list_visible {
                self.list = None;
                self.list_actions.clear();
            }
        }
    }

    /// Applies an editor event from the language-server manager.
    pub fn apply_lsp_event(&mut self, event: LspEvent) {
        if !self.lsp_workspace_allowed {
            return;
        }
        match event {
            LspEvent::Ready {
                server,
                generation,
                name,
                encoding,
                sync,
                capabilities,
            } => {
                crate::log_info!(
                    "lsp",
                    "language server ready";
                    "language" => server.language,
                    "server" => name,
                    "generation" => generation
                );
                self.lsp_servers.insert(
                    server.clone(),
                    ServerState {
                        name: name.clone(),
                        generation,
                        encoding,
                        sync,
                        capabilities,
                    },
                );
                // Buffers opened before the handshake are announced now, in
                // coordinates that are finally known to be right.
                let buffers: Vec<usize> = (0..self.buffers.len())
                    .filter(|buffer_id| {
                        !self.closed_buffers.contains(buffer_id)
                            && self.lsp_server_of(*buffer_id).as_ref() == Some(&server)
                    })
                    .collect();
                for buffer_id in buffers {
                    self.lsp_touch(buffer_id);
                }
                // A normal handshake is routine lifecycle, not retained
                // feedback. Explicit :lsp-status output arrives as
                // `LspEvent::StatusReport`; merely becoming ready stays
                // silent.
            }
            LspEvent::Diagnostics {
                server,
                path,
                version,
                diagnostics,
            } => {
                let resolved = self.resolve_working_path(path.clone());
                let contained =
                    crate::path_safety::ensure_within_root(&self.project_root, &resolved).is_ok();
                let identity = contained
                    .then(|| workspace_edit_path_identity(&resolved).ok())
                    .flatten();
                let live = identity.as_ref().and_then(|identity| {
                    self.lsp_documents.values().find(|document| {
                        document.server == server
                            && workspace_edit_path_identity(&document.path)
                                .is_ok_and(|candidate| candidate == *identity)
                    })
                });
                if let Some(live) = live.filter(|document| {
                    !document.desynced && version.is_none_or(|version| version == document.version)
                }) {
                    self.diagnostics
                        .set(&server, live.path.clone(), diagnostics);
                }
            }
            LspEvent::Status { message, error } => {
                if error {
                    self.error_from("LSP", "Language server error", message);
                } else {
                    self.info_from("LSP", "Language server status", message);
                }
            }
            LspEvent::StatusReport { action, message } => {
                // The report answers a command the person just ran, so it
                // takes over that command's echo while it is still current.
                // The notification is kept either way: it holds the complete
                // text when the interaction line has to cut it, and is the
                // only record once later input has superseded the echo.
                self.update_action_feedback(action, &message);
                self.info_from("LSP", "Language server status", message);
            }
            LspEvent::Stopped { server, message } => {
                // The boundary that knows both which server went away and what
                // editor state went with it. Nothing below reports it again.
                //
                // The language, not `message`: a server closed by its process
                // carries up to 8 KiB of its own stderr in that text, which is
                // unrestricted subprocess output and often quotes source. The
                // person still gets it in full through the notification below,
                // `:lsp-status`, and the language-server boundary that already
                // retains stderr.
                crate::log_warn!("lsp", "language server stopped"; "language" => server.language);
                // Diagnostics with no server behind them are claims about the
                // code that nothing will ever correct, so they go with it.
                self.forget_lsp_server(&server);
                self.error_from("LSP", "Language server stopped", message);
            }
            LspEvent::Restarted { server } => {
                crate::log_info!("lsp", "language server restarted"; "language" => server.language);
                self.forget_lsp_server(&server);
            }
            LspEvent::ApplyEdit {
                server,
                generation,
                encoding,
                id,
                edits,
                skipped,
            } => {
                if self
                    .lsp_servers
                    .get(&server)
                    .is_none_or(|state| state.generation != generation)
                {
                    return;
                }
                let guards = self.lsp_document_guards();
                let outcome = self.apply_document_edits(edits, None, Some(&guards), encoding, None);
                match outcome {
                    Ok(summary) => {
                        self.status(edit_summary("applied", summary, skipped));
                        self.lsp_reply(LspCommand::EditApplied {
                            server,
                            generation,
                            id,
                            applied: true,
                        });
                    }
                    Err(error) => {
                        self.report_document_edit_failure(error, "LSP", "Workspace edit failed");
                        self.lsp_reply(LspCommand::EditApplied {
                            server,
                            generation,
                            id,
                            applied: false,
                        });
                    }
                }
                self.report_new_registry_errors();
            }
            LspEvent::Response { token, response } => {
                let Some(tracked) = self.lsp_requests.remove(&token) else {
                    // A response to a request the editor stopped caring about,
                    // such as a completion the person typed past.
                    return;
                };
                if tracked.cancelled {
                    return;
                }
                // Typing asks for these by itself, so nobody is waiting.
                let unasked = matches!(
                    tracked.pending,
                    PendingRequest::Signature
                        | PendingRequest::Completion {
                            explicit_session: None,
                            ..
                        }
                );
                let action = tracked.action.filter(|_| !unasked);
                self.apply_late_answer(action, |app| {
                    app.apply_lsp_response(tracked, response);
                });
            }
        }
    }

    fn apply_lsp_response(&mut self, tracked: TrackedRequest, response: Response) {
        if let Response::Failed(reason) = response {
            if let PendingRequest::Completion {
                explicit_session: Some(session),
                ..
            } = tracked.pending
                && self.explicit_completion_session() == Some(session)
            {
                self.completion = None;
            }
            self.error_from("LSP", "Language server request failed", reason);
            return;
        }
        if tracked.pending.source_revision_must_match()
            && self
                .buffers
                .get(tracked.buffer)
                .is_none_or(|buffer| buffer.revision() != tracked.revision)
        {
            self.action_warning(
                "Language server result refused",
                "stale language-server response; the originating buffer changed",
            );
            return;
        }
        if tracked.pending.transient_group().is_some() && self.active().buffer != tracked.buffer {
            return;
        }
        if matches!(
            tracked.pending,
            PendingRequest::Edits { .. } | PendingRequest::CodeActions
        ) && !self.lsp_document_guards_are_current(&tracked.documents)
        {
            self.action_warning(
                "Language server result refused",
                "stale language-server response; another document changed, closed, or moved",
            );
            return;
        }
        let TrackedRequest {
            buffer,
            revision,
            documents,
            pending,
            cancelled: _,
            server,
            action: _,
        } = tracked;
        match (pending, response) {
            (PendingRequest::Goto { label }, Response::Locations(locations)) => {
                #[cfg(windows)]
                let locations = self.resolve_open_lsp_locations(locations);
                match locations.len() {
                    0 => self.status(format!("no {label} found")),
                    1 => {
                        if let Err(error) = self.jump_to(&locations[0]) {
                            self.action_failed(error.to_string());
                        }
                    }
                    _ => self.open_location_picker(label, locations),
                }
            }
            (PendingRequest::Goto { label }, Response::Empty) => {
                self.status(format!("no {label} found"));
            }
            (PendingRequest::Hover, Response::Hover(text)) => {
                self.hover = Some(HoverState {
                    lines: text.lines().map(str::to_owned).collect(),
                });
            }
            (PendingRequest::Hover, Response::Empty) => {
                self.hover = None;
                self.status("no documentation here");
            }
            (
                PendingRequest::Completion {
                    buffer,
                    anchor,
                    explicit_session,
                },
                Response::Completions(items),
            ) => {
                self.show_completion(buffer, anchor, explicit_session, items);
            }
            (
                PendingRequest::Completion {
                    explicit_session: Some(session),
                    ..
                },
                Response::Empty,
            ) => {
                if self.explicit_completion_session() == Some(session)
                    && let Some(state) = self.completion.as_mut()
                {
                    state.items.clear();
                    state.selected = 0;
                }
            }
            (
                PendingRequest::Completion {
                    explicit_session: None,
                    ..
                },
                Response::Empty,
            ) => {
                if !self.path_completion_active() && self.explicit_completion_session().is_none() {
                    self.completion = None;
                }
            }
            (PendingRequest::Signature, Response::Signatures(signatures)) => {
                self.signature = (!signatures.is_empty()).then_some(SignatureState { signatures });
            }
            (PendingRequest::Signature, Response::Empty) => self.signature = None,
            (PendingRequest::Symbols { title, path }, Response::Symbols(symbols)) => {
                self.open_symbol_picker(title, &path, symbols);
            }
            (PendingRequest::Symbols { title, .. }, Response::Empty) => {
                self.status(format!("{title}: none"));
            }
            (PendingRequest::CodeActions, Response::Actions(actions)) => {
                self.open_action_picker(actions, buffer, revision, documents);
            }
            (PendingRequest::CodeActions, Response::Empty) => {
                self.status("no code actions here");
            }
            (
                PendingRequest::Edits { label, path },
                Response::Edits {
                    edits,
                    skipped,
                    encoding,
                },
            ) => {
                let fallback = (!path.as_os_str().is_empty()).then_some(path);
                match self.apply_document_edits(edits, fallback, Some(&documents), encoding, None) {
                    Ok(summary) => self.status(edit_summary(label, summary, skipped)),
                    Err(error) => {
                        self.report_document_edit_failure(error, "Runyte", "Action failed")
                    }
                }
                self.report_new_registry_errors();
            }
            (
                PendingRequest::Edits { label, path },
                Response::ActionEdits {
                    edits,
                    skipped,
                    encoding,
                    command,
                },
            ) => {
                let Some((server, generation)) = server else {
                    self.error_from(
                        "LSP",
                        "Language server response failed",
                        "resolved code action lost its server provenance",
                    );
                    return;
                };
                if command.as_ref().is_some_and(|command| {
                    skipped > 0 || !self.action_command_supported(&server, generation, command)
                }) {
                    self.action_failed(
                        "resolved code action command is unsupported or depends on file operations",
                    );
                    return;
                }
                let fallback = (!path.as_os_str().is_empty()).then_some(path);
                match self.apply_document_edits(
                    edits,
                    fallback,
                    Some(&documents),
                    encoding,
                    command.as_ref().map(|_| (&server, generation)),
                ) {
                    Ok(summary) => {
                        self.status(edit_summary(label, summary, skipped));
                        if let Some(command) = command {
                            if summary.2 {
                                self.send_action_command(buffer, server, generation, command);
                            } else {
                                self.action_failed(
                                    "code action command not sent because its edits did not reach every language server",
                                );
                            }
                        }
                    }
                    Err(error) => {
                        self.report_document_edit_failure(error, "Runyte", "Action failed")
                    }
                }
                self.report_new_registry_errors();
            }
            (PendingRequest::Edits { label, .. }, Response::Empty) => {
                self.status(format!("nothing to change ({label})"));
            }
            (pending, response) => {
                // A server answered with a shape its own capabilities did not
                // promise. Reporting beats guessing.
                self.error_from(
                    "LSP",
                    "Language server response failed",
                    format!(
                        "unexpected {} response for {}",
                        response_name(&response),
                        pending.label()
                    ),
                );
            }
        }
    }

    fn show_completion(
        &mut self,
        buffer: usize,
        anchor: Offset,
        explicit_session: Option<u64>,
        items: Vec<Completion>,
    ) {
        if self.path_completion_active() {
            return;
        }
        match explicit_session {
            Some(session) if self.explicit_completion_session() != Some(session) => return,
            None if self.explicit_completion_session().is_some() => return,
            _ => {}
        }
        if !self.accepts_text_input() || self.active().buffer != buffer {
            self.completion = None;
            return;
        }
        if items.is_empty() {
            if let Some(state) = self.completion.as_mut()
                && explicit_session.is_some()
            {
                state.items.clear();
                state.selected = 0;
            } else {
                self.completion = None;
            }
            return;
        }
        // Whatever was typed while the request was in flight becomes the
        // initial filter, so a fast typist does not see a stale list.
        let head = self.active().head();
        let filter = if head > anchor {
            self.buffers[buffer].slice(anchor, head)
        } else {
            String::new()
        };
        self.completion = Some(CompletionState {
            items,
            selected: 0,
            buffer,
            anchor,
            filter,
            source: CompletionSource::Language,
            explicit_session,
        });
        if explicit_session.is_none()
            && self
                .completion
                .as_ref()
                .is_some_and(|state| state.visible_indices().is_empty())
        {
            self.completion = None;
        }
    }

    pub(super) fn path_completion_active(&self) -> bool {
        self.completion
            .as_ref()
            .is_some_and(|state| state.source == CompletionSource::Path)
    }

    /// Resolve server path spellings while accepting the response. Picker
    /// construction and preview rendering continue to read only live buffers.
    #[cfg(windows)]
    fn resolve_open_lsp_locations(
        &self,
        mut locations: Vec<crate::lsp::Location>,
    ) -> Vec<crate::lsp::Location> {
        let open: HashMap<_, _> = self
            .buffers
            .iter()
            .enumerate()
            .filter(|(index, _)| !self.closed_buffers.contains(index))
            .filter_map(|(_, buffer)| buffer.path.as_ref())
            .filter_map(|path| {
                workspace_edit_path_identity(path)
                    .ok()
                    .map(|identity| (identity, path))
            })
            .collect();
        for location in &mut locations {
            if let Ok(identity) = workspace_edit_path_identity(&location.path)
                && let Some(path) = open.get(&identity)
            {
                location.path = (*path).clone();
            }
        }
        locations
    }

    fn open_location_picker(&mut self, label: &'static str, locations: Vec<crate::lsp::Location>) {
        let mut items = Vec::with_capacity(locations.len());
        let mut actions = Vec::with_capacity(locations.len());
        for (index, location) in locations.into_iter().enumerate() {
            items.push(PickerItem::new(
                format!(
                    "{}:{}",
                    display_path(&location.path),
                    u64::from(location.range.start.line) + 1
                ),
                self.location_preview(&location),
                index,
            ));
            actions.push(ListAction::Jump(location));
        }
        self.list_actions = actions;
        let title = format!("{}{}", label[..1].to_uppercase(), &label[1..]);
        self.list = Some(ListPicker::new(title, items).with_primary_action("jump"));
    }

    /// The source line a location points at, when the file is already open.
    ///
    /// Deliberately does not read from disk: a picker row is not worth an
    /// unbounded number of blocking file reads on the render path.
    fn location_preview(&self, location: &crate::lsp::Location) -> String {
        self.buffers
            .iter()
            .enumerate()
            .find(|(index, buffer)| {
                !self.closed_buffers.contains(index)
                    && buffer.path.as_deref() == Some(location.path.as_path())
            })
            .map(|(_, buffer)| buffer)
            .map(|buffer| buffer.line_string(location.range.start.line as usize))
            .map(|line| line.trim().to_owned())
            .unwrap_or_default()
    }

    fn open_symbol_picker(
        &mut self,
        title: &'static str,
        fallback: &Path,
        symbols: Vec<crate::lsp::SymbolEntry>,
    ) {
        if symbols.is_empty() {
            self.status(format!("{title}: none"));
            return;
        }
        let mut items = Vec::with_capacity(symbols.len());
        let mut actions = Vec::with_capacity(symbols.len());
        for (index, symbol) in symbols.into_iter().enumerate() {
            let detail = if symbol.container.is_empty() {
                symbol.kind.to_owned()
            } else {
                format!("{} · {}", symbol.kind, symbol.container)
            };
            items.push(PickerItem::new(symbol.name, detail, index));
            let mut location = symbol.location;
            // Hierarchical document symbols carry no URI; they are always in
            // the document that was asked about.
            if location.path.as_os_str().is_empty() {
                location.path = fallback.to_path_buf();
            }
            actions.push(ListAction::Jump(location));
        }
        self.list_actions = actions;
        self.list = Some(ListPicker::new(title, items).with_primary_action("jump"));
    }

    pub(super) fn open_action_picker(
        &mut self,
        actions: Vec<ActionEntry>,
        buffer: usize,
        revision: u64,
        documents: HashMap<PathBuf, (usize, u64)>,
    ) {
        // A buffer that lost its language or path since asking has no server
        // left to run an action against.
        let Some(server) = self.lsp_server_of(buffer).filter(|_| !actions.is_empty()) else {
            self.status("no code actions here");
            return;
        };
        let items = actions
            .iter()
            .enumerate()
            .map(|(index, action)| PickerItem::new(action.title.clone(), "code action", index))
            .collect();
        self.list_actions = (0..actions.len()).map(ListAction::CodeAction).collect();
        self.lsp_actions = actions;
        let generation = self
            .lsp_servers
            .get(&server)
            .map_or(0, |state| state.generation);
        self.lsp_action_source = Some(super::ActionSource {
            buffer,
            revision,
            documents,
            server,
            generation,
        });
        self.list = Some(ListPicker::new("Code actions", items).with_primary_action("apply"));
    }

    /// Runs a chosen code action.
    ///
    /// An action may carry its edit inline, need a `codeAction/resolve` round
    /// trip first, or be a command the server runs itself and then asks the
    /// editor to apply. All three paths end at `apply_document_edits`.
    /// Whether choosing this action applies it at once, rather than asking its
    /// language server first.
    pub(super) fn code_action_is_immediate(&self, index: usize) -> bool {
        self.lsp_actions.get(index).is_some_and(|entry| {
            matches!(
                entry.action(),
                crate::lsp::CodeActionOrCommand::CodeAction(action)
                    if action.edit.is_some() && action.command.is_none()
            )
        })
    }

    pub(super) fn run_code_action(&mut self, index: usize) {
        let Some(source) = self.lsp_action_source.clone() else {
            self.action_warning(
                "Code action refused",
                "stale code action; the originating buffer changed",
            );
            return;
        };
        let source_buffer = source.buffer;
        let source_revision = source.revision;
        let documents = source.documents;
        let server = source.server;
        let generation = source.generation;
        if self
            .buffers
            .get(source_buffer)
            .is_none_or(|candidate| candidate.revision() != source_revision)
        {
            self.action_warning(
                "Code action refused",
                "stale code action; the originating buffer changed",
            );
            return;
        }
        if self.closed_buffers.contains(&source_buffer) {
            self.action_warning(
                "Code action refused",
                "stale code action; the originating buffer changed",
            );
            return;
        }
        let current_generation = self.lsp_servers.get(&server).map(|state| state.generation);
        if current_generation != Some(generation) {
            self.action_warning(
                "Code action refused",
                "stale code action; the language server restarted",
            );
            return;
        }
        if self
            .lsp_documents
            .get(&source_buffer)
            .is_none_or(|document| document.server != server)
        {
            self.action_warning(
                "Code action refused",
                "stale code action; the document changed language-server ownership",
            );
            return;
        }
        if !self.lsp_document_guards_are_current(&documents) {
            self.action_warning(
                "Code action refused",
                "stale code action; another language-server document changed",
            );
            return;
        }
        let Some(entry) = self.lsp_actions.get(index).cloned() else {
            return;
        };
        let encoding = self.encoding_for(&server);
        match entry.action().clone() {
            crate::lsp::CodeActionOrCommand::Command(command) => {
                self.send_action_command(source_buffer, server, generation, command);
            }
            crate::lsp::CodeActionOrCommand::CodeAction(action) if action.disabled.is_some() => {
                self.action_failed(format!(
                    "code action is disabled: {}",
                    action.disabled.unwrap().reason
                ));
            }
            crate::lsp::CodeActionOrCommand::CodeAction(action) => {
                let command = action.command.clone();
                if command.as_ref().is_some_and(|command| {
                    !self.action_command_supported(&server, generation, command)
                }) {
                    self.action_failed("code action contains an unadvertised command");
                    return;
                }
                match action.edit.clone() {
                    Some(edit) => {
                        match crate::lsp::flatten_edit(edit) {
                            Ok((_, skipped)) if command.is_some() && skipped > 0 => {
                                self.action_failed(
                                    "code action command depends on unsupported file operations",
                                );
                            }
                            Ok((edits, skipped)) => match self.apply_document_edits(
                                edits,
                                None,
                                Some(&documents),
                                encoding,
                                command.as_ref().map(|_| (&server, generation)),
                            ) {
                                Ok(summary) => {
                                    self.status(edit_summary("applied", summary, skipped));
                                    if let Some(command) = command {
                                        if summary.2 {
                                            self.send_action_command(
                                                source_buffer,
                                                server,
                                                generation,
                                                command,
                                            );
                                        } else {
                                            self.action_failed(
                                                "code action command not sent because its edits did not reach every language server",
                                            );
                                        }
                                    }
                                }
                                Err(error) => self.report_document_edit_failure(
                                    error,
                                    "Runyte",
                                    "Action failed",
                                ),
                            },
                            Err(error) => self.action_failed(error),
                        }
                        self.report_new_registry_errors();
                    }
                    None => match command {
                        Some(command) => {
                            self.send_action_command(source_buffer, server, generation, command)
                        }
                        None => self.lsp_request_from(
                            source_buffer,
                            source_revision,
                            RequestKind::ResolveCodeAction(Box::new(action)),
                            PendingRequest::Edits {
                                label: "applied",
                                path: PathBuf::new(),
                            },
                        ),
                    },
                }
            }
        }
    }

    /// Applies per-file edits, one transaction per file so each is a single
    /// undo step.
    ///
    /// Files that are not open are opened rather than written directly: an
    /// edit the person has not seen and has not saved is one they can still
    /// undo or discard.
    fn report_document_edit_failure(
        &mut self,
        error: DocumentEditFailure,
        source: &'static str,
        title: &'static str,
    ) {
        self.failure_from(error.class(), source, title, error.to_string());
    }

    fn apply_document_edits(
        &mut self,
        edits: Vec<DocumentEdit>,
        fallback: Option<PathBuf>,
        guards: Option<&HashMap<PathBuf, (usize, u64)>>,
        encoding: Encoding,
        command_server: Option<(&ServerId, u64)>,
    ) -> std::result::Result<(usize, usize, bool), DocumentEditFailure> {
        struct PlannedEdit {
            target: PlannedTarget,
            transaction: Transaction,
            edit_count: usize,
        }

        enum PlannedTarget {
            Existing { buffer_id: usize, staged: Buffer },
            New { staged: Buffer },
        }

        struct GroupedEdit {
            path: PathBuf,
            identity: PathBuf,
            version: Option<i32>,
            edits: Vec<crate::lsp::TextEdit>,
        }

        let mut grouped = Vec::<GroupedEdit>::new();
        let mut grouped_paths = HashMap::<PathBuf, usize>::new();
        for document in edits {
            let path = if document.path.as_os_str().is_empty() {
                match &fallback {
                    Some(path) => path.clone(),
                    None => {
                        return Err(DocumentEditFailure::MissingTarget);
                    }
                }
            } else {
                document.path
            };
            if document.edits.is_empty() {
                continue;
            }
            // A language server names the files it wants changed, and nothing
            // in the protocol keeps those names inside the project. The module
            // already refuses server-driven creates, renames, and deletes for
            // the same reason; this is the same boundary applied to the text
            // edits themselves, so a rename or code action cannot reach
            // `~/.bashrc` through a `file://` URI.
            let resolved = self.resolve_working_path(path.clone());
            if crate::path_safety::ensure_within_root(&self.project_root, &resolved).is_err() {
                return Err(DocumentEditFailure::OutsideWorkspace {
                    path,
                    root: self.project_root.clone(),
                });
            }
            let identity = workspace_edit_path_identity(&resolved).map_err(|error| {
                DocumentEditFailure::ResolvePath {
                    path: path.clone(),
                    error: error.to_string(),
                }
            })?;

            if let Some(group) = grouped_paths.get(&identity).copied() {
                let grouped = &mut grouped[group];
                if let (Some(left), Some(right)) = (grouped.version, document.version)
                    && left != right
                {
                    return Err(DocumentEditFailure::ConflictingVersions { path, left, right });
                }
                grouped.version = grouped.version.or(document.version);
                grouped.edits.extend(document.edits);
            } else {
                grouped_paths.insert(identity.clone(), grouped.len());
                grouped.push(GroupedEdit {
                    path: resolved,
                    identity,
                    version: document.version,
                    edits: document.edits,
                });
            }
        }

        let mut planned = Vec::with_capacity(grouped.len());
        for document in grouped {
            let path = document.path;
            let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
                (!self.closed_buffers.contains(&index)
                    && buffer.path.as_deref().is_some_and(|candidate| {
                        workspace_edit_path_identity(candidate)
                            .is_ok_and(|identity| identity == document.identity)
                    }))
                .then_some(index)
            });
            if let Some(guards) = guards.filter(|guards| !guards.is_empty()) {
                match (guards.get(&document.identity), existing) {
                    (Some((guarded_buffer, guarded_revision)), Some(buffer_id))
                        if *guarded_buffer == buffer_id
                            && self.buffers[buffer_id].revision() == *guarded_revision
                            && self.buffers[buffer_id].path.as_deref().is_some_and(|path| {
                                workspace_edit_path_identity(path)
                                    .is_ok_and(|current| current == document.identity)
                            }) => {}
                    (Some(_), _) => {
                        return Err(DocumentEditFailure::ChangedSinceRequest { path });
                    }
                    (None, Some(_)) => {
                        return Err(DocumentEditFailure::OpenedSinceRequest { path });
                    }
                    (None, None) => {}
                }
            }
            let buffer_id = if let Some(expected) = document.version {
                let Some(buffer_id) = existing.filter(|buffer_id| {
                    self.lsp_documents.get(buffer_id).is_some_and(|state| {
                        state.version == expected
                            && workspace_edit_path_identity(&state.path)
                                .is_ok_and(|identity| identity == document.identity)
                    })
                }) else {
                    return Err(DocumentEditFailure::VersionChanged { path, expected });
                };
                Some(buffer_id)
            } else {
                existing
            };
            let mut staged = match buffer_id {
                Some(buffer_id) => self.buffers[buffer_id].clone(),
                None => open_or_new(&path, self.listing_view()).map_err(|error| {
                    DocumentEditFailure::OpenFile {
                        error: error.to_string(),
                    }
                })?,
            };
            if staged.is_read_only() {
                return Err(DocumentEditFailure::ReadOnly { path });
            }
            let mut changes = document
                .edits
                .iter()
                .map(|edit| {
                    let (from, to) = checked_lsp_range(staged.text(), edit.range, encoding)
                        .ok_or_else(|| DocumentEditFailure::InvalidRange { path: path.clone() })?;
                    Ok(Change::new(from, to, edit.new_text.clone()))
                })
                .collect::<std::result::Result<Vec<_>, DocumentEditFailure>>()?;
            changes.sort_by_key(|change| (change.from, change.to));
            if changes.windows(2).any(|pair| {
                pair[1].from < pair[0].to
                    || (pair[0].from == pair[0].to
                        && pair[1].from == pair[1].to
                        && pair[0].from == pair[1].from)
            }) {
                return Err(DocumentEditFailure::OverlappingEdits { path });
            }
            let transaction = Transaction::new(changes);
            if !self.executing_program && buffer_id.is_some_and(|id| self.owns_program_buffer(id)) {
                staged.commit_undo_group();
            }
            if !staged.apply(&transaction) {
                continue;
            }
            let target = match buffer_id {
                Some(buffer_id) => PlannedTarget::Existing { buffer_id, staged },
                None => PlannedTarget::New { staged },
            };
            planned.push(PlannedEdit {
                target,
                transaction,
                edit_count: document.edits.len(),
            });
        }

        let changed_files = planned.len();
        let changed_edits = planned.iter().map(|edit| edit.edit_count).sum();
        let mut synchronized = true;
        for edit in planned {
            match edit.target {
                PlannedTarget::Existing { buffer_id, staged } => {
                    self.interrupt_program_edit(buffer_id);
                    let language_before = buffer_language(&self.buffers[buffer_id], &self.registry);
                    let watched = self.syntax[buffer_id].is_some()
                        || self.pending_syntax.contains_key(&buffer_id)
                        || self.lsp_documents.contains_key(&buffer_id);
                    let before = watched.then(|| self.buffers[buffer_id].text().clone());
                    self.buffers[buffer_id] = staged;
                    let delivered = self.reconcile_applied_transaction(
                        buffer_id,
                        language_before,
                        before.as_ref(),
                        &edit.transaction,
                    );
                    if let Some((server, generation)) = command_server {
                        synchronized &= delivered
                            && self.lsp_documents.get(&buffer_id).is_some_and(|document| {
                                document.server == *server && !document.desynced
                            })
                            && self.lsp_servers.get(server).is_some_and(|server| {
                                server.generation == generation
                                    && server.sync.change != ChangeSync::None
                            });
                    }
                }
                PlannedTarget::New { staged } => {
                    self.buffers.push(staged);
                    self.syntax.push(None);
                    let buffer_id = self.buffers.len() - 1;
                    self.reparse_whole(buffer_id);
                    let opened = self.lsp_touch(buffer_id);
                    if let Some((server, generation)) = command_server {
                        synchronized &= opened
                            && self.lsp_documents.get(&buffer_id).is_some_and(|document| {
                                document.server == *server && !document.desynced
                            })
                            && self.lsp_servers.get(server).is_some_and(|server| {
                                server.generation == generation && server.sync.open_close
                            });
                    }
                }
            }
        }
        Ok((changed_files, changed_edits, synchronized))
    }

    /// The buffer holding `path`, opening it if necessary without stealing the
    /// active pane.
    /// Opens a location and puts the primary selection on it.
    fn jump_to(&mut self, location: &crate::lsp::Location) -> Result<()> {
        self.open_file(location.path.clone())?;
        let buffer_id = self.active().buffer;
        let text = self.buffers[buffer_id].text();
        let from = from_lsp_position(text, location.range.start, location.encoding);
        let to = from_lsp_position(text, location.range.end, location.encoding);
        let pane = self.active_mut();
        let selection = if to > from {
            Selection::single(Range::new(from, to.saturating_sub(1)))
        } else {
            Selection::point(from)
        };
        pane.replace_selection(selection);
        pane.mark_selection_semantics(SelectionSemantics::Runyte);
        pane.preserve_scroll = false;
        Ok(())
    }

    fn jump_to_workspace_search_target(&mut self, found: &WorkspaceSearchTarget) -> Result<()> {
        self.open_file(found.path.clone())?;
        let buffer = self.active_buffer();
        let row = found.row.min(buffer.last_row());
        let start = buffer.line_to_offset(row) + found.column.min(buffer.line_len(row));
        let end = (start + found.length).min(buffer.line_to_offset(row) + buffer.line_len(row));
        let selection = if end > start {
            Selection::single(Range::new(start, end - 1))
        } else {
            Selection::point(start)
        };
        self.active_mut().replace_selection(selection);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.active_mut().preserve_scroll = false;
        Ok(())
    }

    pub(super) fn open_workspace_search_result(&mut self) -> Result<()> {
        let row = self.active_buffer().offset_to_row(self.active().head());
        let Some(target) = self
            .active_buffer()
            .workspace_search_target_at(row)
            .cloned()
        else {
            self.status("this workspace-search row is informational");
            return Ok(());
        };
        self.jump_to_workspace_search_target(&target)
    }

    /// Handles a key while the completion popup is open.
    ///
    /// Returns `false` when the key was not the popup's, in which case normal
    /// Insert-mode dispatch continues and the popup re-filters against what
    /// was typed.
    pub(super) fn handle_completion_key(&mut self, key: KeyStroke) -> bool {
        use crate::keymap::ui::{Action, Owner};
        let action = self.keymap.ui().lookup(Owner::Completion, key);
        let directory_buffer = self.active_buffer().is_directory();
        let Some(state) = self.completion.as_mut() else {
            return false;
        };
        let source = state.source;
        match action {
            Some(Action::CancelOrContinue) => {
                self.completion = None;
                // Word completion appears automatically during ordinary
                // prose, so dismissing it must not interpose an extra modal
                // step between Insert and Normal. Let the registry handle
                // the same Escape after closing the popup.
                if source == CompletionSource::Word {
                    return false;
                }
                // A slash in an explorer row is both path syntax and the
                // directory-kind marker, so ordinary editing can open path
                // completion there without an explicit request. Escape's
                // primary meaning in this modal buffer remains leaving
                // Insert mode; let the registry handle it after dismissing
                // the popup instead of requiring a second press.
                !directory_buffer
            }
            Some(Action::Cancel) => {
                self.completion = None;
                true
            }
            Some(Action::Next) => {
                state.step(true);
                true
            }
            Some(Action::Previous) => {
                state.step(false);
                true
            }
            Some(Action::Accept) => {
                self.accept_completion();
                true
            }
            // A completion popup can open on its own — Word for any
            // three-character prefix, Language after `.`/`:`, Path after
            // `/` — so treating Enter as acceptance would make finishing a
            // line, or opening one after a path, a lottery between the
            // ordinary newline and an unwanted candidate. Every source
            // accepts only with Tab; Enter always dismisses and falls
            // through to its usual newline, the same as if nothing had
            // opened.
            Some(Action::DismissAndContinue) => {
                self.completion = None;
                false
            }
            _ => false,
        }
    }

    /// Inserts the selected completion as a single transaction, so an added
    /// import and the word it justifies undo together.
    fn accept_completion(&mut self) {
        let Some(state) = self.completion.take() else {
            return;
        };
        let source = state.source;
        let Some(item) = state.selected_item().cloned() else {
            return;
        };
        let buffer_id = state.buffer;
        if self.active().buffer != buffer_id {
            return;
        }
        let encoding = self
            .lsp_server_of(buffer_id)
            .map_or(Encoding::default(), |server| self.encoding_for(&server));
        let head = self.active().head();
        let mut changes = Vec::with_capacity(item.additional.len() + 1);
        for edit in &item.additional {
            let Some((from, to)) =
                checked_lsp_range(self.buffers[buffer_id].text(), edit.range, encoding)
            else {
                self.error_from(
                    "LSP",
                    "Language server response failed",
                    "completion has an invalid language-server edit range",
                );
                return;
            };
            changes.push(Change::new(from, to, edit.new_text.clone()));
        }
        // A server-supplied range is authoritative: only the server knows how
        // much of what was typed it means to replace.
        let primary = match &item.edit {
            Some((range, text)) => {
                let Some((from, to)) =
                    checked_lsp_range(self.buffers[buffer_id].text(), *range, encoding)
                else {
                    self.error_from(
                        "LSP",
                        "Language server response failed",
                        "completion has an invalid language-server edit range",
                    );
                    return;
                };
                Change::new(from, to.max(head), text.clone())
            }
            None => Change::new(state.anchor.min(head), head, item.insert.clone()),
        };
        let primary_end = primary.to;
        changes.push(primary);
        changes.sort_by_key(|change| (change.from, change.to));
        if changes.windows(2).any(|pair| {
            pair[1].from < pair[0].to
                || (pair[0].from == pair[0].to
                    && pair[1].from == pair[1].to
                    && pair[0].from == pair[1].from)
        }) {
            self.error_from(
                "LSP",
                "Language server response failed",
                "completion has overlapping language-server edits",
            );
            return;
        }
        let transaction = Transaction::new(changes);
        // Carets follow the inserted text rather than sitting before it.
        let end = transaction.map_offset(primary_end, Assoc::After);
        if self.apply_to_buffer(buffer_id, &transaction) {
            let clamped = self.buffers[buffer_id].clamp_offset(end, true);
            self.active_mut()
                .replace_selection(Selection::point(clamped));
        }
        self.report_new_registry_errors();
        self.signature = None;
        if source == CompletionSource::Path && item.insert.ends_with(super::is_path_separator) {
            self.path_completion();
        }
    }

    /// Handles a key while a result picker is open.
    pub(super) fn handle_list_key(&mut self, key: KeyStroke) -> Result<()> {
        let resolved = self.list_input_action(key);
        if resolved == Some(ListInputAction::ReturnToManager) {
            self.return_to_plugin_manager();
            return Ok(());
        }
        // A removed Escape still consumes the generic empty-filter leader.
        let consumed = resolved == Some(ListInputAction::ConsumedLeader);
        let bound = resolved.and_then(ListInputAction::binding).cloned();
        let activating = if let Some(owner) = self.list_menu_ui_owner() {
            matches!(
                self.keymap.ui().lookup(owner, key),
                Some(crate::keymap::ui::Action::Accept | crate::keymap::ui::Action::Back)
            )
        } else {
            bound.as_ref().is_some_and(|binding| {
                binding
                    .program
                    .iter()
                    .any(|action| acts_on_list_selection(action.target()))
            })
        };
        if self.refuse_lost_destination(activating) {
            return Ok(());
        }
        if self.terminal_action_menu.is_some() {
            return self.handle_terminal_action_key(key);
        }
        #[cfg(any(unix, windows))]
        if self.session_action_menu.is_some() {
            return self.handle_session_action_key(key);
        }
        #[cfg(windows)]
        if self.refuse_lost_session(activating, false) {
            return Ok(());
        }
        if self.buffer_action_menu.is_some() {
            return self.handle_buffer_action_key(key);
        }
        if let Some(binding) = bound {
            let closing = self.list_close.is_some();
            self.run_list_program(&binding)?;
            if !closing && let Some(close) = self.list_close.as_mut() {
                close.opened_by = Some(key);
            }
            return Ok(());
        }
        if consumed {
            return Ok(());
        }
        let report = self
            .list
            .as_ref()
            .is_some_and(|list| list.purpose == ListPurpose::Report);
        if report {
            return Ok(());
        }
        let mut preview_changed = false;
        match key.code {
            KeyCode::Char(character)
                if !key
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) =>
            {
                #[cfg(any(unix, windows))]
                if ('1'..='9').contains(&character) && self.session_number_shortcut_is_armed() {
                    self.attach_numbered_session(character);
                    return Ok(());
                }
                // Session-number admission above must run before filtering.
                #[cfg_attr(not(any(unix, windows)), allow(clippy::collapsible_match))]
                if self
                    .list
                    .as_ref()
                    .is_some_and(ListPicker::accepts_filter_input)
                {
                    self.list.as_mut().unwrap().push_filter(character);
                    preview_changed = true;
                }
            }
            _ => {}
        }
        if preview_changed {
            self.list_selection_changed();
        }
        Ok(())
    }

    /// Refuses to act on a destination the selection fell back to when the one
    /// chosen before closed. Anything else is a fresh choice.
    fn refuse_lost_destination(&mut self, acting: bool) -> bool {
        if !self.navigator_open() || !self.navigator_selection_lost {
            return false;
        }
        if acting {
            self.action_failed("selected destination closed; select a destination again");
        } else {
            self.navigator_selection_lost = false;
        }
        acting
    }

    /// Like [`Self::refuse_lost_destination`], but only moving the selection
    /// chooses again.
    #[cfg(windows)]
    fn refuse_lost_session(&mut self, acting: bool, moving: bool) -> bool {
        if !self.session_manager_selection_lost || !self.session_manager_open() {
            return false;
        }
        if acting {
            self.action_failed("selected session changed; select a session again");
        } else if moving {
            self.session_manager_selection_lost = false;
        }
        acting
    }

    /// The same refusals for one step of a list binding.
    pub(super) fn refuse_lost_list_selection(&mut self, target: BindingTarget) -> bool {
        let acting = acts_on_list_selection(target);
        #[cfg(windows)]
        if self.refuse_lost_session(acting, is_list_movement(target)) {
            return true;
        }
        self.refuse_lost_destination(acting)
    }

    pub(super) fn list_menu_ui_owner(&self) -> Option<crate::keymap::ui::Owner> {
        use crate::keymap::ui::Owner;
        if self.terminal_action_menu.is_some() {
            Some(Owner::TerminalActions)
        } else if self.session_action_menu.is_some() {
            Some(Owner::SessionActions)
        } else if self.buffer_action_menu.is_some() {
            Some(Owner::BufferActions)
        } else {
            None
        }
    }

    /// Actions formerly owned by raw list keys run without editor-command
    /// cleanup or terminal interception. Reports deliberately ignore them.
    pub(super) fn run_list_owned_action(&mut self, command: EditorCommand) -> Result<()> {
        if self
            .list
            .as_ref()
            .is_none_or(|list| list.purpose == ListPurpose::Report)
        {
            return Ok(());
        }
        let mut preview_changed = false;
        match command {
            EditorCommand::ListCloseTarget => self.request_list_close(),
            EditorCommand::ListOpenActions => {
                if let Some(action @ (ListAction::Macro(_) | ListAction::ConfiguredMacro(_))) =
                    self.selected_list_action()
                {
                    self.open_macro_actions(action);
                    return Ok(());
                }
                if let Some(ListAction::PluginEntry(index)) = self.selected_list_action() {
                    self.open_plugin_manager_actions(index);
                    return Ok(());
                }
                if let Some(ListAction::Destination(destination)) = self.selected_list_action() {
                    self.open_navigator_actions(destination);
                    return Ok(());
                }
                #[cfg(any(unix, windows))]
                if matches!(self.selected_list_action(), Some(ListAction::Workspace(_))) {
                    self.open_session_actions();
                    return Ok(());
                }
                // An empty terminal list still offers to start a terminal.
                if self.destination_scope() == Some(super::DestinationScope::Terminals) {
                    self.open_terminal_actions();
                    return Ok(());
                }
                if self.list.as_ref().is_some_and(ListPicker::has_tags) {
                    self.list.as_mut().unwrap().cycle_tag();
                    preview_changed = true;
                } else {
                    self.list.as_mut().unwrap().down();
                    preview_changed = true;
                }
            }
            EditorCommand::ListBackspace => {
                self.list.as_mut().unwrap().pop_filter();
                preview_changed = true;
            }
            EditorCommand::ListAccept => {
                self.activate_list_selection()?;
            }
            _ => {}
        }
        if preview_changed {
            self.list_selection_changed();
        }
        Ok(())
    }

    pub(super) fn list_leader_active(&self, key: KeyStroke) -> bool {
        key.canonical_for_binding() == self.keymap.leader() && self.space_dismisses_input_overlay()
    }

    /// The registry scope the open list reads its keys from.
    pub(super) fn list_binding_scope(&self) -> BindingScope {
        #[cfg(any(unix, windows))]
        if self.session_manager_open() {
            return BindingScope::SessionManager;
        }
        BindingScope::Global
    }

    /// What `key` does in the open list, from the same registry that draws
    /// the list's key legend.
    pub(super) fn list_binding_for(&self, key: KeyStroke) -> Option<&Binding> {
        self.list_input_action(key)
            .and_then(ListInputAction::binding)
    }

    pub(super) fn list_input_action(&self, key: KeyStroke) -> Option<ListInputAction<'_>> {
        use crate::keymap::ui::{Action, Owner};
        let manager = self.plugin_manager_actions_open();
        let leader_active = self.space_dismisses_input_overlay();
        if manager
            && self
                .keymap
                .ui()
                .lookup_with_leader(Owner::PluginManagerActions, key, leader_active)
                == Some(Action::Cancel)
        {
            return Some(ListInputAction::ReturnToManager);
        }
        // A transparent return owner controls its own conditional leader. If
        // removed, fall through using the original key, never resurrect Escape.
        let alias = !manager && self.list_leader_active(key);
        let registry_key = if alias {
            KeyStroke::plain(KeyCode::Escape)
        } else {
            key
        };
        self.keymap
            .list_binding(self.list_binding_scope(), registry_key)
            .map(|binding| ListInputAction::Binding {
                binding,
                registry_key,
            })
            .or_else(|| alias.then_some(ListInputAction::ConsumedLeader))
    }

    pub(crate) fn plugin_manager_return_keys(&self) -> Option<String> {
        self.plugin_manager_actions_open()
            .then(|| {
                self.keymap.ui().label_with_leader(
                    crate::keymap::ui::Owner::PluginManagerActions,
                    crate::keymap::ui::Action::Cancel,
                    self.space_dismisses_input_overlay(),
                )
            })
            .filter(|keys| keys != "unbound")
    }

    pub(super) fn run_list_binding(&mut self, target: BindingTarget, count: usize) -> Result<()> {
        // Refused before anything moves, so a chord that cannot act here
        // leaves the list where it was rather than closing it on the way to
        // an error.
        if let Some(reason) = target
            .id()
            .platform_unavailable()
            .map(str::to_owned)
            .or_else(|| {
                let capability = target.id().capability()?;
                self.command_capabilities()
                    .capability_availability(capability)
                    .reason()
                    .map(str::to_owned)
            })
        {
            self.action_failed(reason);
            return Ok(());
        }
        match target {
            BindingTarget::Editor(
                command @ (EditorCommand::ListAccept
                | EditorCommand::ListOpenActions
                | EditorCommand::ListCloseTarget
                | EditorCommand::ListBackspace),
            ) => self.run_list_owned_action(command),
            BindingTarget::Editor(command) => self.execute_counted_editor_command(command, count),
            #[cfg(any(unix, windows))]
            BindingTarget::Colon(ColonCommand::GitWorktrees) => {
                // The worktree view is a buffer, not a layer over the
                // manager, so the manager steps aside for it.
                self.list = None;
                self.open_git_worktrees();
                Ok(())
            }
            BindingTarget::Colon(_) | BindingTarget::Plugin(_) => Ok(()),
        }
    }

    /// Runs one of the generic list commands against the open list. Without
    /// one, the command has nothing to act on and does nothing.
    pub(super) fn run_list_command(&mut self, command: EditorCommand, count: usize) {
        let Some(picker) = self.list.as_mut() else {
            return;
        };
        let page = count.saturating_mul(10);
        if picker.purpose == ListPurpose::Report {
            match command {
                EditorCommand::ListClose => self.list = None,
                EditorCommand::ListNext => picker.report_page_down(count),
                EditorCommand::ListPrevious => picker.report_page_up(count),
                EditorCommand::ListPageDown => picker.report_page_down(page),
                EditorCommand::ListPageUp => picker.report_page_up(page),
                EditorCommand::ListFirst => picker.report_first(),
                EditorCommand::ListLast => picker.report_last(),
                _ => {}
            }
            return;
        }
        match command {
            EditorCommand::ListClose => {
                if self.settings_view.is_some() {
                    self.cancel_settings_picker();
                } else {
                    self.list = None;
                }
                return;
            }
            EditorCommand::ListTogglePreview => {
                if picker.has_preview() {
                    picker.show_preview = !picker.show_preview;
                }
                return;
            }
            EditorCommand::ListNext => picker.down_by(count),
            EditorCommand::ListPrevious => picker.up_by(count),
            EditorCommand::ListPageDown => picker.page_down(page),
            EditorCommand::ListPageUp => picker.page_up(page),
            EditorCommand::ListFirst => picker.first(),
            EditorCommand::ListLast => picker.last(),
            EditorCommand::ListClearFilter => picker.clear_filter(),
            _ => return,
        }
        self.list_selection_changed();
    }

    /// Keeps what depends on the selected row in step with it.
    fn list_selection_changed(&mut self) {
        self.preview_selected_setting_value();
        #[cfg(any(unix, windows))]
        self.request_selected_workspace_preview();
    }

    #[cfg(any(unix, windows))]
    pub(super) fn session_manager_open(&self) -> bool {
        self.list
            .as_ref()
            .is_some_and(|list| list.title.starts_with("Sessions"))
    }

    /// Whether a digit in the session manager is a shortcut rather than text.
    ///
    /// Only while nothing has been typed. Runyte names workspaces `runyte`,
    /// `runyte-2`, `runyte-3` and their paths are full of digits, so a digit
    /// has to stay ordinary filter input the moment somebody is filtering;
    /// what it cannot be is the *first* thing typed, because that is the
    /// keystroke `Space Space 1` is made of. Clearing the filter arms it again,
    /// so
    /// the rule is the state of the filter rather than a mode to keep track of.
    #[cfg(any(unix, windows))]
    pub(super) fn session_number_shortcut_is_armed(&self) -> bool {
        self.list
            .as_ref()
            .is_some_and(|list| list.title.starts_with("Sessions") && list.filter.is_empty())
    }

    #[cfg(any(unix, windows))]
    pub(super) fn open_session_actions(&mut self) {
        let Some(ListAction::Workspace(row)) = self.selected_list_action() else {
            return;
        };
        let Some(selection) = self.workspace_rows.get(row).map(|entry| entry.selection()) else {
            return;
        };
        if self.workspace_row_index(&selection) != Ok(Some(row)) {
            self.action_failed("selected session changed; choose it again");
            return;
        }
        let Some(entry) = self.workspace_rows.get(row) else {
            return;
        };
        // Only what the row's own state can answer: stopping and the digit
        // belong to a running session, forgetting the history record to a
        // stopped one. A stopped session holds no digit to change, so offering
        // to set one would be an answer nothing in the manager could show.
        let mut actions = if cfg!(windows) {
            if entry.running && entry.incompatible_protocol.is_some() {
                vec![SessionAction::ForceClose]
            } else if entry.running {
                let mut actions = Vec::new();
                if self.persistent_session {
                    actions.push(SessionAction::Open);
                }
                actions.extend([
                    SessionAction::Rename,
                    SessionAction::Number,
                    SessionAction::Close,
                    SessionAction::ForceClose,
                ]);
                actions
            } else {
                let mut actions = Vec::new();
                if self.persistent_session {
                    actions.push(SessionAction::Open);
                }
                actions.extend([SessionAction::Rename, SessionAction::Forget]);
                actions
            }
        } else if entry.running {
            vec![
                SessionAction::Open,
                SessionAction::Rename,
                SessionAction::Number,
                SessionAction::Close,
                SessionAction::ForceClose,
            ]
        } else {
            vec![
                SessionAction::Open,
                SessionAction::Rename,
                SessionAction::Forget,
            ]
        };
        // What the manager's chords do, whichever row is selected; only
        // browsing destinations needs a running session under the cursor.
        actions.push(SessionAction::OpenDirectory);
        if entry.running {
            actions.push(SessionAction::Destinations);
        }
        actions.push(SessionAction::Worktrees);
        self.session_action_menu = Some(SessionActionMenu {
            selection,
            actions,
            selected: 0,
            force_armed: false,
        });
    }

    #[cfg(any(unix, windows))]
    fn handle_session_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match self.keymap.ui().lookup(Owner::SessionActions, key) {
            Some(Action::Cancel | Action::Back) => {
                self.session_action_menu = None;
            }
            Some(Action::Next) => {
                let menu = self.session_action_menu.as_mut().unwrap();
                if !menu.actions.is_empty() {
                    menu.selected = (menu.selected + 1) % menu.actions.len();
                    menu.force_armed = false;
                }
            }
            Some(Action::Previous) => {
                let menu = self.session_action_menu.as_mut().unwrap();
                if !menu.actions.is_empty() {
                    menu.selected = (menu.selected + menu.actions.len() - 1) % menu.actions.len();
                    menu.force_armed = false;
                }
            }
            Some(Action::Accept) => {
                if let Some(target) = self
                    .session_action_menu
                    .as_ref()
                    .and_then(SessionActionMenu::selected_action)
                    .and_then(SessionAction::manager_target)
                {
                    self.session_action_menu = None;
                    return self.run_list_binding(target, 1);
                }
                let chosen = self.session_action_menu.as_ref().and_then(|menu| {
                    let action = menu.selected_action()?;
                    let index = self.workspace_row_index(&menu.selection).ok().flatten()?;
                    let row = self.workspace_rows.get(index)?;
                    Some((
                        menu.selection.clone(),
                        row.name.clone(),
                        row.running,
                        action,
                    ))
                });
                let Some((selection, name, running, action)) = chosen else {
                    self.session_action_menu = None;
                    self.action_failed("selected session changed; choose it again");
                    return Ok(());
                };
                if action == SessionAction::ForceClose
                    && running
                    && self
                        .session_action_menu
                        .as_ref()
                        .is_some_and(|menu| !menu.force_armed)
                {
                    self.session_action_menu.as_mut().unwrap().force_armed = true;
                    self.status(format!("force close discards protected buffers, waiters, and live terminals; press {} again to confirm", self.keymap.ui().label(Owner::SessionActions, Action::Accept)));
                    return Ok(());
                }
                match (running, action) {
                    (_, SessionAction::Open) => {
                        #[cfg(windows)]
                        {
                            self.visit_selected_native_session(selection);
                        }
                        #[cfg(unix)]
                        {
                            if !self.restore_workspace_selection(&selection) {
                                self.session_action_menu = None;
                                self.action_failed("selected session changed; choose it again");
                                return Ok(());
                            }
                            self.session_action_menu = None;
                            self.activate_list_selection()?;
                        }
                    }
                    (_, SessionAction::Rename) => {
                        self.list = None;
                        self.session_action_menu = None;
                        self.session_rename_target = Some(selection);
                        #[cfg(windows)]
                        {
                            self.session_manager_return_target = self.session_rename_target.clone();
                        }
                        self.open_prompt(PromptKind::SessionRename);
                        self.command = name.unwrap_or_default();
                        self.command_cursor = self.command.chars().count();
                    }
                    (true, SessionAction::Number) => {
                        self.list = None;
                        self.session_action_menu = None;
                        self.session_number_target = Some(selection.clone());
                        self.session_manager_return_target = Some(selection);
                        self.open_prompt(PromptKind::SessionNumber);
                    }
                    (false, SessionAction::Number) => {
                        self.status("this session is already stopped")
                    }
                    (true, SessionAction::Close) => self.request_session_close(selection),
                    (false, SessionAction::Close) => self.status("this session is already stopped"),
                    (true, SessionAction::ForceClose) => {
                        self.stop_selected_session(selection, true)
                    }
                    (false, SessionAction::ForceClose) => {
                        self.status("this session is already stopped")
                    }
                    (false, SessionAction::Forget) => {
                        #[cfg(unix)]
                        let _ = self.forget_workspace(selection.project_root().to_path_buf());
                        #[cfg(windows)]
                        self.forget_selected_session(selection);
                    }
                    (true, SessionAction::Forget) => {
                        self.status("stop this session before forgetting it")
                    }
                    // Answered above, before the row is consulted.
                    (
                        _,
                        SessionAction::OpenDirectory
                        | SessionAction::Destinations
                        | SessionAction::Worktrees,
                    ) => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn open_terminal_actions(&mut self) {
        let id = match self.selected_list_action() {
            Some(ListAction::Destination(super::OpenDestination::Terminal(id))) => id,
            _ => {
                self.terminal_action_menu = Some(TerminalActionMenu {
                    id: super::TerminalId::from_raw(0),
                    actions: vec![TerminalAction::Create, TerminalAction::CloseExited],
                    selected: 0,
                    close_armed: false,
                });
                return;
            }
        };
        self.open_terminal_actions_for(id);
    }

    pub(super) fn open_terminal_actions_for(&mut self, id: super::TerminalId) {
        if self.terminals.get(id).is_none() {
            self.action_failed("that terminal is gone");
            return;
        }
        self.terminal_action_menu = Some(TerminalActionMenu {
            id,
            actions: vec![
                TerminalAction::Show,
                TerminalAction::Rename,
                TerminalAction::Close,
                TerminalAction::ForceKill,
                TerminalAction::Create,
                TerminalAction::CloseExited,
                TerminalAction::OpenSessionDirectory,
                TerminalAction::Float,
            ],
            selected: 0,
            close_armed: false,
        });
    }

    fn handle_terminal_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match self.keymap.ui().lookup(Owner::TerminalActions, key) {
            Some(Action::Cancel | Action::Back) => {
                self.terminal_action_menu = None;
            }
            Some(Action::Next) => {
                let menu = self.terminal_action_menu.as_mut().unwrap();
                menu.selected = (menu.selected + 1) % menu.actions.len();
                menu.close_armed = false;
            }
            Some(Action::Previous) => {
                let menu = self.terminal_action_menu.as_mut().unwrap();
                menu.selected = (menu.selected + menu.actions.len() - 1) % menu.actions.len();
                menu.close_armed = false;
            }
            Some(Action::Accept) => {
                let (id, action, armed) = {
                    let menu = self.terminal_action_menu.as_ref().unwrap();
                    (menu.id, menu.selected_action(), menu.close_armed)
                };
                let Some(action) = action else {
                    return Ok(());
                };
                if action == TerminalAction::ForceKill {
                    if !self.terminals.get(id).is_some_and(TerminalSession::live) {
                        self.terminal_action_menu.as_mut().unwrap().close_armed = false;
                        self.status(
                            "that terminal is no longer running; use Close to remove its output",
                        );
                        return Ok(());
                    }
                    if !armed {
                        self.terminal_action_menu.as_mut().unwrap().close_armed = true;
                        self.status(format!("force kill ends this terminal and discards its output; press {} again to confirm", self.keymap.ui().label(Owner::TerminalActions, Action::Accept)));
                        return Ok(());
                    }
                }
                if action == TerminalAction::Close {
                    self.request_terminal_close(id);
                    return Ok(());
                }
                if action == TerminalAction::CloseExited
                    && !self.terminals.iter().any(|terminal| !terminal.live())
                {
                    self.status("no exited terminals to close");
                    return Ok(());
                }
                self.terminal_action_menu = None;
                match action {
                    TerminalAction::CloseExited => self.close_exited_terminals(),
                    TerminalAction::OpenSessionDirectory => {
                        self.attach_terminal_reported_directory(id)
                    }
                    TerminalAction::Float => {
                        self.list = None;
                        self.restore_floating_terminal(id);
                    }
                    TerminalAction::Show => {
                        self.list = None;
                        self.show_terminal(id);
                    }
                    TerminalAction::Rename => {
                        self.open_listed_terminal_rename_prompt(id);
                    }
                    TerminalAction::Close | TerminalAction::ForceKill => {
                        self.close_terminal_id(id);
                        self.refresh_navigator();
                        // Closing the last terminal leaves the terminal list
                        // nothing to show, unlike clearing out exited ones,
                        // which keeps it open to start another.
                        if self.destination_scope() == Some(super::DestinationScope::Terminals)
                            && self.terminals.is_empty()
                        {
                            self.list = None;
                        }
                    }
                    TerminalAction::Create => {
                        self.list = None;
                        self.open_terminal(None);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_buffer_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match self.keymap.ui().lookup(Owner::BufferActions, key) {
            Some(Action::Cancel | Action::Back) => {
                self.buffer_action_menu = None;
            }
            Some(Action::Next) => {
                let menu = self.buffer_action_menu.as_mut().unwrap();
                if !menu.actions.is_empty() {
                    menu.selected = (menu.selected + 1) % menu.actions.len();
                }
            }
            Some(Action::Previous) => {
                let menu = self.buffer_action_menu.as_mut().unwrap();
                if !menu.actions.is_empty() {
                    menu.selected = (menu.selected + menu.actions.len() - 1) % menu.actions.len();
                }
            }
            Some(Action::Accept) => {
                let chosen = self
                    .buffer_action_menu
                    .as_ref()
                    .and_then(|menu| menu.selected_action().map(|action| (menu.buffer, action)));
                if let Some((buffer, action)) = chosen {
                    self.run_buffer_action(buffer, action)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn selected_list_action(&self) -> Option<ListAction> {
        self.list
            .as_ref()
            .and_then(ListPicker::selected_item)
            .and_then(|item| self.list_actions.get(item.index))
            .cloned()
    }

    pub(super) fn open_context_actions(&mut self) -> bool {
        if self.open_plugin_actions() {
            return true;
        }
        let actions = self
            .keymap
            .context_actions(self.key_binding_scope())
            .filter(|action| self.setting_context_action_available(action.target))
            .copied()
            .collect::<Vec<_>>();
        if actions.is_empty() {
            return false;
        }
        self.context_action_menu = Some(ContextActionMenu {
            actions,
            selected: 0,
        });
        self.reset_program_input();
        true
    }

    pub(super) fn handle_context_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match self.keymap.ui().lookup(Owner::ContextActions, key) {
            Some(Action::Cancel) => {
                self.context_action_menu = None;
            }
            Some(Action::Next) => {
                let menu = self.context_action_menu.as_mut().unwrap();
                menu.selected = (menu.selected + 1) % menu.actions.len();
            }
            Some(Action::Previous) => {
                let menu = self.context_action_menu.as_mut().unwrap();
                menu.selected = (menu.selected + menu.actions.len() - 1) % menu.actions.len();
            }
            Some(Action::Accept) => {
                if let Some(action) = self
                    .context_action_menu
                    .as_ref()
                    .and_then(ContextActionMenu::selected_action)
                {
                    self.run_context_action(action)?;
                }
            }
            _ => {
                let pressed = key.canonical_for_binding();
                if let Some(action) = self.context_action_menu.as_ref().and_then(|menu| {
                    menu.actions
                        .iter()
                        .find(|action| action.mnemonic == pressed)
                        .copied()
                }) {
                    self.run_context_action(action)?;
                }
            }
        }
        Ok(())
    }

    fn run_context_action(&mut self, action: ContextAction) -> Result<()> {
        self.context_action_menu = None;
        let key = format!("Tab {}", action.mnemonic.label());
        let outcome = self.execute(action.target.invocation()?)?;
        self.report_completed_action(&key, action.description, outcome);
        Ok(())
    }

    pub(crate) fn path_popup_open(&self) -> bool {
        self.path_popup.is_some()
    }

    pub(crate) fn path_action_menu_open(&self) -> bool {
        self.path_action_menu.is_some()
    }

    /// `:path` — opens a read-only popup showing the active buffer's
    /// absolute path. File and directory buffers both keep it in `path`,
    /// the latter kept in step as the explorer navigates.
    pub(super) fn open_path_popup(&mut self) {
        match self.active_buffer().path.as_deref() {
            Some(path) => {
                self.path_popup = Some(PathPopup {
                    path: path.display().to_string(),
                });
            }
            None => self.action_failed("buffer has no path"),
        }
    }

    pub(super) fn handle_path_popup_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match self.keymap.ui().lookup(Owner::Path, key) {
            Some(Action::OpenActions) => {
                self.path_action_menu = Some(PathActionMenu {
                    actions: vec![PathClipboardTarget::System, PathClipboardTarget::Register],
                    selected: 0,
                });
            }
            Some(Action::Cancel) => {
                self.path_popup = None;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn handle_path_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match self.keymap.ui().lookup(Owner::PathActions, key) {
            Some(Action::Cancel) => {
                self.path_action_menu = None;
            }
            Some(Action::Next) => {
                let menu = self.path_action_menu.as_mut().unwrap();
                menu.selected = (menu.selected + 1) % menu.actions.len();
            }
            Some(Action::Previous) => {
                let menu = self.path_action_menu.as_mut().unwrap();
                menu.selected = (menu.selected + menu.actions.len() - 1) % menu.actions.len();
            }
            Some(Action::Accept) => {
                if let Some(action) = self
                    .path_action_menu
                    .as_ref()
                    .and_then(PathActionMenu::selected_action)
                {
                    self.run_path_action(action);
                }
            }
            _ => {
                if let KeyCode::Char(character) = key.code
                    && let Some(action) = self.path_action_menu.as_ref().and_then(|menu| {
                        menu.actions
                            .iter()
                            .find(|action| action.mnemonic() == character)
                            .copied()
                    })
                {
                    self.run_path_action(action);
                }
            }
        }
        Ok(())
    }

    fn run_path_action(&mut self, target: PathClipboardTarget) {
        let Some(popup) = self.path_popup.take() else {
            self.path_action_menu = None;
            return;
        };
        self.path_action_menu = None;
        match target {
            PathClipboardTarget::System => match self.ports.clipboard().write(&popup.path) {
                Ok(()) => self.status("copied path to system clipboard"),
                Err(error) => {
                    self.error_from("Clipboard", "Clipboard operation failed", error.to_string())
                }
            },
            PathClipboardTarget::Register => {
                let selected = self.selected_register;
                self.write_selected_register(Register {
                    text: popup.path,
                    linewise: false,
                    directory: None,
                    block: None,
                    literal_returns: false,
                });
                if selected == '"' {
                    self.status("copied path to register");
                } else {
                    self.status(format!("copied path to register {selected}"));
                }
            }
        }
    }

    pub(super) fn available_buffer_actions(&self, buffer: usize) -> Vec<BufferAction> {
        let Some(buffer_state) = self.buffers.get(buffer) else {
            return Vec::new();
        };
        if self.closed_buffers.contains(&buffer) || buffer_state.is_directory() {
            return Vec::new();
        }
        if !buffer_state.dirty {
            return vec![BufferAction::Close];
        }
        match buffer_state.kind {
            BufferKind::File => vec![BufferAction::Save, BufferAction::Discard],
            BufferKind::Provider(_) | BufferKind::Scratch | BufferKind::CommitMessage => {
                vec![BufferAction::Discard]
            }
            BufferKind::Virtual { .. }
            | BufferKind::Settings { .. }
            | BufferKind::Notifications { .. }
            | BufferKind::GitStatus
            | BufferKind::GitBranches
            | BufferKind::GitConflicts
            | BufferKind::GitWorktrees
            | BufferKind::GitNetwork
            | BufferKind::GitLog
            | BufferKind::GitBlame
            | BufferKind::GitStash
            | BufferKind::GitCommit { .. }
            | BufferKind::WorkspaceSearch { .. }
            | BufferKind::Help
            | BufferKind::Directory => Vec::new(),
        }
    }

    pub(super) fn hidden_buffers_can_close(&self) -> bool {
        (0..self.buffers.len()).any(|id| self.can_close_hidden_buffer(id))
    }

    fn can_close_hidden_buffer(&self, buffer: usize) -> bool {
        !self.closed_buffers.contains(&buffer)
            && !self.buffers[buffer].dirty
            && !self.document_mutation_pending(buffer)
            && !self
                .panes
                .values()
                .any(|pane| pane.destination() == super::OpenDestination::Buffer(buffer))
            && !self.shown_as_markdown_page(buffer)
    }

    /// The live rendered pages of a document, which close with it.
    fn markdown_pages_of(&self, source: usize) -> Vec<usize> {
        self.buffers
            .iter()
            .enumerate()
            .filter(|(page, buffer)| {
                !self.closed_buffers.contains(page)
                    && buffer.markdown_render_source() == Some(source)
            })
            .map(|(page, _)| page)
            .collect()
    }

    /// Whether a pane is reading this document through its rendered page.
    /// Closing the document would close that page, so it is not hidden.
    fn shown_as_markdown_page(&self, source: usize) -> bool {
        let pages = self.markdown_pages_of(source);
        self.panes.values().any(|pane| {
            pages
                .iter()
                .any(|page| pane.destination() == super::OpenDestination::Buffer(*page))
        })
    }

    /// Whether a buffer is the rendered page of a document that is still
    /// open. Such a page lives exactly as long as its document, so the
    /// retention limit for detached special buffers neither counts nor
    /// evicts it: evicting it would forget how a pane last showed the
    /// document while the document is still there to be shown.
    fn is_page_of_open_document(&self, buffer: usize) -> bool {
        self.buffers[buffer]
            .markdown_render_source()
            .is_some_and(|source| !self.closed_buffers.contains(&source))
    }

    fn run_buffer_action(&mut self, buffer: usize, action: BufferAction) -> Result<()> {
        match action {
            BufferAction::Float => {
                self.list = None;
                self.buffer_action_menu = None;
                self.visit_destination(super::OpenDestination::Buffer(buffer), false);
                self.float_active_pane();
            }
            BufferAction::BringHere => {
                self.list = None;
                self.buffer_action_menu = None;
                self.visit_destination(super::OpenDestination::Buffer(buffer), true);
            }
            BufferAction::Save => {
                self.buffer_action_menu = None;
                self.save_buffer(buffer, None, false)?;
                self.refresh_buffer_picker();
            }
            BufferAction::Discard => {
                self.buffer_action_menu = None;
                self.buffer_discard_confirmation = Some(buffer);
                self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
                self.status_confirmation();
            }
            BufferAction::Close => self.request_buffer_close(buffer),
            BufferAction::CloseHidden => {
                self.buffer_action_menu = None;
                // Counted by what closed rather than what was asked to, since
                // a document closes its pages with it.
                let open = self.closed_buffers.len();
                for id in 0..self.buffers.len() {
                    if self.can_close_hidden_buffer(id) {
                        self.retire_buffer(id, false);
                    }
                }
                let count = self.closed_buffers.len() - open;
                self.status(format!(
                    "closed {count} hidden buffers; unsaved buffers kept"
                ));
                self.refresh_navigator();
            }
        }
        Ok(())
    }

    fn refresh_buffer_picker(&mut self) {
        self.refresh_navigator();
    }

    pub(super) fn discard_buffer_changes(&mut self, buffer: usize) -> Result<()> {
        anyhow::ensure!(
            !self.document_mutation_pending(buffer),
            "Document save is pending"
        );
        if self.closed_buffers.contains(&buffer) || self.buffers[buffer].is_directory() {
            self.action_failed("this buffer cannot be discarded here");
            return Ok(());
        }
        let kind = self.buffers[buffer].kind.clone();
        match kind {
            BufferKind::Provider(_) => {
                let language_before = buffer_language(&self.buffers[buffer], &self.registry);
                self.buffers[buffer].discard_provider_changes()?;
                self.resync_replaced_buffer(buffer, language_before);
            }
            BufferKind::File => {
                let language_before = buffer_language(&self.buffers[buffer], &self.registry);
                self.buffers[buffer].reload()?;
                self.resync_replaced_buffer(buffer, language_before);
            }
            BufferKind::CommitMessage => {
                // A blank commit message is not a thing anyone wants left
                // open, so discarding one abandons it outright.
                self.abandon_commit_message(buffer);
                return Ok(());
            }
            BufferKind::Scratch => {
                self.buffers[buffer].discard_changes_to("")?;
                self.clear_syntax_history(buffer);
                self.retire_syntax(buffer);
            }
            BufferKind::Virtual { .. }
            | BufferKind::Settings { .. }
            | BufferKind::Notifications { .. }
            | BufferKind::GitStatus
            | BufferKind::GitBranches
            | BufferKind::GitConflicts
            | BufferKind::GitWorktrees
            | BufferKind::GitNetwork
            | BufferKind::GitLog
            | BufferKind::GitBlame
            | BufferKind::GitStash
            | BufferKind::GitCommit { .. }
            | BufferKind::WorkspaceSearch { .. }
            | BufferKind::Help => {
                self.action_failed("virtual buffers have no changes to discard");
                return Ok(());
            }
            BufferKind::Directory => {
                self.action_failed("this buffer cannot be discarded here");
                return Ok(());
            }
        }
        self.normalize_buffer(buffer);
        self.status(format!(
            "discarded changes to {}",
            self.buffers[buffer].display_name()
        ));
        self.report_new_registry_errors();
        self.refresh_buffer_picker();
        Ok(())
    }

    /// Closes the active buffer while preserving every pane in the layout.
    ///
    /// A plain close refuses unsaved text; losing it requires the deliberately
    /// command-only `:close!`. Every pane that showed the retired identity
    /// returns to its own most recently displayed live buffer, or uses another
    /// live buffer and finally a new scratch when no history remains.
    pub(super) fn close_active_buffer(&mut self, force: bool) {
        if self.document_mutation_pending(self.active().buffer) {
            self.action_warning("Save pending", "Wait for the document write before closing");
            return;
        }
        if self.active_terminal().is_some() {
            self.action_failed("a terminal is not a buffer; close it explicitly in :terminals");
            return;
        }
        let buffer = self.active().buffer;
        if matches!(
            self.buffers[buffer].generated_view_identity(),
            Some(crate::buffer::GeneratedViewIdentity::GitRevisionFile { side: Some(_), .. })
        ) && self.close_temporary_comparison(self.active_pane)
        {
            self.close_buffer(buffer);
            return;
        }
        if self.buffers[buffer].dirty && !force {
            self.action_warning(
                "Close refused",
                "modified buffer; use :close! to discard its unsaved changes",
            );
            return;
        }
        if force {
            self.close_buffer_discarding(buffer);
        } else {
            self.close_buffer_returning_from_commit(buffer);
        }
    }

    /// Closes a buffer whose unsaved text the person has agreed to lose.
    pub(super) fn close_buffer_discarding(&mut self, buffer: usize) {
        if self.document_mutation_pending(buffer) {
            self.action_warning(
                "Save pending",
                "Wait for the document write before discarding",
            );
            return;
        }
        if self.closed_buffers.contains(&buffer) {
            return;
        }
        if self.buffers[buffer].is_directory() {
            // An explorer's unapplied edits are a proposal about the
            // filesystem rather than text, so discarding them means restoring
            // the listing from disk, not blanking it.
            let _ = self.reload_directory_buffer(buffer);
        } else {
            // Closing is itself the discard, so the guard in `close_buffer` —
            // which protects callers that have not asked — is answered.
            self.buffers[buffer].mark_saved();
        }
        self.close_buffer_returning_from_commit(buffer);
    }

    /// Retires a buffer and completes the commit-message cancellation detour.
    pub(super) fn close_buffer_returning_from_commit(&mut self, buffer: usize) {
        if self.refuse_running_merge_message(buffer) {
            return;
        }
        let commit_message = self.buffers[buffer].is_commit_message();
        self.close_buffer(buffer);
        if commit_message {
            self.return_from_commit();
            self.status("commit cancelled; nothing was committed and the index is unchanged");
        }
    }

    pub(super) fn close_buffer(&mut self, buffer: usize) {
        self.retire_buffer(buffer, true);
        self.restore_network_return(buffer);
    }

    fn retire_buffer(&mut self, buffer: usize, announce: bool) {
        if self.document_mutation_pending(buffer) {
            self.action_warning("Save pending", "Wait for the document write before closing");
            return;
        }
        if self.closed_buffers.contains(&buffer) {
            return;
        }
        if self.buffers[buffer].dirty {
            self.buffer_action_menu = None;
            self.action_warning(
                "Close refused",
                "modified buffers must be saved or discarded before closing",
            );
            return;
        }
        self.invalidate_partial_guards(buffer);
        self.close_merge_origin(buffer);

        let name = self.buffers[buffer].display_name();
        let git_path = (self.buffers[buffer].kind == BufferKind::File)
            .then(|| self.buffers[buffer].path.clone())
            .flatten();
        let explorer_directory = self.buffers[buffer]
            .is_directory()
            .then(|| self.buffers[buffer].path.clone())
            .flatten();
        let affected = self
            .panes
            .iter()
            .filter_map(|(pane_id, pane)| (pane.buffer == buffer).then_some(*pane_id))
            .collect::<Vec<_>>();
        let mut replacements = Vec::with_capacity(affected.len());
        let mut scratch = None;
        for pane_id in affected {
            let fallback = loop {
                let candidate = self
                    .panes
                    .get_mut(&pane_id)
                    .and_then(|pane| pane.buffer_history.pop());
                match candidate {
                    // The retiring document's pages close with it.
                    Some(candidate)
                        if candidate != buffer
                            && candidate < self.buffers.len()
                            && !self.closed_buffers.contains(&candidate)
                            && self.buffers[candidate].markdown_render_source() != Some(buffer) =>
                    {
                        break candidate;
                    }
                    Some(_) => continue,
                    None => {
                        let fallback = (1..self.buffers.len())
                            .map(|distance| (buffer + distance) % self.buffers.len())
                            .find(|candidate| {
                                *candidate != buffer
                                    && !self.closed_buffers.contains(candidate)
                                    && self.buffers[*candidate].markdown_render_source()
                                        != Some(buffer)
                            })
                            .unwrap_or_else(|| {
                                *scratch.get_or_insert_with(|| {
                                    self.buffers.push(Buffer::scratch());
                                    self.syntax.push(None);
                                    self.buffers.len() - 1
                                })
                            });
                        break fallback;
                    }
                }
            };
            replacements.push((pane_id, fallback));
        }
        // Retire while this buffer is still active in any pane, so transient
        // hover and signature UI cannot survive its document identity.
        self.retire_lsp_buffer(buffer);
        for (pane_id, pane) in &mut self.panes {
            let jump_fallback = replacements
                .iter()
                .find_map(|(affected, fallback)| (*affected == *pane_id).then_some(*fallback))
                .unwrap_or(pane.buffer);
            pane.jumps.retire_buffer(buffer, jump_fallback);
            pane.buffer_history.retain(|previous| *previous != buffer);
            let owned_explorer = pane.directory_buffer == Some(buffer);
            if owned_explorer {
                pane.directory_buffer = None;
            }
            if (pane.buffer == buffer || owned_explorer)
                && let Some(directory) = explorer_directory.as_ref()
            {
                pane.last_explorer_directory = Some(directory.clone());
            }
        }
        let mut uncover = Vec::new();
        for (pane_id, fallback) in replacements {
            let refreshed = self.panes[&pane_id].terminal.is_none()
                && self.covered_terminal(pane_id, buffer).is_none()
                && self.refresh_background_buffer(fallback);
            let saved_position = self.panes[&pane_id]
                .saved_view_positions
                .get(&fallback)
                .cloned();
            let selection = self
                .take_pending_launch_selection(fallback)
                .unwrap_or_else(|| Selection::point(0));
            let pane = self.panes.get_mut(&pane_id).expect("affected pane exists");
            pane.replace_closed_buffer(fallback);
            pane.replace_selection(selection);
            pane.scroll_row = 0;
            pane.scroll_wrap = 0;
            pane.scroll_col = 0;
            pane.preserve_scroll = false;
            if let Some(position) = saved_position {
                position.restore(pane);
            }
            if refreshed {
                self.normalize_buffer(fallback);
            }
            // Falling back is arriving from history, so a page shows its
            // document as it is now.
            self.refresh_markdown_page(fallback);
            uncover.push(pane_id);
        }
        // A document an external request put over a terminal is done with the
        // pane once it is retired, so `:close` and `:wbc` reveal the terminal
        // again rather than leaving the person on an unrelated fallback
        // buffer with their session only reachable through the terminal list.
        // The retired buffer names the claim: a pane whose covering document
        // is some other buffer is not the one being finished with here.
        for pane_id in uncover {
            self.uncover_terminal(pane_id, buffer);
        }
        self.retire_syntax(buffer);
        self.generated_highlights.remove(&buffer);
        self.generated_highlights_revision = self.generated_highlights_revision.wrapping_add(1);
        self.markdown_positions.retain(|page, _| {
            *page != buffer && self.buffers[*page].markdown_render_source() != Some(buffer)
        });
        self.markdown_rendered_from.remove(&buffer);
        self.closed_buffers.insert(buffer);
        self.forget_revision_comparison(buffer);
        for pane in self.panes.values_mut() {
            pane.saved_view_positions.remove(&buffer);
            pane.selection_history.remove(&buffer);
        }
        if let Some(path) = git_path
            && !self.buffers.iter().enumerate().any(|(candidate, entry)| {
                candidate != buffer
                    && !self.closed_buffers.contains(&candidate)
                    && entry.kind == BufferKind::File
                    && entry.path.as_ref() == Some(&path)
            })
        {
            self.git.forget(&path);
        }
        self.special_buffer_recency
            .retain(|recent| *recent != buffer);
        self.word_index_notify_remove(buffer);
        // Keep the arena slot as a stable asynchronous identity, but drop the
        // text, path, directory projection, and undo/redo allocations it held.
        self.buffers[buffer] = Buffer::scratch();
        // A rendered page is a reading of its document, so it closes with it
        // rather than outliving it as a page `?` could no longer leave.
        for page in self.markdown_pages_of(buffer) {
            self.retire_buffer(page, false);
        }
        if announce {
            self.status(format!("closed {name}"));
        }
        self.refresh_buffer_picker();
    }

    /// Retains the most recently active clean special buffers up to
    /// [`SPECIAL_BUFFER_RETENTION_LIMIT`] and retires the least recent
    /// detached one when another is opened past it.
    ///
    /// Dirty special buffers are deliberately retained and discoverable, and
    /// a visible buffer is never evicted out from under another pane. Empty
    /// scratch buffers keep their independent immediate-retirement policy.
    pub(super) fn retire_detached_ephemeral_buffers(&mut self) {
        for pane in self.panes.values_mut() {
            let Some(explorer) = pane
                .directory_buffer
                .filter(|explorer| pane.buffer != *explorer)
            else {
                continue;
            };
            if let Some(directory) = self.buffers[explorer].path.clone() {
                pane.last_explorer_directory = Some(directory);
            }
        }
        self.special_buffer_recency.retain(|index| {
            !self.closed_buffers.contains(index)
                && self.buffers.get(*index).is_some_and(Buffer::is_special)
        });
        // A special buffer can be created and activated by an asynchronous
        // result between lifecycle passes. Discover unknown identities before
        // touching the current one, so an immediate history jump records the
        // destination as newer than the asynchronous view it just left.
        for (index, buffer) in self.buffers.iter().enumerate() {
            if !self.closed_buffers.contains(&index)
                && buffer.is_special()
                && !self.special_buffer_recency.contains(&index)
            {
                self.special_buffer_recency.push(index);
            }
        }
        if self.active_terminal().is_none() {
            let active = self.active().buffer;
            if self.buffers[active].is_special() {
                self.special_buffer_recency
                    .retain(|recent| *recent != active);
                self.special_buffer_recency.push(active);
            }
        }

        let visible = self
            .panes
            .values()
            .filter(|pane| pane.terminal.is_none())
            .map(|pane| pane.buffer)
            .collect::<HashSet<_>>();
        loop {
            let clean_special_count = self
                .buffers
                .iter()
                .enumerate()
                .filter(|(index, buffer)| {
                    !self.closed_buffers.contains(index)
                        && buffer.is_special()
                        && !buffer.dirty
                        && !self.is_page_of_open_document(*index)
                })
                .count();
            if clean_special_count <= SPECIAL_BUFFER_RETENTION_LIMIT {
                break;
            }
            let candidate = self.special_buffer_recency.iter().copied().find(|index| {
                !visible.contains(index)
                    && !self.document_mutation_pending(*index)
                    && !self.closed_buffers.contains(index)
                    && self.buffers[*index].is_special()
                    && !self.buffers[*index].dirty
                    && !self.is_page_of_open_document(*index)
            });
            let Some(candidate) = candidate else {
                break;
            };
            if self.buffers[candidate].is_commit_message() {
                self.commit_origin = None;
            }
            self.retire_buffer(candidate, false);
        }

        loop {
            let visible = self
                .panes
                .values()
                .filter(|pane| pane.terminal.is_none())
                .map(|pane| pane.buffer)
                .collect::<HashSet<_>>();
            let referenced = self
                .panes
                .values()
                .map(|pane| pane.buffer)
                .collect::<HashSet<_>>();
            let durable_fallback_exists = self.buffers.iter().enumerate().any(|(index, buffer)| {
                !self.closed_buffers.contains(&index)
                    && (buffer.dirty || !buffer.is_special() && !buffer.is_empty_clean_scratch())
            });
            let candidate = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
                if self.closed_buffers.contains(&index)
                    || buffer.dirty
                    || self.document_mutation_pending(index)
                {
                    return None;
                }
                (buffer.is_empty_clean_scratch()
                    && !visible.contains(&index)
                    && !self.shown_as_markdown_page(index)
                    && (!referenced.contains(&index) || durable_fallback_exists))
                    .then_some(index)
            });
            let Some(candidate) = candidate else {
                break;
            };
            if self.buffers[candidate].is_commit_message() {
                self.commit_origin = None;
            }
            self.retire_buffer(candidate, false);
        }
    }

    fn activate_list_selection(&mut self) -> Result<()> {
        let chosen = self.selected_list_action();
        match &chosen {
            Some(ListAction::PluginEntry(index)) => {
                self.open_plugin_manager_actions(*index);
                return Ok(());
            }
            Some(ListAction::PluginLifecycle(intent)) => {
                if let Err(error) = self.queue_plugin_manager_action(intent.clone()) {
                    self.action_failed(error.to_string());
                } else {
                    self.return_to_plugin_manager();
                }
                return Ok(());
            }
            Some(ListAction::PluginManagerBack) => {
                self.return_to_plugin_manager();
                return Ok(());
            }
            _ => {}
        }
        if let Some(ListAction::LspTrust { allowed, remember }) = chosen {
            // Whatever binding or program got here, only a key pressed now
            // allows anything.
            if allowed && (!self.fresh_key_input || self.macro_replay.is_some()) {
                self.action_failed("allowing LSP needs a new key press");
                return Ok(());
            }
            self.choose_lsp_trust(allowed, remember);
            return Ok(());
        }
        if self.settings_view.is_some() && chosen.is_none() {
            self.action_failed("no matching setting choice · clear the filter or press Esc");
            return Ok(());
        }
        if let Some(ListAction::Indentation(action)) = chosen {
            self.activate_indentation_action(action);
            return Ok(());
        }
        if let Some(ListAction::SettingValue { setting, value }) = chosen {
            self.persist_selected_setting(setting, value);
            return Ok(());
        }
        if let Some(ListAction::ExplorerSetting { setting, value }) = chosen {
            self.list = None;
            self.list_actions.clear();
            if let Err(error) = self.change_explorer_setting(setting, value) {
                self.action_failed(error.to_string());
            }
            return Ok(());
        }
        if let Some(ListAction::TutorialMotionHints(hints)) = chosen {
            self.choose_tutorial_motion_hints(hints);
            return Ok(());
        }
        #[cfg(windows)]
        if let Some(ListAction::Workspace(index)) = &chosen {
            let Some(selection) = self.workspace_rows.get(*index).map(|row| row.selection()) else {
                self.action_failed("selected session changed; choose it again");
                return Ok(());
            };
            self.visit_selected_native_session(selection);
            return Ok(());
        }
        #[cfg(unix)]
        if matches!(chosen, Some(ListAction::Workspace(_))) && !self.persistent_session {
            self.action_failed("attaching sessions needs mux mode");
            return Ok(());
        }
        #[cfg(unix)]
        if let Some(ListAction::Workspace(index)) = &chosen {
            let Some(selection) = self.workspace_rows.get(*index).map(|row| row.selection()) else {
                self.action_failed("selected session changed; choose it again");
                return Ok(());
            };
            if selection.publication_key().is_some()
                || self.workspace_row_index(&selection) != Ok(Some(*index))
            {
                self.action_failed("selected session cannot be attached here");
                return Ok(());
            }
        }
        self.list = None;
        self.buffer_action_menu = None;
        match chosen {
            Some(
                ListAction::PluginEntry(_)
                | ListAction::PluginLifecycle(_)
                | ListAction::PluginManagerBack,
            ) => unreachable!("plugin manager choices handled above"),
            Some(ListAction::LspTrust { .. }) => {
                unreachable!("permission choices are handled before closing the list")
            }
            Some(ListAction::Jump(location)) => self.jump_to(&location)?,
            Some(ListAction::OpenPath(path)) => self.open_document(path)?,
            Some(ListAction::OpenPathAtHeading(path, fragment)) => {
                self.open_file_at_heading(path, &fragment)?;
            }
            Some(ListAction::CodeAction(index)) => self.run_code_action(index),
            Some(ListAction::Destination(destination)) => {
                self.visit_open_destination(destination);
            }
            Some(ListAction::PluginCommand {
                command,
                buffer,
                rows,
                query_revision,
            }) => {
                // A redraw that keeps the chosen rows does not invalidate the
                // choice; which actions the view offers is checked on invoke.
                if self.active().buffer != buffer
                    || self.plugin_view_menu_rows(buffer) != rows
                    || self.plugin_view_query_revision(buffer) != query_revision
                {
                    self.action_failed("Application view changed; reopen the actions");
                } else if let Some(command) = self
                    .plugins
                    .commands
                    .get(&command)
                    .filter(|command| !command.arguments.is_empty())
                {
                    // The picker supplies no positional values. Collect them
                    // through the normal palette before capturing an invocation.
                    let value = format!("{} ", command.palette_name());
                    self.open_prompt_with_value(PromptKind::Command, value);
                } else {
                    self.invoke_plugin(command)?;
                }
            }
            Some(ListAction::SyntaxOutline { buffer, target }) => {
                self.jump_to_syntax_outline(buffer, target)
            }
            Some(ListAction::ActionDetails(text)) => self.open_discovery_page(&text),
            Some(ListAction::Macro(register)) => self.replay_macro(register, 1)?,
            Some(ListAction::ConfiguredMacro(name)) => {
                self.replay_configured_macro(crate::keymap::macros::Binding::Named(name), 1)?
            }
            Some(ListAction::CopyMacro(selector)) => self.copy_macro(Some(&selector)),
            Some(ListAction::SaveMacro(register)) => {
                self.open_prompt_with_value(
                    PromptKind::Command,
                    format!(
                        "macro-save {} {}",
                        crate::keymap::macros::recording_name(register),
                        crate::keymap::macros::register_selector(register)
                    ),
                );
            }
            Some(ListAction::MacroListBack) => self.open_macro_list(),
            Some(ListAction::GitNetworkRef(reference)) => {
                self.open_git_network(crate::git::NetworkScope::Ref(reference))
            }
            Some(ListAction::GitCommit(oid)) => self.open_git_commit_oid(oid),
            Some(ListAction::CheckoutGitBranch(branch)) => {
                self.checkout_local_branch_named(&branch)
            }
            Some(ListAction::WorktreeGitBranch(branch)) => {
                self.create_branch_worktree_for_local(&branch)
            }
            Some(ListAction::TutorialMotionHints(_)) => {
                unreachable!("tutorial choices return before closing the shared picker")
            }
            #[cfg(unix)]
            Some(ListAction::Workspace(row)) => {
                if let Some(selection) = self
                    .workspace_rows
                    .get(row)
                    .map(crate::workspace::WorkspaceRow::selection)
                    && self.request_selected_workspace_switch(selection)
                {
                    self.should_quit = true;
                }
            }
            #[cfg(windows)]
            Some(ListAction::Workspace(_)) => {
                unreachable!("native session rows return before attachment")
            }
            Some(ListAction::Indentation(_))
            | Some(ListAction::SettingValue { .. })
            | Some(ListAction::ExplorerSetting { .. }) => {
                unreachable!("settings actions return before closing the shared picker")
            }
            None => {}
        }
        Ok(())
    }

    // -- Presentation-neutral diagnostic queries, for rendering -------------

    /// The sign a row's gutter should carry.
    pub fn row_severity(&self, buffer_id: usize, row: usize) -> Option<crate::lsp::Severity> {
        let path = self.buffers.get(buffer_id)?.path.as_deref()?;
        self.diagnostics.severity_for_row(path, row)
    }

    /// Diagnostic spans on one row, as character offsets into the buffer.
    ///
    /// Converted here rather than when the diagnostic arrived because
    /// publishing is asynchronous: a diagnostic can outlive the text it
    /// described, and converting late clamps it into the current document
    /// instead of pointing past the end of it.
    pub fn diagnostic_spans(
        &self,
        buffer_id: usize,
        row: usize,
    ) -> Vec<(Offset, Offset, crate::lsp::Severity)> {
        let Some(buffer) = self.buffers.get(buffer_id) else {
            return Vec::new();
        };
        let Some(path) = buffer.path.as_deref() else {
            return Vec::new();
        };
        let encoding = self
            .lsp_server_of(buffer_id)
            .map_or(Encoding::default(), |server| self.encoding_for(&server));
        let text = buffer.text();
        self.diagnostics
            .for_row(path, row)
            .into_iter()
            .map(|diagnostic| {
                let (from, to) = from_lsp_range(text, diagnostic.range, encoding);
                // A zero-width diagnostic still has to be visible.
                (from, to.max(from + 1), diagnostic.severity)
            })
            .collect()
    }

    /// The message shown at the end of a row, when the caret is on it.
    pub fn inline_diagnostic(
        &self,
        buffer_id: usize,
        row: usize,
    ) -> Option<(String, crate::lsp::Severity)> {
        let path = self.buffers.get(buffer_id)?.path.as_deref()?;
        let diagnostic = self.diagnostics.for_row(path, row).into_iter().next()?;
        Some((diagnostic.label(), diagnostic.severity))
    }

    /// A short language-server summary for the status line, or `None` when no
    /// server is attached to the active buffer.
    pub fn lsp_summary(&self) -> Option<String> {
        let server = self.lsp_server_of(self.active().buffer)?;
        let server = self.lsp_servers.get(&server)?;
        let (errors, warnings) = self.diagnostics.counts();
        Some(match (errors, warnings) {
            (0, 0) => server.name.clone(),
            _ => format!("{} {errors}E {warnings}W", server.name),
        })
    }

    /// Drops every transient popup. Called whenever the caret moves or the
    /// mode changes, because a popup anchored to a position the caret has left
    /// is worse than no popup.
    pub(super) fn dismiss_popups(&mut self) {
        self.completion = None;
        self.signature = None;
        self.hover = None;
        let buffer = self.active().buffer;
        let cancelled: Vec<u64> = self
            .lsp_requests
            .iter()
            .filter_map(|(token, request)| {
                (request.buffer == buffer && request.pending.transient_group().is_some())
                    .then_some(*token)
            })
            .collect();
        for token in cancelled {
            self.cancel_lsp_request(token);
        }
    }
}
