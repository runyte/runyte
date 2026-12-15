// SPDX-License-Identifier: MPL-2.0

//! Key handling for the interaction-line prompts, the file picker and the finder.

// Application-module dependencies:
#[cfg(any(unix, windows))]
use super::parse_session_number;
use super::{
    App, Axis, ColonCommand, CommandAvailability, CommandId, CommandMatch, CommandOutcome,
    CommandOutcomeHint, CommandState, EditorCommand, FilePicker, FinderTarget, KeyCode, KeyStroke,
    Mode, Modifiers, Path, PickerTarget, PromptKind, Result, SearchMode, SearchQuery, SettingType,
    SettingValue, prompt_backspace, prompt_delete, prompt_delete_range, prompt_insert, prompt_left,
    prompt_right, prompt_word_backward, prompt_word_forward, quote_path_hint, resolve_command,
    unclosed_or_complete_quoted_path,
};

impl App {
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

    pub(super) fn handle_command(&mut self, key: KeyStroke) -> Result<()> {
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

    pub(super) fn handle_picker(&mut self, key: KeyStroke) -> Result<()> {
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
