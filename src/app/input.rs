// SPDX-License-Identifier: MPL-2.0

//! Input ownership, key dispatch, command execution, prompts, and confirmations.

// Application-module dependencies:
#[cfg(any(unix, windows))]
use super::parse_session_number;
use super::{
    ActiveGrammar, App, AppCapabilitySnapshot, ApplyReport, ArgumentKind, Axis, BTreeMap,
    BufferKind, COMMAND_PATH_HINT_LIMIT, COMMANDS, Capabilities, ColonCommand, CommandArguments,
    CommandAvailability, CommandExecutionContext, CommandId, CommandInvocation, CommandMatch,
    CommandOutcome, CommandOutcomeHint, CommandRefusal, CommandState, CommandUnavailable,
    CompletionSource, ContentAlignment, DEFAULT_MACRO_REGISTER, DeletionAuthorization,
    DeletionMode, DelimiterPair, DiffScope, Edge, EditorCommand, EditorIntent, EntryKind,
    FileObservation, FilePicker, FinderTarget, FsOperation, GeneratedViewIdentity, GrammarContext,
    GrammarNotice, GrammarOutput, HOVER_PEEK_ROWS, HashSet, HelpInvocation, InputEvent,
    InputGrammar, Instant, InvocationParameters, KeyCode, KeySequence, KeyStroke, Keymap,
    LineDirection, ListPicker, LspCommand, MaximizedView, Mode, Modifiers, Motion, Offset, Path,
    PathBuf, PathHint, PickerTarget, PointerDrag, PointerEvent, PointerEventKind, PointerOutcome,
    PreparedView, ProgramAction, ProgramActionMenu, ProgramChoice, ProgramOwner, PromptKind, Range,
    RangeIntent, RequestKind, Result, SearchMode, SearchQuery, Selection, SelectionSemantics,
    SettingId, SettingType, SettingValue, SignatureContext, StashScope, SyntaxObject,
    SyntaxObjectPart, SyntaxSelectionTransform, SystemClipboard, TextObjectPart, ViewAlignment,
    buffer_language, char_to_byte, display_path, enclosing_area, expand_home_path, external_open,
    hint_is_not_before, hover_content_rows, is_identifier, is_path_separator,
    is_path_token_boundary, is_word_completion_character, keymap_for, mapped_applied_path,
    persistent_session_availability, pointer_pane, pointer_resize_pair, prompt_backspace,
    prompt_delete, prompt_delete_range, prompt_insert, prompt_left, prompt_right,
    prompt_word_backward, prompt_word_forward, quote_path_hint, rect_contains, resolve_command,
    resolved_operation_path, row_characters, unclosed_or_complete_quoted_path,
};

/// Why Git commands are refused in a project found outside Git. It names the
/// way back, because the project can become a repository while a persistent
/// session keeps running, and nothing looks again until asked.
pub(super) const NOT_A_REPOSITORY_REASON: &str =
    "this project is not in a Git repository; use :git-refresh to look again";

/// How soon a second left press on the same directory tree entry must follow
/// the first to open it as Enter does. Terminals report presses, not double
/// clicks, so the pairing is timed here.
pub(super) const TREE_DOUBLE_CLICK_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(500);

impl App {
    pub(super) fn key_text(&self, template: &str) -> String {
        crate::key_spelling::resolve(template, self.keymap())
            .expect("actionable-message key markers must resolve")
            .text
    }

    /// Returns the registry used by this editor instance.
    ///
    /// Dispatch remains behavior-compatible in the foundation commit; Feature
    /// B will route execution through this same registry.
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// Replaces the binding registry. Primarily useful to deterministic
    /// embedders and tests that need a keymap smaller than the default one.
    pub fn set_keymap(&mut self, keymap: std::sync::Arc<Keymap>) {
        let previous_policy = self.input_session_policy();
        let buffer = self.active().buffer;
        self.keymap = keymap;
        self.rebind_named_mode();
        self.finish_input_policy_change(previous_policy, buffer);
        self.reset_program_input();
    }

    /// Points the registry at the variant the current configuration asks for.
    ///
    /// Called wherever `config` moves — a preview, a save, a rolled-back
    /// preview — because the keymap is a reading of configuration rather than
    /// state of its own, and a stale one would answer keys the reader has
    /// already turned off.
    pub(super) fn sync_keymap(&mut self) {
        let previous_policy = self.input_session_policy();
        let buffer = self.active().buffer;
        let keymap = self
            .configured_keymaps
            .as_ref()
            .map(|maps| {
                std::sync::Arc::clone(&maps[usize::from(self.config.editor.fast_pane_keys)])
            })
            .unwrap_or_else(|| keymap_for(self.config.editor.fast_pane_keys));
        self.keymap = std::sync::Arc::new(
            keymap
                .with_indent_style(self.config.editor.indent)
                .with_motion_shorthand(self.config.editor.selecting_motions)
                .with_indent_overrides(
                    !self.config.indentation.languages.is_empty()
                        || !self.config.indentation.files.is_empty(),
                ),
        );
        self.rebind_named_mode();
        self.finish_input_policy_change(previous_policy, buffer);
        // Synchronous configuration steps may refresh presentation while a
        // binding is executing. The acknowledged cursor owns its continuation.
        if !self.executing_program {
            self.reset_program_input();
        }
    }

    /// Replaces the host clipboard boundary. Primarily useful to deterministic
    /// embedders and tests that must not touch a person's real clipboard.
    pub fn set_system_clipboard(&mut self, clipboard: Box<dyn SystemClipboard>) {
        self.ports.replace_clipboard(clipboard);
    }

    /// Replaces the recoverable-deletion boundary. Primarily useful to
    /// deterministic embedders and tests that must not touch platform trash.
    pub fn set_trash_backend(&mut self, trash: Box<dyn crate::fs_plan::TrashBackend>) {
        self.ports.replace_trash(trash);
    }

    pub(crate) fn replace_active_selection(&mut self, selection: Selection) {
        let buffer = self.active().buffer;
        self.active_mut().replace_selection(selection);
        self.normalize_buffer(buffer);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        self.apply_mode_selection_extent();
    }

    pub fn pending_sequence(&self) -> &KeySequence {
        self.grammar.pending_sequence()
    }

    pub fn pending_count(&self) -> Option<usize> {
        self.grammar.pending_count()
    }

    pub const fn grammar_kind(&self) -> crate::command::GrammarKind {
        self.grammar.kind()
    }

    /// Registry mode used by key discovery for the active grammar.
    pub fn key_hint_mode(&self) -> Option<Mode> {
        // Character-taking commands own the next key before the registry can
        // interpret it as a command or prefix. In particular, the first Space
        // in `r Space Space` is replacement text; only the second Space starts
        // the application command tree. Live jump labels own the keyboard the
        // same way: `z n` names a target even where no such binding exists.
        if self.grammar.awaiting_character().is_some() || self.jump.is_some() {
            return None;
        }
        match self.grammar.kind() {
            crate::command::GrammarKind::Runyte if self.uses_modal_input() => Some(self.mode),
            crate::command::GrammarKind::Runyte => None,
        }
    }

    /// Registry mode a frontend should use while observing this key.
    pub fn key_hint_mode_for_key(&self, key: KeyStroke) -> Option<Mode> {
        if self.jump.is_none()
            && self.accepts_text_input()
            && (key.canonical_for_binding() == self.keymap.window_prefix()
                || !self.grammar.pending_sequence().is_empty())
        {
            return Some(self.mode);
        }
        self.key_hint_mode()
    }

    /// Takes the persistent-session meaning of an editor-level exit.
    ///
    /// Direct workspace switches clear `should_quit` through
    /// `take_workspace_switch` before this is read. The fallback covers older
    /// internal paths that request an ordinary safe quit by setting the public
    /// application flag directly.
    pub fn take_persistent_exit_request(&mut self) -> Option<super::PersistentExitRequest> {
        if !std::mem::take(&mut self.should_quit) {
            return None;
        }
        Some(
            self.persistent_exit_request
                .take()
                .unwrap_or(super::PersistentExitRequest::Quit { force: false }),
        )
    }

    /// Captures every optional capability consulted by the command palette.
    /// One owned value drives the complete projection so rows cannot mix
    /// availability observed before and after an asynchronous service event.
    pub fn command_capabilities(&self) -> AppCapabilitySnapshot {
        let buffer_id = self.active().buffer;
        let language_id = self
            .buffers
            .get(buffer_id)
            .and_then(|buffer| buffer_language(buffer, &self.registry));
        let syntax = if self.syntax.get(buffer_id).is_some_and(Option::is_some) {
            CommandAvailability::Available
        } else if self.pending_syntax.contains_key(&buffer_id) {
            CommandAvailability::Unavailable("Syntax is still parsing".to_owned())
        } else if let Some(failure) = self.failed_syntax.get(&buffer_id) {
            CommandAvailability::Unavailable(failure.clone())
        } else if let Some(error) = language_id.and_then(|language| {
            self.registry
                .errors()
                .into_iter()
                .find(|error| error.language == language)
        }) {
            CommandAvailability::Unavailable(format!("syntax unavailable: {error}"))
        } else {
            CommandAvailability::Unavailable("syntax is unavailable for this buffer".to_owned())
        };
        let lsp_manager = if !self.config.lsp.enable {
            CommandAvailability::Unavailable("language servers are disabled in settings".to_owned())
        } else if !self.lsp_workspace_allowed {
            CommandAvailability::Unavailable(
                "LSP is disabled for this workspace; use :lsp-trust".to_owned(),
            )
        } else if !self.ports.has_lsp() {
            CommandAvailability::Unavailable("language-server manager is not attached".to_owned())
        } else {
            CommandAvailability::Available
        };
        let lsp_document = match self.language_of(buffer_id) {
            None => CommandAvailability::Unavailable(
                "the active buffer has no recognized language".to_owned(),
            ),
            Some(_) if !self.config.lsp.enable => CommandAvailability::Unavailable(
                "language servers are disabled in settings".to_owned(),
            ),
            Some(_) if !self.lsp_workspace_allowed => CommandAvailability::Unavailable(
                "LSP is disabled for this workspace; use :lsp-trust".to_owned(),
            ),
            Some(language) if !self.config.lsp.servers.contains_key(&language) => {
                CommandAvailability::Unavailable(format!(
                    "no language server is configured for {language}"
                ))
            }
            Some(_) if !self.ports.has_lsp() => CommandAvailability::Unavailable(
                "language-server manager is not attached".to_owned(),
            ),
            Some(language)
                if !self
                    .lsp_server_of(buffer_id)
                    .is_some_and(|server| self.lsp_servers.contains_key(&server)) =>
            {
                CommandAvailability::Unavailable(format!(
                    "the {language} language server is not ready"
                ))
            }
            Some(_) if !self.lsp_documents.contains_key(&buffer_id) => {
                CommandAvailability::Unavailable(
                    "the active file is not attached to its language server".to_owned(),
                )
            }
            Some(_) => CommandAvailability::Available,
        };
        let git_project = self.git_project_unavailable().map_or(
            CommandAvailability::Available,
            CommandAvailability::Unavailable,
        );
        // Once discovery has answered, `:git-refresh` can always run: it
        // refreshes a repository, or asks again after a failure or after the
        // project was found outside Git.
        let git_refresh = if self.has_git() && self.git_state.discovery_complete() {
            CommandAvailability::Available
        } else if self.has_git() && self.git.repository().is_some() {
            // Every refresh starts with discovery, and one runs already.
            CommandAvailability::Unavailable("Git repository discovery is still in progress".into())
        } else {
            git_project.clone()
        };
        let git_fetch_branch = if git_project.is_available() {
            self.selected_fetch_target()
                .map(|_| CommandAvailability::Available)
                .unwrap_or_else(CommandAvailability::Unavailable)
        } else {
            git_project.clone()
        };
        let unavailable = |reason: &str| CommandAvailability::Unavailable(reason.into());
        let git_merge_active = if !git_project.is_available() {
            git_project.clone()
        } else {
            match self.merge_ui.inventory.as_ref().map(|i| &i.operation) {
                Some(crate::git::RepositoryOperation::Merge { .. }) => {
                    CommandAvailability::Available
                }
                Some(crate::git::RepositoryOperation::Idle) => unavailable(
                    "there is no active merge; fast-forwards do not need continue or abort",
                ),
                Some(_) => unavailable(
                    "this is a non-merge Git operation; resolve its files, then continue or abort with Git",
                ),
                None => CommandAvailability::Available,
            }
        };
        let git_merge_continue = if git_merge_active.is_available()
            && self
                .merge_ui
                .inventory
                .as_ref()
                .is_some_and(|i| !i.entries.is_empty())
        {
            unavailable("resolve all unmerged index entries before continuing the merge")
        } else {
            git_merge_active.clone()
        };
        let selected_conflict = self.selected_conflict();
        let git_conflict = if !git_project.is_available() {
            git_project.clone()
        } else if selected_conflict.is_some() {
            CommandAvailability::Available
        } else {
            unavailable("select an unresolved conflict file or row")
        };
        let git_conflict_whole = if let (Some(entry), Some(inventory)) =
            (selected_conflict, &self.merge_ui.inventory)
        {
            if inventory.related_paths(&entry.path).len() > 1 {
                unavailable(
                    "structural conflict spans related paths; review saved files or deletions individually",
                )
            } else if entry
                .base
                .iter()
                .chain(entry.current.iter())
                .chain(entry.other.iter())
                .any(|s| s.mode == "160000")
            {
                unavailable("submodule conflict needs external resolution")
            } else {
                git_conflict.clone()
            }
        } else {
            git_conflict.clone()
        };
        let mut snapshot = AppCapabilitySnapshot {
            syntax,
            lsp_manager,
            lsp_document,
            git_project,
            git_refresh,
            git_fetch_branch,
            git_merge_active,
            git_merge_continue,
            git_conflict,
            git_conflict_whole,
            persistent_session: persistent_session_availability(
                cfg!(any(unix, windows)),
                self.persistent_session,
            ),
            session_controls: if cfg!(windows) {
                if self.ports.workspace_service.is_some() {
                    CommandAvailability::Available
                } else {
                    CommandAvailability::Unavailable("session service is unavailable".to_owned())
                }
            } else {
                persistent_session_availability(cfg!(unix), self.persistent_session)
            },
            workspace: CommandAvailability::Available,
            terminals: CommandAvailability::Available,
            contexts: self.command_contexts(),
        };
        // Without a workspace these services were never started, and the
        // reason that helps is the one naming how to get a workspace rather
        // than whichever service-level detail happens to be observed.
        if let Some(plain) = self.editor_mode_capability() {
            for capability in [
                &mut snapshot.lsp_manager,
                &mut snapshot.lsp_document,
                &mut snapshot.git_project,
                &mut snapshot.git_refresh,
                &mut snapshot.git_fetch_branch,
                &mut snapshot.git_merge_active,
                &mut snapshot.git_merge_continue,
                &mut snapshot.git_conflict,
                &mut snapshot.git_conflict_whole,
                &mut snapshot.persistent_session,
                &mut snapshot.session_controls,
                &mut snapshot.workspace,
                &mut snapshot.terminals,
            ] {
                *capability = plain.clone();
            }
        }
        snapshot
    }

