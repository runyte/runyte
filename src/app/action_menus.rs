// SPDX-License-Identifier: MPL-2.0

//! Key handling for the action menus: list menus, context actions, the path popup and its
//! actions, and the program actions.

// Application-module dependencies:
use super::{
    App, ContextAction, ContextActionMenu, KeyCode, KeyStroke, ListAction, PathActionMenu,
    PathClipboardTarget, PathPopup, ProgramAction, ProgramActionMenu, ProgramChoice, PromptKind,
    Register, Result, TerminalAction, TerminalActionMenu, TerminalSession,
};
#[cfg(any(unix, windows))]
use super::{SessionAction, SessionActionMenu};

impl App {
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
        self.set_session_action_menu(SessionActionMenu {
            selection,
            actions,
            selected: 0,
            force_armed: false,
            request: None,
        });
    }

    /// Runs one action of the session menu.
    #[cfg(any(unix, windows))]
    pub(super) fn session_action_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match action {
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

    pub(super) fn open_terminal_actions(&mut self) {
        let id = match self.selected_list_action() {
            Some(ListAction::Destination(super::OpenDestination::Terminal(id))) => id,
            _ => {
                self.set_terminal_action_menu(TerminalActionMenu {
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
        self.set_terminal_action_menu(TerminalActionMenu {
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

    /// Runs one action of the terminal menu.
    pub(super) fn terminal_action_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        use crate::keymap::ui::{Action, Owner};
        match action {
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

    /// Runs one action of the buffer menu.
    pub(super) fn buffer_action_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        use crate::keymap::ui::Action;
        match action {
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
        self.set_context_action_menu(ContextActionMenu {
            actions,
            selected: 0,
        });
        self.reset_program_input();
        true
    }

    pub(super) fn handle_context_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::Owner;
        match self.control_lookup(Owner::ContextActions, key) {
            None => {
                if let Some(action) = self.context_action_choice(key) {
                    self.run_context_action(action)?;
                }
                Ok(())
            }
            action => self.context_action_step(action),
        }
    }

    /// The context action whose letter `key` is.
    fn context_action_choice(&self, key: KeyStroke) -> Option<ContextAction> {
        let pressed = key.canonical_for_binding();
        self.context_action_menu.as_ref().and_then(|menu| {
            menu.actions
                .iter()
                .find(|action| action.mnemonic == pressed)
                .copied()
        })
    }

    /// Runs one action of the context menu.
    pub(super) fn context_action_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        use crate::keymap::ui::Action;
        match action {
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
            _ => {}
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
        match self
            .active_buffer()
            .path
            .as_deref()
            .map(|path| path.display().to_string())
        {
            Some(path) => {
                self.set_path_popup(PathPopup { path });
            }
            None => self.action_failed("buffer has no path"),
        }
    }

    pub(super) fn handle_path_popup_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::Owner;
        self.path_popup_step(self.control_lookup(Owner::Path, key));
        Ok(())
    }

    /// Runs one action of the path popup.
    pub(super) fn path_popup_step(&mut self, action: Option<crate::keymap::ui::Action>) {
        use crate::keymap::ui::Action;
        match action {
            Some(Action::OpenActions) => {
                self.set_path_action_menu(PathActionMenu {
                    actions: vec![PathClipboardTarget::System, PathClipboardTarget::Register],
                    selected: 0,
                });
            }
            Some(Action::Cancel) => {
                self.path_popup = None;
            }
            _ => {}
        }
    }

    pub(super) fn handle_path_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::Owner;
        match self.control_lookup(Owner::PathActions, key) {
            None => {
                if let Some(action) = self.path_action_choice(key) {
                    self.run_path_action(action);
                }
            }
            action => self.path_action_step(action),
        }
        Ok(())
    }

    /// The copy target whose option key `key` is. The menu has read it with
    /// any modifiers since 0.5.
    fn path_action_choice(&self, key: KeyStroke) -> Option<PathClipboardTarget> {
        let KeyCode::Char(character) = key.code else {
            return None;
        };
        self.path_action_menu.as_ref().and_then(|menu| {
            menu.actions
                .iter()
                .find(|action| action.mnemonic() == character)
                .copied()
        })
    }

    /// Runs one action of the path menu.
    pub(super) fn path_action_step(&mut self, action: Option<crate::keymap::ui::Action>) {
        use crate::keymap::ui::Action;
        match action {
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
            _ => {}
        }
    }

    /// Whether the menu of `owner` reads `key` as one of its choices now: a
    /// context action's letter or a path menu's option key that no entry of
    /// the menu's table binds. The router never lets such a key start or
    /// continue a sequence; validation already keeps the letters these
    /// menus can have out of their sequences (`Owner::structural`).
    pub(super) fn menu_choice_key(&self, owner: crate::keymap::ui::Owner, key: KeyStroke) -> bool {
        use crate::keymap::ui::Owner;
        let choice = match owner {
            Owner::ContextActions => self.context_action_choice(key).is_some(),
            Owner::PathActions => self.path_action_choice(key).is_some(),
            _ => false,
        };
        choice && self.control_lookup(owner, key).is_none()
    }

    /// Whether the menu of `owner` has armed its selected action, so that
    /// its accept now approves it: the one answer the approval gates
    /// (`armed_menu_owner`) and the router (`step_approves`) both read.
    pub(super) fn menu_armed(&self, owner: crate::keymap::ui::Owner) -> bool {
        use crate::keymap::ui::Owner;
        match owner {
            Owner::TerminalActions => self
                .terminal_action_menu
                .as_ref()
                .is_some_and(|menu| menu.close_armed),
            Owner::SessionActions => self
                .session_action_menu
                .as_ref()
                .is_some_and(|menu| menu.force_armed),
            _ => false,
        }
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

    pub(super) fn open_program_actions(&mut self) {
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
        self.set_program_action_menu(ProgramActionMenu {
            choice,
            actions,
            selected: 0,
        });
    }

    pub(super) fn handle_program_action_key(&mut self, key: KeyStroke) -> Result<()> {
        use crate::keymap::ui::Owner;
        self.program_action_step(self.control_lookup(Owner::ProgramActions, key));
        Ok(())
    }

    /// Runs one action of the program menu.
    pub(super) fn program_action_step(&mut self, action: Option<crate::keymap::ui::Action>) {
        use crate::keymap::ui::Action;
        match action {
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
}