    pub fn matching_commands(&self) -> Vec<CommandMatch<'_>> {
        let capabilities = self.command_capabilities();
        self.matching_commands_with_capabilities(&capabilities)
    }

    /// The palette rows for the typed text: commands that can run here.
    ///
    /// A command whose platform, service or target is missing is left out
    /// rather than listed dimmed, so what is offered is what would act. The
    /// registry still resolves every spelling: a hidden command typed in
    /// full is refused with its reason on Enter, and its typed text and the
    /// editor are left as they were.
    pub(super) fn matching_commands_with_capabilities(
        &self,
        capabilities: &AppCapabilitySnapshot,
    ) -> Vec<CommandMatch<'_>> {
        let trimmed = self.command.trim();
        let query = trimmed.split_whitespace().next().unwrap_or_default();
        let applicable = |spec: &&'static crate::command::CommandSpec| {
            capabilities.command_availability(spec).is_available()
        };
        if trimmed.starts_with(':') {
            let mut matches = self.plugin_command_matches(trimmed);
            matches.sort_by_key(|matched| {
                (usize::from(!matched.name.starts_with(query)), matched.name)
            });
            return matches;
        }
        if query.is_empty() {
            // Nothing typed yet is a table of contents, so it lists each
            // command once under its canonical name.
            let mut commands = COMMANDS
                .iter()
                .filter(applicable)
                .map(CommandMatch::canonical)
                .collect::<Vec<_>>();
            commands.extend(self.plugin_command_matches(""));
            commands.sort_by_key(|matched| matched.name);
            return commands;
        }
        if trimmed.chars().any(char::is_whitespace)
            && let Some(spec) = resolve_command(query)
        {
            // Arguments follow a complete spelling, so the row is that
            // command or nothing: never another command that happens to
            // match the arguments as text.
            return Some(spec)
                .filter(applicable)
                .map(CommandMatch::canonical)
                .into_iter()
                .collect();
        }
        let terms = trimmed
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        let mut matches = COMMANDS
            .iter()
            .filter(applicable)
            .filter_map(|spec| {
                let matched_name = spec.names().find(|name| name.starts_with(query));
                let haystack = format!(
                    "{} {} {} {} {}",
                    spec.name,
                    spec.aliases.join(" "),
                    spec.usage,
                    spec.description,
                    spec.category().label()
                )
                .to_lowercase();
                (matched_name.is_some() || terms.iter().all(|term| haystack.contains(term))).then(
                    || {
                        matched_name.map_or_else(
                            || CommandMatch::canonical(spec),
                            |name| CommandMatch::new(spec, name),
                        )
                    },
                )
            })
            .collect::<Vec<_>>();
        // Exact names and aliases outrank prefixes, even when the displayed
        // spelling is canonical (e.g. `t` displays `terminal`). Prefixes in
        // turn outrank matches found only in descriptions or other metadata.
        matches.extend(self.plugin_command_matches(trimmed));
        matches.sort_by_key(|matched| {
            let exact = matched.name == query
                || matched.spec.name == query
                || matched.spec.aliases.contains(&query);
            (!exact, !matched.name.starts_with(query))
        });
        matches
    }

    /// Files and directories matching the argument of a path-valued command.
    ///
    /// `None` means the palette is still completing command names. `Some`
    /// means a path argument owns the rows, including when no entry matches.
    pub fn matching_path_hints(&self) -> Option<Vec<PathHint>> {
        let command_len = self.command.chars().count();
        let cursor_at_end = self.command_cursor == command_len;
        let cursor_before_closing_quote = self.command_cursor + 1 == command_len
            && self
                .command
                .chars()
                .last()
                .is_some_and(|character| matches!(character, '\'' | '"'));
        if !cursor_at_end && !cursor_before_closing_quote {
            return None;
        }
        let (name, argument) = self.command.split_once(char::is_whitespace)?;
        let spec = resolve_command(name)?;
        if !matches!(
            spec.arguments,
            CommandArguments::Required(ArgumentKind::Path)
                | CommandArguments::Optional(ArgumentKind::Path)
        ) {
            return None;
        }
        // A command that cannot run here offers no argument rows either:
        // Enter explains why, as it does for the command's own row.
        if !self
            .command_capabilities()
            .command_availability(spec)
            .is_available()
        {
            return None;
        }
        Some(self.path_hints_for(argument))
    }

    /// Files and directories matching one typed path, wherever it was typed.
    ///
    /// Shared by the palette's path arguments and by the finder-path prompt,
    /// so both spell `~`, a relative path, and a trailing separator the same
    /// way and bound their rows the same way.
    fn path_hints_for(&self, argument: &str) -> Vec<PathHint> {
        let argument = argument.trim_start();
        let raw = unclosed_or_complete_quoted_path(argument);
        self.path_hints_for_raw(raw, &self.working_directory, true)
    }

    /// Plugin fields contain literal paths, without palette quoting or home expansion.
    pub(super) fn literal_path_hints(&self, raw: &str) -> Vec<PathHint> {
        self.path_hints_for_raw(raw, &self.project_root, false)
    }

    /// Whether Enter over visible path hints should accept the highlighted
    /// row, as Tab does, rather than submit the typed text.
    ///
    /// A typed path that already names an entry is taken as meant, so Enter
    /// submits it; anything else is an unfinished prefix, and Enter finishes
    /// it. One rule serves every path prompt, and Enter can still submit a
    /// directory whose children are showing as hints. The cost is a new name
    /// that prefixes an existing one: `:w notes` beside `notes.md` completes
    /// to `notes.md`. Hints follow only a cursor at the end of the line, so
    /// Left then Enter submits the shorter name as typed.
    fn enter_accepts_path_hint(&self, raw: &str, root: &Path, expand_home: bool) -> bool {
        if raw.is_empty() {
            return false;
        }
        let typed = PathBuf::from(raw);
        let expanded = if expand_home {
            expand_home_path(typed, self.home_directory.as_deref())
        } else {
            typed
        };
        let path = if expanded.is_absolute() {
            expanded
        } else {
            root.join(expanded)
        };
        // Not `exists`: a dangling symbolic link is still an entry by that name.
        std::fs::symlink_metadata(path).is_err()
    }

    /// Whether Enter in the palette should accept its highlighted path hint,
    /// given the rows [`Self::matching_path_hints`] offers.
    pub(super) fn palette_enter_accepts_path_hint(&self, hints: &[PathHint]) -> bool {
        if self.command_selection >= hints.len() {
            return false;
        }
        let Some((_, argument)) = self.command.split_once(char::is_whitespace) else {
            return false;
        };
        let raw = unclosed_or_complete_quoted_path(argument.trim_start());
        self.enter_accepts_path_hint(raw, &self.working_directory, true)
    }

    /// Whether Enter in the finder-path prompt should accept its highlighted
    /// row, given the rows [`Self::finder_path_hints`] offers.
    pub(super) fn finder_enter_accepts_path_hint(&self, hints: &[PathHint]) -> bool {
        self.command_selection < hints.len()
            && self.enter_accepts_path_hint(
                unclosed_or_complete_quoted_path(self.command.trim_start()),
                &self.working_directory,
                true,
            )
    }

    /// Whether Enter in a plugin field should accept its highlighted path hint.
    pub(super) fn plugin_enter_accepts_path_hint(&self, value: &str) -> bool {
        self.enter_accepts_path_hint(value, &self.project_root, false)
    }

    fn path_hints_for_raw(&self, raw: &str, root: &Path, expand_home: bool) -> Vec<PathHint> {
        let resolve = |path: PathBuf| {
            if path.is_absolute() {
                path
            } else {
                root.join(path)
            }
        };
        let separator = raw
            .chars()
            .rev()
            .find(|character| is_path_separator(*character))
            .unwrap_or(std::path::MAIN_SEPARATOR);
        if raw == "~"
            && expand_home
            && let Some(home) = &self.home_directory
        {
            return vec![PathHint {
                value: format!("~{separator}"),
                name: format!("~{separator}"),
                detail: display_path(home),
                is_directory: true,
            }];
        }

        let typed = PathBuf::from(raw);
        let expanded = if expand_home {
            expand_home_path(typed, self.home_directory.as_deref())
        } else {
            typed
        };
        let ends_in_separator = raw.ends_with(is_path_separator);
        let (directory, prefix) = if raw.is_empty() {
            (root.to_path_buf(), "")
        } else if ends_in_separator {
            (resolve(expanded), "")
        } else {
            let prefix = Path::new(raw)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(raw);
            let parent = expanded.parent().unwrap_or_else(|| Path::new(""));
            (resolve(parent.to_path_buf()), prefix)
        };

        let base_end = raw.rfind(is_path_separator).map_or(0, |index| index + 1);
        let display_base = &raw[..base_end];
        let Some(entries) = self.path_listings.borrow_mut().read(&directory) else {
            return Vec::new();
        };
        let show_hidden = self.config.editor.show_hidden_files || prefix.starts_with('.');
        // Where each row's detail column starts, resolved once: naming the
        // directory per row would ask the operating system for the working
        // directory once per row.
        let detail_base = PathBuf::from(display_path(&directory));
        // Keyed by the order the rows are shown in, so the bound below drops
        // the last row rather than whichever entries the filesystem happened
        // to return late. Reading the whole directory before bounding is what
        // lets a typed prefix find its matches in a directory larger than the
        // bound. The exact spelling is part of the key only to separate two
        // names that differ just in case.
        let mut kept = BTreeMap::<(bool, String, String), PathHint>::new();
        for entry in entries.iter() {
            let name = entry.name.as_str();
            if !name.starts_with(prefix) || (!show_hidden && name.starts_with('.')) {
                continue;
            }
            let is_directory = entry.is_directory;
            // Once the bound is full, only a name that sorts before the last
            // row kept can change the answer. The key holds the row without
            // the base every row shares, so this compares just the name.
            if kept.len() >= COMMAND_PATH_HINT_LIMIT
                && kept.last_key_value().is_some_and(|(last, _)| {
                    hint_is_not_before(name, is_directory, separator, last)
                })
            {
                continue;
            }
            let row = row_characters(name, is_directory, separator).collect::<String>();
            let folded = row.chars().flat_map(char::to_lowercase).collect::<String>();
            kept.insert(
                (!is_directory, folded, row.clone()),
                PathHint {
                    value: format!("{display_base}{row}"),
                    name: row.clone(),
                    detail: detail_base.join(name).display().to_string(),
                    is_directory,
                },
            );
            if kept.len() > COMMAND_PATH_HINT_LIMIT {
                kept.pop_last();
            }
        }
        kept.into_values().collect()
    }

    /// Files and directories matching the finder-path prompt's text.
    ///
    /// The whole prompt is the path, so there is no command name to strip and
    /// no argument gate to pass.
    pub fn finder_path_hints(&self) -> Option<Vec<PathHint>> {
        if self.command_cursor != self.command.chars().count() {
            return None;
        }
        if self.prompt_kind == PromptKind::FinderPath {
            return Some(self.path_hints_for(&self.command));
        }
        if self.prompt_kind == PromptKind::DirectoryTreeAction(super::TreePromptAction::Move) {
            let source = self.directory_tree_prompt_target.as_ref()?;
            return Some(self.path_hints_for_raw(&self.command, source.parent()?, false));
        }
        None
    }

    fn command_hint_count(&self) -> usize {
        if let Some(hints) = self.matching_plugin_hints() {
            return hints.len();
        }
        self.matching_path_hints()
            .map_or_else(|| self.matching_commands().len(), |hints| hints.len())
    }

    /// Handles one frontend-neutral input event.
    ///
    /// Literal text stays one event and one edit transaction. Macro recording
    /// stores the same raw event ordering that arrived at this boundary.
    pub fn handle_input(&mut self, input: InputEvent) -> Result<()> {
        self.discard_departed_temporary_mode();
        let previous = self.plugin_physical_input;
        self.plugin_physical_input = self.fresh_physical_approval_key(&input);
        let previous_fresh = std::mem::replace(
            &mut self.fresh_key_input,
            matches!(input, InputEvent::Key(_)) && self.macro_replay.is_none(),
        );
        let result = self.handle_frontend_input(input, true, true);
        self.fresh_key_input = previous_fresh;
        self.plugin_physical_input = previous;
        self.apply_mode_selection_extent();
        self.record_visual_mark();
        result
    }

    /// The generic list receives input only after every covering owner. Keep
    /// approval classification on that same ownership boundary.
    pub(super) fn list_input_active(&self) -> bool {
        self.list_layer_input_active() && self.list_menu_ui_owner().is_none()
    }

    pub(super) fn list_layer_input_active(&self) -> bool {
        self.macro_replay.is_none() && self.list_layer_reads_keys()
    }

    /// Whether the next key, typed or replayed, reaches the list layer.
    pub(super) fn list_layer_reads_keys(&self) -> bool {
        self.list.is_some()
            && !self.context_overlay_active()
            && self.plugins.input.is_none()
            && self.plugins.provider_reload.is_none()
            && self.plugins.provider_overwrite.is_none()
            && !self.session_inventory_open()
            && !self.session_directory_chooser_open()
            && self.merge_ui.review.is_none()
            && self.directory_tree_delete.is_none()
            && self.directory_tree_destination.is_none()
            && self.fs_confirmation.is_none()
            && self.directory_reload_confirmation.is_none()
            && self.file_reload_confirmation.is_none()
            && self.git_discard_confirmation.is_none()
            && self.git_stash_confirmation.is_none()
            && self.git_branch_switch.is_none()
            && self.git_branch_deletion.is_none()
            && self.git_pull_rebase.is_none()
            && self.git_worktree_removal.is_none()
            && self.list_close.is_none()
            && self.buffer_discard_confirmation.is_none()
            && self.context_action_menu.is_none()
            && self.program_action_menu.is_none()
            && self.path_action_menu.is_none()
            && self.path_popup.is_none()
            && self.picker.is_none()
    }

    pub(super) fn fresh_physical_approval_key(&self, input: &InputEvent) -> bool {
        let InputEvent::Key(key) = input else {
            return false;
        };
        let plain_enter = key.code == KeyCode::Enter && key.modifiers.is_empty();
        if self.list_input_active() {
            return match self.list_input_action(*key) {
                Some(super::language_workflows::ListInputAction::Binding {
                    binding,
                    registry_key,
                }) if binding.can_start_with(EditorCommand::ListAccept) => {
                    plain_enter
                        || self
                            .keymap
                            .list_key_is_configured(self.list_binding_scope(), registry_key)
                }
                _ => false,
            };
        }

        if self.mode == Mode::Command
            && !self.has_input_overlay()
            && !self.context_overlay_active()
            && self.jump.is_none()
            && self.macro_replay.is_none()
            && !self.session_inventory_open()
            && !self.session_directory_chooser_open()
        {
            use crate::keymap::ui::Action;
            let owner = self.prompt_ui_owner();
            self.keymap.ui().lookup(owner, *key) == Some(Action::Accept)
                && (plain_enter
                    || self
                        .keymap
                        .ui()
                        .explicitly_configured(owner, Action::Accept))
        } else {
            plain_enter
        }
    }

    /// Applies an operating-system key repeat through the ordinary input
    /// lifecycle while withholding one-shot approval authority. Repeats still
    /// invalidate captured foreground state and retain normal motion/count
    /// behavior, but cannot accept a native confirmation or handoff.
    pub(crate) fn handle_repeated_input(&mut self, input: InputEvent) -> Result<()> {
        let repeated_enter = matches!(
            input,
            InputEvent::Key(KeyStroke {
                code: KeyCode::Enter,
                modifiers: Modifiers::NONE,
            })
        );
        let repeated_context_accept =
            matches!(&input, InputEvent::Key(key) if self.context_accept_key(*key));
        let provider_owner = self.provider_ui_owner();
        let repeated_provider_accept =
            matches!(&input, InputEvent::Key(key) if self.provider_repeat_suppressed(*key));
        let plugin_owned = !self.context_overlay_active()
            && provider_owner.is_none()
            && self.macro_replay.is_none()
            && self.plugins.input.is_some();
        let approval = if self.context_overlay_active() {
            !repeated_context_accept
        } else if provider_owner.is_some() {
            !repeated_provider_accept
        } else {
            !repeated_enter
        };
        let previous = self.plugin_physical_input;
        self.plugin_physical_input = false;
        let previous_fresh = std::mem::replace(&mut self.fresh_key_input, false);
        let result = self.handle_frontend_input(input, approval, false);
        self.fresh_key_input = previous_fresh;
        self.plugin_physical_input = previous;
        if result.is_ok() && repeated_provider_accept {
            match provider_owner {
                Some(crate::keymap::ui::Owner::ProviderReload) => {
                    self.retain_provider_reload_after_repeat()
                }
                Some(crate::keymap::ui::Owner::ProviderOverwrite) => {
                    self.retain_provider_overwrite_after_repeat()
                }
                _ => {}
            }
        } else if result.is_ok() && provider_owner.is_none() && !plugin_owned && repeated_enter {
            // The repeat invalidated every earlier invocation, but this
            // retained surface still belongs to the same visible interaction.
            // A later fresh acceptance must be able to approve it.
            if let Some(surface) = self.plugins.input.as_mut() {
                surface.context.foreground = self.plugins.foreground_generation;
            }
            self.retain_provider_reload_after_repeat();
            self.retain_provider_overwrite_after_repeat();
        }
        result
    }

    fn handle_frontend_input(
        &mut self,
        input: InputEvent,
        approval: bool,
        fresh: bool,
    ) -> Result<()> {
        self.settle_one_command_mode();
        let result = self.handle_frontend_input_owned(input, approval, fresh);
        self.settle_one_command_mode();
        result
    }

    fn handle_frontend_input_owned(
        &mut self,
        input: InputEvent,
        approval: bool,
        fresh: bool,
    ) -> Result<()> {
        if !matches!(input, InputEvent::Pointer(_)) {
            self.refused_repeat = false;
        }
        if self.pane_resize.is_some() || self.placement_preview.is_some() {
            return self.handle_input_inner(input, false);
        }
        if self.context_overlay_active() {
            self.handle_context_input(input, approval);
            return Ok(());
        }
        self.cancel_plugin_validation_intent();
        let reload_owned_input = self.plugins.provider_reload.is_some();
        self.sync_provider_reload();
        let overwrite_owned_input = self.plugins.provider_overwrite.is_some();
        self.sync_provider_overwrite();
        self.sync_plugin_input();
        if !matches!(input, InputEvent::Pointer(_)) {
            self.prompt_input_error = None;
            self.plugins.foreground_generation += 1;
            self.cancel_pointer_drag_preserving_pane_release();
        }
        if self.macro_replay.is_some() {
            if matches!(&input, InputEvent::Key(key) if self.keymap.ui().lookup(
                crate::keymap::ui::Owner::MacroReplay, *key,
            ) == Some(crate::keymap::ui::Action::Cancel))
            {
                self.cancel_macro_replay();
            } else {
                self.macro_replay_progress_status();
            }
            return Ok(());
        }
        if reload_owned_input && self.plugins.provider_reload.is_some() {
            self.last_interaction = Instant::now();
            if approval {
                self.handle_provider_reload_input(input);
            }
            return Ok(());
        }
        if overwrite_owned_input && self.plugins.provider_overwrite.is_some() {
            self.last_interaction = Instant::now();
            if approval {
                self.handle_provider_overwrite_input(input);
            }
            return Ok(());
        }
        // A stale surface no longer owns ordinary editor input. Keep its
        // original ownership latched so the same event cannot approve another
        // surface that replaced it (or enter a newly started macro).
        if (reload_owned_input || overwrite_owned_input) && self.plugin_has_input_surface() {
            self.last_interaction = Instant::now();
            return Ok(());
        }
        if self.plugins.input.is_some() {
            self.last_interaction = Instant::now();
            let previous = self.plugin_physical_input;
            self.handle_plugin_input(input, fresh);
            self.plugin_physical_input = previous;
            return Ok(());
        }
        if self.list_close.is_some() && !fresh {
            return Ok(());
        }
        // Dropped here, a repeat is not recorded either, for a macro to accept.
        if !fresh && matches!(&input, InputEvent::Key(key) if self.key_accepts_decision(*key)) {
            // The tree asks its question on the interaction line.
            self.refused_repeat = self.tree_interaction().is_none();
            return Ok(());
        }
        self.handle_input_inner(input, false)
    }

    pub(super) fn handle_replayed_input(&mut self, input: InputEvent) -> Result<()> {
        if self.context_overlay_active() || self.list_close.is_some() {
            return Ok(());
        }
        self.prompt_input_error = None;
        self.refused_repeat = false;
        if self.plugins.provider_reload.is_some()
            || self.plugins.provider_overwrite.is_some()
            || self.plugins.input.is_some()
        {
            self.cancel_plugin_validation_intent();
            return Ok(());
        }
        let previous_fresh = std::mem::replace(&mut self.fresh_key_input, false);
        let result = self.handle_input_inner(input, true);
        self.fresh_key_input = previous_fresh;
        // Macros and `.` leave Visual areas for `gv` as typed keys do.
        self.record_visual_mark();
        result
    }

    fn handle_input_inner(&mut self, input: InputEvent, replaying: bool) -> Result<()> {
        if self.describe_key.is_some() {
            self.capture_described_input(input);
            self.settle_one_command_mode();
            return Ok(());
        }
        if !matches!(input, InputEvent::Pointer(_)) {
            self.begin_one_command_input();
        }
        // Something else closed the prompt a program was waiting for, such as
        // a file opened from outside. The program may not claim this input.
        if self.prompt_continuation.is_some() && self.mode != Mode::Command {
            self.reset_program_input();
        }
        self.settle_mode_selection_extent();
        self.begin_change_input(&input);
        self.capturing_change_input = true;
        let from_prompt = self.mode == Mode::Command && self.prompt_continuation.is_none();
        let result = self.with_selection_action(|app| {
            let result = app.handle_input_action(input, replaying);
            // A prompt's command may finish later, so its rows stay until the
            // next input. A program that waited for the prompt has run.
            if !from_prompt {
                app.settle_mode_selection_extent();
            }
            result
        });
        self.capturing_change_input = false;
        self.settle_one_command_mode();
        self.finish_change_input(result.is_ok());
        result
    }

    fn handle_input_action(&mut self, input: InputEvent, replaying: bool) -> Result<()> {
        // A selected-line request belongs to the exact interaction state that
        // produced it. Later keyboard or text intent makes that selection
        // stale even when it did not edit the buffer.
        let overlay_owns_input = self.has_input_overlay();
        let interactive = !matches!(input, InputEvent::Pointer(_));
        let previous_action = self.active_action_id;
        if interactive {
            let action = self.next_action_id;
            self.next_action_id = self.next_action_id.wrapping_add(1).max(1);
            self.active_action_id = Some(action);
            self.invalidate_all_partial_guards();
            // Filtering and navigating an open popup continue the command
            // that opened it. Keep teaching that command until input returns
            // to the editor; background notifications never replace it.
            if !overlay_owns_input {
                self.action_feedback = None;
            }
            // Something other than a key has closed the prompt.
            if self.mode != Mode::Command {
                self.reason_after_prompt = None;
            }
        }
        self.last_interaction = Instant::now();
        self.status_error = false;
        let recording_before = self.recording_macro;
        let recordable = !matches!(input, InputEvent::Pointer(_));
        let recorded_input = input.clone();
        let result = if self.placement_preview.is_some() {
            self.handle_placement_input(input);
            Ok(())
        } else if self.pane_resize.is_some() {
            self.handle_resize_input(input);
            Ok(())
        } else {
            match input {
                InputEvent::Key(key) => {
                    let asking = self.confirmation_asks_for_itself();
                    let reported = self.status_revision;
                    let result = self.handle_key_stroke(key);
                    // The key has answered the question, and says what came
                    // of it. The question left nothing on the message line.
                    if asking
                        && self.status_revision != reported
                        && !self.confirmation_asks_for_itself()
                    {
                        self.report_input_feedback();
                    }
                    result
                }
                InputEvent::Text(text) => self.handle_text(&text),
                InputEvent::ClipboardPaste => {
                    if self.jump.take().is_some() {
                        self.status("jump cancelled");
                        self.report_input_feedback();
                    } else if !overlay_owns_input
                        && self.active_terminal().is_none()
                        && self.mode != Mode::Command
                    {
                        self.reset_program_input();
                        // Native paste is a semantic input, independent of key
                        // remapping. Its explicit tail matches the preset roles.
                        let normal_tail = self.uses_modal_input();
                        if !normal_tail || self.require_editing_role(Mode::Normal) {
                            self.execute_editor_command(EditorCommand::ClipboardPaste)?;
                            if normal_tail && !self.status_error && !self.sequence_halted {
                                self.set_editing_role(Mode::Normal);
                                self.normalize_buffer(self.active().buffer);
                            }
                        }
                    }
                    Ok(())
                }
                InputEvent::Pointer(_) => Ok(()),
            }
        };
        if result.is_ok() {
            self.retire_detached_ephemeral_buffers();
            if !overlay_owns_input {
                self.note_destination_activation();
            }
            self.refresh_navigator();
        }
        if result.is_ok()
            && recordable
            && !replaying
            && let Some(register) = recording_before
            && self.recording_macro == Some(register)
        {
            self.macro_staging.push(recorded_input);
            // An unresolved sequence may yet turn out to be the one that stops
            // the recording, so it only joins the macro once it has resolved
            // into something else.
            if self.grammar.pending_sequence().is_empty() {
                let staged = std::mem::take(&mut self.macro_staging);
                self.macros.entry(register).or_default().extend(staged);
            }
        }
        if result.is_ok() {
            self.reconcile_tutorial();
        }
        self.show_reason_after_prompt();
        self.active_action_id = previous_action;
        result
    }

    /// Convenience entry point for embedders and tests producing one key.
    pub fn handle_key(&mut self, key: KeyStroke) -> Result<()> {
        self.handle_input(key.into())
    }

    /// Applies one owned pointer event through the exact fold/wrap projection
    /// that produced the visible frame.
    ///
    /// A future frontend can supply the same [`PreparedView`] without knowing
    /// anything about terminal cells or Crossterm event types.
    pub fn handle_pointer(&mut self, event: PointerEvent, view: &PreparedView) -> Result<()> {
        self.handle_pointer_repeated(event, view, 1).map(|_| ())
    }

    /// Applies a bounded run of identical wheel events. Frontends use this to
    /// preserve scroll distance while avoiding one transport and PTY queue
    /// operation per physical wheel report.
    pub fn handle_pointer_repeated(
        &mut self,
        event: PointerEvent,
        view: &PreparedView,
        repetitions: u16,
    ) -> Result<PointerOutcome> {
        self.exclude_change_unit();
        if self.pane_resize.is_some() || self.placement_preview.is_some() {
            return Ok(PointerOutcome::Unchanged);
        }
        use crate::keymap::pointer_actions::{Action as PointerAction, Trigger};
        let bindings = self.keymap.pointer().clone();
        let press = |action| bindings.press(action, event);
        let scroll = bindings.wheel(event);
        if let Some(button) = self.pointer_link_pressed {
            match event.kind {
                PointerEventKind::Up(released) if released == button => {
                    self.pointer_link_pressed = None;
                    return Ok(PointerOutcome::Unchanged);
                }
                PointerEventKind::Drag(pressed) if pressed == button => {
                    return Ok(PointerOutcome::Unchanged);
                }
                PointerEventKind::Drag(_) | PointerEventKind::Up(_)
                    if button != crate::input::PointerButton::Left =>
                {
                    return Ok(PointerOutcome::Unchanged);
                }
                PointerEventKind::Down(pressed)
                    if button != crate::input::PointerButton::Left || pressed == button =>
                {
                    self.pointer_link_pressed = None
                }
                _ => {}
            }
        }
        if self.context_overlay_active() {
            return Ok(PointerOutcome::Unchanged);
        }
        self.cancel_plugin_validation_intent();
        let reload_owned_input = self.plugins.provider_reload.is_some();
        self.sync_provider_reload();
        let overwrite_owned_input = self.plugins.provider_overwrite.is_some();
        self.sync_provider_overwrite();
        if overwrite_owned_input || reload_owned_input {
            return Ok(PointerOutcome::Unchanged);
        }
        if self.macro_replay.is_some() {
            return Ok(PointerOutcome::Unchanged);
        }
        if self.consume_cancelled_pane_pointer(event) {
            return Ok(PointerOutcome::Unchanged);
        }
        if event.kind == PointerEventKind::Moved && self.pointer_pane_drag_active() {
            return Ok(PointerOutcome::Unchanged);
        }
        // Crossterm's mouse capture includes passive any-motion events. They
        // carry no editor intent and must not clear status, hints, or trigger
        // any semantic work when this owned boundary is used by another
        // frontend.
        if event.kind == PointerEventKind::Moved {
            if !pointer_pane(view, event.column, event.row).is_some_and(|id| self.is_floating(id))
                && view.tree_area.is_some_and(|area| {
                    event.column >= area.x
                        && event.column < area.x.saturating_add(area.width)
                        && event.row >= area.y
                        && event.row < area.y.saturating_add(area.height)
                })
            {
                return Ok(PointerOutcome::Unchanged);
            }
            self.forward_terminal_pointer(event, view, 1);
            return Ok(PointerOutcome::Unchanged);
        }
        self.plugins.foreground_generation += 1;
        if !self.pointer_drag_matches(event) {
            self.pointer_autoscroll = None;
        }
        // Any press ends a pending tree double click; only a second press on
        // the same tree entry below gets to complete it.
        let previous_tree_click = if matches!(event.kind, PointerEventKind::Down(_)) {
            self.cancel_pointer_drag();
            self.directory_tree_click.take()
        } else {
            None
        };
        self.last_interaction = Instant::now();
        if self.mode == Mode::Command || self.has_input_overlay() {
            self.invalidate_all_partial_guards();
            self.status_error = false;
            self.pointer_drag = None;
            return Ok(PointerOutcome::Changed);
        }
        if self.handle_floating_pointer(event, view) {
            return Ok(PointerOutcome::Changed);
        }
        if matches!(self.pointer_drag, Some(PointerDrag::DirectoryTreeResize)) {
            match event.kind {
                PointerEventKind::Drag(_) if self.pointer_drag_matches(event) => self.resize_tree(
                    i32::from(event.column) - i32::from(view.geometry.editor.x) + 1,
                    view.geometry.editor.width,
                ),
                PointerEventKind::Up(_) => {
                    self.release_pointer_drag(event);
                }
                _ => {}
            }
            return Ok(PointerOutcome::Changed);
        }
        // A captured pane drag owns its release even over the directory sidebar.
        if matches!(self.pointer_drag, Some(PointerDrag::MovePane { .. }))
            && self.handle_pane_drag(event, view)
        {
            self.invalidate_all_partial_guards();
            return Ok(PointerOutcome::Changed);
        }
        if let Some(area) = view.tree_area
            && !pointer_pane(view, event.column, event.row).is_some_and(|id| self.is_floating(id))
            && event.column >= area.x
            && event.column < area.x.saturating_add(area.width)
            && event.row >= area.y
            && event.row < area.y.saturating_add(area.height)
        {
            if self.jump.take().is_some() {
                self.status("jump cancelled");
                self.report_input_feedback();
            }
            match event.kind {
                PointerEventKind::Down(button)
                    if press(PointerAction::TreeResize)
                        || press(PointerAction::TreeSelect)
                        || bindings.matches(
                            PointerAction::TreeOpen,
                            Trigger::double_click(button),
                            event.modifiers,
                        ) =>
                {
                    if press(PointerAction::TreeResize)
                        && event.column == area.x.saturating_add(area.width).saturating_sub(1)
                    {
                        self.begin_pointer_drag(PointerDrag::DirectoryTreeResize, button);
                        return Ok(PointerOutcome::Changed);
                    }
                    if !press(PointerAction::TreeSelect)
                        && !bindings.matches(
                            PointerAction::TreeOpen,
                            Trigger::double_click(button),
                            event.modifiers,
                        )
                    {
                        return Ok(PointerOutcome::Unchanged);
                    }
                    if event.row <= area.y {
                        return Ok(PointerOutcome::Unchanged);
                    }
                    // As outside the tree, a press cancels any pending
                    // prefix, which would otherwise outlive a double click.
                    self.reset_program_input();
                    let row = usize::from(event.row.saturating_sub(area.y.saturating_add(1)));
                    let mut double_click = false;
                    if let Some(selected) = view.tree_rows.get(row) {
                        let now = self.last_interaction;
                        double_click = bindings.matches(
                            PointerAction::TreeOpen,
                            Trigger::double_click(button),
                            event.modifiers,
                        ) && previous_tree_click.is_some_and(
                            |(path, at, previous_button, previous_bindings)| {
                                &path == selected
                                    && previous_button == button
                                    && previous_bindings == bindings
                                    && now.saturating_duration_since(at)
                                        <= TREE_DOUBLE_CLICK_INTERVAL
                            },
                        );
                        if press(PointerAction::TreeSelect) || double_click {
                            self.directory_tree.selected = selected.clone();
                        }
                        // A third press starts a new pair rather than
                        // toggling a directory straight back.
                        if !double_click {
                            self.directory_tree_click =
                                Some((selected.clone(), now, button, bindings.clone()));
                        }
                    }
                    if press(PointerAction::TreeSelect) || double_click {
                        self.enter_directory_tree();
                    }
                    if double_click {
                        // Reported here rather than returned: a persistent
                        // host publishes no frame for a failed pointer event,
                        // and opening a file can fail where selecting cannot.
                        if self.directory_tree.kind(&self.directory_tree.selected)
                            == Some(crate::fs_plan::EntryKind::Directory)
                        {
                            self.directory_tree.toggle_selected(
                                self.directory_tree
                                    .show_hidden(self.config.editor.show_hidden_files),
                            );
                        } else if let Err(error) =
                            self.execute_editor_command(EditorCommand::DirectoryTreeOpen)
                        {
                            self.action_failed(error.to_string());
                        }
                        // The bookkeeping `handle_input` does after a key that
                        // may have opened a buffer.
                        self.retire_detached_ephemeral_buffers();
                        self.note_destination_activation();
                        self.refresh_navigator();
                    }
                }
                _ if scroll == Some(PointerAction::ScrollUp) => self
                    .directory_tree
                    .select_relative(-3 * isize::try_from(repetitions).unwrap_or(isize::MAX / 3)),
                _ if scroll == Some(PointerAction::ScrollDown) => self
                    .directory_tree
                    .select_relative(3 * isize::try_from(repetitions).unwrap_or(isize::MAX / 3)),
                _ => {}
            }
            return Ok(PointerOutcome::Changed);
        }
        if self.handle_pane_drag(event, view) {
            self.invalidate_all_partial_guards();
            self.status_error = false;
            return Ok(PointerOutcome::Changed);
        }
        // A native preview owns its visible surface independently of source
        // selection or link bindings. Its border still belongs to pane resizing.
        if self.native_media
            && press(PointerAction::PreviewSelect)
            && !(press(PointerAction::Resize)
                && pointer_resize_pair(view, event.column, event.row).is_some())
            && let Some(pane_id) = pointer_pane(view, event.column, event.row)
            && view.pane(pane_id).is_some_and(|pane| {
                event.column >= pane.body.x
                    && event.column < pane.body.x.saturating_add(pane.body.width)
                    && event.row >= pane.body.y
                    && event.row < pane.body.y.saturating_add(pane.body.height)
            })
            && self
                .document_previews
                .get(&pane_id)
                .is_some_and(|preview| preview.source == self.panes[&pane_id].buffer)
        {
            self.invalidate_all_partial_guards();
            self.cancel_program_on_focus_change(pane_id);
            self.reset_program_input();
            self.jump = None;
            self.activate_pane_from_pointer(pane_id);
            self.pointer_drag = None;
            return Ok(PointerOutcome::Changed);
        }
        if self.native_media && press(PointerAction::OpenLink) {
            let PointerEventKind::Down(button) = event.kind else {
                unreachable!("link press")
            };
            self.pointer_link_pressed = Some(button);
            let operand_pane = self.grammar.awaiting_character().map(|_| self.active_pane);
            if operand_pane.is_some() {
                self.active_mut().program_owner = None;
                self.active_mut().program_selection_origin = None;
            }
            self.invalidate_all_partial_guards();
            self.reset_program_input();
            self.jump = None;
            self.status_error = false;
            // A followed link is a completed action like `gf`, so it gets its
            // own echo identity: a browser launch that finishes later updates
            // this click's interaction line rather than an older key's.
            let previous_action = self.active_action_id;
            self.active_action_id = Some(self.next_action_id);
            self.next_action_id = self.next_action_id.wrapping_add(1).max(1);
            let state = CommandState::capture(self);
            let attempted = self.open_pointer_link(event, view).unwrap_or_else(|error| {
                // Navigation can fail after moving focus; publish that state
                // and its error just as a directory-tree double click does.
                self.action_failed(error.to_string());
                true
            });
            if attempted {
                let outcome = state.outcome(self, CommandOutcomeHint::Infer);
                let spelling = if bindings.is_default(PointerAction::OpenLink) {
                    if cfg!(target_os = "macos") {
                        "Cmd-left-click".to_owned()
                    } else {
                        "Ctrl-left-click".to_owned()
                    }
                } else {
                    bindings.label(PointerAction::OpenLink)
                };
                self.action_feedback = None;
                self.report_completed_action(
                    &spelling,
                    "Open the file or web link under the pointer",
                    outcome,
                );
            }
            self.active_action_id = previous_action;
            if operand_pane.is_some_and(|pane| pane != self.active_pane) {
                self.report_program_focus_cancellation();
            }
            self.retire_detached_ephemeral_buffers();
            self.note_destination_activation();
            self.refresh_navigator();
            return Ok(PointerOutcome::Changed);
        }
        let active_pane = self.active_pane;
        let selection_drag = self.pointer_drag.is_some()
            && matches!(
                event.kind,
                PointerEventKind::Drag(_) | PointerEventKind::Up(_)
            );
        if !selection_drag && self.forward_terminal_pointer(event, view, repetitions) {
            return Ok(if self.active_pane != active_pane {
                self.invalidate_all_partial_guards();
                self.status_error = false;
                PointerOutcome::Changed
            } else {
                PointerOutcome::Unchanged
            });
        }
        self.invalidate_all_partial_guards();
        self.status_error = false;
        if press(PointerAction::SessionActivate)
            && let Some(strip) = &view.session_strip
            && event.row.checked_add(1) == Some(view.geometry.editor.y)
            && event.column >= view.geometry.editor.x
        {
            if self.jump.take().is_some() {
                self.status("jump cancelled");
                self.report_input_feedback();
            }
            self.reset_program_input();
            self.pointer_drag = None;
            let column = usize::from(event.column - view.geometry.editor.x);
            if let Some(label) = strip
                .snapshot
                .layout(view.geometry.editor.width)
                .entries
                .iter()
                .find(|label| label.cells.contains(&column))
                && let Some(selection) = strip.targets.get(label.index)
                && {
                    #[cfg(windows)]
                    {
                        self.current_native_publication.as_ref() != Some(selection)
                    }
                    #[cfg(not(windows))]
                    {
                        selection.project_root() != self.project_root
                    }
                }
                && self.request_selected_workspace_switch(selection.clone())
            {
                self.workspace_switch.as_mut().unwrap().running_only = true;
            }
            return Ok(PointerOutcome::Changed);
        }
        if press(PointerAction::Resize)
            && !pointer_pane(view, event.column, event.row).is_some_and(|id| self.is_floating(id))
            && let Some((first, second, axis)) = pointer_resize_pair(view, event.column, event.row)
        {
            if self.jump.take().is_some() {
                self.status("jump cancelled");
                self.report_input_feedback();
            }
            self.reset_program_input();
            let PointerEventKind::Down(button) = event.kind else {
                unreachable!("resize press")
            };
            self.begin_pointer_drag(
                PointerDrag::Resize {
                    first,
                    second,
                    axis,
                    last_column: event.column,
                    last_row: event.row,
                },
                button,
            );
            return Ok(PointerOutcome::Changed);
        }

        match event.kind {
            PointerEventKind::Down(button)
                if (press(PointerAction::Select) || press(PointerAction::Extend))
                    && !(press(PointerAction::Copy)
                        && self.pointer_over_active_selection(view, event.column, event.row)) =>
            {
                if self.jump.take().is_some() {
                    self.status("jump cancelled");
                    self.report_input_feedback();
                }
                let Some(pane_id) = pointer_pane(view, event.column, event.row) else {
                    self.reset_program_input();
                    self.pointer_drag = None;
                    return Ok(PointerOutcome::Changed);
                };
                self.cancel_program_on_focus_change(pane_id);
                self.reset_program_input();
                self.activate_pane_from_pointer(pane_id);
                // Native preview clicks focus the pane without placing a caret
                // in the source text hidden underneath its document surface.
                if self.native_media
                    && self
                        .document_previews
                        .get(&pane_id)
                        .is_some_and(|preview| preview.source == self.panes[&pane_id].buffer)
                {
                    self.pointer_drag = None;
                    return Ok(PointerOutcome::Changed);
                }
                if let Some(terminal) = self.terminal_of_pane(pane_id) {
                    // Live cells still belong to the child. Once review has
                    // captured them, however, they are an immutable
                    // Runyte-owned surface and accept the same character-cell
                    // selection gesture as a document.
                    let body = view.pane(pane_id).unwrap().body;
                    if !rect_contains(body, event.column, event.row) {
                        self.pointer_drag = None;
                        return Ok(PointerOutcome::Changed);
                    }
                    let rows = usize::from(body.height);
                    let screen_row = usize::from(event.row - body.y);
                    let screen_column = usize::from(event.column - body.x);
                    let extend = press(PointerAction::Extend);
                    let Some(offset) = self.terminals.get(terminal).and_then(|session| {
                        session.review_offset_at_view_cell(rows, screen_row, screen_column)
                    }) else {
                        self.pointer_drag = None;
                        return Ok(PointerOutcome::Changed);
                    };
                    let anchor = if extend {
                        self.terminals
                            .get(terminal)
                            .and_then(|session| session.review_selection_anchor())
                            .unwrap_or(offset)
                    } else {
                        offset
                    };
                    // Recorded once the gesture ends, as a document drag is.
                    self.selection_drag_origin = self.capture_selection_origin();
                    if let Some(session) = self.terminals.get_mut(terminal) {
                        session.set_review_selection(anchor, offset);
                    }
                    self.begin_pointer_drag(
                        PointerDrag::TerminalSelection {
                            pane: pane_id,
                            terminal,
                            anchor,
                        },
                        button,
                    );
                    self.set_editing_role(if anchor == offset {
                        Mode::Normal
                    } else {
                        Mode::Select
                    });
                    self.dismiss_popups();
                    return Ok(PointerOutcome::Changed);
                }
                // Focus has already settled, so this mode is the one the
                // press leaves behind. A Shift-click is extending a selection
                // rather than placing an Insert caret, so its head addresses a
                // character even when the pane was in Insert mode.
                let extend = press(PointerAction::Extend);
                let insert = self.accepts_text_input() && !extend;
                let Some(offset) =
                    self.pointer_offset(view, pane_id, event.column, event.row, insert)
                else {
                    self.pointer_drag = None;
                    return Ok(PointerOutcome::Changed);
                };
                self.selection_drag_origin = self.capture_selection_origin();
                let previous_mode = self.mode;
                let previous_binding_mode = self.binding_mode_name();
                let previous_accepts_text = self.accepts_text_input();
                let previous_overwrites = self.overwrites_text_input();
                let anchor = if extend {
                    self.pointer_anchor(pane_id)
                } else {
                    offset
                };
                let (selection, semantics) = self.pointer_selection(anchor, offset);
                let pane = self.panes.get_mut(&pane_id).unwrap();
                pane.replace_selection(selection);
                pane.mark_selection_semantics(semantics);
                let buffer_id = pane.buffer;
                self.begin_pointer_drag(
                    PointerDrag::Selection {
                        pane: pane_id,
                        buffer: buffer_id,
                        anchor,
                    },
                    button,
                );
                if extend && anchor != offset {
                    self.set_editing_role(Mode::Select);
                } else if previous_accepts_text {
                    self.restore_binding_mode(previous_mode, previous_binding_mode.as_deref());
                    if previous_overwrites {
                        self.replace_session = Some(super::ReplaceSession {
                            buffer: self.active().buffer,
                            steps: Vec::new(),
                        });
                    }
                } else if anchor == offset {
                    self.set_editing_role(Mode::Normal);
                } else {
                    self.set_editing_role(Mode::Select);
                }
                self.dismiss_popups();
            }
            PointerEventKind::Drag(_) if self.pointer_drag_matches(event) => {
                match self.pointer_drag {
                    Some(PointerDrag::Selection {
                        pane,
                        buffer,
                        anchor,
                    }) => {
                        if self
                            .panes
                            .get(&pane)
                            .is_none_or(|candidate| candidate.buffer != buffer)
                        {
                            self.pointer_drag = None;
                            return Ok(PointerOutcome::Changed);
                        }
                        // A drag builds a selection whatever mode it started in,
                        // and a selection covers characters.
                        self.update_pointer_autoscroll(event, view);
                        let Some(offset) =
                            self.pointer_drag_offset(view, pane, event.column, event.row)
                        else {
                            return Ok(PointerOutcome::Changed);
                        };
                        self.activate_pane(pane);
                        let (selection, semantics) = self.pointer_selection(anchor, offset);
                        let candidate = self.panes.get_mut(&pane).unwrap();
                        candidate.replace_selection(selection);
                        candidate.mark_selection_semantics(semantics);
                        candidate.preserve_scroll = true;
                        self.set_editing_role(if anchor == offset {
                            Mode::Normal
                        } else {
                            Mode::Select
                        });
                    }
                    Some(PointerDrag::TerminalSelection {
                        pane,
                        terminal,
                        anchor,
                    }) => {
                        if self.terminal_of_pane(pane) != Some(terminal) {
                            self.pointer_drag = None;
                            return Ok(PointerOutcome::Changed);
                        }
                        let Some(prepared) = view.pane(pane) else {
                            self.pointer_drag = None;
                            return Ok(PointerOutcome::Changed);
                        };
                        if !rect_contains(prepared.body, event.column, event.row) {
                            return Ok(PointerOutcome::Changed);
                        }
                        let screen_row = usize::from(event.row.saturating_sub(prepared.body.y));
                        let screen_column =
                            usize::from(event.column.saturating_sub(prepared.body.x));
                        let Some(offset) = self.terminals.get(terminal).and_then(|session| {
                            session.review_offset_at_view_cell(
                                usize::from(prepared.body.height),
                                screen_row,
                                screen_column,
                            )
                        }) else {
                            return Ok(PointerOutcome::Changed);
                        };
                        self.activate_pane(pane);
                        if let Some(session) = self.terminals.get_mut(terminal) {
                            session.set_review_selection(anchor, offset);
                        }
                        self.set_editing_role(if anchor == offset {
                            Mode::Normal
                        } else {
                            Mode::Select
                        });
                    }
                    Some(PointerDrag::Resize {
                        first,
                        second,
                        axis,
                        last_column,
                        last_row,
                    }) => {
                        let cells = match axis {
                            Axis::Horizontal => i32::from(event.column) - i32::from(last_column),
                            Axis::Vertical => i32::from(event.row) - i32::from(last_row),
                        };
                        let delta = cells.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                        if delta != 0 {
                            self.layout.resize_between_cells(
                                first,
                                second,
                                view.layout_area(),
                                delta,
                            );
                        }
                        self.pointer_drag = Some(PointerDrag::Resize {
                            first,
                            second,
                            axis,
                            last_column: event.column,
                            last_row: event.row,
                        });
                    }
                    Some(PointerDrag::DirectoryTreeResize) => {
                        unreachable!("tree drag is handled before pane input")
                    }
                    Some(PointerDrag::MovePane { .. }) => {
                        unreachable!("pane moves are handled before pane input")
                    }
                    None => {}
                }
            }
            PointerEventKind::Up(_) => {
                self.release_pointer_drag(event);
            }
            _ if matches!(
                scroll,
                Some(PointerAction::ScrollUp | PointerAction::ScrollDown)
            ) =>
            {
                let Some(pane) = pointer_pane(view, event.column, event.row) else {
                    return Ok(PointerOutcome::Changed);
                };
                if !self.panes.contains_key(&pane) {
                    return Ok(PointerOutcome::Changed);
                }
                // A wheel over a terminal moves its scrollback. The pane's
                // buffer is the document behind it, and scrolling that would
                // move a viewport nobody can see.
                if let Some(id) = self.terminal_of_pane(pane)
                    && let Some(session) = self.terminals.get_mut(id)
                {
                    let lines = 3usize.saturating_mul(usize::from(repetitions));
                    if scroll == Some(PointerAction::ScrollUp) {
                        session.scroll_back(lines);
                    } else {
                        session.scroll_forward(lines);
                    }
                    return Ok(PointerOutcome::Changed);
                }
                let direction = if scroll == Some(PointerAction::ScrollUp) {
                    -1
                } else {
                    1
                };
                for _ in 0..3usize.saturating_mul(usize::from(repetitions)) {
                    self.scroll_pane(pane, direction);
                }
            }
            _ if matches!(
                scroll,
                Some(PointerAction::ScrollLeft | PointerAction::ScrollRight)
            ) =>
            {
                let Some(pane) = pointer_pane(view, event.column, event.row) else {
                    return Ok(PointerOutcome::Changed);
                };
                if !self.panes.contains_key(&pane) {
                    return Ok(PointerOutcome::Changed);
                }
                let soft_wrap = self.pane_soft_wrap(pane);
                let buffer = self.panes[&pane].buffer;
                let prefix_width = self.buffers[buffer].row_prefix_width();
                let overflow = soft_wrap
                    && view.pane(pane).is_some_and(|prepared| {
                        prepared.rows.iter().any(|row| {
                            row.document_row
                                .and_then(|row| {
                                    crate::wrap::table_layout(
                                        &self.buffers[buffer],
                                        row,
                                        prepared.wrap_width,
                                        self.indentation_for(buffer).tab_width,
                                    )
                                })
                                .is_some_and(|layout| layout.width > prepared.wrap_width)
                        })
                    });
                if prefix_width > 0 || !soft_wrap || overflow {
                    let candidate = self.panes.get_mut(&pane).unwrap();
                    let columns = 3usize.saturating_mul(usize::from(repetitions));
                    if scroll == Some(PointerAction::ScrollLeft) {
                        let text_columns = columns.min(candidate.scroll_col);
                        candidate.scroll_col -= text_columns;
                        candidate.row_prefix_scroll = candidate
                            .row_prefix_scroll
                            .saturating_sub(columns - text_columns);
                    } else {
                        let prefix_columns =
                            columns.min(prefix_width.saturating_sub(candidate.row_prefix_scroll));
                        candidate.row_prefix_scroll += prefix_columns;
                        if !soft_wrap || overflow {
                            candidate.scroll_col = candidate
                                .scroll_col
                                .saturating_add(columns - prefix_columns);
                        }
                    }
                    candidate.preserve_scroll = true;
                }
            }
            PointerEventKind::Down(button) if press(PointerAction::Copy) => {
                self.pointer_drag = None;
                if !bindings.is_default(PointerAction::Copy)
                    || press(PointerAction::Select)
                    || press(PointerAction::Extend)
                {
                    self.pane_pointer_owned = true;
                    self.pane_pointer_button = Some(button);
                }
                if !self.pointer_over_active_selection(view, event.column, event.row) {
                    return Ok(PointerOutcome::Changed);
                }
                self.jump = None;
                self.reset_program_input();
                let terminal_review = self
                    .terminal_of_pane(self.active_pane)
                    .and_then(|terminal| self.terminals.get(terminal))
                    .is_some_and(|session| session.reviewing());
                let state = CommandState::capture(self);
                self.execute_editor_command(EditorCommand::ClipboardYank)?;
                let mut outcome = state.outcome(self, CommandOutcomeHint::Infer);
                if terminal_review && matches!(outcome, CommandOutcome::Status(_)) {
                    outcome = CommandOutcome::Status("yanked to system clipboard".to_owned());
                }
                self.report_completed_action(
                    &if bindings.is_default(PointerAction::Copy) {
                        "right mouse click".to_owned()
                    } else {
                        bindings.label(PointerAction::Copy)
                    },
                    "Yank to the system clipboard",
                    outcome,
                );
            }
            _ => {}
        }
        Ok(PointerOutcome::Changed)
    }

    /// Whether a pointer cell belongs to text the active surface would copy.
    ///
    /// Document selections retain their own inclusive or half-open semantics,
    /// while terminal review exposes the exact cell spans it highlights. A
    /// secondary press only invokes clipboard yank when it lands on one of
    /// those spans, so it never moves the selection it is about to copy.
    fn pointer_over_active_selection(&self, view: &PreparedView, column: u16, row: u16) -> bool {
        let Some(prepared) = view.pane(self.active_pane) else {
            return false;
        };
        if !rect_contains(prepared.body, column, row) {
            return false;
        }
        if let Some(id) = self.terminal_of_pane(self.active_pane) {
            let Some(session) = self.terminals.get(id).filter(|session| session.reviewing()) else {
                return false;
            };
            let terminal = session.view(usize::from(prepared.body.height));
            let pointer_row = usize::from(row - prepared.body.y);
            let pointer_column = usize::from(column - prepared.body.x);
            let highlighted = terminal.highlights.iter().any(|highlight| {
                matches!(
                    highlight.kind,
                    crate::terminal::TerminalHighlightKind::Selection
                        | crate::terminal::TerminalHighlightKind::ActiveMatch
                ) && highlight.row == pointer_row
                    && pointer_column >= highlight.start_column
                    && pointer_column < highlight.end_column
            });
            let caret = terminal.cursor.is_some_and(|(caret_row, caret_column)| {
                let width = terminal
                    .rows
                    .get(caret_row)
                    .and_then(|cells| cells.get(caret_column))
                    .map_or(1, |cell| usize::from(cell.width.max(1)));
                caret_row == pointer_row
                    && pointer_column >= caret_column
                    && pointer_column < caret_column.saturating_add(width)
            });
            return highlighted || caret;
        }

        let Some(offset) = self.pointer_text_offset(view, self.active_pane, column, row) else {
            return false;
        };
        let pane = self.active();
        let buffer = self.active_buffer();
        pane.selection.ranges().iter().any(|range| {
            let (from, to) = super::movement::selection_span(
                buffer,
                range,
                pane.selection_semantics(),
                pane.selection.mode_imposed_linewise(),
            );
            offset >= from && offset < to
        })
    }

    /// The buffer offset of the exact text cell under the pointer.
    ///
    /// Caret placement deliberately clamps the gutter, content margin, and
    /// blank cells after a row onto the nearest character. Selection hit
    /// testing must not: those cells carry no selection highlight and a
    /// secondary press on them is not a press on selected text.
    pub(super) fn pointer_text_offset(
        &self,
        view: &PreparedView,
        pane_id: usize,
        column: u16,
        row: u16,
    ) -> Option<Offset> {
        let pane = view.pane(pane_id)?;
        if !pane.drawable || !rect_contains(pane.body, column, row) {
            return None;
        }
        let live_pane = self.panes.get(&pane_id)?;
        if live_pane.buffer != pane.buffer_id {
            return None;
        }
        let projected = pane.rows.get(usize::from(row - pane.body.y))?;
        let document_row = projected.document_row?;
        let buffer = self.buffers.get(pane.buffer_id)?;
        let line = buffer.line_string(document_row);
        let text_x = pane.body.x.saturating_add(
            (pane.gutter_width + pane.content_indent + pane.row_prefix_width) as u16,
        );
        let screen_cell = usize::from(column.checked_sub(text_x)?);
        if let Some(index) = projected.segment.and_then(|segment| segment.table) {
            let layout = crate::wrap::table_layout(
                buffer,
                document_row,
                pane.wrap_width,
                self.indentation_for(pane.buffer_id).tab_width,
            )?;
            let scroll = if layout.width > pane.wrap_width {
                pane.scroll_col
            } else {
                0
            };
            return layout
                .visible(buffer, document_row, index, scroll, pane.wrap_width)
                .into_iter()
                .find(|atom| screen_cell >= atom.x && screen_cell < atom.x + atom.width)
                .and_then(|atom| atom.offset)
                .map(|column| buffer.line_to_offset(document_row) + column);
        }
        let segment = projected.segment;
        let (start, end, cells) = segment.map_or_else(
            || {
                let start = pane.scroll_col.min(buffer.line_len(document_row));
                let end = buffer.line_len(document_row);
                let cells = crate::wrap::cells_from_column(
                    &line,
                    start,
                    end,
                    self.indentation_for(pane.buffer_id).tab_width,
                );
                (start, end, cells)
            },
            |segment| {
                (
                    segment.start,
                    segment.end,
                    segment.end_cell.saturating_sub(segment.start_cell),
                )
            },
        );
        if screen_cell == cells {
            let offset = buffer.line_to_offset(document_row) + end;
            let final_segment =
                segment.is_none_or(|segment| segment.end == buffer.line_len(document_row));
            let caret_drawn = pane_id == self.active_pane
                && final_segment
                && cells < pane.text_width.saturating_sub(pane.row_prefix_width)
                && live_pane
                    .selection
                    .ranges()
                    .iter()
                    .any(|range| range.head == offset);
            return caret_drawn.then_some(offset);
        }
        if screen_cell > cells {
            return None;
        }
        let character = if segment.is_some() {
            crate::wrap::column_for_cell_from(
                &line,
                start,
                screen_cell,
                self.indentation_for(pane.buffer_id).tab_width,
            )
        } else {
            crate::wrap::column_for_scrolled_cell(
                &line,
                start,
                screen_cell,
                self.indentation_for(pane.buffer_id).tab_width,
            )
        }
        .min(end);
        Some(buffer.line_to_offset(document_row) + character)
    }

    /// Native link clicks use the same target resolver as `gf`, but always
    /// infer from the clicked character rather than an existing selection.
    /// Returns whether the click reached text a link could be read from.
    fn open_pointer_link(&mut self, event: PointerEvent, view: &PreparedView) -> Result<bool> {
        let Some(pane) = view
            .panes
            .iter()
            .rev()
            .find(|pane| rect_contains(pane.area, event.column, event.row))
            .filter(|pane| pane.drawable && rect_contains(pane.body, event.column, event.row))
        else {
            return Ok(false);
        };
        if self.terminal_of_pane(pane.pane_id) != pane.terminal {
            return Ok(false);
        }
        if let Some(terminal) = pane.terminal {
            let Some(session) = self.terminals.get(terminal) else {
                return Ok(false);
            };
            let target = session.navigation_target_at_view_cell(
                usize::from(pane.body.height),
                usize::from(event.row - pane.body.y),
                usize::from(event.column - pane.body.x),
            );
            let directory = session.directory().to_path_buf();
            let reviewing = session.reviewing();
            self.leave_directory_tree();
            if self.active_pane != pane.pane_id {
                self.enter_normal_mode();
                self.activate_pane(pane.pane_id);
                self.set_editing_role(if reviewing {
                    Mode::Normal
                } else {
                    Mode::Insert
                });
            }
            let result = self.open_navigation_target(target, Some(directory), true);
            if self.active_terminal().is_none()
                && self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            {
                self.enter_normal_mode();
            }
            result.map(|()| true)
        } else {
            let Some(offset) =
                self.pointer_text_offset(view, pane.pane_id, event.column, event.row)
            else {
                return Ok(false);
            };
            self.activate_pane_from_pointer(pane.pane_id);
            self.active_mut()
                .replace_selection(Selection::point(offset));
            self.goto_file_under_cursor().map(|()| true)
        }
    }

    fn forward_terminal_pointer(
        &mut self,
        event: PointerEvent,
        view: &PreparedView,
        repetitions: u16,
    ) -> bool {
        let Some(pane) = view
            .panes
            .iter()
            .rev()
            .find(|pane| rect_contains(pane.area, event.column, event.row))
            .filter(|pane| rect_contains(pane.body, event.column, event.row))
        else {
            return false;
        };
        let Some(id) = self.terminal_of_pane(pane.pane_id) else {
            return false;
        };
        let Some(session) = self.terminals.get(id) else {
            return false;
        };
        // Review is Runyte-owned immutable history. Its wheel and selection
        // gestures must not leak into the live child behind it even if that
        // child left mouse reporting enabled.
        if session.reviewing() || !session.sgr_mouse_reporting() {
            return false;
        }
        if matches!(event.kind, PointerEventKind::Down(_)) {
            self.activate_pane_from_pointer(pane.pane_id);
        }
        let column = event.column.saturating_sub(pane.body.x);
        let row = event.row.saturating_sub(pane.body.y);
        if let Some(session) = self.terminals.get_mut(id) {
            let _ = session.send_mouse_repeated(event, column, row, repetitions);
        }
        // Once the child requests pointer reports, every event inside its body
        // belongs to it even when its bounded input queue is momentarily full.
        true
    }

    /// The selection a pointer press or drag installs, given the character
    /// cell it was anchored on and the one it is over now.
    ///
    /// A pointer names a character, not a boundary between two of them, so a
    /// drag covers the pressed cell and the cell under the pointer and
    /// everything between. That is Runyte's own inclusive range model, which
    /// is why a pointer selection carries Runyte semantics rather than the
    /// half-open ones a syntax range produces.
    pub(super) fn pointer_selection(
        &self,
        anchor: Offset,
        head: Offset,
    ) -> (Selection, SelectionSemantics) {
        let selection = Selection::single(Range::new(anchor, head));
        (selection, SelectionSemantics::Runyte)
    }

    /// The character cell a Shift-click extends from.
    ///
    /// An inclusive range is anchored on a character it covers whichever way
    /// it runs, so its anchor is already a cell. A half-open syntax range keeps its
    /// anchor one past the covered character when it runs backward.
    fn pointer_anchor(&self, pane: usize) -> Offset {
        let pane = &self.panes[&pane];
        if pane.selection_semantics() == SelectionSemantics::Runyte {
            return pane.selection.primary().anchor;
        }
        self.half_open_to_inclusive(pane.selection.clone())
            .primary()
            .anchor
    }

    /// The character a pointer at `column`, `row` names in `pane_id`.
    ///
    /// `insert` carries the one difference between the two caret models the
    /// editor already has: an Insert caret may sit past the last character of
    /// a row, so that clicking the blank area beyond a line appends to it,
    /// while every other caret addresses a character and stops on the last
    /// one. Keyboard motion has always clamped this way; the pointer is given
    /// the same rule rather than a second one of its own.
    pub(super) fn pointer_offset(
        &self,
        view: &PreparedView,
        pane_id: usize,
        column: u16,
        row: u16,
        insert: bool,
    ) -> Option<Offset> {
        let pane = view.pane(pane_id)?;
        if !pane.drawable || !rect_contains(pane.body, column, row) {
            return None;
        }
        let live_pane = self.panes.get(&pane_id)?;
        if live_pane.buffer != pane.buffer_id {
            return None;
        }
        let projected = pane.rows.get(usize::from(row - pane.body.y))?;
        // Filler belongs to no line, so clicking it is like clicking the blank
        // area past the end of a buffer: it selects nothing rather than
        // silently snapping to a neighbour the person did not aim at.
        let shown_row = projected.document_row?;
        let buffer = self.buffers.get(pane.buffer_id)?;
        // An Insert caret may be put on the row after a final line break.
        let document_row = if insert {
            shown_row
        } else {
            let caret_row = buffer.offset_to_row(live_pane.head());
            shown_row.min(self.last_caret_row(buffer).max(caret_row))
        };
        let segment = projected.segment.filter(|_| document_row == shown_row);
        let line = buffer.line_string(document_row);
        // Content alignment moves the text, not the buffer, so a pointer is
        // translated back through the same indent before it names a column.
        // Anything landing in the margin names the first column of the row,
        // exactly as a click on the gutter does.
        let text_x = pane.body.x.saturating_add(
            (pane.gutter_width + pane.content_indent + pane.row_prefix_width) as u16,
        );
        let screen_cell = usize::from(column.saturating_sub(text_x));
        if let Some(index) = segment.and_then(|segment| segment.table) {
            let layout = crate::wrap::table_layout(
                buffer,
                document_row,
                pane.wrap_width,
                self.indentation_for(pane.buffer_id).tab_width,
            )?;
            let scroll = if layout.width > pane.wrap_width {
                pane.scroll_col
            } else {
                0
            };
            return layout
                .column(index, screen_cell.saturating_add(scroll), false)
                .map(|column| {
                    buffer.clamp_offset(buffer.line_to_offset(document_row) + column, insert)
                });
        }
        let start = segment
            .map(|segment| segment.start)
            .unwrap_or(pane.scroll_col);
        let column_for_cell = if segment.is_some() {
            crate::wrap::column_for_cell_from
        } else {
            crate::wrap::column_for_scrolled_cell
        };
        let mut character = column_for_cell(
            &line,
            start,
            screen_cell,
            self.indentation_for(pane.buffer_id).tab_width,
        );
        if let Some(segment) = segment {
            character = character.min(segment.end);
        }
        character = character.min(self.buffers[pane.buffer_id].line_len(document_row));
        let offset = self.buffers[pane.buffer_id].line_to_offset(document_row) + character;
        Some(self.buffers[pane.buffer_id].clamp_offset(offset, insert))
    }

    pub(super) fn cancel_program_on_focus_change(&mut self, pane: usize) {
        if pane != self.active_pane && self.grammar.awaiting_character().is_some() {
            self.reset_program_input();
            self.active_mut().program_owner = None;
            self.active_mut().program_selection_origin = None;
            self.report_program_focus_cancellation();
        }
    }

    pub(super) fn report_program_focus_cancellation(&mut self) {
        let message = "binding cancelled: pane focus changed while waiting for a character";
        if self.status_error {
            self.status.push_str("; ");
            self.status.push_str(message);
            self.status_revision = self.status_revision.wrapping_add(1);
        } else {
            self.status(message);
        }
    }

    fn handle_key_stroke(&mut self, mut key: KeyStroke) -> Result<()> {
        if self.grammar.awaiting_character().is_some()
            && self
                .active()
                .program_owner
                .as_ref()
                .is_some_and(|owner| *owner != self.program_owner())
        {
            self.reset_program_input();
            self.active_mut().program_owner = None;
            self.status("binding cancelled: its view changed while waiting for a character");
            return Ok(());
        }
        if let KeyCode::Char(character) = key.code
            && character.is_control()
            && self.has_single_line_text_input()
        {
            return self.handle_text(&character.to_string());
        }
        if self.plugins.provider_reload.is_some() || self.plugins.provider_overwrite.is_some() {
            return Ok(());
        }
        if self.session_inventory_open() {
            return self.handle_session_inventory_key(key);
        }
        if self.session_directory_chooser_open() {
            return self.handle_session_directory_key(key);
        }
        self.refresh_navigator();
        // The effective leader opens most application surfaces, so the same
        // key closes a modal overlay that already owns input. Route it through Escape
        // instead of clearing state here: settings previews, confirmations,
        // and nested action menus each retain their existing cancellation
        // semantics. Exact-text confirmations are the exception because a
        // branch or path can legitimately contain a space.
        let legacy_key = if key.canonical_for_binding() == self.keymap.leader()
            && self.space_dismisses_input_overlay()
        {
            KeyStroke::new(KeyCode::Escape, Modifiers::NONE)
        } else {
            key
        };
        if self.merge_review_reads_keys() {
            return self.handle_merge_review_key(key);
        }
        if self.directory_tree_delete.is_some() {
            self.handle_tree_delete_key(key);
            return Ok(());
        }
        if self.directory_tree_destination.is_some() {
            return self.handle_tree_destination_key(key);
        }
        if self.fs_confirmation.is_some() {
            return self.handle_fs_confirmation(key);
        }
        if self.directory_reload_confirmation.is_some() {
            return self.handle_directory_reload_confirmation(key);
        }
        if self.file_reload_confirmation.is_some() {
            return self.handle_file_reload_confirmation(key);
        }
        if self.git_discard_confirmation.is_some() {
            return self.handle_git_discard_confirmation(key);
        }
        if self.git_stash_confirmation.is_some() {
            return self.handle_git_stash_confirmation(key);
        }
        if self.git_branch_switch.is_some() {
            return self.handle_branch_switch_confirmation(key);
        }
        if self.git_branch_deletion.is_some() {
            return self.handle_branch_deletion_confirmation(key);
        }
        if self.git_pull_rebase.is_some() {
            return self.handle_pull_rebase_confirmation(key);
        }
        if self.git_worktree_removal.is_some() {
            return self.handle_worktree_removal_confirmation(key);
        }
        if self.list_close.is_some() {
            return self.handle_list_close_key(key);
        }
        if self.buffer_discard_confirmation.is_some() {
            return self.handle_buffer_discard_confirmation(key);
        }
        if self.context_action_menu.is_some() {
            return self.handle_context_action_key(key);
        }
        if self.program_action_menu.is_some() {
            return self.handle_program_action_key(key);
        }
        if self.path_action_menu.is_some() {
            return self.handle_path_action_key(key);
        }
        if self.path_popup.is_some() {
            return self.handle_path_popup_key(key);
        }
        if self.picker.is_some() {
            return self.handle_picker(key);
        }
        if self.list.is_some() {
            return self.handle_list_key(key);
        }
        key = legacy_key;
        // Live jump labels own the keyboard: every key either names a label or
        // dismisses them.
        if self.jump.is_some() {
            return self.handle_jump_labels(key);
        }
        // A hover popup is a one-shot overlay: the next keystroke dismisses it
        // and is then handled normally, so reading documentation never eats an
        // edit. Long documentation has an acceptance action as the exception: it
        // opens the complete text as a reusable read-only buffer.
        if self.hover_accepts_key(key) {
            let text = self.hover.take().unwrap().lines.join("\n");
            self.open_virtual_page(
                GeneratedViewIdentity::Documentation,
                "[documentation]".to_owned(),
                &text,
                ContentAlignment::default(),
            );
            return Ok(());
        }
        self.hover = None;

        if self.grammar.awaiting_character().is_some() {
            return self.handle_editor_input(InputEvent::Key(key));
        }

        // A pending sequence is already owned by the editor grammar.
        if self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            && let Some(id) = self.active_terminal()
            && self.grammar.pending_sequence().is_empty()
            && self.keymap.terminal_input_route_named(
                self.current_binding_mode(),
                key,
                self.persistent_session,
                self.config.editor.fast_pane_keys,
            ) == crate::keymap::terminal_input::Route::Child
        {
            return self.handle_terminal_key(id, key);
        }

        if self
            .keymap
            .ui()
            .lookup(crate::keymap::ui::Owner::ContextLauncher, key)
            == Some(crate::keymap::ui::Action::OpenActions)
            && !self.directory_tree.focused
            && self.uses_modal_input()
            && self.grammar.pending_sequence().is_empty()
            && self.grammar.awaiting_character().is_none()
        {
            if self.open_context_actions() {
                return Ok(());
            }
            if !self.has_language_server() {
                self.status("No actions available for this selection");
                return Ok(());
            }
        }

        match self.mode {
            Mode::Command => self.handle_command(key),
            Mode::Insert | Mode::Replace | Mode::Normal | Mode::Select => {
                self.handle_editor_input(InputEvent::Key(key))
            }
            // Lists read their keys in `handle_list_key`; the editor never
            // enters this mode itself.
            Mode::List => Ok(()),
        }
    }

    pub(super) fn space_dismisses_input_overlay(&self) -> bool {
        if self.exact_confirmation_accepts_space() {
            return false;
        }
        if self.merge_ui.review.is_some() {
            return true;
        }
        // A nested action menu is the topmost overlay even when the picker
        // beneath it already has a query.
        if self.context_action_menu.is_some()
            || self.program_action_menu.is_some()
            || self.path_action_menu.is_some()
            || self.buffer_action_menu.is_some()
            || self.terminal_action_menu.is_some()
            || self.session_action_menu.is_some()
        {
            return true;
        }
        if let Some(picker) = self.picker.as_ref() {
            // An initial Space is the symmetric close gesture. Once a file or
            // content query exists, spaces retain their established role as
            // separators between fuzzy terms.
            return picker.query.is_empty();
        }
        if let Some(list) = self.list.as_ref() {
            // A filterable list is the same interaction as the finder above
            // and follows the same rule, so a commit search can be narrowed
            // with more than one word. A report has no filter for a space to
            // belong to, so Space still closes it outright.
            return !list.accepts_filter_input() || list.filter.is_empty();
        }
        self.has_input_overlay()
    }

    fn exact_confirmation_accepts_space(&self) -> bool {
        self.merge_ui
            .review
            .as_ref()
            .is_some_and(super::git_merge_review::MergeReview::input_focused)
            || self.git_branch_switch.is_some()
            || self
                .git_branch_deletion
                .as_ref()
                .is_some_and(|confirmation| confirmation.typed())
            || self
                .git_worktree_removal
                .as_ref()
                .is_some_and(|confirmation| confirmation.typed())
    }

    pub(crate) fn hover_accepts_key(&self, key: KeyStroke) -> bool {
        use crate::keymap::ui::{Action, Owner};
        self.keymap.ui().lookup(Owner::Hover, key) == Some(Action::Accept)
            && !self.has_input_overlay()
            && self.jump.is_none()
            && self.mode != Mode::Command
            && self.completion.is_none()
            && self.grammar.pending_sequence().is_empty()
            // Character operands remain structural, including modified characters.
            && !(matches!(key.code, KeyCode::Char(_))
                && (self.grammar.awaiting_character().is_some()
                    || (self.accepts_text_input()
                        && !key.modifiers.intersects(
                            Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER,
                        ))))
            && self.hover.as_ref().is_some_and(|hover| {
                hover.lines.len() > self.hover_visible_rows()
            })
    }

    pub(crate) fn hover_accept_label(&self) -> String {
        use crate::keymap::ui::{Action, Owner};
        self.keymap
            .ui()
            .reachable_label(Owner::Hover, Action::Accept, None, |key| {
                self.macro_replay.is_none()
                    && self.hover_accepts_key(key)
                    && !(key.canonical_for_binding() == self.keymap.leader()
                        && self.space_dismisses_input_overlay())
            })
    }

    pub(super) fn hover_visible_rows(&self) -> usize {
        enclosing_area(self.areas.values().copied())
            .map(|area| hover_content_rows(area.height))
            .unwrap_or(HOVER_PEEK_ROWS)
    }

    /// Follow the same ownership order as literal text dispatch. A covered
    /// list or an untyped confirmation must not acquire input from this guard.
    pub(super) fn has_single_line_text_input(&self) -> bool {
        if self.plugins.input.is_some()
            || self.plugins.provider_reload.is_some()
            || self.plugins.provider_overwrite.is_some()
        {
            return false;
        }
        if self.merge_review_reads_keys()
            && self
                .merge_ui
                .review
                .as_ref()
                .is_some_and(super::git_merge_review::MergeReview::input_focused)
        {
            return true;
        }
        if self.git_branch_switch.is_some() {
            return true;
        }
        if let Some(confirmation) = &self.git_branch_deletion {
            return confirmation.typed();
        }
        if let Some(confirmation) = &self.git_worktree_removal {
            return confirmation.typed();
        }
        if self.directory_tree_delete.is_some()
            || self.directory_tree_destination.is_some()
            || self.fs_confirmation.is_some()
            || self.directory_reload_confirmation.is_some()
            || self.list_close.is_some()
            || self.buffer_discard_confirmation.is_some()
            || self.context_action_menu.is_some()
            || self.program_action_menu.is_some()
        {
            return false;
        }
        if self.picker.is_some() || self.session_directory_chooser_open() {
            return true;
        }
        if let Some(list) = &self.list {
            return self.buffer_action_menu.is_none()
                && self.terminal_action_menu.is_none()
                && list.accepts_filter_input();
        }
        self.jump.is_none() && self.mode == Mode::Command
    }

    fn reject_prompt_controls(&mut self, text: &str, message: &'static str) -> bool {
        if !text.chars().any(char::is_control) {
            return false;
        }
        self.prompt_input_error = Some(message);
        self.action_failed(message);
        true
    }

    fn handle_text(&mut self, text: &str) -> Result<()> {
        if !text.is_empty()
            && !self.has_input_overlay()
            && self.grammar.awaiting_character().is_some()
        {
            self.reset_program_input();
            self.action_failed("expected a character key; binding cancelled");
            return Ok(());
        }
        if self.has_single_line_text_input()
            && self.reject_prompt_controls(
                text,
                "Control characters are not allowed; nothing was inserted",
            )
        {
            return Ok(());
        }
        if self.plugins.provider_reload.is_some() || self.plugins.provider_overwrite.is_some() {
            return Ok(());
        }
        if text.is_empty() {
            return Ok(());
        }
        if self.merge_review_reads_keys()
            && let Some(review) = self.merge_ui.review.as_mut()
        {
            if review.input_focused() {
                insert_confirmation_text(&mut review.acknowledgment, &mut review.cursor, text);
            }
            return Ok(());
        }
        if let Some(confirmation) = self.git_branch_switch.as_mut() {
            insert_confirmation_text(&mut confirmation.input, &mut confirmation.cursor, text);
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            return Ok(());
        }
        if let Some(confirmation) = self.git_branch_deletion.as_mut() {
            if confirmation.typed() {
                insert_confirmation_text(&mut confirmation.input, &mut confirmation.cursor, text);
                self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            }
            return Ok(());
        }
        if let Some(confirmation) = self.git_worktree_removal.as_mut() {
            if confirmation.typed() {
                insert_confirmation_text(&mut confirmation.input, &mut confirmation.cursor, text);
                self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            }
            return Ok(());
        }
        if self.directory_tree_delete.is_some()
            || self.directory_tree_destination.is_some()
            || self.fs_confirmation.is_some()
            || self.directory_reload_confirmation.is_some()
            || self.list_close.is_some()
            || self.buffer_discard_confirmation.is_some()
            || self.context_action_menu.is_some()
            || self.program_action_menu.is_some()
        {
            return Ok(());
        }
        if let Some(picker) = self.picker.as_mut() {
            if self.file_scanner.is_some() {
                picker.insert_query_text_unranked(text);
            } else {
                picker.insert_query_text(text);
            }
            self.restart_content_scan_if_needed();
            self.rank_resource_finder();
            if self.finder.is_some() {
                self.refresh_finder_preview();
            } else {
                self.refresh_file_picker_preview();
            }
            return Ok(());
        }
        if self.session_directory_chooser_open() {
            self.insert_session_directory_text(text);
            return Ok(());
        }
        if self.list.is_some() {
            if self.buffer_action_menu.is_none()
                && self.terminal_action_menu.is_none()
                && self
                    .list
                    .as_ref()
                    .is_some_and(ListPicker::accepts_filter_input)
            {
                let list = self.list.as_mut().unwrap();
                for character in text.chars() {
                    list.push_filter(character);
                }
                self.preview_selected_setting_value();
            }
            return Ok(());
        }
        if self.jump.take().is_some() {
            self.status("jump cancelled");
            self.report_input_feedback();
            return Ok(());
        }
        self.hover = None;

        // A paste into a terminal is the child's, bracketed if it asked for
        // that, so a multi-line paste into a shell is data rather than a
        // sequence of commands it runs as they arrive.
        if let Some(id) = self.active_terminal()
            && self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            && let Some(session) = self.terminals.get_mut(id)
        {
            if !session.send_text(text) {
                self.action_failed("terminal input queue is full or the paste exceeds 1 MiB");
            }
            return Ok(());
        }

        if self.mode == Mode::Command {
            let cursor = char_to_byte(&self.command, self.command_cursor);
            self.command.insert_str(cursor, text);
            self.command_cursor += text.chars().count();
            self.command_selection = 0;
        } else if self.mode != Mode::List && self.accepts_text_input() {
            return self.handle_editor_input(InputEvent::Text(text.to_owned()));
        }
        Ok(())
    }

    fn program_owner(&self) -> ProgramOwner {
        ProgramOwner {
            binding_generation: self.active().binding_generation,
            named_mode: self.current_binding_mode(),
            buffer_revision: self.active_buffer().revision(),
            selection_revision: self.active().selection_revision,
            mode: self.mode,
            scope: self.key_binding_scope(),
            selection: self.capture_selection_origin(),
        }
    }

    pub(super) fn handle_editor_input(&mut self, mut input: InputEvent) -> Result<()> {
        if let InputEvent::Key(key) = input
            && self.cancel_submode(key)
        {
            return Ok(());
        }
        loop {
            if let InputEvent::Key(key) = &input
                && self.accepts_text_input()
                && self.grammar.pending_sequence().is_empty()
                && self.grammar.awaiting_character().is_none()
                && self.handle_completion_key(*key)
            {
                self.exclude_change_unit();
                return Ok(());
            }

            let typed_character = match &input {
                InputEvent::Key(key) => match key.code {
                    KeyCode::Char(character) => Some(character),
                    _ => None,
                },
                _ => None,
            };
            let configured_description = self
                .grammar
                .program_description()
                .map(str::to_owned)
                .or_else(|| {
                    if let InputEvent::Key(key) = &input
                        && self.grammar.awaiting_character().is_none()
                    {
                        let mut sequence = self.grammar.pending_sequence().clone();
                        sequence.push(*key);
                        match self.lookup_active_binding(&sequence) {
                            crate::keymap::Lookup::Exact(binding)
                                if binding.configured_actions || binding.program.len() > 1 =>
                            {
                                Some(binding.description.to_string())
                            }
                            _ => None,
                        }
                    } else {
                        None
                    }
                });
            let resuming_program = self.grammar.program_description().is_some();
            let context = GrammarContext::new(self.mode, self.key_binding_scope(), &self.keymap)
                .with_binding_mode(self.current_binding_mode())
                .with_submode(self.submode_return.is_some())
                .with_recording_macro(self.recording_macro.is_some())
                .with_register(self.selected_register)
                .with_explicit_register(
                    self.change_register_prefix.is_some() || self.selected_register != '"',
                );
            let output = self.grammar.translate(input, context)?;
            if self.grammar.dropped_prefixes() {
                self.drop_register_prefix();
            }
            let Some(next) = self.run_editor_program(
                output,
                typed_character,
                configured_description.as_deref(),
                resuming_program,
            )?
            else {
                return Ok(());
            };
            input = next;
        }
    }

    /// Executes an acknowledged grammar output. Character and prompt operands
    /// use this same path so tails, hooks and undo ownership finish only once.
    pub(super) fn run_editor_program(
        &mut self,
        output: GrammarOutput,
        typed_character: Option<char>,
        configured_description: Option<&str>,
        resuming_program: bool,
    ) -> Result<Option<InputEvent>> {
        let GrammarOutput {
            intents,
            reprocess,
            post_action,
            resolved_binding,
        } = output;
        if self.grammar.program_description().is_some()
            && self.grammar.awaiting_character() != Some(EditorCommand::SelectRegister)
        {
            self.note_change_binding();
        }
        let resolved_macro = intents
            .iter()
            .any(|intent| matches!(intent, EditorIntent::Macro(_, _)));
        if !resuming_program && self.grammar.program_description().is_some() {
            // The program owns the captured prefix, including across operand
            // waits. An unused prefix must not escape into the next binding.
            self.selected_register = '"';
        }
        if self.grammar.program_description().is_none() {
            self.finish_program_undo(false);
        }
        // Counted programs must finish their accepting step before their
        // tail. Reserve bounded atomic work up front instead of letting
        // singleton macro scheduling defer repetitions past that tail.
        let program_repetitions = self.grammar.program_repetitions();
        let atomic = program_repetitions.is_some() && self.macro_replay.is_some();
        if atomic
            && !self
                .grammar
                .program_reserved_for(self.macro_replay_generation)
            && !self
                .reserve_macro_replay_program_work(program_repetitions.as_deref().unwrap_or(&[]))
        {
            self.reset_program_input();
            return Ok(None);
        }
        if self.macro_replay.is_some() {
            self.grammar
                .reserve_program_for(self.macro_replay_generation);
        }
        if self.grammar.program_description().is_some() && self.program_undo.is_none() {
            self.begin_program_undo();
        }
        let previous_executing = self.executing_program;
        self.executing_program = self.program_undo.is_some();
        let previous_atomic = self.atomic_program_replay;
        self.atomic_program_replay |= atomic;
        let result = (|| -> Result<Option<CommandOutcome>> {
            let mut command_outcome = None;
            // The first failure of a step that lets the program go on.
            let mut failure = None;
            let mut pending_intents = intents.into_iter();
            let mut next = pending_intents.next();
            while let Some(intent) = next {
                if self.grammar.take_hook_ready()
                    && self.macro_replay.is_some()
                    && !self.reserve_macro_replay_program_work(
                        &self.grammar.program_repetitions().unwrap_or_default(),
                    )
                {
                    self.reset_program_input();
                    break;
                }
                self.sequence_halted = false;
                if let Some(target) = self.refused_continued_step(&intent) {
                    self.action_failed(format!("{} is unavailable here", target.name()));
                    self.end_program(true);
                    break;
                }
                command_outcome = self
                    .apply_editor_intent(intent, typed_character)?
                    .or(command_outcome);
                self.reconcile_search_selection_presentation();
                if self.prompt_continuation.is_some()
                    && matches!(command_outcome, Some(CommandOutcome::Prompt(_)))
                {
                    break;
                }
                let failed = self.status_error
                    || self.sequence_halted
                    || matches!(
                        command_outcome,
                        Some(CommandOutcome::UserError(_) | CommandOutcome::Unavailable(_))
                    );
                let ended = self.should_quit
                    || self.workspace_switch.is_some()
                    || matches!(
                        command_outcome,
                        Some(
                            CommandOutcome::Confirmation(_)
                                | CommandOutcome::Prompt(_)
                                | CommandOutcome::AsynchronousRequest(_)
                        )
                    )
                    // A list binding ends with a step that opens another list.
                    || (self.grammar.continued_step().is_some() && self.has_input_overlay());
                if failed && !ended && self.grammar.continue_after_failure() {
                    let outcome = command_outcome.take();
                    failure.get_or_insert((
                        self.status.clone(),
                        self.status_error,
                        self.sequence_halted,
                        outcome,
                    ));
                    self.status_error = false;
                } else if failed || ended {
                    self.end_program(failed);
                    break;
                }
                next = match pending_intents.next() {
                    Some(intent) => Some(intent),
                    None => self
                        .grammar
                        .next_program_intent(self.current_binding_mode())?,
                };
            }
            // The steps after a failed one have run, unless one of them waits
            // for more input. Report the failure in place of their results.
            if let Some((status, status_error, sequence_halted, outcome)) = failure
                && self.prompt_continuation.is_none()
                && self.grammar.awaiting_character().is_none()
            {
                self.status = status;
                self.status_error = status_error;
                self.sequence_halted = sequence_halted;
                command_outcome = outcome;
                self.end_program(true);
            }
            Ok(command_outcome)
        })();
        self.atomic_program_replay = previous_atomic;
        self.executing_program = previous_executing;
        let command_outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                self.reset_program_input();
                return Err(error);
            }
        };
        if let Some(continuation) = self.prompt_continuation.as_mut() {
            continuation.output = Some(GrammarOutput {
                intents: Vec::new(),
                reprocess,
                post_action,
                resolved_binding,
            });
            continuation.description = configured_description.map(str::to_owned);
            return Ok(None);
        }
        if self.grammar.awaiting_character().is_some() {
            self.active_mut().program_owner = Some(self.program_owner());
            self.grammar
                .retain_operand_context(resolved_binding, post_action, reprocess);
            return Ok(None);
        }
        if let Some(command) = self
            .macro_replay
            .as_mut()
            .and_then(|r| r.commands.last_mut())
        {
            command.program_undo = self.program_undo.take();
        } else {
            self.finish_program_undo(!self.status_error && !self.sequence_halted);
        }
        let modal_input = self.uses_modal_input();
        self.grammar.complete(post_action, modal_input);
        if let Some((sequence, target)) = resolved_binding {
            let outcome = command_outcome.unwrap_or_else(|| {
                if self.status_error {
                    CommandOutcome::UserError(self.status.clone())
                } else {
                    CommandOutcome::Completed
                }
            });
            if !resolved_macro
                && !matches!(
                    outcome,
                    CommandOutcome::UserError(_) | CommandOutcome::Unavailable(_)
                )
            {
                self.note_tutorial_action(target.id(), &sequence.to_string());
            }
            self.report_completed_action(
                &sequence.to_string(),
                configured_description.unwrap_or_else(|| target.description()),
                outcome,
            );
        }
        if let Some(mode) = self.grammar.preferred_mode()
            && self.uses_modal_input()
        {
            self.set_editing_role(mode);
        }

        Ok(reprocess.filter(|_| self.accepts_text_input()))
    }

    /// Drops what is left of a binding's program and the commands it deferred.
    fn end_program(&mut self, failed: bool) {
        if failed {
            self.leave_failed_submode();
        }
        self.reset_program_input();
        self.finish_deferred_program_undo();
        if let Some(replay) = self.macro_replay.as_mut() {
            replay.commands.clear();
        }
    }

    pub(crate) fn pristine_search_selection(&self, pane: usize) -> bool {
        self.search_selection.is_some_and(|presentation| {
            presentation.pane == pane
                && self
                    .panes
                    .get(&pane)
                    .is_some_and(|pane| pane.selection_revision == presentation.revision)
        })
    }

    pub(crate) fn awaiting_character_command(&self) -> Option<EditorCommand> {
        self.grammar.awaiting_character()
    }

    /// A selection motion turns search results into ordinary selections. Keep
    /// the remembered query for `n`/`N`, but stop describing or drawing the
    /// ranges as though they were still the exact matches search installed.
    fn reconcile_search_selection_presentation(&mut self) {
        let Some(presentation) = self.search_selection else {
            return;
        };
        if self.pristine_search_selection(presentation.pane) {
            return;
        }
        self.search_selection = None;
        if self.motion_policy() == crate::keymap::mode_graph::Motions::Extend {
            let count = self.active().selection.len();
            self.status(format!(
                "{count} selection{}",
                if count == 1 { "" } else { "s" }
            ));
        }
    }

    pub(super) fn register_is_empty(&self, register: char) -> bool {
        self.registers.get(&register).is_none_or(|register| {
            register.text.is_empty()
                && register
                    .directory
                    .as_ref()
                    .is_none_or(|directory| directory.entries.is_empty())
        })
    }

    fn apply_editor_intent(
        &mut self,
        intent: EditorIntent,
        typed_character: Option<char>,
    ) -> Result<Option<CommandOutcome>> {
        if let EditorIntent::EvaluateCondition(condition) = intent {
            use crate::keymap::program::Condition;
            if self.grammar.condition_starts_program()
                && let Some((mode, name)) = self.take_temporary_mode()
            {
                self.restore_binding_mode(mode, name.as_deref());
            }
            if !condition.applicable_to(self.key_binding_scope(), self.mode) {
                self.action_failed("condition is not available for this buffer type");
                return Ok(None);
            }
            let value = match condition {
                Condition::Mode(mode) => self.mode == mode,
                Condition::NamedMode(name) => {
                    self.binding_mode_name().as_deref() == Some(name.as_str())
                }
                Condition::BufferType(_) => condition.matches_buffer_type(self.key_binding_scope()),
                Condition::RegisterEmpty => self.register_is_empty(self.grammar.pending_register()),
                Condition::SelectionLinewise
                    if matches!(
                        self.key_binding_scope(),
                        crate::keymap::BindingScope::Media
                            | crate::keymap::BindingScope::DirectoryTree
                            | crate::keymap::BindingScope::SessionManager
                    ) =>
                {
                    false
                }
                Condition::SelectionHasText
                | Condition::MultipleSelections
                | Condition::SelectionLinewise => {
                    let selection = if let Some(id) = self.active_terminal() {
                        self.terminals
                            .get(id)
                            .and_then(|session| session.review_selection_state())
                            .map(|(_, selection)| selection)
                    } else {
                        Some(&self.active().selection)
                    };
                    selection.is_some_and(|selection| match condition {
                        Condition::SelectionHasText => {
                            selection.ranges().iter().any(|range| !range.is_empty())
                        }
                        Condition::SelectionLinewise => selection.is_linewise(),
                        _ => selection.len() > 1,
                    })
                }
                Condition::ReadOnly => {
                    self.active_terminal().is_some()
                        || matches!(
                            self.key_binding_scope(),
                            crate::keymap::BindingScope::Media
                                | crate::keymap::BindingScope::DirectoryTree
                                | crate::keymap::BindingScope::SessionManager
                        )
                        || self.mode == Mode::List
                        || self.active_buffer().is_read_only()
                }
                Condition::RecordingMacro => self.recording_macro.is_some(),
                Condition::MediaAtFit => self.media_view().at_fit(),
                Condition::MediaHasSelection => self.media_view().selected,
                Condition::TreeEntryExpanded => self.directory_tree.selected_expanded(),
                Condition::TreeEntryIsDirectory => {
                    self.directory_tree.kind(&self.directory_tree.selected)
                        == Some(crate::fs_plan::EntryKind::Directory)
                }
                // Only a list's own bindings can ask.
                Condition::ListFilterEmpty => false,
                Condition::TreeEntryIsRoot => {
                    self.directory_tree.selected == self.directory_tree.root
                }
            };
            self.grammar.resolve_condition(value);
            return Ok(None);
        }
        if self.directory_tree.focused
            && !matches!(
                intent,
                EditorIntent::Command(_) | EditorIntent::Notice(_) | EditorIntent::Macro(_, _)
            )
        {
            return Ok(None);
        }
        if let EditorIntent::Range(range) = &intent {
            let repetitions = match range {
                RangeIntent::SelectLine { count, .. } => count.get(),
            };
            if (!self.atomic_program_replay || self.grammar.conditional_program())
                && !self.reserve_macro_replay_range_work(repetitions)
            {
                self.sequence_halted = true;
                return Ok(None);
            }
        }
        // A step after one that left a linewise mode acts on characters.
        self.settle_mode_selection_extent();
        match intent {
            EditorIntent::Macro(binding, count) => {
                self.change_unit = None;
                self.selected_register = '"';
                self.replay_configured_macro(binding, count)?;
            }
            EditorIntent::EvaluateCondition(_) => {
                unreachable!("handled before input-owner filtering")
            }
            EditorIntent::Command(invocation) => {
                if let crate::command::CommandId::Editor(command) = invocation.id() {
                    self.note_change_command(command);
                }
                if self.grammar.conditional_program()
                    && !matches!(
                        invocation.id(),
                        crate::command::CommandId::Editor(
                            EditorCommand::RepeatLastChange
                                | EditorCommand::RepeatLastChangeCommand
                                | EditorCommand::ReplayMacro
                                | EditorCommand::ReplayMacroOrLast
                                | EditorCommand::ReplayLastMacro
                                | EditorCommand::ReplayDefaultMacro
                        )
                    )
                    && self.macro_replay.is_some()
                    && invocation.id().descriptor().is_some_and(|d| {
                        d.policy.count == crate::command::descriptor::CountBehavior::Repeat
                    })
                    && !self.reserve_macro_replay_range_work(invocation.execution().repetitions())
                {
                    self.sequence_halted = true;
                    return Ok(None);
                }
                let (register, extend, exclusive) = self.grammar.step_overrides();
                if exclusive.is_some()
                    && !crate::keymap::program::supports_exclusive(self.key_binding_scope())
                {
                    self.action_failed("exclusive is unavailable in this view");
                    return Ok(None);
                }
                if extend.is_some()
                    && !invocation
                        .id()
                        .descriptor()
                        .is_some_and(|d| d.supports_extend_in(self.key_binding_scope()))
                {
                    self.action_failed("extend is unavailable in this view");
                    return Ok(None);
                }
                // A register left behind in another pane or buffer goes first, so
                // that it does not take this step's with it.
                self.discard_departed_temporary_mode();
                let previous_register = self.selected_register;
                if let Some((register, _)) = register {
                    self.selected_register = register;
                }
                let observable_editor_effect = invocation.id().descriptor().is_some_and(|d| {
                    use crate::command::descriptor::ActionEffect;
                    d.supports_extend
                        || (!d.policy.effects.is_empty()
                            && d.policy.effects.iter().all(|effect| match effect {
                                ActionEffect::Text
                                | ActionEffect::Selection
                                | ActionEffect::Mode
                                | ActionEffect::Pane
                                | ActionEffect::View => true,
                                // An edit whose prompt has been answered.
                                ActionEffect::Prompt => {
                                    d.policy.effects.contains(&ActionEffect::Text)
                                        && matches!(
                                            invocation.parameters(),
                                            InvocationParameters::OptionalText(Some(_))
                                        )
                                }
                                _ => false,
                            }))
                });
                let before = (observable_editor_effect && self.grammar.has_pending_hook())
                    .then(|| self.binding_effect());
                let previous_extend = std::mem::replace(&mut self.step_extend, extend);
                let resolved_exclusive =
                    self.resolve_motion_exclusivity(exclusive, invocation.id());
                let previous_exclusive =
                    std::mem::replace(&mut self.step_exclusive, resolved_exclusive);
                let exclusive_origin = (self.step_exclusive && self.motion_extends()).then(|| {
                    (
                        self.active_pane,
                        self.active().buffer,
                        self.active().selection.clone(),
                    )
                });
                let command = match invocation.id() {
                    crate::command::CommandId::Editor(command) => Some(command),
                    _ => None,
                };
                let block_motion = self.block_extent_mode()
                    && invocation
                        .id()
                        .descriptor()
                        .is_some_and(|d| d.supports_extend);
                let result = if block_motion {
                    self.run_block_motion(command, |app| app.execute(invocation))
                } else {
                    self.execute(invocation)
                };
                let exclusive_moved = exclusive_origin
                    .as_ref()
                    .filter(|_| self.motion_extends())
                    .map(|(pane, buffer, selection)| {
                        *pane == self.active_pane
                            && *buffer == self.active().buffer
                            && selection.ranges() != self.active().selection.ranges()
                    });
                if let Some((_, _, origin)) = &exclusive_origin
                    && exclusive_moved == Some(true)
                    && result.is_ok()
                    && !self.status_error
                    && !self.sequence_halted
                {
                    let selection = super::movement::exclusive_motion_selection(
                        self.active_buffer(),
                        origin,
                        &self.active().selection,
                    );
                    self.active_mut().replace_selection(selection);
                    self.active_mut()
                        .mark_selection_semantics(SelectionSemantics::ExclusiveMotion);
                }
                // A motion that stays put can still be an operand, an empty one.
                if exclusive_moved == Some(false)
                    && result.is_ok()
                    && !self.status_error
                    && !self.sequence_halted
                    && command.is_some_and(EditorCommand::takes_empty_operand)
                    && self.active().selection.ranges().iter().all(Range::is_empty)
                {
                    self.active_mut()
                        .mark_selection_semantics(SelectionSemantics::ExclusiveMotion);
                    self.grammar.note_empty_operand();
                }
                if result.is_ok()
                    && self.prompt_continuation.is_none()
                    && !self.status_error
                    && !self.sequence_halted
                    && exclusive_moved.unwrap_or_else(|| {
                        before.is_none_or(|before| before != self.binding_effect())
                    })
                {
                    self.grammar.note_binding_effect();
                }
                if let Some(command) = command
                    && !self.status_error
                    && result.as_ref().is_ok_and(|outcome| {
                        !matches!(
                            outcome,
                            CommandOutcome::UserError(_) | CommandOutcome::Unavailable(_)
                        )
                    })
                {
                    self.note_change_command_ran(command);
                }
                self.step_extend = previous_extend;
                self.step_exclusive = previous_exclusive;
                if extend == Some(false)
                    && result.is_ok()
                    && !self.status_error
                    && self.active_terminal().is_none()
                    && self.active().selection.ranges().iter().all(Range::is_empty)
                {
                    self.active_mut()
                        .mark_selection_semantics(SelectionSemantics::Runyte);
                }
                if let Some((_, consume)) = register {
                    self.selected_register = if consume { '"' } else { previous_register };
                }
                return result.map(Some);
            }
            EditorIntent::InsertText(text) => {
                if self.active_terminal().is_some() {
                    self.action_failed("literal editing is unavailable in terminal review");
                    return Ok(None);
                }
                if let Some(reason) = self.active_buffer().read_only_reason() {
                    self.action_failed(reason);
                    return Ok(None);
                }
                // Typed characters never hold a line break; pasted text does.
                let pasted = super::Register {
                    text,
                    ..Default::default()
                };
                self.decide_line_ending(&pasted);
                let text = pasted.for_buffer(self.active_buffer()).text;
                if self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::Overwrite {
                    self.replace_mode_text(&text);
                } else if let Some(character) =
                    typed_character.filter(|character| text == character.to_string())
                {
                    self.insert_typed_character(character);
                } else {
                    self.insert_text(&text);
                }
                self.after_insert(&text);
            }
            EditorIntent::Range(RangeIntent::SelectLine { direction, count }) => {
                let before = self
                    .grammar
                    .has_pending_hook()
                    .then(|| self.binding_effect());
                let command = match direction {
                    LineDirection::Down => EditorCommand::SelectLine,
                    LineDirection::Up => EditorCommand::SelectLineUp,
                };
                for _ in 0..count.get() {
                    self.execute_editor_command(command)?;
                }
                if !self.status_error
                    && !self.sequence_halted
                    && before.is_none_or(|before| before != self.binding_effect())
                {
                    self.grammar.note_binding_effect();
                }
            }
            EditorIntent::Notice(notice) => {
                match notice {
                    GrammarNotice::BindingNoEffect => self.leave_failed_submode(),
                    GrammarNotice::PendingSequence(sequence) => {
                        self.status(format!("{sequence} …"))
                    }
                    GrammarNotice::Count(count) => {
                        self.note_change_count_key();
                        self.status(format!("{count} …"));
                    }
                    GrammarNotice::SequenceCancelled => {
                        self.note_change_sequence_cancelled();
                        self.status("key sequence cancelled");
                        // Backspace over the last key only takes it back.
                        if self.grammar.dropped_prefixes() {
                            self.leave_failed_submode();
                        }
                    }
                    GrammarNotice::NoBinding(sequence) => {
                        self.error_unretained(format!("No binding: {sequence}"));
                        self.leave_failed_submode();
                    }
                    GrammarNotice::AwaitingCharacter(_)
                    | GrammarNotice::AwaitingSecondCharacter { .. }
                        if self.has_input_overlay() || self.mode == Mode::Command =>
                    {
                        self.action_failed(
                            "character action unavailable while an overlay owns input",
                        );
                    }
                    GrammarNotice::AwaitingCharacter(command) => {
                        self.status(command.metadata().description);
                    }
                    GrammarNotice::AwaitingSecondCharacter { command, first } => {
                        self.status(match command {
                            EditorCommand::SurroundReplace => format!("replace {first} with …"),
                            _ => format!("{} {first} …", command.metadata().description),
                        });
                    }
                    GrammarNotice::CharacterInputCancelled => {
                        self.status("character input cancelled");
                        self.leave_failed_submode();
                    }
                    GrammarNotice::ExpectedCharacter => self.action_failed("expected a character"),
                    GrammarNotice::InvalidRegister {
                        register,
                        macros_only,
                    } => self.action_failed(if macros_only {
                        format!("macro register must be a-z, not '{register}'")
                    } else {
                        format!("register must be a-z, A-Z, quote, or underscore, not '{register}'")
                    }),
                    GrammarNotice::UnavailableBinding {
                        target,
                        availability,
                    } => {
                        let reason = availability
                            .reason()
                            .expect("unavailable grammar notice has a reason");
                        let state = match availability {
                            crate::keymap::BindingAvailability::Planned(_) => "planned",
                            crate::keymap::BindingAvailability::Unsupported(_) => "unsupported",
                            crate::keymap::BindingAvailability::Implemented => {
                                unreachable!("implemented binding cannot be unavailable")
                            }
                        };
                        self.action_failed(format!(
                            "{} is {state}: {reason}",
                            target.description()
                        ));
                    }
                }
                self.report_input_feedback();
            }
        }
        Ok(None)
    }

    pub(super) fn inclusive_to_half_open(
        &self,
        selection: Selection,
        inclusive: bool,
    ) -> Selection {
        let end = self.active_buffer().len_chars();
        selection.transform_coordinates(|range| {
            if range.is_empty() {
                if inclusive {
                    let row = self.active_buffer().offset_to_row(range.head);
                    let row_end = self.active_buffer().line_to_offset(row)
                        + self.active_buffer().line_len(row);
                    let next = self.active_buffer().next_grapheme(range.head);
                    return Range::new(range.head, next.min(row_end));
                }
                return range;
            }
            let past = |offset: usize| {
                if inclusive {
                    self.active_buffer().next_grapheme(offset).min(end)
                } else {
                    offset
                }
            };
            if range.anchor <= range.head {
                Range::new(range.anchor, past(range.head))
            } else {
                Range::new(past(range.anchor), range.head)
            }
        })
    }

    pub(super) fn half_open_to_inclusive(&self, selection: Selection) -> Selection {
        let buffer = self.active_buffer();
        selection.transform_coordinates(|range| {
            if range.is_empty() {
                range
            } else if range.anchor < range.head {
                // The character that ends before `head`, whether `head` is a
                // boundary or, from a span built per code point, inside one.
                Range::new(range.anchor, buffer.grapheme_floor(range.head - 1))
            } else {
                Range::new(buffer.grapheme_floor(range.anchor - 1), range.head)
            }
        })
    }

    pub(super) fn confirmation_ui_owner(&self) -> Option<crate::keymap::ui::Owner> {
        use crate::keymap::ui::Owner;
        if self.context_overlay_active()
            || self.plugins.input.is_some()
            || self.plugins.provider_reload.is_some()
            || self.plugins.provider_overwrite.is_some()
            || self.session_inventory_open()
            || self.session_directory_chooser_open()
            || self.merge_ui.review.is_some()
        {
            return None;
        }
        if self.directory_tree_delete.is_some() {
            return Some(Owner::TreeDelete);
        }
        if self.directory_tree_destination.is_some() {
            return Some(Owner::TreeDestination);
        }
        if self.fs_confirmation.is_some() {
            return Some(Owner::FilesystemConfirmation);
        }
        if self.directory_reload_confirmation.is_some()
            || self.file_reload_confirmation.is_some()
            || self.git_discard_confirmation.is_some()
        {
            return Some(Owner::Confirmation);
        }
        if self.git_stash_confirmation.is_some() {
            return Some(Owner::StashConfirmation);
        }
        if self.git_branch_switch.is_some() || self.git_branch_deletion.is_some() {
            return Some(Owner::TextConfirmation);
        }
        if self.git_pull_rebase.is_some() {
            return Some(Owner::Confirmation);
        }
        if self.git_worktree_removal.is_some() {
            return Some(Owner::TextConfirmation);
        }
        if self.list_close.is_some() {
            return Some(Owner::ListClose);
        }
        self.buffer_discard_confirmation
            .map(|_| Owner::Confirmation)
    }

    pub(super) fn confirmation_action(&self, key: KeyStroke) -> Option<crate::keymap::ui::Action> {
        self.keymap.ui().lookup_with_leader(
            self.confirmation_ui_owner()?,
            key,
            self.space_dismisses_input_overlay(),
        )
    }

    pub(super) fn filesystem_permanent_choice(&self, key: KeyStroke) -> bool {
        self.confirmation_ui_owner() == Some(crate::keymap::ui::Owner::FilesystemConfirmation)
            && self.confirmation_action(key).is_none()
            && key.code == KeyCode::Char('P')
            && key.modifiers.is_empty()
    }

    fn handle_fs_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::Action;
        match self.confirmation_action(key) {
            Some(Action::Cancel) => {
                self.fs_confirmation = None;
                self.status("filesystem plan cancelled");
            }
            Some(Action::Accept) => self.apply_fs_confirmation(DeletionMode::Trash),
            Some(
                action @ (Action::Next
                | Action::Previous
                | Action::PageDown
                | Action::PageUp
                | Action::First
                | Action::Last),
            ) => {
                let confirmation = self.fs_confirmation.as_mut().unwrap();
                let last = confirmation.plan.operations().len().saturating_sub(1);
                confirmation.selected = match action {
                    Action::Next => confirmation.selected.saturating_add(1).min(last),
                    Action::Previous => confirmation.selected.saturating_sub(1),
                    Action::PageDown => confirmation.selected.saturating_add(10).min(last),
                    Action::PageUp => confirmation.selected.saturating_sub(10),
                    Action::First => 0,
                    Action::Last => last,
                    _ => unreachable!(),
                };
            }
            None if self.filesystem_permanent_choice(key) => {
                self.apply_fs_confirmation(DeletionMode::Permanent)
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_directory_reload_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        match self.confirmation_action(key) {
            Some(crate::keymap::ui::Action::Cancel) => {
                self.directory_reload_confirmation = None;
                self.status("directory refresh cancelled");
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let Some(confirmation) = self.directory_reload_confirmation.take() else {
                    return Ok(());
                };
                match confirmation.destination {
                    // Discarding is what the navigation was waiting on, so it
                    // resumes through the ordinary path with a clean buffer.
                    Some(path) => {
                        self.buffers[confirmation.buffer].mark_saved();
                        self.open_document(path)?;
                        if let Some(entry) = confirmation.focus_entry {
                            self.focus_directory_entry(&entry);
                        }
                        self.enter_normal_mode();
                    }
                    None => self.reload_directory_buffer(confirmation.buffer)?,
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_git_discard_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        match self.confirmation_action(key) {
            Some(crate::keymap::ui::Action::Cancel) => {
                self.git_discard_confirmation = None;
                self.status("discard cancelled; nothing was changed");
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let Some(confirmation) = self.git_discard_confirmation.take() else {
                    return Ok(());
                };
                self.apply_git_discard(confirmation.paths)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_branch_deletion_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        let action = self.confirmation_action(key);
        match action {
            Some(crate::keymap::ui::Action::Cancel) => {
                self.git_branch_deletion = None;
                self.status("delete cancelled; the branch is still there");
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let valid = self
                    .git_branch_deletion
                    .as_ref()
                    .is_some_and(|confirmation| {
                        !confirmation.typed() || confirmation.input == confirmation.plan.branch
                    });
                if !valid {
                    self.action_failed("type the exact branch name before deleting it");
                    return Ok(());
                }
                let Some(confirmation) = self.git_branch_deletion.take() else {
                    return Ok(());
                };
                let authorization = if confirmation.typed() {
                    DeletionAuthorization::Typed
                } else {
                    DeletionAuthorization::Enter
                };
                match confirmation.cascade {
                    Some(cascade) => {
                        self.apply_branch_cascade(confirmation.plan, cascade, authorization)
                    }
                    None => self.apply_branch_deletion(confirmation.plan, authorization),
                }
            }
            _ => {
                if let Some(confirmation) = self.git_branch_deletion.as_mut()
                    && confirmation.typed()
                {
                    edit_confirmation_text(
                        &mut confirmation.input,
                        &mut confirmation.cursor,
                        action,
                        key,
                    );
                    self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
                }
            }
        }
        Ok(())
    }

    fn handle_branch_switch_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        let action = self.confirmation_action(key);
        match action {
            Some(crate::keymap::ui::Action::Cancel) => {
                if let Some(confirmation) = self.git_branch_switch.take() {
                    self.status(confirmation.action.cancelled_message());
                }
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let valid = self
                    .git_branch_switch
                    .as_ref()
                    .is_some_and(|confirmation| confirmation.input == confirmation.action.branch());
                if !valid {
                    self.action_failed("type the exact branch name before switching branches");
                    return Ok(());
                }
                let Some(confirmation) = self.git_branch_switch.take() else {
                    return Ok(());
                };
                self.apply_branch_switch(confirmation.repository, confirmation.action);
            }
            _ => {
                if let Some(confirmation) = self.git_branch_switch.as_mut() {
                    edit_confirmation_text(
                        &mut confirmation.input,
                        &mut confirmation.cursor,
                        action,
                        key,
                    );
                    self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
                }
            }
        }
        Ok(())
    }

    fn handle_pull_rebase_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        let cancelled = match self.confirmation_action(key) {
            Some(crate::keymap::ui::Action::Cancel) => true,
            Some(crate::keymap::ui::Action::Accept) => {
                if self.git_pull_rebase.take().is_some() {
                    self.rebase_onto_upstream();
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        if cancelled && let Some(confirmation) = self.git_pull_rebase.take() {
            // The fetch behind the refused pull already ran, so the branch list
            // now shows the drift even though nothing was replayed.
            self.status(format!(
                "{} was left as it is, still {} commit(s) behind {}",
                confirmation.branch, confirmation.behind, confirmation.upstream
            ));
        }
        Ok(())
    }

    fn handle_worktree_removal_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        let action = self.confirmation_action(key);
        match action {
            Some(crate::keymap::ui::Action::Cancel) => {
                let Some(confirmation) = self.git_worktree_removal.take() else {
                    return Ok(());
                };
                self.status(format!(
                    "remove cancelled; worktree {} was kept and no branch was deleted",
                    crate::git::display_path(&confirmation.plan.path)
                ));
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let valid = self
                    .git_worktree_removal
                    .as_ref()
                    .is_some_and(|confirmation| {
                        !confirmation.typed() || confirmation.input == confirmation.expected()
                    });
                if !valid {
                    self.action_failed(
                        "type the exact branch name or worktree path before removing it",
                    );
                    return Ok(());
                }
                let Some(confirmation) = self.git_worktree_removal.take() else {
                    return Ok(());
                };
                let authorization = if confirmation.typed() {
                    DeletionAuthorization::Typed
                } else {
                    DeletionAuthorization::Enter
                };
                #[cfg(windows)]
                self.apply_worktree_removal(
                    confirmation.plan,
                    authorization,
                    confirmation.reviewed_live,
                );
                #[cfg(not(windows))]
                self.apply_worktree_removal(confirmation.plan, authorization);
            }
            _ => {
                if let Some(confirmation) = self.git_worktree_removal.as_mut()
                    && confirmation.typed()
                {
                    edit_confirmation_text(
                        &mut confirmation.input,
                        &mut confirmation.cursor,
                        action,
                        key,
                    );
                    self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
                }
            }
        }
        Ok(())
    }

    fn handle_buffer_discard_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        match self.confirmation_action(key) {
            Some(crate::keymap::ui::Action::Cancel) => {
                self.buffer_discard_confirmation = None;
                self.status("discard cancelled");
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let Some(buffer) = self.buffer_discard_confirmation.take() else {
                    return Ok(());
                };
                self.discard_buffer_changes(buffer)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_file_reload_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        match self.confirmation_action(key) {
            Some(crate::keymap::ui::Action::Cancel) => {
                self.file_reload_confirmation = None;
                self.status("reload cancelled");
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let Some(mut confirmation) = self.file_reload_confirmation.take() else {
                    return Ok(());
                };
                if confirmation.buffer >= self.buffers.len()
                    || self.closed_buffers.contains(&confirmation.buffer)
                {
                    self.action_failed("the file buffer was closed; reload cancelled");
                    return Ok(());
                }
                let Some(current) =
                    self.buffers[confirmation.buffer].observe_now(confirmation.buffer)
                else {
                    self.action_failed(
                        "the buffer is no longer an ordinary file; reload cancelled",
                    );
                    return Ok(());
                };
                if current.generation != confirmation.generation
                    || current.path != confirmation.path
                {
                    self.action_failed("the file baseline changed; review reload again");
                    return Ok(());
                }
                if current.observation != confirmation.observation {
                    self.apply_file_observation(current.clone());
                    if matches!(current.observation, FileObservation::Text { .. })
                        && self.buffers[confirmation.buffer]
                            .external_file_status()
                            .is_stale()
                    {
                        confirmation.observation = current.observation;
                        self.file_reload_confirmation = Some(confirmation);
                    }
                    self.action_failed("the file changed again on disk; review reload again");
                    return Ok(());
                }
                self.install_file_reload(confirmation.buffer, &confirmation.observation)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn apply_fs_confirmation(&mut self, deletion: DeletionMode) {
        if self.plugins.filesystem_applying || !self.plugins.document_saves.is_empty() {
            self.action_warning(
                "Save pending",
                "Wait for document writes before applying filesystem changes",
            );
            return;
        }
        if self.plugins.filesystem_confirmation.is_some() {
            self.plugins.filesystem_accepted = Some(deletion);
            return;
        }
        let Some(confirmation) = self.fs_confirmation.take() else {
            return;
        };
        let initiating_buffer = match confirmation.origin {
            super::FsConfirmationOrigin::Explorer { buffer }
            | super::FsConfirmationOrigin::Plugin { buffer } => buffer,
        };
        self.apply_native_filesystem_plan(confirmation.plan, Some(initiating_buffer), deletion);
    }

    /// Apply a captured native plan independently of any pending approval.
    /// Tree callers have no initiating buffer; explorer callers retain theirs.
    pub(super) fn apply_native_filesystem_plan(
        &mut self,
        plan: super::FsPlan,
        initiating_buffer: Option<usize>,
        deletion: DeletionMode,
    ) {
        let root = plan.root().to_path_buf();
        let tree_origin = initiating_buffer.is_none();
        match plan.apply_with_trash(deletion, self.ports.trash()) {
            Ok(report) => {
                if tree_origin {
                    self.refresh_directory_tree_after_report(&root, &report);
                }
                let count = report.applied.len();
                let warning =
                    self.reconcile_applied_filesystem(&root, initiating_buffer, &report, true);
                let mut status = format!(
                    "applied {count} filesystem operation{}",
                    if count == 1 { "" } else { "s" }
                );
                if let Some(warning) = warning {
                    status.push_str(" · ");
                    status.push_str(&warning);
                }
                self.status(status);
            }
            Err(error) => {
                if tree_origin
                    && (!error.report.applied.is_empty() || !error.report.recovery.is_empty())
                {
                    self.refresh_directory_tree_after_report(&root, &error.report);
                }
                let warning = self.reconcile_applied_filesystem(
                    &root,
                    initiating_buffer,
                    &error.report,
                    false,
                );
                let mut message = error.to_string();
                if let Some(warning) = warning {
                    message.push_str(" · ");
                    message.push_str(&warning);
                }
                if !error.report.recovery.is_empty() || !error.report.applied.is_empty() {
                    self.error_from("Filesystem", "Filesystem plan needs recovery", message);
                } else {
                    self.action_failed(message);
                }
            }
        }
    }

    pub(super) fn reconcile_applied_filesystem(
        &mut self,
        root: &Path,
        initiating_buffer: Option<usize>,
        report: &ApplyReport,
        completed: bool,
    ) -> Option<String> {
        let mut warnings = Vec::new();
        let mut affected_directories = HashSet::new();
        let mut deleted_paths = Vec::new();
        let mut moved_sources = HashSet::new();
        for recovery in &report.recovery {
            if let Some(parent) = recovery.original.parent() {
                affected_directories.insert(parent.to_path_buf());
            }
            if recovery.kind == crate::fs_plan::RecoveryKind::Original {
                // The old path may now belong to a different file. Leave open
                // text and its accepted disk baseline intact; ordinary save
                // conflict checks must still compare against that baseline.
                warnings.push(format!(
                    "original at {} requires recovery; retained location {}",
                    recovery.original.display(),
                    recovery.retained.display()
                ));
            }
        }
        for operation in &report.applied {
            match operation {
                FsOperation::Create { path, .. } | FsOperation::Copy { to: path, .. } => {
                    if let Some(parent) = resolved_operation_path(root, path).parent() {
                        affected_directories.insert(parent.to_path_buf());
                    }
                }
                FsOperation::Rename { from, to, .. } | FsOperation::Move { from, to, .. } => {
                    let source = resolved_operation_path(root, from);
                    if let Some(parent) = source.parent() {
                        affected_directories.insert(parent.to_path_buf());
                    }
                    if matches!(operation, FsOperation::Move { .. }) {
                        moved_sources.insert(source);
                    }
                    if let Some(parent) = resolved_operation_path(root, to).parent() {
                        affected_directories.insert(parent.to_path_buf());
                    }
                }
                FsOperation::Delete { path, kind } => {
                    let path = resolved_operation_path(root, path);
                    if let Some(parent) = path.parent() {
                        affected_directories.insert(parent.to_path_buf());
                    }
                    deleted_paths.push((path, *kind));
                }
            }
        }
        affected_directories = affected_directories
            .into_iter()
            .map(|directory| {
                mapped_applied_path(root, &directory, &report.applied).unwrap_or(directory)
            })
            .collect();

        let retargeted = self
            .buffers
            .iter()
            .enumerate()
            .filter_map(|(index, buffer)| {
                let path = buffer.path.as_deref()?;
                let mapped = mapped_applied_path(root, path, &report.applied)?;
                (mapped != path).then_some((index, path.to_path_buf(), mapped))
            })
            .collect::<Vec<_>>();
        let mut git_paths = Vec::new();
        for (buffer_id, previous, mapped) in retargeted {
            if self.closed_buffers.contains(&buffer_id) {
                continue;
            }
            self.buffers[buffer_id].retarget_path(mapped.clone());
            if self.buffers[buffer_id].kind == BufferKind::File {
                self.git.forget(&previous);
                git_paths.push(mapped);
            }
            self.reparse_whole(buffer_id);
            // `lsp_touch` compares both path and language against the opened
            // document, closing the old URI before opening the new identity.
            self.lsp_touch(buffer_id);
        }

        let mut reload = Vec::new();
        let mut rebase = Vec::new();
        for (index, buffer) in self.buffers.iter().enumerate() {
            if self.closed_buffers.contains(&index) {
                continue;
            }
            let Some(path) = buffer.path.as_deref() else {
                continue;
            };
            if deleted_paths.iter().any(|(deleted, kind)| {
                path == deleted || (*kind == EntryKind::Directory && path.starts_with(deleted))
            }) {
                warnings.push(format!("open buffer has stale path {}", path.display()));
            }
            if !buffer.is_directory() {
                continue;
            }
            let affected = Some(index) == initiating_buffer
                || affected_directories.contains(path)
                || affected_directories
                    .iter()
                    .any(|directory| directory.starts_with(path));
            if !affected {
                continue;
            }
            if Some(index) == initiating_buffer && !completed {
                warnings.push(
                    "directory edits retained after partial application; refresh before retrying"
                        .to_owned(),
                );
            } else if buffer.dirty
                && Some(index) != initiating_buffer
                && !self.contains_only_deletions(index, &moved_sources)
            {
                rebase.push((index, path.to_path_buf()));
            } else {
                reload.push(index);
            }
        }
        for (index, path) in rebase {
            match self.buffers[index].rebase_directory_after_external_removals(&moved_sources) {
                Ok(true) => {}
                Ok(false) | Err(_) => warnings.push(format!(
                    "affected explorer {} kept unsaved edits; refresh it before saving",
                    path.display()
                )),
            }
        }
        let view = self.listing_view();
        for index in reload {
            self.forget_directory_view(index);
            self.forget_directory_jumps(index);
            let refresh = if Some(index) == initiating_buffer && completed {
                self.buffers[index].accept_directory_plan(self.config.editor.show_hidden_files)
            } else {
                self.buffers[index].reload_directory(view)
            };
            match refresh {
                Ok(()) => {
                    self.clear_syntax_history(index);
                    self.retire_syntax(index);
                    self.normalize_buffer(index);
                }
                Err(error) => warnings.push(format!(
                    "could not refresh explorer {}: {error}",
                    self.buffers[index].display_name()
                )),
            }
        }
        if !report.applied.is_empty() {
            // These writes are editor-owned and already complete. Reconcile
            // directly rather than depending on an optional native watcher.
            self.reconcile_git_after_filesystem(git_paths);
        }
        warnings.sort();
        warnings.dedup();
        (!warnings.is_empty()).then(|| warnings.join(" · "))
    }

    /// Keeps the completion and signature popups in step with typing.
    ///
    /// Completion is requested on a trigger character rather than on every
    /// keystroke: an open popup filters locally as the word grows, so asking
    /// again per letter would be a round trip that changes nothing.
    ///
    /// Which characters those are is the server's own answer, read from the
    /// handshake, so a language whose calls are not written `f(a, b)` is asked
    /// where its own author said to ask. Both are `false` without a server.
    fn after_insert(&mut self, text: &str) {
        let Some(character) = text.chars().next_back() else {
            return;
        };
        // A paste is already one completed edit. Its intermediate characters
        // never had their own caret positions, so refresh only the final
        // context instead of repeating filesystem work and LSP requests.
        if text.len() > character.len_utf8() && text.contains(')') && character != ')' {
            self.signature = None;
        }
        if self.explicit_completion_session().is_some() && text.chars().any(char::is_whitespace) {
            self.completion = None;
        }
        let showing_signature = self.signature.is_some();
        let (completion_trigger, signature_trigger) =
            self.active_server_capabilities()
                .map_or((false, false), |capabilities| {
                    (
                        capabilities.triggers_completion(character),
                        capabilities.triggers_signature_help(character, showing_signature),
                    )
                });
        if let Some(session) = self.explicit_completion_session() {
            if completion_trigger {
                self.restart_explicit_lsp_completion(session);
            } else if is_identifier(character) {
                self.refresh_explicit_completion_filter();
            } else {
                let head = self.active().head();
                if let Some(state) = self.completion.as_mut() {
                    state.anchor = head;
                    state.filter.clear();
                    state.selected = 0;
                }
            }
            self.after_insert_signature(character, signature_trigger, showing_signature);
            return;
        }
        let was_path_completion = self.path_completion_active();
        if let Some(source) = self.completion.as_ref().map(|state| state.source) {
            let keeps_popup = text.chars().all(|character| match source {
                CompletionSource::Language => character.is_alphanumeric() || character == '_',
                CompletionSource::Path => {
                    !is_path_token_boundary(character) && !super::is_path_separator(character)
                }
                CompletionSource::Word => is_word_completion_character(character),
            });
            // A path popup is rebuilt from the directory below rather than
            // narrowed in place. Its items are only the bounded best of a
            // listing collected for the shorter prefix, so filtering them
            // would answer the longer one from a set that never contained
            // every match for it.
            if !keeps_popup || source == CompletionSource::Path {
                self.completion = None;
            } else if let Some(state) = self.completion.as_mut() {
                state.filter.push_str(text);
                state.selected = 0;
                if state.visible_indices().is_empty() {
                    self.completion = None;
                }
            }
        }
        if super::is_path_separator(character) || self.completion.is_none() {
            self.path_completion();
        }
        if was_path_completion || self.path_completion_active() {
            return;
        }
        self.word_completion(character);
        if completion_trigger {
            self.lsp_completion();
        }
        self.after_insert_signature(character, signature_trigger, showing_signature);
    }

    /// Asks for signature help, or dismisses the popup, for one typed
    /// character.
    ///
    /// A server that lists `)` among its retrigger characters is asked again
    /// there, which is what makes `f(g(a), b)` return to `f`'s signature
    /// rather than lose it: only the server knows which call the caret is
    /// inside now, and only the context tells it that this `)` closed an inner
    /// call rather than opening a fresh one. When the server named nothing,
    /// the popup is closed locally instead, so it can never be left open over
    /// a call that has ended.
    fn after_insert_signature(&mut self, character: char, trigger: bool, showing: bool) {
        if trigger {
            self.lsp_signature(SignatureContext {
                trigger: Some(character),
                retrigger: showing,
            });
        } else if character == ')' {
            self.signature = None;
        }
    }

    /// What the active buffer's server advertised, or `None` when it has no
    /// server or none has finished its handshake yet.
    fn active_server_capabilities(&self) -> Option<&Capabilities> {
        let server = self.lsp_server_of(self.active().buffer)?;
        Some(&self.lsp_servers.get(&server)?.capabilities)
    }

    /// Whether the active buffer has a server that finished its handshake.
    pub(super) fn has_language_server(&self) -> bool {
        self.active_server_capabilities().is_some()
    }

    pub(crate) fn prompt_ui_owner(&self) -> crate::keymap::ui::Owner {
        use crate::keymap::ui::Owner;
        match self.prompt_kind {
            PromptKind::Command => Owner::CommandPrompt,
            PromptKind::ExternalProgram => Owner::ProgramPrompt,
            PromptKind::FinderPath
            | PromptKind::DirectoryTreeAction(super::TreePromptAction::Move) => Owner::PathPrompt,
            _ => Owner::TextPrompt,
        }
    }

    fn handle_command(&mut self, key: KeyStroke) -> Result<()> {
        if self.prompt_kind != PromptKind::Command {
            return self.handle_search_prompt(key);
        }
        use crate::keymap::ui::Action;
        let action = self.keymap.ui().lookup(self.prompt_ui_owner(), key);
        if let Some(action) = action
            && self.handle_prompt_action(action)?
        {
            return Ok(());
        }
        match action {
            Some(Action::Accept) => {
                if self
                    .matching_path_hints()
                    .is_some_and(|hints| self.palette_enter_accepts_path_hint(&hints))
                {
                    self.complete_selected_command();
                    return Ok(());
                }
                // Completion or a prefilled prompt may supply text without a
                // paste event. Never execute an undisplayed control suffix.
                if self.reject_prompt_controls(
                    &self.command.clone(),
                    "Control characters are not allowed; input was not submitted",
                ) {
                    return Ok(());
                }
                let command =
                    if matches!(self.command.split_whitespace().next(), Some("pipe" | "|")) {
                        self.command.trim_start()
                    } else {
                        self.command.trim()
                    }
                    .to_owned();
                if command.is_empty() {
                    return Ok(());
                }
                let name = command.split_whitespace().next().unwrap_or_default();
                let spec = resolve_command(name);
                let plugin = self.plugin_command_named(name);
                let description = if let Some(spec) = spec {
                    spec.description.to_owned()
                } else if let Some(plugin) = plugin {
                    plugin.description.clone()
                } else {
                    self.complete_selected_command();
                    return Ok(());
                };
                let availability =
                    spec.map(|spec| self.command_capabilities().command_availability(spec));
                if let Some(CommandAvailability::Unavailable(reason)) = availability {
                    // The palette leaves this command out, so while it is
                    // open nothing on screen could say why Enter did
                    // nothing. Close it as an attempted command does and
                    // echo the refusal in the interaction line instead.
                    // Nothing runs, so this ends as a cancelled prompt does.
                    self.command.clear();
                    self.command_cursor = 0;
                    self.command_selection = 0;
                    self.command_selection_anchor = None;
                    let selection = self.prompt_selection.take();
                    self.set_editing_role(Mode::Normal);
                    self.collapse_prompt_selection(selection);
                    self.mark_unavailable(reason.clone());
                    self.report_completed_action(
                        &format!(":{name}"),
                        &description,
                        CommandOutcome::Unavailable(reason),
                    );
                    if let Some(mode) = self.grammar.preferred_mode() {
                        self.set_editing_role(mode);
                    }
                    return Ok(());
                }
                let has_argument = command
                    .split_once(char::is_whitespace)
                    .is_some_and(|(_, argument)| !argument.trim().is_empty());
                if let Some(spec) = spec
                    && !has_argument
                    && (spec.arguments.is_required()
                        || (spec.id
                            == CommandId::Colon(crate::command::ColonCommand::ChangeDirectory)
                            && self.contextual_directory().is_none()))
                {
                    self.command = format!("{} ", spec.name);
                    self.command_cursor = self.command.chars().count();
                    self.command_selection = 0;
                    return Ok(());
                }
                // Schema errors are correctable input, so unlike a successful
                // command they leave the palette and its text open. This is
                // also where argumentless commands reject accidental extras.
                let invocation = match self.parse_command(&command) {
                    Ok(invocation) => invocation,
                    Err(error) => {
                        self.action_failed(error.to_string());
                        return Ok(());
                    }
                };
                self.command.clear();
                self.command_cursor = 0;
                self.command_selection = 0;
                self.set_editing_role(
                    if matches!(
                        invocation.id(),
                        CommandId::Colon(
                            ColonCommand::DescribeKey
                                | ColonCommand::DescribeMode
                                | ColonCommand::ActionBrowser
                        )
                    ) {
                        self.prompt_origin_mode
                    } else {
                        Mode::Normal
                    },
                );
                if matches!(
                    invocation.id(),
                    CommandId::Colon(
                        ColonCommand::DescribeKey
                            | ColonCommand::DescribeMode
                            | ColonCommand::ActionBrowser
                    )
                ) {
                    let name = self.prompt_origin_binding_mode.clone();
                    self.restore_binding_mode(self.prompt_origin_mode, name.as_deref());
                }
                let outcome = self.execute(invocation)?;
                self.report_completed_action(&format!(":{name}"), &description, outcome);
                if let Some(mode) = self.grammar.preferred_mode()
                    && (!matches!(self.mode, Mode::Command | Mode::List)
                        && !self.accepts_text_input())
                {
                    self.set_editing_role(mode);
                }
            }
            Some(Action::Previous) => self.select_previous_command(),
            Some(Action::Next) => self.select_next_command(),
            Some(Action::First) => {
                self.command_selection = 0;
                self.anchor_command_selection();
            }
            Some(Action::Last) => {
                self.command_selection = self.command_hint_count().saturating_sub(1);
                self.anchor_command_selection();
            }
            Some(Action::Complete) => self.complete_selected_command(),
            None if matches!(key.code, KeyCode::Char(_))
                && !key
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::ALT) =>
            {
                let KeyCode::Char(ch) = key.code else {
                    unreachable!()
                };
                prompt_insert(&mut self.command, self.command_cursor, ch);
                self.command_cursor += 1;
                self.command_selection = 0;
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn picker_ui_owner(&self) -> crate::keymap::ui::Owner {
        if self.finder.is_some() {
            crate::keymap::ui::Owner::Finder
        } else {
            crate::keymap::ui::Owner::FilePicker
        }
    }

    fn handle_picker(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::Action;
        let owner = self.picker_ui_owner();
        let leader_active = self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.query.is_empty());
        let action = self
            .keymap
            .ui()
            .lookup_with_leader(owner, key, leader_active);
        if action == Some(Action::Cancel) {
            self.close_file_picker();
            return Ok(());
        }
        // Pacing holds a ranked answer back from the reader, never from the
        // reader's own keys. Every key but a query edit reads the list —
        // moving the selection, opening a row, switching mode — and reads it
        // as the ranker last left it, so nothing is accepted from a list that
        // has already been answered.
        if !edits_picker_query(key, action) {
            self.publish_paced_picker_rows();
        }

        if action == Some(Action::ToggleMode) {
            self.toggle_finder_mode();
            return Ok(());
        }
        if self.finder.is_some() {
            return self.handle_resource_picker(key, action);
        }

        let page = 10;
        let mut selection_changed = false;
        let mut query_changed = false;
        let result: Result<Option<PickerTarget>> = match action {
            Some(Action::Previous) => {
                self.picker.as_mut().unwrap().up();
                selection_changed = true;
                Ok(None)
            }
            Some(Action::Next) => {
                self.picker.as_mut().unwrap().down();
                selection_changed = true;
                Ok(None)
            }
            Some(Action::PageUp) => {
                self.picker.as_mut().unwrap().page_up(page);
                selection_changed = true;
                Ok(None)
            }
            Some(Action::PageDown) => {
                self.picker.as_mut().unwrap().page_down(page);
                selection_changed = true;
                Ok(None)
            }
            Some(Action::SplitHorizontal) => {
                let target = self.picker.as_ref().and_then(FilePicker::selected_target);
                if let Some(target) = target {
                    self.close_file_picker();
                    let was_showing = self.active().buffer;
                    self.split(Axis::Vertical, Some(target.path.clone()))?;
                    self.land_on_picker_target(&target, was_showing);
                }
                return Ok(());
            }
            Some(Action::SplitVertical) => {
                let target = self.picker.as_ref().and_then(FilePicker::selected_target);
                if let Some(target) = target {
                    self.close_file_picker();
                    let was_showing = self.active().buffer;
                    self.split(Axis::Horizontal, Some(target.path.clone()))?;
                    self.land_on_picker_target(&target, was_showing);
                }
                return Ok(());
            }
            Some(Action::TogglePreview) => {
                let picker = self.picker.as_mut().unwrap();
                picker.show_preview = !picker.show_preview;
                Ok(None)
            }
            Some(Action::First) => {
                self.picker.as_mut().unwrap().first();
                selection_changed = true;
                Ok(None)
            }
            Some(Action::Last) => {
                self.picker.as_mut().unwrap().last();
                selection_changed = true;
                Ok(None)
            }
            Some(Action::MoveLeft) => {
                self.picker.as_mut().unwrap().query_left();
                Ok(None)
            }
            Some(Action::MoveRight) => {
                self.picker.as_mut().unwrap().query_right();
                Ok(None)
            }
            Some(Action::Backspace) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor > 0;
                if self.file_scanner.is_some() {
                    picker.backspace_query_unranked();
                } else {
                    picker.backspace_query();
                }
                selection_changed = query_changed;
                Ok(None)
            }
            Some(Action::DeleteBackward) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor > 0;
                if self.file_scanner.is_some() {
                    picker.backspace_query_unranked();
                } else {
                    picker.backspace_query();
                }
                selection_changed = query_changed;
                Ok(None)
            }
            Some(Action::Delete) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor < picker.query.chars().count();
                if self.file_scanner.is_some() {
                    picker.delete_query_unranked();
                } else {
                    picker.delete_query();
                }
                selection_changed = query_changed;
                Ok(None)
            }
            Some(Action::DeleteWordBackward) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor > 0;
                if self.file_scanner.is_some() {
                    picker.delete_query_word_unranked();
                } else {
                    picker.delete_query_word();
                }
                selection_changed = query_changed;
                Ok(None)
            }
            Some(Action::DeleteToEnd) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor < picker.query.chars().count();
                if self.file_scanner.is_some() {
                    picker.delete_query_end_unranked();
                } else {
                    picker.delete_query_end();
                }
                selection_changed = query_changed;
                Ok(None)
            }
            Some(Action::MoveStart) => {
                self.picker.as_mut().unwrap().query_cursor = 0;
                Ok(None)
            }
            Some(Action::MoveEnd) => {
                let picker = self.picker.as_mut().unwrap();
                picker.query_cursor = picker.query.chars().count();
                Ok(None)
            }
            Some(Action::Accept) => Ok(self.picker.as_ref().and_then(FilePicker::selected_target)),
            None if matches!(key.code, KeyCode::Char(_))
                && !key
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) =>
            {
                let KeyCode::Char(character) = key.code else {
                    unreachable!()
                };
                if self.file_scanner.is_some() {
                    self.picker
                        .as_mut()
                        .unwrap()
                        .insert_query_unranked(character);
                } else {
                    self.picker.as_mut().unwrap().insert_query(character);
                }
                selection_changed = true;
                query_changed = true;
                Ok(None)
            }
            _ => Ok(None),
        };
        self.restart_content_scan_if_needed();
        if query_changed {
            self.rank_resource_finder();
        }
        if selection_changed {
            self.refresh_file_picker_preview();
        }
        if let Some(target) = result? {
            self.close_file_picker();
            let was_showing = self.active().buffer;
            self.open_file(target.path.clone())?;
            self.land_on_picker_target(&target, was_showing);
        }
        Ok(())
    }

    fn handle_resource_picker(
        &mut self,
        key: KeyStroke,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        use crate::keymap::ui::Action;
        let page = 10;
        let mut query_changed = false;
        match action {
            Some(Action::Previous) => {
                self.finder.as_mut().unwrap().up();
            }
            Some(Action::Next) => {
                self.finder.as_mut().unwrap().down();
            }
            Some(Action::PageUp) => {
                self.finder.as_mut().unwrap().page_up(page);
            }
            Some(Action::PageDown) => {
                self.finder.as_mut().unwrap().page_down(page);
            }
            Some(Action::First) => self.finder.as_mut().unwrap().first(),
            Some(Action::Last) => self.finder.as_mut().unwrap().last(),
            Some(Action::MoveLeft) => {
                self.picker.as_mut().unwrap().query_left();
            }
            Some(Action::MoveRight) => {
                self.picker.as_mut().unwrap().query_right();
            }
            Some(Action::Backspace) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor > 0;
                if self.file_scanner.is_some() {
                    picker.backspace_query_unranked();
                } else {
                    picker.backspace_query();
                }
            }
            Some(Action::DeleteBackward) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor > 0;
                if self.file_scanner.is_some() {
                    picker.backspace_query_unranked();
                } else {
                    picker.backspace_query();
                }
            }
            Some(Action::Delete) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor < picker.query.chars().count();
                if self.file_scanner.is_some() {
                    picker.delete_query_unranked();
                } else {
                    picker.delete_query();
                }
            }
            Some(Action::DeleteWordBackward) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor > 0;
                if self.file_scanner.is_some() {
                    picker.delete_query_word_unranked();
                } else {
                    picker.delete_query_word();
                }
            }
            Some(Action::DeleteToEnd) => {
                let picker = self.picker.as_mut().unwrap();
                query_changed = picker.query_cursor < picker.query.chars().count();
                if self.file_scanner.is_some() {
                    picker.delete_query_end_unranked();
                } else {
                    picker.delete_query_end();
                }
            }
            Some(Action::MoveStart) => {
                self.picker.as_mut().unwrap().query_cursor = 0;
            }
            Some(Action::MoveEnd) => {
                let picker = self.picker.as_mut().unwrap();
                picker.query_cursor = picker.query.chars().count();
            }
            Some(Action::SplitHorizontal) => {
                let target = self
                    .finder
                    .as_ref()
                    .zip(self.picker.as_ref())
                    .and_then(|(finder, picker)| finder.selected_target(picker));
                if let Some(FinderTarget::File(target)) = target {
                    self.close_file_picker();
                    let was_showing = self.active().buffer;
                    self.split(Axis::Vertical, Some(target.path.clone()))?;
                    self.land_on_picker_target(&target, was_showing);
                }
                return Ok(());
            }
            Some(Action::SplitVertical) => {
                let target = self
                    .finder
                    .as_ref()
                    .zip(self.picker.as_ref())
                    .and_then(|(finder, picker)| finder.selected_target(picker));
                if let Some(FinderTarget::File(target)) = target {
                    self.close_file_picker();
                    let was_showing = self.active().buffer;
                    self.split(Axis::Horizontal, Some(target.path.clone()))?;
                    self.land_on_picker_target(&target, was_showing);
                }
                return Ok(());
            }
            Some(Action::TogglePreview) => {
                let picker = self.picker.as_mut().unwrap();
                picker.show_preview = !picker.show_preview;
            }
            Some(Action::Accept) => {
                if let (Some(finder), Some(picker)) = (self.finder.as_ref(), self.picker.as_ref())
                    && let Some(target) = finder.selected_target(picker)
                {
                    self.activate_finder_target(target);
                }
                return Ok(());
            }
            None if matches!(key.code, KeyCode::Char(_))
                && !key
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) =>
            {
                let KeyCode::Char(character) = key.code else {
                    unreachable!()
                };
                if self.file_scanner.is_some() {
                    self.picker
                        .as_mut()
                        .unwrap()
                        .insert_query_unranked(character);
                } else {
                    self.picker.as_mut().unwrap().insert_query(character);
                }
                query_changed = true;
            }
            _ => {}
        }
        self.restart_content_scan_if_needed();
        if query_changed {
            self.rank_resource_finder();
        }
        self.refresh_finder_preview();
        Ok(())
    }

    /// Lands on what a picker row named: the line of a content match, or,
    /// for a row naming only a file, the view this pane last showed it in.
    pub(super) fn land_on_picker_target(&mut self, target: &PickerTarget, was_showing: usize) {
        if target.row.is_some() {
            self.select_picker_target(target);
        } else {
            self.resume_markdown_page(was_showing);
        }
    }

    pub(super) fn select_picker_target(&mut self, target: &PickerTarget) {
        let Some(row) = target.row else {
            return;
        };
        let buffer_id = self.active().buffer;
        if self.buffers[buffer_id].path.as_deref() != Some(target.path.as_path()) {
            return;
        }
        let row = row.min(self.buffers[buffer_id].len_lines().saturating_sub(1));
        let column = target.column.min(self.buffers[buffer_id].line_len(row));
        let offset = self.buffers[buffer_id].line_to_offset(row) + column;
        self.active_mut()
            .replace_selection(Selection::point(offset));
    }

    pub(super) fn execute_editor_command(&mut self, command: EditorCommand) -> Result<()> {
        self.with_selection_action(|app| app.execute_editor_command_action(command))
    }

    pub(super) fn execute_counted_editor_command(
        &mut self,
        command: EditorCommand,
        count: usize,
    ) -> Result<()> {
        self.with_selection_action(|app| app.execute_editor_command_count(command, count))
    }

    fn is_line_selection_action(command: EditorCommand) -> bool {
        matches!(
            command,
            EditorCommand::SelectLine
                | EditorCommand::SelectLineUp
                | EditorCommand::ExtendLineAbove
                | EditorCommand::ExtendLineBelow
                | EditorCommand::SelectInsideParagraph
                | EditorCommand::SelectAroundParagraph
        )
    }

    fn is_atomic_selection_action(command: EditorCommand) -> bool {
        crate::keymap::temporary::is_atomic_selection_action(command)
    }

    fn finish_atomic_line_selection(&mut self, command: EditorCommand) {
        if crate::keymap::temporary::discards_temporary(command) {
            self.line_select = None;
        }
    }

    fn execute_editor_command_action(&mut self, command: EditorCommand) -> Result<()> {
        self.execute_editor_command_count(command, 1)
    }

    fn execute_editor_command_count(&mut self, command: EditorCommand, count: usize) -> Result<()> {
        self.execute_editor_command_with_address(command, count, None)
    }

    fn execute_editor_command_with_address(
        &mut self,
        command: EditorCommand,
        count: usize,
        address: Option<usize>,
    ) -> Result<()> {
        self.note_change_command(command);
        use EditorCommand as Command;
        let role = match command {
            Command::TerminalEnterInput
            | Command::AppendAfter
            | Command::InsertLineStart
            | Command::InsertLineEnd
            | Command::OpenLineBelow
            | Command::OpenLineAbove => Some(Mode::Insert),
            _ => None,
        };
        if role.is_some_and(|role| !self.require_editing_role(role)) {
            return Ok(());
        }
        self.finish_atomic_line_selection(command);
        // Retire the temporary gesture for atomic edits without changing mode.
        // Row extent belongs to the selection and survives this bookkeeping.
        if matches!(
            command,
            Command::ReplaceWithRegister
                | Command::DeleteSelection
                | Command::DeleteSelectionForChange
        ) {
            self.line_select = None;
        }
        if self.handle_merge_command(command) {
            return Ok(());
        }
        if self.handle_directory_tree_command(command)? {
            return Ok(());
        }
        if let Some(reason) = CommandId::Editor(command).platform_unavailable() {
            self.mark_unavailable(reason);
            return Ok(());
        }
        if self.refuse_in_editor_mode(CommandId::Editor(command)) {
            return Ok(());
        }

        // Before the read-only check, because a terminal is not read only —
        // it is not a document at all, and the buffer whose permissions that
        // check reads is the one hidden behind it.
        if let Some(id) = self.active_terminal() {
            let linewise_extent = self
                .terminals
                .get(id)
                .and_then(|session| session.review_selection_state())
                .is_some_and(|(_, selection)| selection.is_linewise());
            if !crate::keymap::temporary::continues_temporary(command)
                && let Some((mode, name)) = self.take_temporary_mode()
            {
                self.restore_binding_mode(mode, name.as_deref());
            }
            if self.execute_terminal_command_count(id, command, linewise_extent, count) {
                return Ok(());
            }
        }
        if let Some(reason) = self.active_buffer().read_only_reason()
            && command.is_mutating()
        {
            if !matches!(
                command,
                Command::CutSelection
                    | Command::CutSelectionForChange
                    | Command::CutSelectionOrLinesForChange
                    | Command::ReplaceWithRegister
                    | Command::DeleteSelection
                    | Command::PasteAfter
                    | Command::PasteBefore
                    | Command::DirectoryPaste
                    | Command::PasteAfterOrReplace
                    | Command::PasteBeforeOrReplace
                    | Command::ClipboardPaste
                    | Command::ClipboardPasteAfter
                    | Command::ClipboardPasteBefore
                    | Command::DeleteSelectionForChange
            ) {
                self.set_editing_role(Mode::Normal);
            }
            self.action_failed(reason);
            return Ok(());
        }

        // Explicit view alignment is honored until the next editor command.
        // Alignment and scroll commands set this back to true below.
        self.active_mut().preserve_scroll = false;
        // A popup is anchored to a caret position; any command that is not
        // about the popup itself may move that caret, so it goes.
        let preserves_explicit_completion = self.explicit_completion_session().is_some()
            && matches!(
                command,
                Command::DeleteCharBackward | Command::DeleteCharForward
            );
        if !matches!(command, Command::TriggerCompletion) && !preserves_explicit_completion {
            self.completion = None;
        }
        if !matches!(command, Command::ShowDocumentation) {
            self.hover = None;
        }
        self.apply_mode_selection_extent();
        let linewise_extent = self.active().selection.is_linewise();
        // A line selection lives only for as long as `x`/`X` keep arriving.
        // Anything else ends it and hands the mode back, so `j` after `x` is a
        // plain motion rather than an extension.
        if !crate::keymap::temporary::continues_temporary(command)
            && let Some((mode, name)) = self.take_temporary_mode()
            && !matches!(
                command,
                Command::CutSelection
                    | Command::CutSelectionForChange
                    | Command::CutSelectionOrLinesForChange
                    | Command::ReplaceWithRegister
                    | Command::DeleteSelection
                    | Command::DeleteSelectionForChange
            )
        {
            self.restore_binding_mode(mode, name.as_deref());
        }
        if self.handle_media_command(command) {
            return Ok(());
        }
        match command {
            Command::MediaShowPage
            | Command::MediaZoomIn
            | Command::MediaZoomOut
            | Command::MediaFit
            | Command::MediaActualSize
            | Command::MediaPanLeft
            | Command::MediaPanRight
            | Command::MediaMoveUp
            | Command::MediaMoveDown
            | Command::MediaCopySelection
            | Command::MediaBack
            | Command::MediaSelectAll => {
                self.status("media commands require an image or PDF pane");
            }
            Command::MediaSelectionClear | Command::MediaLeave => {
                self.action_failed("media commands require an image or PDF pane");
            }
            Command::ToggleDirectoryTree
            | Command::FocusDirectoryTree
            | Command::DirectoryTreeUp
            | Command::DirectoryTreeDown
            | Command::DirectoryTreeCollapse
            | Command::DirectoryTreeSelectParent
            | Command::DirectoryTreeExpand
            | Command::DirectoryTreeSelectFirstChild
            | Command::DirectoryTreeSearch
            | Command::DirectoryTreeSearchNext
            | Command::DirectoryTreeSearchPrevious
            | Command::DirectoryTreeFirst
            | Command::DirectoryTreeLast
            | Command::DirectoryTreePageUp
            | Command::DirectoryTreePageDown
            | Command::DirectoryTreeOpen
            | Command::DirectoryTreeClose
            | Command::DirectoryTreeRefresh => unreachable!("tree commands are handled first"),
            Command::DirectoryTreeLegend
            | Command::DirectoryTreeVertical
            | Command::DirectoryTreeHorizontal
            | Command::DirectoryTreePane1
            | Command::DirectoryTreePane2
            | Command::DirectoryTreePane3
            | Command::DirectoryTreePane4
            | Command::DirectoryTreePane5
            | Command::DirectoryTreePane6
            | Command::DirectoryTreePane7
            | Command::DirectoryTreePane8
            | Command::DirectoryTreePane9
            | Command::DirectoryTreeNew
            | Command::DirectoryTreeRename
            | Command::DirectoryTreeDelete
            | Command::DirectoryTreeMove => unreachable!("tree commands are handled first"),
            Command::FitSelectionForNormalMode => self.fit_selection_for_normal_mode(),
            Command::ModeEnter => self.action_failed("mode-enter requires a mode argument"),
            Command::OpenCommandPalette => self.open_prompt(PromptKind::Command),
            Command::MoveLeft => self.motion(Motion::Left),
            Command::MoveRight => self.motion(Motion::Right),
            Command::MoveLeftOnLine => self.motion(Motion::LeftOnLine),
            Command::MoveRightOnLine => {
                let motion = if self.step_exclusive && self.motion_extends() {
                    Motion::RightPastLine
                } else {
                    Motion::RightOnLine
                };
                self.motion(motion);
            }
            Command::MoveUp => self.motion(Motion::Up),
            Command::MoveDown => self.motion(Motion::Down),
            Command::MoveLineStart => self.motion(Motion::LineStart),
            Command::MoveLineEnd => self.motion(Motion::LineEnd),
            Command::MoveLineEndDown => self.move_line_end_down(count),
            Command::MoveFirstNonWhitespace => self.motion(Motion::FirstNonWhitespace),
            Command::MoveFirstNonBlank => self.motion(Motion::FirstNonBlank),
            Command::MoveFirstNonBlankDown => self.move_first_non_blank_down(count),
            Command::MoveToPastedText => self.move_to_pasted_text(),
            Command::MoveToUndoneChange => self.move_to_undone_change(),
            Command::GotoCountedLine => self.goto_counted_line(address),
            Command::ExtendByCount => self.extend_by_count(count),
            // The file boundaries are the two motions that can cross an
            // arbitrary distance, so they are the two that record a jump.
            Command::MoveFileStart => {
                self.push_jump();
                self.motion(Motion::FileStart);
            }
            Command::MoveLastLine => self.goto_document_line(address),
            Command::MoveFileEnd => {
                self.push_jump();
                self.motion(Motion::FileEnd);
            }
            Command::SelectWordForChange | Command::SelectLongWordForChange => {
                self.select_words_for_change(command == Command::SelectLongWordForChange, count);
            }
            Command::SelectWordForOperator
            | Command::SelectLongWordForOperator
            | Command::SelectWordForDelete
            | Command::SelectLongWordForDelete => self.select_words_for_operator(
                matches!(
                    command,
                    Command::SelectLongWordForOperator | Command::SelectLongWordForDelete
                ),
                count,
                matches!(
                    command,
                    Command::SelectWordForDelete | Command::SelectLongWordForDelete
                ),
            ),
            Command::SelectLinesForOperator => {
                self.select_rows_for_operator(0, count.saturating_sub(1));
            }
            Command::SelectLinesForDelete => self.select_lines_for_delete(),
            Command::SelectLinesDownForOperator => self.select_rows_for_operator(0, count),
            Command::SelectLinesUpForOperator => self.select_rows_for_operator(count, 0),
            Command::MoveWordForward => self.word_motion(Motion::WordForward, command),
            Command::MoveWordBackward => self.word_motion(Motion::WordBack, command),
            Command::MoveWordEnd => self.word_motion(Motion::WordEnd, command),
            Command::MoveLongWordForward => self.word_motion(Motion::LongWordForward, command),
            Command::MoveLongWordBackward => self.word_motion(Motion::LongWordBack, command),
            Command::MoveLongWordEnd => self.word_motion(Motion::LongWordEnd, command),
            Command::MoveWordOrEmptyRowForward => {
                self.vim_forward_word_motion(Motion::WordOrEmptyRowForward);
            }
            Command::MoveWordOrEmptyRowBackward => self.motion(Motion::WordOrEmptyRowBack),
            Command::MoveLongWordOrEmptyRowForward => {
                self.vim_forward_word_motion(Motion::LongWordOrEmptyRowForward);
            }
            Command::MoveLongWordOrEmptyRowBackward => {
                self.motion(Motion::LongWordOrEmptyRowBack);
            }
            Command::GotoNextParagraphBoundary => self.motion(Motion::NextParagraphBoundary),
            Command::GotoPreviousParagraphBoundary => {
                self.motion(Motion::PreviousParagraphBoundary)
            }
            Command::GotoNextParagraph => self.motion(Motion::NextParagraph),
            Command::GotoPreviousParagraph => self.motion(Motion::PreviousParagraph),
            Command::FindNextCharOnLine
            | Command::FindPreviousCharOnLine
            | Command::FindTillNextCharOnLine
            | Command::FindTillPreviousCharOnLine
            | Command::FindNextChar
            | Command::FindPreviousChar
            | Command::FindTillNextChar
            | Command::FindTillPreviousChar
            | Command::ReplaceChar
            | Command::BlockReplace
            | Command::ReplaceCharacters
            | Command::SurroundAdd
            | Command::SurroundReplace
            | Command::SurroundDelete
            | Command::SelectRegister
            | Command::InsertRegister
            | Command::RecordMacro
            | Command::ReplayMacro
            | Command::ReplayMacroOrLast => {
                unreachable!("character-taking commands are intercepted before execution")
            }
            Command::RepeatFind => self.repeat_character_find(false, count),
            Command::RepeatFindReverse => self.repeat_character_find(true, count),
            Command::StopMacroRecording => self.stop_macro_recording(),
            Command::RecordDefaultMacro => self.record_default_macro(),
            Command::RepeatLastChange => {
                self.repeat_last_change(None)?;
            }
            Command::RepeatLastChangeCommand => {
                self.repeat_last_change_command(None)?;
            }
            Command::ReplayDefaultMacro => {
                self.replay_macro(DEFAULT_MACRO_REGISTER, 1)?;
            }
            Command::ReplayLastMacro => {
                self.replay_last_macro(1)?;
            }
            Command::ListMacros => self.open_macro_list(),
            Command::PageUp => self.motion(Motion::PageUp),
            Command::PageDown => self.motion(Motion::PageDown),
            Command::HalfPageUp => self.motion(Motion::HalfPageUp),
            Command::HalfPageDown => self.motion(Motion::HalfPageDown),
            Command::InsertCounted => {
                self.action_failed("insert-counted requires a position argument")
            }
            Command::AppendAfter => self.enter_insert(true),
            Command::InsertLineStart => {
                self.motion(Motion::LineStart);
                self.enter_insert(false);
            }
            Command::InsertLineEnd => {
                let buffer = self.active_buffer();
                let selection = self.active().selection.transform(|range| {
                    let row = buffer.offset_to_row(range.head);
                    Range::point(buffer.line_to_offset(row) + buffer.line_len(row))
                });
                self.active_mut().replace_selection(selection);
                self.append_insert = None;
                self.set_editing_role(Mode::Insert);
            }
            Command::OpenLineBelow => self.open_line(false),
            Command::OpenLineAbove => self.open_line(true),
            Command::ToggleCase => self.toggle_case(),
            Command::Lowercase => self.change_case(Some(false)),
            Command::Uppercase => self.change_case(Some(true)),
            Command::MoveWordEndForward => self.vim_forward_word_motion(Motion::WordEndForward),
            Command::MoveLongWordEndForward => {
                self.vim_forward_word_motion(Motion::LongWordEndForward);
            }
            Command::MoveWordEndBackward => self.motion(Motion::WordEndBackward),
            Command::MoveLongWordEndBackward => self.motion(Motion::LongWordEndBackward),
            Command::CutCharacters => self.cut_characters(count, false),
            Command::CutCharactersForChange => self.cut_characters(count, true),
            Command::ToggleCaseCharacters => self.toggle_case_characters(count),
            Command::YankLines => self.yank_lines(count),
            Command::SelectionUndo => self.restore_selection_history(false),
            Command::SelectionRedo => self.restore_selection_history(true),
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::Yank => {
                self.yank(linewise_extent);
            }
            Command::YankLine => {
                self.yank_line();
            }
            Command::DirectoryPaste => self.directory_paste_count(linewise_extent, count),
            Command::PasteAfterOrReplace => self.paste_count(
                super::editing::Paste::AfterOrReplace,
                linewise_extent,
                count,
            ),
            Command::PasteAfter => {
                self.paste_count(super::editing::Paste::After, linewise_extent, count)
            }
            Command::ReplaceWithRegister => {
                self.paste_count(super::editing::Paste::Replace, linewise_extent, count)
            }
            Command::PasteBefore => {
                self.paste_count(super::editing::Paste::Before, linewise_extent, count)
            }
            Command::PasteBeforeOrReplace => self.paste_count(
                super::editing::Paste::BeforeOrReplace,
                linewise_extent,
                count,
            ),
            Command::Reindent => self.reindent(),
            Command::Indent => self.indent(false, count),
            Command::Unindent => self.indent(true, count),
            Command::ToggleComments => self.toggle_comments(),
            Command::CutSelection => self.cut_selection(false, linewise_extent),
            Command::CutSelectionForChange => self.cut_selection(true, false),
            Command::CutSelectionOrLinesForChange => self.cut_selection(true, linewise_extent),
            Command::DeleteSelection => self.delete_selection_or_char(false, linewise_extent),
            Command::DeleteSelectionForChange => self.delete_selection_or_char(true, false),
            Command::SelectLine => self.extend_line(true),
            Command::SelectLineUp => self.select_line_up(),
            Command::ExtendLineAbove => self.extend_line(false),
            Command::ExtendLineBelow => self.extend_line(true),
            Command::SelectAll => self.select_all(),
            Command::MatchBracket => self.match_bracket(),
            Command::MatchPair => self.match_pair(),
            Command::CollapseSelectionStart => self.collapse_selection_raw(true),
            Command::CollapseSelectionHead => self.collapse_selection_raw(false),
            Command::CollapseSelection => self.collapse_selection(),
            Command::FlipSelection => self.flip_selection(),
            Command::BlockSwitchCorner => self.block_switch_corner(false),
            Command::BlockSwitchCornerHorizontal => self.block_switch_corner(true),
            Command::BlockExtendLineEnd => self.block_extend_line_end(),
            Command::BlockCut => self.block_cut(false),
            Command::BlockChange => self.block_cut(true),
            Command::BlockYank => self.block_yank(),
            Command::BlockPut => self.block_put(count),
            Command::BlockInsert => self.block_insert(false),
            Command::BlockAppend => self.block_insert(true),
            Command::BlockLowercase => {
                self.block_change_case(super::visual_block::BlockCase::Lower)
            }
            Command::BlockUppercase => {
                self.block_change_case(super::visual_block::BlockCase::Upper)
            }
            Command::BlockToggleCase => {
                self.block_change_case(super::visual_block::BlockCase::Toggle)
            }
            Command::BlockIndent => self.block_shift(false, count),
            Command::BlockUnindent => self.block_shift(true, count),
            Command::NumberIncrement => self.add_to_numbers(count as i128, false),
            Command::NumberDecrement => self.add_to_numbers(-(count as i128), false),
            Command::NumberIncrementProgressive => self.add_to_numbers(count as i128, true),
            Command::NumberDecrementProgressive => self.add_to_numbers(-(count as i128), true),
            Command::SelectLastVisual => self.select_last_visual(),
            Command::InsertAtLastInsert => self.insert_at_last_insert(),
            Command::ExpandSyntaxSelection => self.expand_syntax_selection()?,
            Command::ShrinkSyntaxSelection => self.shrink_syntax_selection()?,
            Command::SelectSyntaxParent => {
                self.transform_syntax_selection(SyntaxSelectionTransform::Parent)?
            }
            Command::SelectSyntaxChild => {
                self.transform_syntax_selection(SyntaxSelectionTransform::FirstNamedChild)?
            }
            Command::SelectPreviousSyntaxSibling => {
                self.transform_syntax_selection(SyntaxSelectionTransform::PreviousNamedSibling)?
            }
            Command::SelectNextSyntaxSibling => {
                self.transform_syntax_selection(SyntaxSelectionTransform::NextNamedSibling)?
            }
            Command::SelectSyntaxFunction => {
                self.select_syntax_object(SyntaxObject::Function, SyntaxObjectPart::Around)?
            }
            Command::SelectInsideSyntaxFunction => {
                self.select_syntax_object(SyntaxObject::Function, SyntaxObjectPart::Inside)?
            }
            Command::SelectSyntaxClass => {
                self.select_syntax_object(SyntaxObject::Class, SyntaxObjectPart::Around)?
            }
            Command::SelectInsideSyntaxClass => {
                self.select_syntax_object(SyntaxObject::Class, SyntaxObjectPart::Inside)?
            }
            Command::SelectSyntaxParameter => {
                self.select_syntax_object(SyntaxObject::Parameter, SyntaxObjectPart::Around)?
            }
            Command::SelectInsideSyntaxParameter => {
                self.select_syntax_object(SyntaxObject::Parameter, SyntaxObjectPart::Inside)?
            }
            Command::SelectAroundParentheses => {
                self.select_delimiter(Some(DelimiterPair::Parentheses), SyntaxObjectPart::Around)?
            }
            Command::SelectInsideParentheses => {
                self.select_delimiter(Some(DelimiterPair::Parentheses), SyntaxObjectPart::Inside)?
            }
            Command::SelectAroundSquareBrackets => self.select_delimiter(
                Some(DelimiterPair::SquareBrackets),
                SyntaxObjectPart::Around,
            )?,
            Command::SelectInsideSquareBrackets => self.select_delimiter(
                Some(DelimiterPair::SquareBrackets),
                SyntaxObjectPart::Inside,
            )?,
            Command::SelectAroundBraces => {
                self.select_delimiter(Some(DelimiterPair::Braces), SyntaxObjectPart::Around)?
            }
            Command::SelectInsideBraces => {
                self.select_delimiter(Some(DelimiterPair::Braces), SyntaxObjectPart::Inside)?
            }
            Command::SelectAroundAngleBrackets => {
                self.select_delimiter(Some(DelimiterPair::AngleBrackets), SyntaxObjectPart::Around)?
            }
            Command::SelectInsideAngleBrackets => {
                self.select_delimiter(Some(DelimiterPair::AngleBrackets), SyntaxObjectPart::Inside)?
            }
            Command::SelectAroundDoubleQuotes => {
                self.select_delimiter(Some(DelimiterPair::DoubleQuotes), SyntaxObjectPart::Around)?
            }
            Command::SelectInsideDoubleQuotes => {
                self.select_delimiter(Some(DelimiterPair::DoubleQuotes), SyntaxObjectPart::Inside)?
            }
            Command::SelectAroundSingleQuotes => {
                self.select_delimiter(Some(DelimiterPair::SingleQuotes), SyntaxObjectPart::Around)?
            }
            Command::SelectInsideSingleQuotes => {
                self.select_delimiter(Some(DelimiterPair::SingleQuotes), SyntaxObjectPart::Inside)?
            }
            Command::SelectAroundBackticks => {
                self.select_delimiter(Some(DelimiterPair::Backticks), SyntaxObjectPart::Around)?
            }
            Command::SelectInsideBackticks => {
                self.select_delimiter(Some(DelimiterPair::Backticks), SyntaxObjectPart::Inside)?
            }
            Command::SelectInsideTag => self.select_tag_object(TextObjectPart::Inside, count),
            Command::SelectAroundTag => self.select_tag_object(TextObjectPart::Around, count),
            Command::SelectInsideWord => {
                self.select_word_object(false, TextObjectPart::Inside, count, false)
            }
            Command::SelectAroundWord => {
                self.select_word_object(false, TextObjectPart::Around, count, false)
            }
            Command::SelectAroundWordKeepIndent => {
                self.select_word_object(false, TextObjectPart::Around, count, true)
            }
            Command::SelectInsideLongWord => {
                self.select_word_object(true, TextObjectPart::Inside, count, false)
            }
            Command::SelectAroundLongWord => {
                self.select_word_object(true, TextObjectPart::Around, count, false)
            }
            Command::SelectAroundLongWordKeepIndent => {
                self.select_word_object(true, TextObjectPart::Around, count, true)
            }
            Command::SelectInsideParagraph => self.select_paragraph(TextObjectPart::Inside),
            Command::SelectAroundParagraph => self.select_paragraph(TextObjectPart::Around),
            Command::SelectAroundClosestDelimiter => {
                self.select_delimiter(None, SyntaxObjectPart::Around)?
            }
            Command::SelectInsideClosestDelimiter => {
                self.select_delimiter(None, SyntaxObjectPart::Inside)?
            }
            Command::GotoPreviousSyntaxFunction => {
                self.navigate_syntax_object(SyntaxObject::Function, false)?
            }
            Command::GotoNextSyntaxFunction => {
                self.navigate_syntax_object(SyntaxObject::Function, true)?
            }
            Command::GotoPreviousSyntaxClass => {
                self.navigate_syntax_object(SyntaxObject::Class, false)?
            }
            Command::GotoNextSyntaxClass => {
                self.navigate_syntax_object(SyntaxObject::Class, true)?
            }
            Command::GotoPreviousSyntaxParameter => {
                self.navigate_syntax_object(SyntaxObject::Parameter, false)?
            }
            Command::GotoNextSyntaxParameter => {
                self.navigate_syntax_object(SyntaxObject::Parameter, true)?
            }
            Command::DocumentOutline => self.open_document_outline()?,
            Command::ToggleSyntaxFold => self.toggle_syntax_fold(),
            Command::FoldAllSyntax => self.fold_all_syntax(),
            Command::UnfoldAllSyntax => self.unfold_all_syntax(),
            Command::SplitSelectionAtLineEnds => self.split_selection_at_line_edges(true),
            Command::SplitSelectionAtLineStarts => self.split_selection_at_line_edges(false),
            Command::KeepPrimarySelection => self.keep_primary_selection(),
            Command::RemovePrimarySelection => self.remove_primary_selection(),
            Command::CopySelectionDown => self.copy_selection(true),
            Command::CopySelectionUp => self.copy_selection(false),
            Command::CopySelectionDownPadded => self.copy_selection_padded(true),
            Command::CopySelectionUpPadded => self.copy_selection_padded(false),
            Command::RotateSelectionForward => self.rotate_selection(true),
            Command::RotateSelectionBackward => self.rotate_selection(false),
            Command::RotateSelectionContentsForward => self.rotate_selection_contents(true),
            Command::RotateSelectionContentsBackward => self.rotate_selection_contents(false),
            Command::KeepMatchingSelections => {
                self.open_step_prompt(command, PromptKind::FilterSelections { keep: true })
            }
            Command::RemoveMatchingSelections => {
                self.open_step_prompt(command, PromptKind::FilterSelections { keep: false })
            }
            Command::AlignSelections => self.align_selections(),
            Command::TrimSelections => self.trim_selections(),
            Command::TrimTrailingWhitespace => self.trim_trailing_whitespace_in_selection(),
            Command::HardWrap => self.hard_wrap_selections(self.config.editor.hard_wrap_width),
            Command::Reflow => self.reflow_selections(self.config.editor.hard_wrap_width),
            Command::InsertText => self.action_failed("insert-text requires a literal argument"),
            Command::JoinSelections => self.open_step_prompt(command, PromptKind::JoinDelimiter),
            Command::JoinLines => self.join_lines(),
            Command::JoinLinesDown => self.join_lines_down(count),
            Command::FormatTable => self.format_selected_tables(),
            Command::Search => {
                self.open_step_prompt(command, PromptKind::Search(SearchMode::Insensitive))
            }
            Command::SearchRegex => {
                self.open_step_prompt(command, PromptKind::Search(SearchMode::Regex))
            }
            Command::SearchCursorForward | Command::SearchCursorBackward => {
                self.open_cursor_search(command, count);
            }
            Command::SearchCursorWordForward | Command::SearchCursorWordBackward => {
                self.search_cursor_word(command == Command::SearchCursorWordBackward, count);
            }
            Command::SearchCursorRepeat | Command::SearchCursorReverse => {
                self.repeat_cursor_search(command == Command::SearchCursorReverse, count);
            }
            Command::SearchNext => self.repeat_search(false),
            Command::SearchPrevious => self.repeat_search(true),
            Command::SearchExtendNext => self.extend_search(false),
            Command::SearchExtendPrevious => self.extend_search(true),
            Command::SearchSelectAllMatches => {
                self.search_select_all_matches();
            }
            Command::SearchSetFromSelection => self.set_search_from_selection(),
            Command::AlignViewCenter => self.align_view(ViewAlignment::Center),
            Command::AlignViewTop => self.align_view(ViewAlignment::Top),
            Command::AlignViewBottom => self.align_view(ViewAlignment::Bottom),
            Command::AlignViewMiddle => self.align_view_middle(),
            Command::ScrollViewDown => self.scroll_view(1),
            Command::ScrollViewUp => self.scroll_view(-1),
            Command::GotoWindowTop => self.motion(Motion::WindowTop),
            Command::GotoWindowCenter => self.motion(Motion::WindowCenter),
            Command::GotoWindowBottom => self.motion(Motion::WindowBottom),
            Command::GotoFile => self.goto_file_under_cursor()?,
            Command::GotoWord => self.label_visible_words(),
            Command::ToggleSoftWrap => {
                self.config.editor.soft_wrap = !self.config.editor.soft_wrap;
                let mut message = if self.config.editor.soft_wrap {
                    "soft wrap enabled".to_owned()
                } else {
                    "soft wrap disabled".to_owned()
                };
                if self.config.editor.always_wrap_rendered_markdown
                    && self.active_buffer().markdown_render_source().is_some()
                    && self.pane_soft_wrap(self.active_pane)
                {
                    message.push_str(
                        "; rendered Markdown stays wrapped (always_wrap_rendered_markdown)",
                    );
                }
                self.status(message);
            }
            Command::ToggleWhitespace => {
                self.config.editor.render_whitespace = !self.config.editor.render_whitespace;
                self.status(if self.config.editor.render_whitespace {
                    "whitespace markers enabled"
                } else {
                    "whitespace markers disabled"
                });
            }
            Command::PreviewDocument => self.preview_document(),
            Command::ToggleMarkdownRender => self.toggle_markdown_render(),
            Command::ToggleFocus => {
                self.config.focus.enabled = !self.config.focus.enabled;
                self.status(if self.config.focus.enabled {
                    "focus mode enabled"
                } else {
                    "focus mode disabled"
                });
            }
            Command::ToggleZen => self.toggle_maximized(MaximizedView::Zen),
            Command::ToggleFullscreen => self.toggle_maximized(MaximizedView::Fullscreen),
            Command::OpenExplorer => self.open_active_directory_explorer()?,
            Command::OpenWorkingDirectoryExplorer => self.open_explorer(None)?,
            Command::OpenFilePicker => self.open_project_picker()?,
            Command::OpenAllFilesPicker => self.open_all_files_picker()?,
            Command::OpenPathFilePicker => self.open_prompt(PromptKind::FinderPath),
            Command::OpenDirectoryFilePicker => self.open_directory_picker()?,
            Command::OpenExplorerSystem => self.open_explorer_system(),
            Command::OpenExplorerFinder => self.open_explorer_finder()?,
            Command::OpenFuzzyGrep => self.open_project_grep()?,
            Command::OpenDirectoryFuzzyGrep => self.open_directory_grep()?,
            Command::OpenSettings => self.open_settings_buffer(),
            Command::OpenThemeSettings => self.open_setting_values(SettingId::Theme),
            Command::OpenDirectoryEntry => self.open_directory_entry()?,
            Command::OpenChangedFile => self.open_changed_file()?,
            Command::StageAllChangedFiles => self.stage_all_changed_files(),
            Command::CheckoutBranch => self.checkout_selected_branch(),
            Command::CreateBranch => self.create_branch_prompt(),
            Command::DeleteBranch => self.delete_selected_branch(),
            Command::MergeBranch
            | Command::OpenGitConflicts
            | Command::OpenGitConflict
            | Command::ContinueMerge
            | Command::AbortMerge
            | Command::NextConflict
            | Command::PreviousConflict
            | Command::KeepConflictCurrent
            | Command::TakeConflictOther
            | Command::InspectConflictSides
            | Command::ResolveConflict
            | Command::ResolveConflictLiteralMarkers
            | Command::ReturnToGitConflicts
            | Command::KeepConflictFileCurrent
            | Command::TakeConflictFileOther
            | Command::MergeReviewApprove
            | Command::MergeReviewCancel
            | Command::MergeReviewBack
            | Command::MergeReviewNext
            | Command::MergeReviewPrevious
            | Command::MergeReviewLeft
            | Command::MergeReviewRight
            | Command::MergeReviewEnter => unreachable!("handled merge commands"),
            Command::FetchBranch => self.fetch_selected_branch(),
            Command::PullBranch => self.pull_current_branch(),
            Command::PushBranch => self.push_selected_branch(),
            Command::OpenWorktree => self.open_selected_worktree(),
            Command::CreateWorktree => self.create_branch_worktree_prompt(),
            Command::CreateNewWorktree => self.create_worktree_prompt(true),
            Command::RemoveWorktree => self.remove_selected_worktree(),
            Command::NextGitNetworkPage => self.next_git_network_page(),
            Command::PreviousGitNetworkPage => self.previous_git_network_page(),
            Command::NextGitLogPage => self.next_git_log_page(),
            Command::PreviousGitLogPage => self.previous_git_log_page(),
            Command::OpenGitCommit => self.open_selected_git_commit(),
            Command::OpenWorkspaceSearchResult => self.open_workspace_search_result()?,
            Command::OpenParentDirectory => self.open_parent_directory()?,
            Command::RefreshDirectory => self.refresh_directory()?,
            Command::ToggleHiddenFiles => self.toggle_hidden_files()?,
            Command::ToggleDirectoryDetails => self.toggle_directory_details()?,
            Command::ChooseExplorerOrder => self.choose_explorer_order()?,
            Command::SplitVertical => self.split_window(Axis::Horizontal)?,
            Command::SplitHorizontal => self.split_window(Axis::Vertical)?,
            Command::Save => self.save(None, false)?,
            Command::ForceSave => self.save(None, true)?,
            Command::ShowHelp => self.open_help(),
            Command::ShowAbout => self.open_about(),
            Command::ShowTutorial => self.open_tutorial(None)?,
            command @ (Command::OverrideSettingLanguage
            | Command::OverrideSettingPattern
            | Command::RemoveSettingOverride) => self.run_setting_action(command),
            Command::ActivateSetting => self.activate_selected_setting(),
            Command::FocusWindowLeft => self.focus_from_terminal_insert(-1, 0),
            Command::FocusWindowDown => self.focus_from_terminal_insert(0, 1),
            Command::FocusWindowUp => self.focus_from_terminal_insert(0, -1),
            Command::FocusWindowRight => self.focus_from_terminal_insert(1, 0),
            Command::ToggleFloatingPane => self.toggle_float(),
            Command::NewFloatingPane => self.new_float(),
            Command::OpenFloatingPane => self.open_floating_pane(),
            Command::ToggleAllFloatingPanes => self.toggle_all_floats(),
            Command::FloatPane => self.float_active_pane(),
            Command::DockPane => self.dock_active_pane(),
            Command::HideFloatingPane => self.hide_float(self.active_pane),
            Command::HideFloatingPanes => self.hide_all_floats(),
            Command::ToggleFloatingTerminal => self.toggle_floating_terminal(),
            Command::NewFloatingTerminal => self.new_floating_terminal(),
            Command::NextFloatingTerminal => self.next_floating_terminal(),
            Command::MovePane => self.begin_placement_preview(true),
            Command::MergePane => self.begin_merge(),
            Command::NextWindow => self.next_window_from_terminal_insert(),
            Command::SwapWindow => self.swap_window(),
            Command::MoveWindowLeft => self.move_pane_to_edge(Axis::Horizontal, Edge::Start),
            Command::MoveWindowDown => self.move_pane_to_edge(Axis::Vertical, Edge::End),
            Command::MoveWindowUp => self.move_pane_to_edge(Axis::Vertical, Edge::Start),
            Command::MoveWindowRight => self.move_pane_to_edge(Axis::Horizontal, Edge::End),
            Command::CloseWindow => self.close_pane(),
            Command::OnlyWindow => self.only_window(),
            Command::EqualizeWindows => self.equalize_panes(),
            Command::DeleteWordBackward if self.overwrites_text_input() => {
                self.restore_replace_word()
            }
            Command::DeleteWordBackward => self.delete_word_backward(),
            Command::DeleteWordForward => self.delete_word_forward(),
            Command::DeleteToLineStart if self.overwrites_text_input() => {
                self.restore_replace_line()
            }
            Command::DeleteToLineStart => self.delete_to_line_start(),
            Command::DeleteToLineEnd => self.delete_to_line_end(),
            Command::DeleteCharBackward => {
                if !self.overwrites_text_input() {
                    self.edit_backspace();
                } else {
                    self.restore_replace_step();
                }
                self.refresh_explicit_completion_filter();
            }
            Command::DeleteCharForward => {
                self.edit_delete();
                self.refresh_explicit_completion_filter();
            }
            Command::InsertNewline if self.overwrites_text_input() => self.replace_mode_text("\n"),
            Command::InsertNewline => self.edit_newline(),
            Command::InsertTab if self.overwrites_text_input() => {
                self.replace_mode_indentation(self.active_indentation().style)
            }
            Command::InsertTab => self.insert_indentation(self.active_indentation().style),
            Command::InsertLiteralTab if self.overwrites_text_input() => {
                self.replace_mode_indentation(self.active_indentation().style.other())
            }
            Command::InsertLiteralTab => {
                self.insert_indentation(self.active_indentation().style.other())
            }
            Command::CommitUndoCheckpoint => {
                let buffer_id = self.active().buffer;
                if !self.repeat_owns_buffer(buffer_id) {
                    self.buffers[buffer_id].commit_undo_group();
                }
            }
            Command::GotoDefinition => {
                let position = self.lsp_cursor();
                self.lsp_goto(RequestKind::Definition(position));
            }
            Command::GotoDeclaration => {
                let position = self.lsp_cursor();
                self.lsp_goto(RequestKind::Declaration(position));
            }
            Command::GotoTypeDefinition => {
                let position = self.lsp_cursor();
                self.lsp_goto(RequestKind::TypeDefinition(position));
            }
            Command::GotoImplementation => {
                let position = self.lsp_cursor();
                self.lsp_goto(RequestKind::Implementation(position));
            }
            Command::GotoReferences => {
                let position = self.lsp_cursor();
                self.lsp_goto(RequestKind::References(position));
            }
            Command::ShowDocumentation => self.lsp_hover(),
            Command::DocumentSymbols => self.lsp_document_symbols(),
            Command::WorkspaceSymbols => self.lsp_workspace_symbols(),
            Command::Diagnostics => self.open_diagnostics_picker(),
            Command::RenameSymbol => self.lsp_rename_prompt(),
            Command::CodeAction => self.lsp_code_actions(),
            Command::TriggerCompletion => {
                if self.has_language_server() && !self.accepts_text_input() {
                    if !self.require_editing_role(Mode::Insert) {
                        return Ok(());
                    }
                    self.enter_insert(false);
                }
                self.start_explicit_lsp_completion();
            }
            Command::JumpBackward => self.jump(true),
            Command::JumpForward => self.jump(false),
            Command::JumpBackwardBuffer => self.jump_in(true, true),
            Command::JumpForwardBuffer => self.jump_in(false, true),
            Command::NewBuffer => self.open_scratch_buffer(),
            Command::OpenNavigator => self.open_navigator(),
            Command::ListAccept
            | Command::ListOpenActions
            | Command::ListBackspace
            | Command::ListCloseTarget => {
                self.run_list_owned_action(command)?;
            }
            Command::ListNext
            | Command::ListPrevious
            | Command::ListPageDown
            | Command::ListPageUp
            | Command::ListFirst
            | Command::ListLast
            | Command::ListTogglePreview
            | Command::ListClearFilter
            | Command::ListClose => self.run_list_command(command, count),
            Command::OpenSessionDestinations =>
            {
                #[cfg(any(unix, windows))]
                if self.session_manager_open() {
                    self.open_session_inventory();
                }
            }
            Command::PreviousDestination => self.previous_destination(),
            Command::PreviousSession => self.previous_persistent_session(),
            Command::Session1 => self.attach_numbered_session('1'),
            Command::Session2 => self.attach_numbered_session('2'),
            Command::Session3 => self.attach_numbered_session('3'),
            Command::Session4 => self.attach_numbered_session('4'),
            Command::Session5 => self.attach_numbered_session('5'),
            Command::Session6 => self.attach_numbered_session('6'),
            Command::Session7 => self.attach_numbered_session('7'),
            Command::Session8 => self.attach_numbered_session('8'),
            Command::Session9 => self.attach_numbered_session('9'),
            Command::NextRunningSession => self.cycle_persistent_session(true),
            Command::PreviousRunningSession => self.cycle_persistent_session(false),
            Command::OpenSessionDirectory => self.open_session_directory_chooser(),
            Command::OpenExplorerSession => self.open_explorer_session(),
            Command::OpenExplorerWorkspace => self.change_to_explorer_workspace(),
            Command::OpenBufferPicker => self.open_buffer_picker(),
            Command::GlobalSearch => {
                self.open_prompt(PromptKind::GlobalSearch(SearchMode::Insensitive))
            }
            Command::GlobalSearchRegex => {
                self.open_prompt(PromptKind::GlobalSearch(SearchMode::Regex))
            }
            Command::OpenTerminal => self.open_terminal(None),
            Command::OpenTerminalDirectoryRoot => self.open_terminal_directory_root(None),
            Command::OpenTerminalFileDirectory
            | Command::OpenTerminalSelectedDirectory
            | Command::OpenTerminalSessionDirectory => self.action_failed(format!(
                "{} is a typed command",
                command.metadata().description.to_lowercase()
            )),
            Command::OpenTerminalList => self.open_terminal_list(),
            Command::RenameTerminal => self.open_terminal_rename_prompt(),
            Command::ShowTerminal => self.action_failed(format!(
                "{} is a typed command",
                command.metadata().description.to_lowercase()
            )),
            Command::LeaveTerminal => self.leave_terminal(),
            Command::CopyTerminalOutput => self.copy_terminal_output(),
            Command::SendToTerminal => self.send_to_terminal(),
            Command::TerminalUndoPaste
            | Command::TerminalEnterInput
            | Command::TerminalPaste
            | Command::TerminalClipboardPasteText
            | Command::TerminalSearch
            | Command::TerminalSearchRegex
            | Command::TerminalSearchNext
            | Command::TerminalSearchPrevious => self.action_failed("this action needs a terminal"),
            Command::ClipboardPasteAfter => {
                self.clipboard_paste_count(false, linewise_extent, count)
            }
            Command::ClipboardPasteBefore => {
                self.clipboard_paste_count(true, linewise_extent, count)
            }
            Command::ClipboardYank => self.clipboard_yank(),
            Command::ClipboardPaste => self.clipboard_paste_any(linewise_extent),
            Command::ShellPipe => {
                self.action_failed(format!(
                    "{} is not available",
                    command.metadata().description
                ));
            }
        }
        self.reveal_active_selection_from_folds();
        Ok(())
    }

    fn handle_search_prompt(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::Action;
        let action = self.keymap.ui().lookup(self.prompt_ui_owner(), key);
        if let Some(action) = action
            && self.handle_prompt_action(action)?
        {
            return Ok(());
        }
        match action {
            Some(Action::Accept) => {
                let kind = self.prompt_kind;
                if matches!(kind, PromptKind::CursorSearch { .. }) {
                    return self.accept_cursor_search();
                }
                if kind == PromptKind::FinderPath
                    && self
                        .finder_path_hints()
                        .is_some_and(|hints| self.finder_enter_accepts_path_hint(&hints))
                {
                    self.complete_selected_finder_path();
                    return Ok(());
                }
                let value = if kind == PromptKind::ExternalProgram {
                    self.selected_program_choice()
                        .map_or_else(|| self.command.clone(), |choice| choice.launch_value())
                } else {
                    self.command.clone()
                };
                if self.reject_prompt_controls(
                    &value,
                    "Control characters are not allowed; input was not submitted",
                ) {
                    return Ok(());
                }
                if self.prompt_continuation.is_some() {
                    return self.accept_step_prompt(value);
                }
                if let PromptKind::IndentationPattern(setting) = kind {
                    if let Err(error) = crate::indentation::compile_pattern(&value) {
                        self.action_failed(error);
                        return Ok(());
                    }
                    self.finish_prompt();
                    self.open_override_value(setting, crate::indentation::Scope::Files(value));
                    return Ok(());
                }
                if let PromptKind::SettingValue(setting) | PromptKind::IndentationValue(setting) =
                    kind
                {
                    let value = match setting.descriptor().value_type {
                        SettingType::Integer { minimum, maximum } => {
                            let Ok(number) = value.trim().parse::<usize>() else {
                                self.action_failed(format!(
                                    "{} must be an integer from {minimum} through {maximum}",
                                    setting.descriptor().title
                                ));
                                return Ok(());
                            };
                            SettingValue::Integer(number)
                        }
                        SettingType::Text => SettingValue::Text(value),
                        SettingType::KeyPreset
                        | SettingType::Boolean
                        | SettingType::Theme
                        | SettingType::SessionStrip
                        | SettingType::RunMode
                        | SettingType::PaneStyle
                        | SettingType::ExplorerSort
                        | SettingType::Indent => {
                            self.action_failed("this setting must be chosen from its list");
                            return Ok(());
                        }
                    };
                    if let Err(error) = setting.validate(&value, &self.config) {
                        self.action_failed(error.to_string());
                        return Ok(());
                    }
                    let saved = if matches!(kind, PromptKind::IndentationValue(_)) {
                        if let Some(scope) = self.indentation_prompt_scope.clone() {
                            self.persist_indentation_override(setting, scope, Some(value))
                        } else {
                            false
                        }
                    } else {
                        self.persist_selected_setting(setting, value)
                    };
                    if saved {
                        self.finish_prompt();
                    }
                    return Ok(());
                }
                // Taken before `close_prompt`, which drops them so an abandoned
                // prompt cannot leave a file, or a branch, waiting behind the
                // next one.
                let target = self.external_target.take();
                #[cfg(any(unix, windows))]
                let session_rename_target = self.session_rename_target.take();
                #[cfg(any(unix, windows))]
                let session_number_target = self.session_number_target.take();
                let terminal_rename_target = self.terminal_rename_target.take();
                let directory_tree_prompt_target = self.directory_tree_prompt_target.take();
                let start_point = self.git_branch_start.take();
                let worktree_start = self.git_worktree_start.take();
                let worktree_new_branch = self.git_worktree_new_branch.take();
                let worktree_upstream = self.git_worktree_upstream.take();
                // Taken so closing does not scroll back to where the prompt
                // opened: an accepted search keeps the view it previewed.
                let search_preview = self.take_search_preview();
                self.finish_prompt();
                if kind == PromptKind::ExternalProgram {
                    if let Some(target) = target {
                        self.open_externally(&target, value);
                    }
                } else if kind == PromptKind::Rename {
                    if value.trim().is_empty() {
                        self.action_failed("rename needs a new name");
                    } else {
                        self.lsp_rename(value);
                    }
                } else if kind == PromptKind::SessionRename {
                    #[cfg(any(unix, windows))]
                    if let Some(target) = session_rename_target {
                        self.rename_selected_session(target, value);
                    }
                    #[cfg(not(any(unix, windows)))]
                    self.action_failed("persistent mode is not yet supported on this platform");
                } else if kind == PromptKind::SessionNumber {
                    #[cfg(any(unix, windows))]
                    if let Some(target) = session_number_target {
                        match parse_session_number(&value) {
                            Ok(number) => self.number_selected_session(target, number),
                            Err(error) => self.action_failed(error),
                        }
                    }
                    #[cfg(not(any(unix, windows)))]
                    self.action_failed("persistent mode is not yet supported on this platform");
                } else if let PromptKind::SaveClosePath { buffer, revision } = kind {
                    self.save_close_path(buffer, revision, &value)?;
                } else if kind == PromptKind::TerminalRename {
                    if let Some(id) = terminal_rename_target {
                        if value.trim().is_empty() {
                            self.action_failed("a terminal name cannot be empty");
                        } else {
                            self.rename_terminal_id(id, &value);
                        }
                        // Back to where the rename was asked for. The list is
                        // rebuilt after the rename so it shows the new name,
                        // and no pane has changed what it is showing. An empty
                        // list has nothing to return to, and its own "no
                        // terminals" message would bury the failure that got
                        // here.
                        if !self.terminals.is_empty() {
                            self.open_terminal_list();
                        }
                    }
                } else if kind == PromptKind::NewBranch {
                    if let Some(start_point) = start_point {
                        self.create_branch(value, start_point);
                    }
                } else if kind == PromptKind::NewWorktreeBranch {
                    let name = value.trim().to_owned();
                    if name.is_empty() {
                        self.action_failed("a new worktree branch needs a name");
                    } else if let Some(start) = worktree_start {
                        self.git_worktree_start = Some(start);
                        self.git_worktree_new_branch = Some(name);
                        self.git_worktree_upstream = worktree_upstream;
                        self.open_prompt(PromptKind::WorktreeDestination);
                    }
                } else if kind == PromptKind::WorktreeDestination {
                    if let Some(start) = worktree_start {
                        self.create_worktree(value, start, worktree_new_branch, worktree_upstream);
                    }
                } else if kind == PromptKind::JoinDelimiter {
                    // Deliberately before the shared empty-value refusal below:
                    // an empty delimiter is the default answer, not a mistake.
                    self.join_selections(&value);
                } else if let PromptKind::GlobalSearch(mode) = kind {
                    if value.is_empty() {
                        self.action_failed("global search pattern is empty");
                    } else {
                        self.open_global_search(&value, mode);
                    }
                } else if let PromptKind::TerminalSearch(mode) = kind {
                    if value.is_empty() {
                        self.action_failed("terminal search pattern is empty");
                    } else {
                        self.search_terminal_review(&value, mode);
                    }
                } else if kind == PromptKind::FinderPath {
                    if value.is_empty() {
                        self.action_failed("finder path is empty");
                    } else if let Err(error) = self
                        .open_finder_path(Path::new(unclosed_or_complete_quoted_path(value.trim())))
                    {
                        self.action_failed(error.to_string());
                    }
                } else if kind == PromptKind::DirectoryTreeSearch {
                    let result = self.directory_tree.search(&value);
                    self.report_tree_search(result);
                } else if let PromptKind::DirectoryTreeAction(action) = kind {
                    if let Some(target) = directory_tree_prompt_target {
                        self.accept_directory_tree_prompt(action, target, &value);
                    }
                } else if let PromptKind::FilterSelections { keep } = kind {
                    if value.is_empty() {
                        self.action_failed("filter pattern is empty");
                    } else {
                        self.filter_selections(keep, &value);
                    }
                } else {
                    // Reaching here means `kind` is one of the three search
                    // prompts: everything else was matched above. Wrapped in
                    // `CommandState`/`report_completed_action` the same way a
                    // key-bound search (`n`, `N`, `*`, `#`) already is, so a
                    // failed or empty search echoes on the interaction line
                    // instead of only reaching the retained notification.
                    let state = CommandState::capture(self);
                    if value.is_empty() {
                        self.finish_search_preview(search_preview, false);
                        self.action_failed("search pattern is empty");
                    } else if let PromptKind::Search(mode) = kind {
                        let region = self.scoping_region();
                        let found = self.commit_search(SearchQuery {
                            pattern: value,
                            mode,
                            region,
                            whole_word: None,
                        });
                        self.finish_search_preview(search_preview, found);
                    }
                    let (spelling, description) = match kind {
                        PromptKind::Search(SearchMode::Insensitive) => {
                            ("s", "Search for text, ignoring case")
                        }
                        PromptKind::Search(SearchMode::Sensitive) => {
                            ("S", "Search for text, matching case")
                        }
                        PromptKind::Search(SearchMode::Regex) => {
                            ("/", "Search with a regular expression")
                        }
                        _ => unreachable!(
                            "handle_search_prompt's catch-all only reaches search prompt kinds: {kind:?}"
                        ),
                    };
                    let outcome = state.outcome(self, CommandOutcomeHint::Infer);
                    self.report_completed_action(spelling, description, outcome);
                }
            }
            Some(Action::Previous) if self.prompt_kind == PromptKind::ExternalProgram => {
                self.command_selection = self.command_selection.saturating_sub(1);
            }
            Some(Action::Next) if self.prompt_kind == PromptKind::ExternalProgram => {
                let last = self.matching_program_choices().len().saturating_sub(1);
                self.command_selection = (self.command_selection + 1).min(last);
            }
            Some(Action::OpenActions) if self.prompt_kind == PromptKind::ExternalProgram => {
                self.open_program_actions();
            }
            Some(Action::Previous)
                if self.prompt_kind == PromptKind::FinderPath
                    || self.prompt_kind
                        == PromptKind::DirectoryTreeAction(super::TreePromptAction::Move) =>
            {
                self.command_selection = self.command_selection.saturating_sub(1);
            }
            Some(Action::Next)
                if self.prompt_kind == PromptKind::FinderPath
                    || self.prompt_kind
                        == PromptKind::DirectoryTreeAction(super::TreePromptAction::Move) =>
            {
                let last = self
                    .finder_path_hints()
                    .map_or(0, |hints| hints.len().saturating_sub(1));
                self.command_selection = (self.command_selection + 1).min(last);
            }
            Some(Action::Complete)
                if self.prompt_kind == PromptKind::FinderPath
                    || self.prompt_kind
                        == PromptKind::DirectoryTreeAction(super::TreePromptAction::Move) =>
            {
                self.complete_selected_finder_path();
            }
            None if matches!(key.code, KeyCode::Char(_))
                && !key
                    .modifiers
                    .intersects(Modifiers::CONTROL | Modifiers::ALT) =>
            {
                let KeyCode::Char(ch) = key.code else {
                    unreachable!()
                };
                prompt_insert(&mut self.command, self.command_cursor, ch);
                self.command_cursor += 1;
                self.command_selection = 0;
            }
            _ => {}
        }
        Ok(())
    }

    /// Cached programs still reachable from what has been typed.
    pub fn matching_programs(&self) -> Vec<&str> {
        if self.prompt_kind != PromptKind::ExternalProgram {
            return Vec::new();
        }
        self.programs.matching(&self.command)
    }

    /// Selectable external-program rows, with the configured default first.
    pub fn matching_program_choices(&self) -> Vec<ProgramChoice> {
        if self.prompt_kind != PromptKind::ExternalProgram {
            return Vec::new();
        }
        let query = self.command.trim();
        let system = external_open::system_default_program();
        let custom_default = self.programs.default_program();
        let default = custom_default.or(system);
        let mut choices = Vec::new();
        let mut push = |program: &str, is_system: bool| {
            if !query.is_empty() && !program.starts_with(query)
                || choices
                    .iter()
                    .any(|choice: &ProgramChoice| choice.program == program)
            {
                return;
            }
            choices.push(ProgramChoice {
                program: program.to_owned(),
                system: is_system,
                remembered: self
                    .programs
                    .programs()
                    .iter()
                    .any(|known| known == program),
                is_default: default == Some(program),
            });
        };
        if let Some(program) = default {
            push(program, system == Some(program));
        }
        if let Some(program) = system {
            push(program, true);
        }
        for program in self.programs.programs() {
            push(program, false);
        }
        choices
    }

    fn selected_program_choice(&self) -> Option<ProgramChoice> {
        self.matching_program_choices()
            .get(self.command_selection)
            .cloned()
    }

    fn open_program_actions(&mut self) {
        let Some(choice) = self.selected_program_choice() else {
            return;
        };
        let mut actions = Vec::new();
        if choice.remembered {
            actions.push(ProgramAction::Delete);
        }
        if !choice.is_default {
            actions.push(ProgramAction::SetDefault);
        }
        if actions.is_empty() {
            self.status("the system opener is already the default");
            return;
        }
        self.program_action_menu = Some(ProgramActionMenu {
            choice,
            actions,
            selected: 0,
        });
    }

    fn handle_program_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match self.keymap.ui().lookup(Owner::ProgramActions, key) {
            Some(Action::Cancel) => {
                self.program_action_menu = None;
            }
            Some(Action::Next) => {
                let menu = self.program_action_menu.as_mut().unwrap();
                if !menu.actions.is_empty() {
                    menu.selected = (menu.selected + 1) % menu.actions.len();
                }
            }
            Some(Action::Previous) => {
                let menu = self.program_action_menu.as_mut().unwrap();
                if !menu.actions.is_empty() {
                    menu.selected = (menu.selected + menu.actions.len() - 1) % menu.actions.len();
                }
            }
            Some(Action::Accept) => {
                let chosen = self.program_action_menu.as_ref().and_then(|menu| {
                    menu.selected_action()
                        .map(|action| (menu.choice.clone(), action))
                });
                if let Some((choice, action)) = chosen {
                    self.run_program_action(&choice, action);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn run_program_action(&mut self, choice: &ProgramChoice, action: ProgramAction) {
        let result = match action {
            ProgramAction::Delete => self
                .programs
                .forget(&choice.program)
                .map(|_| format!("forgot {}", choice.program)),
            ProgramAction::SetDefault => {
                let default = (!choice.system).then_some(choice.program.as_str());
                self.programs
                    .set_default(default)
                    .map(|()| format!("{} is now the default application", choice.program))
            }
        };
        match result {
            Ok(status) => {
                self.program_action_menu = None;
                self.command.clear();
                self.command_cursor = 0;
                self.command_selection = 0;
                self.status(status);
            }
            Err(error) => self.error_from("Runyte", "Program choice failed", error.to_string()),
        }
    }

    /// Execute editing actions without synthesizing their old key spellings.
    fn handle_prompt_action(&mut self, action: crate::keymap::ui::Action) -> Result<bool> {
        use crate::keymap::ui::Action;
        match action {
            Action::Cancel => self.close_prompt(),
            Action::Save => {
                self.save(None, false)?;
            }
            Action::MoveLeft => {
                self.command_cursor = prompt_left(&self.command, self.command_cursor)
            }
            Action::MoveRight => {
                self.command_cursor = prompt_right(&self.command, self.command_cursor)
            }
            Action::MoveStart => self.command_cursor = 0,
            Action::MoveEnd => self.command_cursor = self.command.chars().count(),
            Action::WordLeft => {
                self.command_cursor = prompt_word_backward(&self.command, self.command_cursor)
            }
            Action::WordRight => {
                self.command_cursor = prompt_word_forward(&self.command, self.command_cursor)
            }
            Action::DeleteWordBackward => {
                let start = prompt_word_backward(&self.command, self.command_cursor);
                prompt_delete_range(&mut self.command, start, self.command_cursor);
                self.command_cursor = start;
            }
            Action::DeleteToStart => {
                prompt_delete_range(&mut self.command, 0, self.command_cursor);
                self.command_cursor = 0;
            }
            Action::DeleteToEnd => {
                let end = self.command.chars().count();
                prompt_delete_range(&mut self.command, self.command_cursor, end);
            }
            Action::Backspace | Action::DeleteBackward => {
                prompt_backspace(&mut self.command, &mut self.command_cursor);
                if action == Action::Backspace {
                    self.command_selection = 0;
                }
            }
            Action::Delete | Action::DeleteForward => {
                prompt_delete(&mut self.command, self.command_cursor);
                if action == Action::Delete {
                    self.command_selection = 0;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn open_prompt(&mut self, kind: PromptKind) {
        if self.prompt_continuation.is_some() {
            self.reset_program_input();
        }
        self.indentation_prompt_scope = None;
        self.indentation_prompt_hint = None;
        self.abandon_search_preview();
        self.prompt_input_error = None;
        if self.mode != Mode::Command {
            self.prompt_origin_mode = self.mode;
            self.prompt_origin_binding_mode = self.binding_mode_name();
            self.prompt_selection = self.capture_prompt_selection();
        }
        self.set_editing_role(Mode::Command);
        self.prompt_kind = kind;
        self.command.clear();
        self.command_cursor = 0;
        self.command_selection = 0;
        self.command_selection_anchor = None;
        self.program_action_menu = None;
        self.prompt_revision = self.prompt_revision.wrapping_add(1);
        self.begin_search_preview();
    }

    pub(super) fn open_prompt_with_value(&mut self, kind: PromptKind, value: String) {
        self.open_prompt(kind);
        self.command_cursor = value.chars().count();
        self.command = value;
        self.prompt_revision = self.prompt_revision.wrapping_add(1);
    }

    pub(super) fn close_prompt(&mut self) {
        if self.prompt_continuation.is_some() {
            self.cancel_prompt_continuation();
            return;
        }
        self.cancel_selection_prompt();
        let selection = self.prompt_selection.take();
        if selection.is_some() {
            // Outside text, V-LINE has the Normal role, and the prompt would
            // return to it by name.
            self.prompt_origin_binding_mode = None;
        }
        self.finish_prompt();
        self.collapse_prompt_selection(selection);
    }

    pub(super) fn finish_prompt(&mut self) {
        self.indentation_prompt_scope = None;
        self.indentation_prompt_hint = None;
        self.abandon_search_preview();
        self.prompt_input_error = None;
        #[cfg(any(unix, windows))]
        let session_manager_return_target = self.session_manager_return_target.take();
        // Still set only when the prompt is being abandoned: a submitted
        // rename takes its own target before closing.
        let abandoned_terminal_rename = self.terminal_rename_target.take().is_some();
        self.command.clear();
        self.command_cursor = 0;
        self.command_selection = 0;
        self.command_selection_anchor = None;
        self.program_action_menu = None;
        self.prompt_kind = PromptKind::Command;
        // Abandoning the prompt abandons the file with it, so a later prompt
        // cannot inherit a target nobody asked about. The branch a new one
        // would have started from is dropped for the same reason.
        self.external_target = None;
        self.directory_tree_prompt_target = None;
        #[cfg(any(unix, windows))]
        {
            self.session_rename_target = None;
            self.session_number_target = None;
        }
        self.git_branch_start = None;
        self.git_worktree_start = None;
        self.git_worktree_new_branch = None;
        self.git_worktree_upstream = None;
        let mode = self.grammar.preferred_mode().unwrap_or(Mode::Normal);
        let name = (mode == self.prompt_origin_mode)
            .then(|| self.prompt_origin_binding_mode.clone())
            .flatten();
        self.restore_binding_mode(mode, name.as_deref());
        if abandoned_terminal_rename && !self.terminals.is_empty() {
            self.open_terminal_list();
        }
        #[cfg(any(unix, windows))]
        if let Some(target) = session_manager_return_target {
            self.rebuild_workspace_picker();
            if self.restore_workspace_selection(&target) {
                self.request_selected_workspace_preview();
            } else {
                #[cfg(windows)]
                {
                    self.session_manager_selection_lost = true;
                }
            }
        }
    }

    pub(super) fn normal_mode_selection(
        &self,
        buffer_id: usize,
        selection: Selection,
        _semantics: SelectionSemantics,
        mode: Mode,
        name: Option<&str>,
    ) -> Selection {
        let policy = self.source_unbound_key_policy(mode, name);
        if policy != crate::keymap::mode_graph::UnboundKeys::Report {
            let buffer = &self.buffers[buffer_id];
            let retreat = policy == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
                && (self
                    .append_insert
                    .as_ref()
                    .is_some_and(|append| append.buffer == buffer_id)
                    || self.keymap.mode_graph().is_some_and(|graph| {
                        self.source_binding_mode(mode, name)
                            .is_some_and(|id| graph.insert_exit_previous(id))
                    }));
            selection.transform(|range| {
                let mut head = range.head;
                if retreat {
                    // The caret never steps back across the row start, so an
                    // append that ended on a fresh line stays on that line.
                    let row = buffer.offset_to_row(head);
                    if head > buffer.line_to_offset(row) {
                        head = buffer.previous_grapheme(head);
                    }
                }
                Range::point(buffer.clamp_offset(head, false))
            })
        } else {
            selection.collapse()
        }
    }

    /// Mode transition housekeeping without Escape's selection conversion.
    pub(super) fn enter_mode_preserving_selection(&mut self, mode: Mode) -> bool {
        let id = self.keymap.named_mode_for(mode, self.key_binding_scope());
        self.enter_mode_with_properties(mode, id)
    }

    pub(super) fn enter_mode_with_properties(
        &mut self,
        mode: Mode,
        target: Option<crate::keymap::mode_graph::ModeId>,
    ) -> bool {
        use crate::keymap::mode_graph::{Motions, UnboundKeys};
        let policy = target
            .and_then(|id| self.keymap.mode_graph()?.get(id))
            .map(|mode| mode.unbound_keys())
            .unwrap_or_else(|| self.source_unbound_key_policy(mode, None));
        let accepts_text = matches!(policy, UnboundKeys::PassToBuffer | UnboundKeys::Overwrite);
        let extends = target
            .and_then(|id| {
                self.keymap
                    .mode_graph()
                    .map(|graph| graph.motions(id) == Motions::Extend)
            })
            .unwrap_or(false);
        if let Some(id) = self.active_terminal() {
            if policy == UnboundKeys::Overwrite {
                self.action_failed("replace mode needs an editable buffer");
                return false;
            }
            let (_, rows) = self.pane_cells(self.active_pane);
            let scroll_offset = self.config.editor.scroll_offset;
            let session = self.terminals.get_mut(id).expect("active terminal");
            if policy == UnboundKeys::PassToBuffer {
                session.scroll_to_live();
            } else if extends {
                session.begin_review();
                session.focus_review_selection(rows.max(1), scroll_offset);
            }
            self.line_select = None;
            self.set_editing_role(mode);
            self.grammar.reset_prefix();
            return true;
        }
        if accepts_text {
            if matches!(
                self.key_binding_scope(),
                crate::keymap::BindingScope::DirectoryTree | crate::keymap::BindingScope::Media
            ) {
                self.action_failed("this buffer type does not support text input modes");
                return false;
            }
            if let Some(reason) = self.active_buffer().read_only_reason() {
                self.action_failed(reason);
                return false;
            }
        }
        self.line_select = None;
        if extends {
            self.begin_media_selection();
        }
        if self.mode == mode
            && self.current_binding_mode() == target
            && (policy != UnboundKeys::Overwrite
                || self
                    .replace_session
                    .as_ref()
                    .is_some_and(|session| session.buffer == self.active().buffer))
        {
            self.set_editing_role(mode);
            return true;
        }
        let buffer = self.active().buffer;
        let mut block_return = None;
        if self.accepts_text_input() {
            self.record_insert_mark();
            self.finish_counted_insert();
            block_return = self.finish_block_insert();
            self.commit_edit_checkpoint(buffer);
        }
        self.replace_session = None;
        self.append_insert = None;
        if accepts_text {
            self.buffers[buffer].begin_undo_group();
            if policy == UnboundKeys::Overwrite {
                self.replace_session = Some(super::ReplaceSession {
                    buffer,
                    steps: Vec::new(),
                });
            }
        }
        self.set_editing_role(mode);
        self.grammar.reset_prefix();
        if let Some(caret) = block_return {
            self.return_from_block_insert(caret);
        }
        true
    }

    fn fit_selection_for_normal_mode(&mut self) {
        self.record_insert_mark();
        self.finish_counted_insert();
        let block_return = self.finish_block_insert();
        let buffer = self.active().buffer;
        let selection = self.normal_mode_selection(
            buffer,
            self.active().selection.clone(),
            self.active().selection_semantics(),
            self.mode,
            self.binding_mode_name().as_deref(),
        );
        self.active_mut().replace_selection(selection);
        self.active_mut()
            .mark_selection_semantics(SelectionSemantics::Runyte);
        if let Some(caret) = block_return {
            self.return_from_block_insert(caret);
        }
        self.dismiss_popups();
    }

    pub(super) fn enter_normal_mode(&mut self) {
        self.record_insert_mark();
        self.finish_counted_insert();
        let block_return = self.finish_block_insert();
        let buffer_id = self.active().buffer;
        if self.accepts_text_input() {
            self.commit_edit_checkpoint(buffer_id);
        }
        let selection = self.normal_mode_selection(
            buffer_id,
            self.active().selection.clone(),
            self.active().selection_semantics(),
            self.mode,
            self.binding_mode_name().as_deref(),
        );
        self.active_mut().replace_selection(selection);
        self.replace_session = None;
        self.append_insert = None;
        self.set_editing_role(Mode::Normal);
        match self.grammar.kind() {
            crate::command::GrammarKind::Runyte => self
                .active_mut()
                .mark_selection_semantics(SelectionSemantics::Runyte),
        }
        if let Some(caret) = block_return {
            self.return_from_block_insert(caret);
        }
        self.grammar.reset_prefix();
        self.dismiss_popups();
    }

    pub(super) fn enter_insert(&mut self, after: bool) {
        if !self.require_editing_role(Mode::Insert) {
            return;
        }
        let buffer_id = self.active().buffer;
        let buffer = &self.buffers[buffer_id];
        let selection = self.active().selection.transform(|range| {
            if after {
                let row = buffer.offset_to_row(range.to());
                let row_end = buffer.line_to_offset(row) + buffer.line_len(row);
                Range::point(buffer.next_grapheme(range.to()).min(row_end))
            } else {
                Range::point(range.from())
            }
        });
        self.active_mut().replace_selection(selection);
        self.buffers[buffer_id].begin_undo_group();
        self.append_insert = after.then(|| super::AppendInsert {
            pane: self.active_pane,
            buffer: buffer_id,
            revision: self.buffers[buffer_id].revision(),
            carets: self.active().selection.clone(),
        });
        self.set_editing_role(Mode::Insert);
    }

    /// Ends the append record when anything but its own edits moved the
    /// carets since it was last brought up to date, or Insert mode was left
    /// without Escape. Runs before every outer action.
    pub(super) fn check_append_insert(&mut self) {
        let Some(append) = &self.append_insert else {
            return;
        };
        if self.unbound_key_policy() != crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            || append.pane != self.active_pane
            || append.buffer != self.active().buffer
            || append.carets != self.active().selection
        {
            self.append_insert = None;
        }
    }

    /// Brings the append record up to date after an outer action that edited
    /// its buffer, so the carets that edit left behind are the ones Escape
    /// steps back from.
    pub(super) fn follow_append_insert(&mut self) {
        if let Some(append) = &self.append_insert
            && append.revision != self.buffers[append.buffer].revision()
        {
            self.record_append_insert_carets();
        }
    }

    /// Records the current carets as the ones the append session's typing
    /// left, while that session is still the active Insert session.
    pub(super) fn record_append_insert_carets(&mut self) {
        let pane = self.active_pane;
        let buffer = self.active().buffer;
        let carets = self.active().selection.clone();
        let revision = self.buffers[buffer].revision();
        if self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            && let Some(append) = &mut self.append_insert
            && append.pane == pane
            && append.buffer == buffer
        {
            append.revision = revision;
            append.carets = carets;
        }
    }

    /// Executes one validated semantic invocation. Key bindings, the command
    /// palette, and headless callers all enter through this boundary.
    /// User input and environmental operation failures are returned as typed
    /// outcomes; `Result::Err` is reserved for a fatal invariant failure at
    /// the application boundary.
    pub fn execute(&mut self, invocation: CommandInvocation) -> Result<CommandOutcome> {
        self.discard_departed_temporary_mode();
        self.pane_resize = None;
        self.placement_preview = None;
        self.with_selection_action(|app| app.execute_selection_action(invocation))
    }

    fn execute_selection_action(
        &mut self,
        invocation: CommandInvocation,
    ) -> Result<CommandOutcome> {
        self.plugins.foreground_generation += 1;
        self.sync_provider_reload();
        self.sync_provider_overwrite();
        self.cancel_pointer_drag_preserving_pane_release();
        // Protocol and headless semantic commands bypass `handle_input`, but
        // they can move the originating selection just as surely as a key.
        self.invalidate_all_partial_guards();
        self.action_feedback = None;
        self.refused_repeat = false;
        // Direct and protocol callers get the same semantic error reset as a
        // terminal key. Retained feedback lives in the notification center;
        // status_error remains only part of command-outcome inference.
        self.status_error = false;
        let before = CommandState::capture(self);
        let (id, parameters, execution, unavailable) = invocation.into_parts();
        if let Some(reason) = id.platform_unavailable() {
            self.mark_unavailable(reason);
            return Ok(CommandOutcome::Unavailable(self.status.clone()));
        }
        if self.refuse_in_editor_mode(id) {
            return Ok(CommandOutcome::Unavailable(self.status.clone()));
        }
        if let CommandId::Plugin(id) = id {
            let arguments = match &parameters {
                InvocationParameters::OptionalText(Some(text)) => text.as_str(),
                _ => "",
            };
            return self.invoke_plugin_arguments(id, arguments);
        }
        if let Some(unavailable) = unavailable {
            let CommandId::Editor(command) = id else {
                unreachable!("only editor registry bindings carry availability")
            };
            let (availability, reason) = match unavailable {
                CommandUnavailable::Planned(reason) => ("planned", reason),
                CommandUnavailable::Unsupported(reason) => ("unsupported", reason),
            };
            self.mark_unavailable(format!(
                "{} is {availability}: {reason}",
                command.metadata().description
            ));
            return Ok(CommandOutcome::Unavailable(self.status.clone()));
        }
        if id.capability() == Some(crate::command::CommandCapability::Syntax)
            && let CommandAvailability::Unavailable(reason) = self.command_capabilities().syntax
        {
            self.mark_unavailable(reason);
            return Ok(CommandOutcome::Unavailable(self.status.clone()));
        }
        let hint = match id {
            CommandId::Colon(ColonCommand::Pipe) => CommandOutcomeHint::Asynchronous,
            CommandId::Colon(ColonCommand::Format) => {
                if self.has_language_server() {
                    CommandOutcomeHint::Asynchronous
                } else {
                    CommandOutcomeHint::Unavailable
                }
            }
            CommandId::Colon(ColonCommand::LspRestart | ColonCommand::LspStatus) => {
                if self.ports.has_lsp() {
                    CommandOutcomeHint::Asynchronous
                } else {
                    CommandOutcomeHint::Unavailable
                }
            }
            CommandId::Editor(EditorCommand::ShellPipe) => CommandOutcomeHint::Unavailable,
            CommandId::Editor(EditorCommand::RenameSymbol) => {
                if self.has_language_server() {
                    CommandOutcomeHint::Infer
                } else {
                    CommandOutcomeHint::Unavailable
                }
            }
            CommandId::Editor(
                EditorCommand::GotoDefinition
                | EditorCommand::GotoDeclaration
                | EditorCommand::GotoTypeDefinition
                | EditorCommand::GotoImplementation
                | EditorCommand::GotoReferences
                | EditorCommand::ShowDocumentation
                | EditorCommand::DocumentSymbols
                | EditorCommand::WorkspaceSymbols
                | EditorCommand::CodeAction
                | EditorCommand::TriggerCompletion,
            ) => {
                if self.has_language_server() {
                    CommandOutcomeHint::Asynchronous
                } else {
                    CommandOutcomeHint::Unavailable
                }
            }
            _ => CommandOutcomeHint::Infer,
        };
        let execution_result = match id {
            CommandId::Plugin(_) => unreachable!("handled before interactive dispatch"),
            CommandId::Editor(command) => {
                self.execute_editor_invocation(command, parameters, execution)
            }
            CommandId::Colon(command) => self.execute_colon_invocation(command, parameters),
        };
        if let Err(error) = execution_result {
            if let Some(refusal) = error.downcast_ref::<CommandRefusal>() {
                self.failure_from(
                    refusal.class(),
                    "Runyte",
                    "Command failed",
                    error.to_string(),
                );
            } else {
                self.error_from("Runyte", "Command failed", error.to_string());
            }
            return Ok(CommandOutcome::UserError(self.status.clone()));
        }
        if !self.status_error && !self.sequence_halted {
            self.apply_mode_selection_extent();
        }
        self.retire_detached_ephemeral_buffers();
        self.note_destination_activation();
        self.refresh_navigator();
        let outcome = before.outcome(self, hint);
        Ok(outcome)
    }

    fn execute_editor_invocation(
        &mut self,
        command: EditorCommand,
        parameters: InvocationParameters,
        execution: CommandExecutionContext,
    ) -> Result<()> {
        let origin = (command.descriptor().supports_extend
            && self.active_terminal().is_none()
            && self.active().selection_semantics() == SelectionSemantics::ExclusiveMotion)
            .then(|| {
                (
                    self.active_pane,
                    self.active().buffer,
                    self.active().selection.clone(),
                )
            });
        let result = self.execute_editor_invocation_inner(command, parameters, execution);
        if let Some((pane, buffer, selection)) = origin
            && !(self.step_exclusive && self.motion_extends())
            && pane == self.active_pane
            && buffer == self.active().buffer
            && selection.ranges() != self.active().selection.ranges()
            && result.is_ok()
            && !self.status_error
            && !self.sequence_halted
        {
            self.active_mut()
                .mark_selection_semantics(SelectionSemantics::Runyte);
        }
        result
    }

    fn execute_editor_invocation_inner(
        &mut self,
        command: EditorCommand,
        parameters: InvocationParameters,
        execution: CommandExecutionContext,
    ) -> Result<()> {
        self.finish_atomic_line_selection(command);
        if let (EditorCommand::ModeEnter, InvocationParameters::OneCommandMode(name)) =
            (command, &parameters)
        {
            self.enter_one_command_mode(name);
            return Ok(());
        }
        if let (EditorCommand::ModeEnter, InvocationParameters::TemporaryMode(name)) =
            (command, &parameters)
        {
            let previous = self
                .line_select
                .clone()
                .unwrap_or_else(|| self.temporary_mode_origin());
            self.enter_named_binding_mode(name);
            if !self.status_error && !self.sequence_halted {
                self.line_select = Some(previous);
            }
            return Ok(());
        }
        if let (EditorCommand::ModeEnter, InvocationParameters::OptionalText(Some(name))) =
            (command, &parameters)
        {
            self.enter_named_binding_mode(name);
            return Ok(());
        }
        if command == EditorCommand::InsertCounted
            && let InvocationParameters::OptionalText(Some(position)) = &parameters
        {
            if !crate::keymap::admission::admits_command(self.key_binding_scope(), command) {
                self.action_failed("counted insertion needs a text buffer");
            } else if let Some(reason) = self.active_buffer().read_only_reason() {
                self.action_failed(reason);
            } else {
                self.with_selection_action(|app| {
                    app.start_counted_insert(position, execution.repetitions())
                });
            }
            return Ok(());
        }
        if command == EditorCommand::InsertText
            && let InvocationParameters::OptionalText(Some(value)) = &parameters
        {
            if !crate::keymap::admission::admits_command(self.key_binding_scope(), command) {
                self.action_failed("action is unavailable in this view");
            } else if let Some(reason) = self.active_buffer().read_only_reason() {
                self.action_failed(reason);
            } else {
                self.completion = None;
                self.hover = None;
                self.active_mut().preserve_scroll = false;
                self.insert_literal_at_carets(value);
            }
            return Ok(());
        }
        if command
            .supplied_argument()
            .is_some_and(|arg| arg.replaces_prompt())
            && let InvocationParameters::OptionalText(Some(value)) = &parameters
        {
            self.execute_supplied_prompt(command, value, execution.repetitions());
            return Ok(());
        }
        if command == EditorCommand::ShowHelp && self.directory_tree.focused {
            match &parameters {
                InvocationParameters::Help(HelpInvocation::ActiveView) => {
                    self.open_help();
                    self.leave_directory_tree();
                    self.set_editing_role(Mode::Normal);
                    return Ok(());
                }
                InvocationParameters::Help(HelpInvocation::Manual(_)) => {
                    self.leave_directory_tree();
                }
                _ => {}
            }
        }
        if self.handle_directory_tree_command(command)? {
            return Ok(());
        }
        // Before parameters and characters are read: character-taking and
        // prompting commands never reach the media handler.
        if self.refuse_on_media_surface(command) {
            return Ok(());
        }
        match (command, parameters) {
            (EditorCommand::ShowHelp, InvocationParameters::Help(request)) => {
                match request {
                    HelpInvocation::ActiveView => {
                        return self.execute_editor_command(EditorCommand::ShowHelp);
                    }
                    HelpInvocation::Manual(topic) => self.open_manual(topic.as_deref()),
                }
                return Ok(());
            }
            (EditorCommand::ShowTutorial, InvocationParameters::OptionalText(request)) => {
                return self.open_tutorial(request.as_deref());
            }
            (EditorCommand::Save, InvocationParameters::OptionalPath(path)) => {
                return match path {
                    Some(path) => self.save(Some(path), false),
                    None => self.execute_editor_command(EditorCommand::Save),
                };
            }
            (EditorCommand::ForceSave, InvocationParameters::OptionalPath(path)) => {
                return self.save(path, true);
            }
            (EditorCommand::SplitVertical, InvocationParameters::OptionalPath(path)) => {
                return match path {
                    Some(path) => self.split_document(Axis::Horizontal, path),
                    None => self.execute_editor_command(EditorCommand::SplitVertical),
                };
            }
            (EditorCommand::SplitHorizontal, InvocationParameters::OptionalPath(path)) => {
                return match path {
                    Some(path) => self.split_document(Axis::Vertical, path),
                    None => self.execute_editor_command(EditorCommand::SplitHorizontal),
                };
            }
            (EditorCommand::OpenThemeSettings, InvocationParameters::OptionalText(name)) => {
                // A named theme is a direct switch persisted to the config;
                // without one, the settings menu is the chooser.
                return match name {
                    Some(name) => self.set_theme(&name),
                    None => self.execute_editor_command(EditorCommand::OpenThemeSettings),
                };
            }
            (EditorCommand::OpenTerminal, InvocationParameters::OptionalText(command)) => {
                self.open_terminal(command);
                return Ok(());
            }
            (
                EditorCommand::OpenTerminalFileDirectory,
                InvocationParameters::OptionalText(command),
            ) => {
                self.open_terminal_file_directory(command);
                return Ok(());
            }
            (
                EditorCommand::OpenTerminalDirectoryRoot,
                InvocationParameters::OptionalText(command),
            ) => {
                self.open_terminal_directory_root(command);
                return Ok(());
            }
            (
                EditorCommand::OpenTerminalSelectedDirectory,
                InvocationParameters::OptionalText(command),
            ) => {
                self.open_terminal_selected_directory(command);
                return Ok(());
            }
            (
                EditorCommand::OpenTerminalSessionDirectory,
                InvocationParameters::OptionalText(Some(target)),
            ) => {
                self.open_terminal_session_directory(&target);
                return Ok(());
            }
            (EditorCommand::ShowTerminal, InvocationParameters::OptionalText(Some(target))) => {
                self.show_terminal_target(&target);
                return Ok(());
            }
            (EditorCommand::RenameTerminal, InvocationParameters::OptionalText(Some(name))) => {
                self.rename_active_terminal(&name);
                return Ok(());
            }
            (EditorCommand::SendToTerminal, InvocationParameters::OptionalText(target)) => {
                self.send_to_terminal_target(target.as_deref());
                return Ok(());
            }
            (
                EditorCommand::OpenWorkingDirectoryExplorer,
                InvocationParameters::OptionalPath(path),
            ) => {
                return match path {
                    Some(path) => self.open_explorer(Some(path)),
                    None => {
                        self.execute_editor_command(EditorCommand::OpenWorkingDirectoryExplorer)
                    }
                };
            }
            (EditorCommand::OpenPathFilePicker, InvocationParameters::OptionalPath(path)) => {
                return match path {
                    Some(path) => self.open_finder_path(&path),
                    // A bare `:file-picker-path` asks the same question the
                    // key does rather than refusing for want of an argument.
                    None => {
                        self.open_prompt(PromptKind::FinderPath);
                        Ok(())
                    }
                };
            }
            (_, InvocationParameters::None) => {}
            _ => anyhow::bail!("invalid parameters for {}", command.metadata().name),
        }

        if let Some(character) = execution.character() {
            if self.active_terminal().is_none()
                && command.is_mutating()
                && let Some(reason) = self.active_buffer().read_only_reason()
            {
                self.action_failed(reason);
                return Ok(());
            }
            let repeated_character_command = matches!(
                command,
                EditorCommand::FindNextChar
                    | EditorCommand::FindPreviousChar
                    | EditorCommand::FindTillNextChar
                    | EditorCommand::FindTillPreviousChar
            );
            let selecting = self.selecting_motions_apply(command);
            let repetitions = if self.macro_replay.is_some()
                && !self.atomic_program_replay
                && repeated_character_command
            {
                1
            } else {
                execution.repetitions()
            };
            if let Some(id) = self.active_terminal() {
                match command {
                    EditorCommand::FindNextChar
                    | EditorCommand::FindPreviousChar
                    | EditorCommand::FindTillNextChar
                    | EditorCommand::FindTillPreviousChar => {
                        let forward = matches!(
                            command,
                            EditorCommand::FindNextChar | EditorCommand::FindTillNextChar
                        );
                        let till = matches!(
                            command,
                            EditorCommand::FindTillNextChar | EditorCommand::FindTillPreviousChar
                        );
                        let (_, rows) = self.pane_cells(self.active_pane);
                        let scroll_offset = self.config.editor.scroll_offset;
                        let extend = self.motion_extends();
                        let mut found = true;
                        if let Some(session) = self.terminals.get_mut(id) {
                            for _ in 0..repetitions {
                                found &=
                                    session.find_review_character(character, forward, till, extend);
                            }
                            session.focus_review_selection(rows.max(1), scroll_offset);
                        }
                        if !found {
                            self.action_failed(format!("character not found: {character}"));
                        }
                        self.defer_replayed_character_repetitions(
                            command,
                            character,
                            execution.repetitions().saturating_sub(repetitions),
                        )?;
                        return Ok(());
                    }
                    EditorCommand::ReplaceChar
                    | EditorCommand::ReplaceCharacters
                    | EditorCommand::BlockReplace => {
                        self.action_failed(format!(
                            "replace character needs a buffer · {} shows this pane's again",
                            self.binding_label(EditorCommand::LeaveTerminal)
                        ));
                        return Ok(());
                    }
                    EditorCommand::SurroundAdd
                    | EditorCommand::SurroundReplace
                    | EditorCommand::SurroundDelete => {
                        self.action_failed(format!(
                            "surround editing needs a buffer · {} shows this pane's again",
                            self.binding_label(EditorCommand::LeaveTerminal)
                        ));
                        return Ok(());
                    }
                    _ => {}
                }
            }
            match command {
                EditorCommand::FindNextCharOnLine
                | EditorCommand::FindPreviousCharOnLine
                | EditorCommand::FindTillNextCharOnLine
                | EditorCommand::FindTillPreviousCharOnLine => {
                    if crate::keymap::admission::admits_command(self.key_binding_scope(), command) {
                        self.find_character_on_line(
                            character,
                            matches!(
                                command,
                                EditorCommand::FindNextCharOnLine
                                    | EditorCommand::FindTillNextCharOnLine
                            ),
                            matches!(
                                command,
                                EditorCommand::FindTillNextCharOnLine
                                    | EditorCommand::FindTillPreviousCharOnLine
                            ),
                            execution.repetitions(),
                        );
                    } else {
                        self.action_failed("line character find needs a text buffer");
                    }
                }
                EditorCommand::ReplaceChar => self.replace_with_char(character),
                EditorCommand::BlockReplace => self.block_replace(character),
                EditorCommand::ReplaceCharacters => {
                    if crate::keymap::admission::admits_command(self.key_binding_scope(), command) {
                        self.replace_characters(execution.repetitions(), character);
                    } else {
                        self.action_failed("replace characters needs a text buffer");
                    }
                }
                EditorCommand::SurroundAdd => self.surround_add(character),
                EditorCommand::SurroundReplace => {
                    let replacement = execution
                        .second_character()
                        .expect("validated invocation owns a second character");
                    self.surround_replace(character, replacement)?;
                }
                EditorCommand::SurroundDelete => self.surround_delete(character)?,
                EditorCommand::FindNextChar
                | EditorCommand::FindPreviousChar
                | EditorCommand::FindTillNextChar
                | EditorCommand::FindTillPreviousChar
                    if selecting =>
                {
                    self.select_to_character(
                        character,
                        matches!(
                            command,
                            EditorCommand::FindNextChar | EditorCommand::FindTillNextChar
                        ),
                        matches!(
                            command,
                            EditorCommand::FindTillNextChar | EditorCommand::FindTillPreviousChar
                        ),
                    );
                }
                EditorCommand::FindNextChar => {
                    for _ in 0..repetitions {
                        self.find_character(character, true, false);
                    }
                }
                EditorCommand::FindPreviousChar => {
                    for _ in 0..repetitions {
                        self.find_character(character, false, false);
                    }
                }
                EditorCommand::FindTillNextChar => {
                    for _ in 0..repetitions {
                        self.find_character(character, true, true);
                    }
                }
                EditorCommand::FindTillPreviousChar => {
                    for _ in 0..repetitions {
                        self.find_character(character, false, true);
                    }
                }
                EditorCommand::SelectRegister => self.select_register(character),
                EditorCommand::InsertRegister => self.insert_register(character),
                EditorCommand::RecordMacro => self.start_macro_recording(character),
                EditorCommand::ReplayMacro | EditorCommand::ReplayMacroOrLast => {
                    if command == EditorCommand::ReplayMacroOrLast && character == '@' {
                        self.replay_last_macro(execution.repetitions())?;
                    } else {
                        self.replay_macro(character, execution.repetitions())?;
                    }
                }
                _ => unreachable!("validated invocation owns a character-taking command"),
            }
            if repeated_character_command {
                self.defer_replayed_character_repetitions(
                    command,
                    character,
                    execution.repetitions().saturating_sub(repetitions),
                )?;
            }
            return Ok(());
        }

        if command == EditorCommand::MoveLastLine
            || (command == EditorCommand::GotoCountedLine && self.active_terminal().is_none())
        {
            return self.with_selection_action(|app| {
                app.execute_editor_command_with_address(command, 1, execution.count())
            });
        }

        if let Some(line) = execution.count()
            && matches!(
                command,
                EditorCommand::MoveFileStart
                    | EditorCommand::MoveFileEnd
                    | EditorCommand::GotoCountedLine
            )
        {
            if let Some(id) = self.active_terminal() {
                let (_, rows) = self.pane_cells(self.active_pane);
                let scroll_offset = self.config.editor.scroll_offset;
                let extend = self.motion_extends();
                if let Some(session) = self.terminals.get_mut(id) {
                    session.goto_review_line(line, extend);
                    session.focus_review_selection(rows.max(1), scroll_offset);
                }
            } else {
                self.goto_line(line);
            }
            return Ok(());
        }
        if command == EditorCommand::RepeatLastChange {
            return self.repeat_last_change(execution.count());
        }
        if command == EditorCommand::RepeatLastChangeCommand {
            return self.repeat_last_change_command(execution.count());
        }
        if matches!(
            command,
            EditorCommand::ReplayDefaultMacro | EditorCommand::ReplayLastMacro
        ) {
            self.change_unit = None;
            if command == EditorCommand::ReplayLastMacro {
                self.replay_last_macro(execution.repetitions())?;
            } else {
                self.replay_macro(DEFAULT_MACRO_REGISTER, execution.repetitions())?;
            }
            return Ok(());
        }
        if matches!(
            command,
            EditorCommand::SearchCursorForward
                | EditorCommand::SearchCursorBackward
                | EditorCommand::SearchCursorWordForward
                | EditorCommand::SearchCursorWordBackward
                | EditorCommand::SearchCursorRepeat
                | EditorCommand::SearchCursorReverse
                | EditorCommand::RepeatFind
                | EditorCommand::RepeatFindReverse
                | EditorCommand::SelectInsideTag
                | EditorCommand::SelectAroundTag
                | EditorCommand::SelectWordForChange
                | EditorCommand::SelectLongWordForChange
                | EditorCommand::SelectWordForOperator
                | EditorCommand::SelectLongWordForOperator
                | EditorCommand::SelectWordForDelete
                | EditorCommand::SelectLongWordForDelete
                | EditorCommand::SelectLinesForOperator
                | EditorCommand::SelectLinesDownForOperator
                | EditorCommand::SelectLinesUpForOperator
                | EditorCommand::MoveLineEndDown
                | EditorCommand::MoveFirstNonBlankDown
                | EditorCommand::JoinLinesDown
                | EditorCommand::CutCharacters
                | EditorCommand::CutCharactersForChange
                | EditorCommand::ToggleCaseCharacters
                | EditorCommand::YankLines
                | EditorCommand::Indent
                | EditorCommand::Unindent
                | EditorCommand::BlockIndent
                | EditorCommand::BlockUnindent
                | EditorCommand::BlockPut
                | EditorCommand::NumberIncrement
                | EditorCommand::NumberDecrement
                | EditorCommand::NumberIncrementProgressive
                | EditorCommand::NumberDecrementProgressive
                | EditorCommand::TerminalPaste
                | EditorCommand::TerminalClipboardPasteText
                | EditorCommand::DirectoryPaste
                | EditorCommand::ReplaceWithRegister
                | EditorCommand::PasteAfterOrReplace
                | EditorCommand::PasteBeforeOrReplace
                | EditorCommand::PasteBefore
                | EditorCommand::PasteAfter
                | EditorCommand::SelectInsideWord
                | EditorCommand::SelectAroundWord
                | EditorCommand::SelectAroundWordKeepIndent
                | EditorCommand::SelectAroundLongWordKeepIndent
                | EditorCommand::SelectInsideLongWord
                | EditorCommand::SelectAroundLongWord
                | EditorCommand::ExtendByCount
                | EditorCommand::ClipboardPasteAfter
                | EditorCommand::ClipboardPasteBefore
        ) {
            return self.with_selection_action(|app| {
                app.execute_editor_command_count(command, execution.repetitions())
            });
        }
        // A selection-producing action with no result keeps its informational
        // status but must not run a default mode tail. Aggregate across counts:
        // reaching a boundary after earlier successes still applies that tail.
        let selection_before = (self.active_terminal().is_none()
            && (Self::is_atomic_selection_action(command)
                || Self::is_line_selection_action(command)
                || command == EditorCommand::ShrinkSyntaxSelection))
            .then(|| self.active().selection_revision);
        let repetitions = if self.macro_replay.is_some() && !self.atomic_program_replay {
            1
        } else {
            execution.repetitions()
        };
        // Where an earlier binding's undo was made is no longer of interest. An
        // earlier step's is: this one may have nothing left to undo.
        if matches!(command, EditorCommand::Undo | EditorCommand::Redo) && self.first_history_step()
        {
            self.last_undo = None;
        }
        let mut state = (repetitions > 1)
            .then(|| self.repeated_motion_state(command))
            .flatten();
        for _ in 0..repetitions {
            self.execute_editor_command(command)?;
            if state.is_some() {
                let next = self.repeated_motion_state(command);
                if state == next {
                    break;
                }
                state = next;
            }
            if self.atomic_program_replay
                && (self.status_error
                    || self.sequence_halted
                    || self.should_quit
                    || self.workspace_switch.is_some())
            {
                break;
            }
        }
        if selection_before == Some(self.active().selection_revision) {
            self.sequence_halted = true;
        }
        let deferred = execution.repetitions().saturating_sub(repetitions);
        if deferred > 0 && !self.should_quit && self.workspace_switch.is_none() {
            let invocation =
                CommandInvocation::editor(command, CommandExecutionContext::default())?;
            self.defer_macro_command(invocation, deferred);
        }
        Ok(())
    }

    /// Everything a repeated motion, undo or redo acts on. A repetition that
    /// leaves it as it was would do so however often it ran.
    fn repeated_motion_state(&self, command: EditorCommand) -> Option<impl PartialEq + use<>> {
        let repeats = matches!(
            command,
            EditorCommand::Undo
                | EditorCommand::Redo
                | EditorCommand::MoveLeft
                | EditorCommand::MoveRight
                | EditorCommand::MoveUp
                | EditorCommand::MoveDown
                | EditorCommand::MoveLeftOnLine
                | EditorCommand::MoveRightOnLine
                | EditorCommand::MoveWordForward
                | EditorCommand::MoveWordBackward
                | EditorCommand::MoveWordEnd
                | EditorCommand::MoveWordEndBackward
                | EditorCommand::MoveWordEndForward
                | EditorCommand::MoveLongWordForward
                | EditorCommand::MoveLongWordBackward
                | EditorCommand::MoveLongWordEnd
                | EditorCommand::MoveLongWordEndBackward
                | EditorCommand::MoveLongWordEndForward
                | EditorCommand::MoveWordOrEmptyRowForward
                | EditorCommand::MoveWordOrEmptyRowBackward
                | EditorCommand::MoveLongWordOrEmptyRowForward
                | EditorCommand::MoveLongWordOrEmptyRowBackward
                | EditorCommand::GotoNextParagraph
                | EditorCommand::GotoPreviousParagraph
                | EditorCommand::GotoNextParagraphBoundary
                | EditorCommand::GotoPreviousParagraphBoundary
                | EditorCommand::PageUp
                | EditorCommand::PageDown
                | EditorCommand::HalfPageUp
                | EditorCommand::HalfPageDown
        );
        let review = self.active_terminal().and_then(|id| {
            let session = self.terminals.get(id)?;
            let (generation, selection) = session.review_selection_state()?;
            Some((generation, selection.clone(), session.scroll()))
        });
        if !repeats
            || self.block_corner().is_some()
            || (review.is_none() && !self.text_selection_surface())
        {
            return None;
        }
        let pane = self.active();
        Some((
            review,
            (
                self.active_pane,
                pane.buffer,
                pane.scroll_row,
                pane.scroll_wrap,
            ),
            self.active_buffer().revision(),
            (pane.selection.clone(), pane.selection_semantics()),
            (
                self.mode,
                self.current_binding_mode(),
                self.line_select.is_some(),
            ),
            pane.folds.collapsed.clone(),
            self.kept_vertical_goals().to_vec(),
        ))
    }

    fn defer_replayed_character_repetitions(
        &mut self,
        command: EditorCommand,
        character: char,
        repetitions: usize,
    ) -> Result<()> {
        if repetitions == 0 {
            return Ok(());
        }
        let execution =
            CommandExecutionContext::resolved(std::num::NonZeroUsize::MIN, Some(character));
        let invocation = CommandInvocation::editor(command, execution)?;
        self.defer_macro_command(invocation, repetitions);
        Ok(())
    }

    fn execute_colon_invocation(
        &mut self,
        command: ColonCommand,
        parameters: InvocationParameters,
    ) -> Result<()> {
        self.execute_colon_invocation_for_workspace_platform(
            command,
            parameters,
            cfg!(any(unix, windows)),
        )
    }

    pub(super) fn execute_colon_invocation_for_workspace_platform(
        &mut self,
        command: ColonCommand,
        parameters: InvocationParameters,
        platform_supports_persistent_sessions: bool,
    ) -> Result<()> {
        use ColonCommand as Colon;

        if self.directory_tree.focused
            && matches!(
                command,
                Colon::Quit | Colon::ForceQuit | Colon::CloseBuffer | Colon::ForceCloseBuffer
            )
        {
            self.hide_directory_tree();
            return Ok(());
        }
        if self.refuse_in_editor_mode(CommandId::Colon(command)) {
            return Ok(());
        }

        match (command, parameters) {
            (Colon::ChangeDirectory, InvocationParameters::OptionalPath(path)) => {
                self.change_directory(path)
            }
            (Colon::InitializeWorkspace, InvocationParameters::OptionalPath(path)) => {
                self.initialize_workspace(path)
            }
            (Colon::SessionAttach, InvocationParameters::Path(path)) => {
                if self.reject_unavailable_persistent_session(
                    platform_supports_persistent_sessions,
                    true,
                ) {
                    return Ok(());
                }
                if self.request_workspace_switch_for_platform(
                    path,
                    platform_supports_persistent_sessions,
                ) && cfg!(unix)
                {
                    self.should_quit = true;
                }
                Ok(())
            }
            (Colon::SessionList, InvocationParameters::None) => {
                #[cfg(unix)]
                if self.reject_unavailable_persistent_session(
                    platform_supports_persistent_sessions,
                    true,
                ) {
                    return Ok(());
                }
                #[cfg(any(unix, windows))]
                {
                    #[cfg(windows)]
                    if self.ports.workspace_service.is_none() {
                        self.action_failed("session service is unavailable");
                        return Ok(());
                    }
                    self.workspace_previews.clear();
                    self.workspace_preview_target = None;
                    #[cfg(windows)]
                    {
                        self.session_manager_selection_lost = false;
                    }
                    #[cfg_attr(windows, allow(unused_mut))]
                    let mut picker =
                        ListPicker::new("Sessions · loading…", Vec::new()).with_key_legend();
                    #[cfg(unix)]
                    {
                        picker.primary_action = Some("open".to_owned());
                    }
                    self.list = Some(picker);
                    self.request_workspace_refresh();
                }
                Ok(())
            }
            (Colon::SessionStop, InvocationParameters::OptionalPath(selector)) => {
                #[cfg(unix)]
                if self.reject_unavailable_persistent_session(
                    platform_supports_persistent_sessions,
                    true,
                ) {
                    return Ok(());
                }
                #[cfg(unix)]
                self.stop_session(selector.unwrap_or_else(|| self.project_root.clone()));
                #[cfg(windows)]
                match selector {
                    Some(selector) => self.stop_session_selector(selector),
                    None => self.stop_current_session(),
                }
                Ok(())
            }
            (Colon::SessionRename, InvocationParameters::SessionRename { workspace, name }) => {
                #[cfg(unix)]
                if self.reject_unavailable_persistent_session(
                    platform_supports_persistent_sessions,
                    true,
                ) {
                    return Ok(());
                }
                #[cfg(unix)]
                self.rename_session(workspace, name);
                #[cfg(windows)]
                self.rename_session_selector(workspace, name);
                Ok(())
            }
            (Colon::SessionClean, InvocationParameters::None) => {
                #[cfg(windows)]
                self.clean_session_history();
                #[cfg(not(windows))]
                self.action_failed("native session history cleaning is available on Windows");
                Ok(())
            }
            (Colon::Format, InvocationParameters::None) => {
                self.lsp_format();
                Ok(())
            }
            (Colon::CloseBuffer, InvocationParameters::None) => {
                self.close_active_buffer(false);
                Ok(())
            }
            (Colon::ForceCloseBuffer, InvocationParameters::None) => {
                self.close_active_buffer(true);
                Ok(())
            }
            (Colon::DiffThis, InvocationParameters::None) => {
                self.diff_this();
                Ok(())
            }
            (Colon::DiffDisk, InvocationParameters::None) => {
                self.diff_disk();
                Ok(())
            }
            (Colon::DiffRemote, InvocationParameters::None) => self.queue_provider_inspection(),
            (Colon::DiffOff, InvocationParameters::None) => {
                self.diff_off();
                Ok(())
            }
            (Colon::GitCommit, InvocationParameters::None) => {
                self.open_commit_message();
                Ok(())
            }
            (Colon::GitCancel, InvocationParameters::None) => {
                self.cancel_git();
                Ok(())
            }
            (Colon::GitCompare, InvocationParameters::None) => {
                self.open_revision_comparison();
                Ok(())
            }
            (Colon::GitBranches, InvocationParameters::None) => {
                self.open_git_branches();
                Ok(())
            }
            (Colon::GitWorktrees, InvocationParameters::None) => {
                self.open_git_worktrees();
                Ok(())
            }
            (Colon::GitNetwork | Colon::GitNetworkAll, InvocationParameters::None) => {
                self.open_git_network(crate::git::NetworkScope::All);
                Ok(())
            }
            (Colon::GitNetworkHead, InvocationParameters::None) => {
                self.open_git_network(crate::git::NetworkScope::Head);
                Ok(())
            }
            (Colon::GitNetworkChooseRef, InvocationParameters::None) => {
                self.choose_git_network_ref();
                Ok(())
            }
            (Colon::GitNetworkRef, InvocationParameters::OptionalText(Some(reference))) => {
                self.open_git_network(crate::git::NetworkScope::Ref(reference));
                Ok(())
            }
            (Colon::GitLog, InvocationParameters::None) => {
                self.open_git_log();
                Ok(())
            }
            (Colon::GitSearchCommits, InvocationParameters::None) => {
                self.open_git_commit_search();
                Ok(())
            }
            (Colon::GitStashes, InvocationParameters::None) => {
                self.open_git_stashes();
                Ok(())
            }
            (Colon::GitStashTracked, InvocationParameters::OptionalText(name)) => {
                self.request_stash_create(StashScope::TrackedWorktree, name);
                Ok(())
            }
            (Colon::GitStashAll, InvocationParameters::OptionalText(name)) => {
                self.request_stash_create(StashScope::TrackedWorktreeAndIndex, name);
                Ok(())
            }
            (Colon::GitStashUntracked, InvocationParameters::OptionalText(name)) => {
                self.request_stash_create(StashScope::TrackedAndUntracked, name);
                Ok(())
            }
            (Colon::GitStashApply, InvocationParameters::None) => {
                self.request_selected_stash(false);
                Ok(())
            }
            (Colon::GitStashDrop, InvocationParameters::None) => {
                self.request_selected_stash(true);
                Ok(())
            }
            (Colon::GitStageHunk, InvocationParameters::None) => {
                self.request_partial_hunk(DiffScope::Unstaged, false);
                Ok(())
            }
            (Colon::GitUnstageHunk, InvocationParameters::None) => {
                self.request_partial_hunk(DiffScope::Staged, false);
                Ok(())
            }
            (Colon::GitStageLines, InvocationParameters::None) => {
                self.request_partial_hunk(DiffScope::Unstaged, true);
                Ok(())
            }
            (Colon::GitBlame, InvocationParameters::None) => {
                self.request_git_blame(false);
                Ok(())
            }
            (Colon::GitBlameFile, InvocationParameters::None) => {
                self.request_git_blame(true);
                Ok(())
            }
            (Colon::GitDiscard, InvocationParameters::None) => {
                self.discard_git_changes();
                Ok(())
            }
            (Colon::GitDiff, InvocationParameters::None) => {
                self.open_git_diff();
                Ok(())
            }
            (Colon::GitDiffSideBySide, InvocationParameters::None) => {
                self.open_git_file_comparison();
                Ok(())
            }
            (Colon::GitIndex, InvocationParameters::None) => {
                self.open_git_index();
                Ok(())
            }
            (Colon::GitRefresh, InvocationParameters::None) => {
                self.refresh_git();
                Ok(())
            }
            (Colon::GitStatus, InvocationParameters::None) => {
                self.open_git_status();
                Ok(())
            }
            (Colon::GitStage, InvocationParameters::None) => {
                self.stage_files(true);
                Ok(())
            }
            (Colon::GitUnstage, InvocationParameters::None) => {
                self.stage_files(false);
                Ok(())
            }
            (Colon::Grammar, InvocationParameters::Grammar(grammar)) => {
                match grammar {
                    Some(grammar) => self.select_grammar(grammar),
                    None => self.status(format!("active grammar: {}", self.grammar.kind())),
                }
                Ok(())
            }
            (Colon::LspTrust, InvocationParameters::None) => {
                self.open_lsp_trust();
                Ok(())
            }
            (Colon::AgentChannel, InvocationParameters::None) => {
                self.request_agent_channel();
                Ok(())
            }
            (Colon::ContextAccess, InvocationParameters::OptionalText(identity)) => {
                self.request_context_access(identity);
                Ok(())
            }
            (Colon::LspRestart, InvocationParameters::OptionalText(language)) => {
                // A restart also finds each document's root again, so a
                // marker file added since takes effect.
                self.forget_lsp_roots();
                if !self.lsp_send(LspCommand::Restart(language)) {
                    self.status("language servers are not running");
                }
                Ok(())
            }
            (Colon::ConfigReload, InvocationParameters::None) => {
                self.reload_configuration();
                Ok(())
            }
            (Colon::CopyMacro, InvocationParameters::OptionalText(argument)) => {
                self.copy_macro(argument.as_deref());
                Ok(())
            }
            (Colon::MacroSave, InvocationParameters::OptionalText(Some(argument))) => {
                self.save_macro(&argument);
                Ok(())
            }
            (Colon::KeymapExport, InvocationParameters::OptionalPath(path)) => {
                self.export_keymap(path);
                Ok(())
            }
            (
                Colon::WriteConfig | Colon::ForceWriteConfig,
                InvocationParameters::OptionalPath(path),
            ) => {
                self.write_configuration(path, command == Colon::ForceWriteConfig);
                Ok(())
            }
            (Colon::LspStatus, InvocationParameters::None) => {
                if !self.lsp_send(LspCommand::Status {
                    action: self.active_action_id,
                }) {
                    self.status("language servers are not running");
                }
                Ok(())
            }
            (Colon::LogOpen, InvocationParameters::None) => {
                self.open_log_buffer();
                Ok(())
            }
            (Colon::Notifications, InvocationParameters::None) => {
                self.open_notifications_buffer();
                Ok(())
            }
            (Colon::DescribeMode, InvocationParameters::None) => {
                self.describe_mode();
                Ok(())
            }
            (Colon::DescribeKey, InvocationParameters::None) => {
                self.start_describe_key();
                Ok(())
            }
            (Colon::ActionBrowser, InvocationParameters::None) => {
                self.open_action_browser();
                Ok(())
            }
            (Colon::CopyBinding, InvocationParameters::None) => {
                self.copy_described_binding();
                Ok(())
            }
            (Colon::Path, InvocationParameters::None) => {
                self.open_path_popup();
                Ok(())
            }
            (Colon::Pipe, InvocationParameters::OptionalText(Some(command))) => {
                self.request_pipe(command)
            }
            (Colon::PipeCancel, InvocationParameters::None) => {
                self.cancel_pipe();
                Ok(())
            }
            (Colon::Plugins, InvocationParameters::None) => {
                self.open_plugin_manager();
                Ok(())
            }
            (
                Colon::PluginStop | Colon::PluginRestart,
                InvocationParameters::OptionalText(Some(id)),
            ) => {
                let action = if command == Colon::PluginStop {
                    crate::plugin::manager::Action::Stop
                } else {
                    crate::plugin::manager::Action::Restart
                };
                self.plugin_manager_action_by_id(&id, action)
            }
            (Colon::ServiceHealth, InvocationParameters::None) => {
                self.open_service_health();
                Ok(())
            }
            (Colon::Open, InvocationParameters::Path(path)) => self.open_document(path),
            (Colon::Detach, InvocationParameters::None) => {
                self.request_detach();
                Ok(())
            }
            (Colon::Quit, InvocationParameters::None) => {
                self.request_view_quit(false);
                Ok(())
            }
            (Colon::ForceQuit, InvocationParameters::None) => {
                self.request_view_quit(true);
                Ok(())
            }
            (Colon::QuitAll, InvocationParameters::None) => {
                self.request_quit(false, ":qa!");
                Ok(())
            }
            (Colon::ForceQuitAll, InvocationParameters::None) => {
                self.request_quit(true, ":qa!");
                Ok(())
            }
            (Colon::TerminateQuitAll, InvocationParameters::None) => {
                self.request_quit_terminating_terminals();
                Ok(())
            }
            (Colon::QuitHere, InvocationParameters::None) => {
                self.request_quit_here(false);
                Ok(())
            }
            (Colon::ForceQuitHere, InvocationParameters::None) => {
                self.request_quit_here(true);
                Ok(())
            }
            (Colon::Reload, InvocationParameters::None) => self.reload_active(),
            (Colon::Resize, InvocationParameters::None) => {
                self.begin_resize();
                Ok(())
            }
            (Colon::WriteQuit, InvocationParameters::None) => {
                let buffer = self.active().buffer;
                if self.buffers[buffer].provider().is_some() {
                    self.queue_provider_save(
                        buffer,
                        Some(super::plugin_providers::ProviderSaveClose::QuitView),
                    );
                    return Ok(());
                }
                let commit_message = self.buffers[buffer].is_commit_message();
                self.save(None, false)?;
                // Writing a commit message consumes that workflow buffer and
                // returns this pane to its origin. Applying `:q` afterwards
                // would unexpectedly close the origin (or the whole editor),
                // so `:wq` deliberately means the same thing as `:w` there.
                if !commit_message && self.active().buffer == buffer && !self.status_error {
                    self.request_view_quit(false);
                }
                Ok(())
            }
            (Colon::WriteBufferClose, InvocationParameters::None) => {
                let buffer = self.active().buffer;
                if self.buffers[buffer].provider().is_some() {
                    self.queue_provider_save(
                        buffer,
                        Some(super::plugin_providers::ProviderSaveClose::CloseBuffer),
                    );
                    return Ok(());
                }
                let commit_message = self.buffers[buffer].is_commit_message();
                self.save(None, false)?;
                if !commit_message
                    && self.active().buffer == buffer
                    && !self.status_error
                    && !self.complete_parent_wait(false)
                {
                    self.close_active_buffer(false);
                }
                Ok(())
            }
            _ => anyhow::bail!("invalid parameters for colon command {command:?}"),
        }
    }

    /// Refuses a command that needs a persistent session host.
    ///
    /// `require_persistent_mode` separates the two callers. A `session`
    /// command addresses the host and nothing else, so standalone mode refuses
    /// it outright. The worktree list's `Enter` is a Git view's action that
    /// only its attachment half needs a host for, so it passes `false` and
    /// keeps its own message about what was refused.
    pub(super) fn reject_unavailable_persistent_session(
        &mut self,
        platform_supports_persistent_sessions: bool,
        require_persistent_mode: bool,
    ) -> bool {
        let CommandAvailability::Unavailable(reason) = persistent_session_availability(
            platform_supports_persistent_sessions,
            !require_persistent_mode || self.persistent_session,
        ) else {
            return false;
        };
        self.action_failed(reason);
        true
    }

    pub(super) fn select_grammar(&mut self, kind: crate::command::GrammarKind) {
        if self.executing_program && self.grammar.kind() == kind {
            self.grammar.reset_prefix();
        } else {
            self.reset_program_input();
            self.grammar = ActiveGrammar::new(kind);
        }
        match kind {
            crate::command::GrammarKind::Runyte => {
                self.active_mut()
                    .mark_selection_semantics(SelectionSemantics::Runyte);
                self.enter_normal_mode();
            }
        }
        self.status(format!("active grammar: {kind}"));
    }

    /// Test convenience for exercising the typed parser and semantic entry
    /// point without manufacturing terminal input.
    #[cfg(test)]
    pub(super) fn execute_command(&mut self, command: &str) -> Result<CommandOutcome> {
        match self.parse_command(command) {
            Ok(invocation) => self.execute(invocation),
            Err(error) => {
                self.action_failed(error.to_string());
                Ok(CommandOutcome::UserError(self.status.clone()))
            }
        }
    }

    fn select_next_command(&mut self) {
        let count = self.command_hint_count();
        if count > 0 {
            self.command_selection = match self.current_command_row() {
                Some(row) => (row + 1) % count,
                None => 0,
            };
            self.anchor_command_selection();
        }
    }

    fn select_previous_command(&mut self) {
        let count = self.command_hint_count();
        if count > 0 {
            self.command_selection = match self.current_command_row() {
                Some(row) => (row + count - 1) % count,
                None => count - 1,
            };
            self.anchor_command_selection();
        }
    }

    /// Which palette row is selected among `matches`.
    ///
    /// A command chosen by moving through the rows stays selected while the
    /// rows shift beneath it, as they do when a job finishes or a terminal
    /// closes with the palette open. Once that command is no longer offered
    /// nothing is selected, so completing refuses rather than taking
    /// whichever command moved into its row.
    ///
    /// Typing the exact spelling of a command that cannot run here selects
    /// nothing either, until a row is chosen deliberately: the rows offered
    /// are other commands, and completing to one of them would turn what was
    /// typed into a different command.
    pub fn selected_command_row(&self, matches: &[CommandMatch<'_>]) -> Option<usize> {
        match &self.command_selection_anchor {
            Some((text, id)) if *text == self.command => {
                matches.iter().position(|matched| matched.spec.id == *id)
            }
            _ if self.typed_command_refusal().is_some() => None,
            _ => (!matches.is_empty()).then(|| self.command_selection.min(matches.len() - 1)),
        }
    }

    /// Why the command whose complete spelling is typed cannot run here, as
    /// Enter would report it, or `None` when it can or none is typed.
    fn typed_command_refusal(&self) -> Option<String> {
        let typed = self.command.trim();
        if typed.is_empty() || typed.contains(char::is_whitespace) {
            return None;
        }
        if let Some(spec) = resolve_command(typed) {
            let reason = self
                .command_capabilities()
                .command_availability(spec)
                .reason()?
                .to_owned();
            return Some(format!("{} is unavailable: {reason}", spec.description));
        }
        // A plugin spelling, in `:` or `::`, is hidden by its own preflight.
        let command = self.plugin_command_named(typed)?;
        let error = self.plugin_command_preflight(command).err()?;
        Some(format!("{} is unavailable: {error}", command.description))
    }

    /// The selected row of whichever rows the palette shows.
    fn current_command_row(&self) -> Option<usize> {
        if self.matching_plugin_hints().is_some() || self.matching_path_hints().is_some() {
            return Some(self.command_selection);
        }
        self.selected_command_row(&self.matching_commands())
    }

    /// Remembers the command now selected, when the rows are commands.
    fn anchor_command_selection(&mut self) {
        self.command_selection_anchor =
            if self.matching_plugin_hints().is_some() || self.matching_path_hints().is_some() {
                None
            } else {
                self.matching_commands()
                    .get(self.command_selection)
                    .map(|matched| (self.command.clone(), matched.spec.id))
            };
    }

    /// Accepts the selected finder-path row. The whole prompt is one path, so
    /// nothing has to be quoted against a following argument.
    fn complete_selected_finder_path(&mut self) {
        let Some(hints) = self.finder_path_hints() else {
            return;
        };
        let Some(hint) = hints.get(self.command_selection) else {
            return;
        };
        self.command = hint.value.clone();
        self.command_cursor = self.command.chars().count();
        self.command_selection = 0;
    }

    pub(super) fn complete_selected_command(&mut self) {
        if let Some(hints) = self.matching_plugin_hints() {
            let Some(entry) = hints.get(self.command_selection) else {
                return;
            };
            let name = self.command.split_once(char::is_whitespace).unwrap().0;
            self.command = format!("{name} {}", entry.configured_id);
            self.command_cursor = self.command.chars().count();
            self.command_selection = 0;
            return;
        }
        if let Some(hints) = self.matching_path_hints() {
            let Some(hint) = hints.get(self.command_selection) else {
                return;
            };
            let Some((name, argument)) = self.command.split_once(char::is_whitespace) else {
                return;
            };
            let preferred_quote = argument
                .trim_start()
                .chars()
                .next()
                .filter(|character| matches!(character, '\'' | '"'));
            let (argument, cursor_before_closing_quote) =
                quote_path_hint(&hint.value, preferred_quote, hint.is_directory);
            self.command = format!("{name} {argument}");
            self.command_cursor =
                self.command.chars().count() - usize::from(cursor_before_closing_quote);
            self.command_selection = 0;
            return;
        }
        if let Some((name, argument)) = self.command.split_once(char::is_whitespace)
            && resolve_command(name)
                .is_some_and(|spec| spec.id == CommandId::Colon(ColonCommand::Grammar))
        {
            let argument = argument.trim();
            if let Some(grammar) = crate::command::GrammarKind::ALL
                .iter()
                .find(|grammar| grammar.name().starts_with(argument))
            {
                self.command = format!("{name} {grammar}");
                self.command_cursor = self.command.chars().count();
                self.command_selection = 0;
            }
            return;
        }
        if let Some((name, argument)) = self.command.split_once(char::is_whitespace)
            && resolve_command(name)
                .is_some_and(|spec| spec.id == CommandId::Editor(EditorCommand::ShowHelp))
        {
            let argument = argument.trim();
            if let Some(topic) = crate::manual::ManualTopic::ALL
                .iter()
                .map(|topic| topic.slug())
                .chain(std::iter::once("macros"))
                .find(|topic| topic.starts_with(argument))
            {
                self.command = format!("{name} {topic}");
                self.command_cursor = self.command.chars().count();
                self.command_selection = 0;
            }
            return;
        }
        let matches = self.matching_commands();
        let Some(matched) = self
            .selected_command_row(&matches)
            .and_then(|row| matches.get(row))
            .cloned()
        else {
            drop(matches);
            if let Some(refusal) = self.typed_command_refusal() {
                // A hidden command typed in full is completed by nothing:
                // the rows on offer are other commands.
                self.mark_unavailable(refusal);
            } else if self
                .command_selection_anchor
                .as_ref()
                .is_some_and(|(text, _)| *text == self.command)
            {
                // The command chosen has gone since it was selected. Taking
                // the row's new occupant would complete a command nobody
                // chose, so the selection starts over instead.
                self.command_selection = 0;
                self.command_selection_anchor = None;
                self.mark_unavailable("the selected command is no longer available here");
            }
            return;
        };
        let argument = self
            .command
            .split_once(char::is_whitespace)
            .map(|(_, argument)| argument.trim_start().to_owned());
        // Completing to the spelling the row shows, not the canonical name
        // behind it, so Tab never rewrites what someone deliberately typed.
        let name = matched.name.to_owned();
        let accepts_arguments = matched.spec.arguments.accepts_arguments();
        self.command = name;
        if accepts_arguments {
            self.command.push(' ');
            if let Some(argument) = argument {
                self.command.push_str(&argument);
            }
        }
        self.command_cursor = self.command.chars().count();
        self.command_selection = 0;
    }
}

/// Whether a key in a picker only edits its query.
///
/// Query editing is the one thing a picker does that does not read the list,
/// so it is also the only thing that may run against rows the ranker has
/// already replaced. Caret movement is counted with the rest: publishing a
/// held answer before it costs nothing and keeps the rule one line long.
fn edits_picker_query(key: KeyStroke, action: Option<crate::keymap::ui::Action>) -> bool {
    use crate::keymap::ui::Action;
    matches!(
        action,
        Some(Action::Backspace | Action::Delete | Action::DeleteWordBackward | Action::DeleteToEnd)
    ) || (action.is_none()
        && matches!(key.code, KeyCode::Char(_))
        && !key
            .modifiers
            .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER))
}

fn edit_confirmation_text(
    input: &mut String,
    cursor: &mut usize,
    action: Option<crate::keymap::ui::Action>,
    key: KeyStroke,
) {
    use crate::keymap::ui::Action;
    let mut characters = input.chars().collect::<Vec<_>>();
    *cursor = (*cursor).min(characters.len());
    match (action, key.code) {
        (None, KeyCode::Char(character))
            if !key
                .modifiers
                .intersects(Modifiers::CONTROL | Modifiers::ALT) =>
        {
            characters.insert(*cursor, character);
            *cursor += 1;
        }
        (Some(Action::Backspace), _) if *cursor > 0 => {
            let start = crate::grapheme::str_previous(input, *cursor);
            characters.drain(start..*cursor);
            *cursor = start;
        }
        (Some(Action::Delete), _) if *cursor < characters.len() => {
            let end = crate::grapheme::str_next(input, *cursor);
            characters.drain(*cursor..end);
        }
        (Some(Action::MoveLeft), _) => *cursor = crate::grapheme::str_previous(input, *cursor),
        (Some(Action::MoveRight), _) => {
            *cursor = crate::grapheme::str_next(input, *cursor).min(characters.len());
        }
        (Some(Action::MoveStart), _) => *cursor = 0,
        (Some(Action::MoveEnd), _) => *cursor = characters.len(),
        _ => return,
    }
    *input = characters.into_iter().collect();
}

fn insert_confirmation_text(input: &mut String, cursor: &mut usize, text: &str) {
    *cursor = (*cursor).min(input.chars().count());
    input.insert_str(char_to_byte(input, *cursor), text);
    *cursor += text.chars().count();
}

#[cfg(test)]
mod extent_parity_tests {
    use super::*;
    use crate::{
        app::{FrameGeometry, Register},
        config::Config,
        text::Transaction,
    };

    #[test]
    fn selected_text_consumers_preserve_dev_characterwise_and_x_ranges() {
        // Expected spans are the dev contract, including its empty-row
        // separator handling and legacy inclusive search/filter interpretation.
        for (source, range, half_open, line, span, inclusive) in [
            (
                "alpha\nbeta\n",
                Range::new(1, 3),
                false,
                false,
                (1, 4),
                (1, 4),
            ),
            (
                "alpha\nbeta\n",
                Range::new(3, 1),
                false,
                false,
                (1, 4),
                (1, 4),
            ),
            (
                "alpha\nbeta\n",
                Range::new(1, 3),
                true,
                false,
                (1, 3),
                (1, 4),
            ),
            (
                "alpha\nbeta\n",
                Range::point(0),
                false,
                true,
                (0, 5),
                (0, 5),
            ),
            ("a\nbeta\n", Range::point(0), false, true, (0, 1), (0, 1)),
            ("\nbeta\n", Range::point(0), false, true, (0, 1), (0, 1)),
            ("a\n", Range::point(2), false, true, (1, 2), (1, 2)),
        ] {
            let mut config = Config::default();
            config.editor.line_numbers = false;
            config.editor.scratch_markdown = false;
            let mut app = App::new(config, None).unwrap();
            app.buffers[0].apply(&Transaction::insert(0, source));
            app.active_mut().replace_selection(Selection::single(range));
            if line {
                app.handle_key(crate::input::KeyStroke::char('x')).unwrap();
            }
            if half_open {
                app.active_mut()
                    .mark_selection_semantics(SelectionSemantics::HalfOpen);
            }
            let selection = app.active().selection.clone();
            let raw = selection.primary();
            let spans = app.plugin_selection_spans(app.active_pane);
            assert_eq!(
                (spans[0].from, spans[0].to),
                span,
                "plugin {source:?} {raw:?}"
            );
            assert_eq!(
                app.inclusive_operative_range(&raw),
                inclusive,
                "legacy consumer {source:?}"
            );
            let region = app
                .scoping_region()
                .map(|region| super::super::region_spans(app.active_buffer(), &region));
            assert_eq!(
                region,
                (span.1 - span.0 >= 2).then(|| vec![span]),
                "search scope {source:?}"
            );
            if !raw.is_empty() {
                app.set_search_from_selection();
                assert_eq!(
                    app.search.pattern,
                    app.active_buffer().slice(inclusive.0, inclusive.1)
                );
            }
            app.filter_selections(
                true,
                &regex::escape(&app.active_buffer().slice(inclusive.0, inclusive.1)),
            );
            assert!(!app.status_error, "filter {source:?}: {}", app.status);
            app.native_media = true;
            app.preview_document();
            assert_eq!(
                app.document_previews[&app.active_pane].text,
                if raw.is_empty() {
                    source.to_owned()
                } else {
                    app.active_buffer().slice(span.0, span.1)
                },
                "preview {source:?}"
            );
            let area = crate::layout::Rect {
                width: 40,
                height: 8,
                ..Default::default()
            };
            let view = app.prepare_view(FrameGeometry {
                screen: area,
                editor: area,
                status: Default::default(),
                message: Default::default(),
            });
            let pane = view.pane(app.active_pane).unwrap();
            for offset in 0..source.chars().count() {
                if app.active_buffer().char_at(offset) == Some('\n') {
                    continue;
                }
                let row = app.active_buffer().offset_to_row(offset);
                let col = offset - app.active_buffer().line_to_offset(row);
                assert_eq!(
                    app.pointer_over_active_selection(
                        &view,
                        pane.body.x + pane.gutter_width as u16 + col as u16,
                        pane.body.y + row as u16
                    ),
                    offset >= span.0 && offset < span.1,
                    "hit {source:?} {offset}"
                );
            }
            app.paste_register(
                &Register {
                    text: "R".into(),
                    linewise: false,
                    directory: None,
                    block: None,
                    literal_returns: false,
                },
                super::super::editing::Paste::Replace,
                line,
            );
            let expected = format!(
                "{}R{}",
                source.chars().take(span.0).collect::<String>(),
                source.chars().skip(span.1).collect::<String>()
            );
            assert_eq!(
                app.active_buffer().to_string(),
                expected,
                "register replace {source:?}"
            );
        }
    }
}
