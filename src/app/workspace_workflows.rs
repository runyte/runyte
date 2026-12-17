// SPDX-License-Identifier: MPL-2.0

//! Persistent-session discovery, selection, preview, and lifecycle requests.

// Application-module dependencies:
use super::{App, PathBuf, WorkspaceSwitchRequest, WorkspaceSwitchTarget};
#[cfg(any(unix, windows))]
use super::{
    ListAction, ListPicker, PickerItem, WorkspaceEvent, WorkspaceServiceHandle,
    compact_session_elapsed, session_picker_preview, terminal_output_status,
};
#[cfg(any(unix, windows))]
use crate::workspace::WorkspaceSelection;

#[cfg(any(unix, windows))]
const SESSION_STATUS_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

impl App {
    #[cfg(any(unix, windows))]
    fn finish_session_inventory(
        &mut self,
        generation: u64,
        path: PathBuf,
        selection: WorkspaceSelection,
        result: Result<crate::workspace::DestinationInventory, String>,
    ) {
        if !self
            .session_navigation
            .inventory
            .as_ref()
            .is_some_and(|inventory| {
                inventory.generation == generation
                    && inventory.path == path
                    && selection == inventory.selection
            })
        {
            return;
        }
        match result {
            Ok(inventory) => {
                let items = inventory
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| {
                        PickerItem::new(entry.label.clone(), entry.detail.clone(), index)
                    })
                    .collect();
                self.list = Some(
                    ListPicker::fuzzy(
                        if inventory.truncated {
                            "Session destinations · first 1024"
                        } else {
                            "Session destinations"
                        },
                        items,
                    )
                    .as_manager("attach and visit", "Escape", "back"),
                );
                let state = self.session_navigation.inventory.as_mut().unwrap();
                state.incarnation = Some(inventory.incarnation);
                state.entries = inventory.entries;
                if state.entries.is_empty() {
                    self.list = Some(
                        ListPicker::new(
                            "Session destinations",
                            vec![PickerItem::new(
                                "No open destinations",
                                "Return to sessions",
                                0,
                            )],
                        )
                        .as_report(),
                    );
                }
            }
            Err(error) => {
                self.list = Some(
                    ListPicker::new(
                        "Session destinations · unavailable",
                        vec![PickerItem::new(error, "Return to sessions", 0)],
                    )
                    .as_report(),
                );
            }
        }
    }

    /// The native worker and its event receiver remain owned by HostServices.
    #[cfg(windows)]
    pub fn detach_workspace_service(&mut self) {
        self.ports.workspace_service = None;
        self.session_navigation.observation_pending = false;
        self.session_navigation.health_unknown = true;
    }

    #[cfg(any(unix, windows))]
    pub fn apply_workspace_event(&mut self, event: WorkspaceEvent) {
        let action = self.workspace_event_action(&event);
        self.apply_late_answer(action, |app| app.apply_workspace_answer(event));
    }

    /// Numbers a request to change a session.
    #[cfg(any(unix, windows))]
    fn next_session_request(&mut self) -> u64 {
        self.workspace_generation = self.workspace_generation.wrapping_add(1).max(1);
        self.workspace_generation
    }

    /// Remembers who asked for a change that the session service has taken on.
    /// Only the latest can still be on the message line, so a newer request
    /// takes its place. An open action menu is the one that asked.
    #[cfg(any(unix, windows))]
    fn session_request_accepted(&mut self, generation: u64) {
        self.session_request = self.active_action_id.map(|action| (generation, action));
        if let Some(menu) = self.session_action_menu.as_mut() {
            menu.request = Some(generation);
        }
    }

    /// The action that is waiting for this answer of the session service.
    #[cfg(unix)]
    fn workspace_event_action(&self, event: &WorkspaceEvent) -> Option<u64> {
        let removal = match event {
            WorkspaceEvent::Inspected { .. } => true,
            WorkspaceEvent::Stopped {
                generation,
                selector,
                selection: None,
                ..
            } => self
                .worktree_teardown
                .as_ref()
                .is_some_and(|teardown| teardown.awaits_stop(*generation, selector)),
            WorkspaceEvent::Forgotten {
                generation, path, ..
            } => self
                .worktree_teardown
                .as_ref()
                .is_some_and(|teardown| teardown.awaits_forget(*generation, path)),
            _ => false,
        };
        if removal {
            self.worktree_removal_action
        } else {
            self.session_change_action(event)
        }
    }

    /// The action that is waiting for this answer of the session service.
    #[cfg(windows)]
    fn workspace_event_action(&self, event: &WorkspaceEvent) -> Option<u64> {
        let removal = matches!(
            event,
            WorkspaceEvent::WorktreePrepared { .. }
                | WorkspaceEvent::WorktreeInspected { .. }
                | WorkspaceEvent::WorktreeFinalized { .. }
        );
        if removal {
            self.worktree_removal_action
        } else {
            self.session_change_action(event)
        }
    }

    #[cfg(any(unix, windows))]
    fn session_change_action(&self, event: &WorkspaceEvent) -> Option<u64> {
        let generation = match event {
            WorkspaceEvent::Stopped { generation, .. }
            | WorkspaceEvent::Renamed { generation, .. }
            | WorkspaceEvent::Numbered { generation, .. }
            | WorkspaceEvent::Forgotten { generation, .. } => *generation,
            #[cfg(windows)]
            WorkspaceEvent::Cleaned { generation, .. } => *generation,
            WorkspaceEvent::Observed { .. } => {
                return self
                    .session_navigation
                    .pending_cycle
                    .and(self.session_navigation.cycle_action);
            }
            _ => return None,
        };
        self.session_request
            .filter(|(request, _)| *request == generation)
            .map(|(_, action)| action)
    }

    #[cfg(windows)]
    fn apply_workspace_answer(&mut self, event: WorkspaceEvent) {
        match event {
            WorkspaceEvent::Refreshed { generation, result }
                if generation == self.workspace_generation =>
            {
                match result {
                    Ok(rows) => self.accept_native_workspace_rows(rows),
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Polled { result } => {
                if self
                    .list
                    .as_ref()
                    .is_some_and(|picker| picker.title.starts_with("Sessions"))
                    && let Ok(rows) = result
                {
                    self.accept_native_workspace_rows(rows);
                }
            }
            WorkspaceEvent::Observed { result } => {
                self.session_navigation.observation_pending = false;
                if std::mem::take(&mut self.session_navigation.observation_invalidated) {
                    self.observe_session_strip();
                    return;
                }
                match result {
                    Ok(rows) => {
                        self.session_navigation.health_unknown = false;
                        self.accept_native_workspace_rows(rows);
                        if let Some(next) = self.session_navigation.pending_cycle.take() {
                            if self
                                .workspace_rows
                                .iter()
                                .any(|row| row.running && row.publication_key.is_some())
                            {
                                self.cycle_persistent_session(next);
                            } else {
                                self.action_failed("no running sessions are available");
                            }
                        }
                    }
                    Err(error) => {
                        self.session_navigation.health_unknown = true;
                        if self.session_navigation.pending_cycle.take().is_some() {
                            self.action_failed(format!(
                                "cannot discover running sessions: {error}"
                            ));
                        }
                    }
                }
            }
            WorkspaceEvent::Inventory {
                generation,
                path,
                selection,
                result,
            } => self.finish_session_inventory(generation, path, selection, result),
            WorkspaceEvent::Previewed {
                generation,
                selection,
                result,
                ..
            } => {
                if generation == self.workspace_preview_generation
                    && self.workspace_preview_target.as_ref() == Some(&selection)
                    && self
                        .workspace_row_index(&selection)
                        .ok()
                        .flatten()
                        .is_some()
                {
                    self.workspace_preview_target = None;
                    self.workspace_previews.insert(selection, result);
                    if self
                        .list
                        .as_ref()
                        .is_some_and(|picker| picker.title.starts_with("Sessions"))
                    {
                        self.rebuild_workspace_picker();
                    }
                }
            }
            WorkspaceEvent::Stopped {
                generation,
                selector,
                selection,
                result,
            } => {
                if !self.takes_session_answer(generation, &selector, selection.as_ref(), &result) {
                    return;
                }
                match result {
                    Ok(()) => {
                        self.request_workspace_refresh();
                        self.status(format!("stopped session for {}", selector.display()));
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Renamed {
                generation,
                path,
                selection,
                name,
                result,
            } => {
                if !self.takes_session_answer(generation, &path, selection.as_ref(), &result) {
                    return;
                }
                match result {
                    Ok(()) => {
                        self.request_workspace_refresh();
                        self.status(format!("renamed session for {} to {name}", path.display()));
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Numbered {
                generation,
                path,
                selection,
                number,
                result,
            } => {
                if !self.takes_session_answer(generation, &path, selection.as_ref(), &result) {
                    return;
                }
                match result {
                    Ok(displaced) => {
                        let subject = match number {
                            Some(number) => {
                                format!("session for {} is now {number}", path.display())
                            }
                            None => format!("session for {} has no number", path.display()),
                        };
                        self.request_workspace_refresh();
                        match displaced {
                            Some(displaced) => self.status(format!(
                                "{subject}; {} took the number it gave up",
                                displaced.display()
                            )),
                            None => self.status(subject),
                        }
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Forgotten {
                generation,
                path,
                result,
            } => {
                if !self.takes_forget_answer(generation, &path, &result) {
                    return;
                }
                match result {
                    Ok(true) => {
                        self.request_workspace_refresh();
                        self.status(format!("forgot session record for {}", path.display()));
                    }
                    Ok(false) => self.status(format!(
                        "session for {} was not in the recent list",
                        path.display()
                    )),
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Cleaned { generation, result } => {
                let awaited = self
                    .workspace_pending_clean
                    .take_if(|pending| *pending == generation)
                    .is_some();
                if !self.receive_session_answer(generation, None, awaited, &result) {
                    return;
                }
                match result {
                    Ok(count) => {
                        self.request_workspace_refresh();
                        self.status(format!("cleaned {count} stopped session records"));
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::DirectoryWorktrees { generation, result } => {
                if generation == self.session_navigation.generation
                    && self.session_directory_chooser_open()
                    && let Ok(roots) = result
                {
                    self.session_navigation.worktrees = roots;
                    self.refresh_session_directory_chooser();
                }
            }
            WorkspaceEvent::WorktreePrepared {
                generation,
                path,
                result,
            } => self.finish_native_worktree_prepared(generation, path, *result),
            WorkspaceEvent::WorktreeInspected {
                generation,
                path,
                result,
            } => self.finish_native_worktree_review(generation, path, *result),
            WorkspaceEvent::WorktreeFinalized {
                generation,
                path,
                result,
            } => self.finish_native_worktree_finalized(generation, path, result),
            WorkspaceEvent::ControlWarnings {
                generation,
                details,
                omitted,
            } if generation == self.workspace_generation
                || self.workspace_pending_selector == Some(generation)
                || self
                    .workspace_pending_forget
                    .as_ref()
                    .is_some_and(|(pending, _)| *pending == generation)
                || self
                    .workspace_pending_selection
                    .as_ref()
                    .is_some_and(|(pending, _)| *pending == generation) =>
            {
                let summary = if omitted == 0 {
                    details.join("; ")
                } else {
                    format!("{}; {omitted} more warnings", details.join("; "))
                };
                self.push_notification(crate::notification::NotificationDraft::new(
                    crate::notification::NotificationSeverity::Warning,
                    "Session",
                    "Cleanup warning",
                    summary,
                ));
            }
            _ => {}
        }
    }

    #[cfg(windows)]
    fn accept_native_workspace_rows(&mut self, rows: Vec<crate::workspace::WorkspaceRow>) {
        let old = self.selected_workspace_selection();
        let manager_open = self
            .list
            .as_ref()
            .is_some_and(|picker| picker.title.starts_with("Sessions"));
        self.replace_workspace_rows(rows);
        self.sync_workspace_number_from_rows();
        if manager_open {
            self.rebuild_workspace_picker();
            if let Some(selection) = old {
                self.session_manager_selection_lost = !self.restore_workspace_selection(&selection);
            }
            if !self.session_manager_selection_lost {
                self.request_selected_workspace_preview();
            }
        }
    }

    #[cfg(windows)]
    pub(super) fn request_workspace_refresh(&mut self) {
        self.workspace_generation = self.workspace_generation.wrapping_add(1).max(1);
        let generation = self.workspace_generation;
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return;
        };
        match service.try_refresh(generation, false) {
            Ok(()) => {
                self.next_workspace_status_poll =
                    std::time::Instant::now() + SESSION_STATUS_POLL_INTERVAL;
                self.status("refreshing sessions…");
            }
            Err(error) => self.error_from("Host", "Host operation failed", error),
        }
    }

    #[cfg(windows)]
    pub(crate) fn refresh_workspace_activity(&mut self) -> bool {
        self.observe_session_strip();
        if !self
            .list
            .as_ref()
            .is_some_and(|picker| picker.title.starts_with("Sessions"))
            || std::time::Instant::now() < self.next_workspace_status_poll
        {
            return false;
        }
        self.next_workspace_status_poll = std::time::Instant::now() + SESSION_STATUS_POLL_INTERVAL;
        if let Some(service) = self.ports.workspace_service.as_ref() {
            let _ = service.try_poll();
        }
        self.rebuild_workspace_picker();
        true
    }

    #[cfg(windows)]
    pub(super) fn stop_selected_session(&mut self, selection: WorkspaceSelection, force: bool) {
        let Ok(Some(index)) = self.workspace_row_index(&selection) else {
            self.action_failed("selected session changed; choose it again");
            return;
        };
        if !self.workspace_rows[index].running {
            self.status("this session is already stopped");
            return;
        }
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| service.try_stop_selected(generation, selection.clone(), force));
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = Some((generation, selection));
                self.status(if force {
                    "force-stopping session…"
                } else {
                    "stopping session…"
                });
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn number_selected_session(
        &mut self,
        selection: WorkspaceSelection,
        number: Option<u8>,
    ) {
        let Ok(Some(index)) = self.workspace_row_index(&selection) else {
            self.action_failed("selected session changed; choose it again");
            return;
        };
        if !self.workspace_rows[index].running || selection.publication_key().is_none() {
            self.status("this session is already stopped");
            return;
        }
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| service.try_number_selected(generation, selection.clone(), number));
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = Some((generation, selection));
                self.status("numbering session…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn forget_selected_session(&mut self, selection: WorkspaceSelection) {
        let Ok(Some(index)) = self.workspace_row_index(&selection) else {
            self.action_failed("selected session changed; choose it again");
            return;
        };
        if self.workspace_rows[index].running || selection.publication_key().is_some() {
            self.status("stop this session before forgetting it");
            return;
        }
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| service.try_forget_selected(generation, selection.clone()));
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_forget = Some((generation, selection));
                self.status("forgetting session record…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn rename_selected_session(&mut self, selection: WorkspaceSelection, name: String) {
        if self
            .workspace_row_index(&selection)
            .ok()
            .flatten()
            .is_none()
        {
            self.action_failed("selected session changed; choose it again");
            return;
        }
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| service.try_rename_selected(generation, selection.clone(), &name));
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = Some((generation, selection));
                self.status("renaming session…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn stop_session_selector(&mut self, selector: PathBuf) {
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| {
                service.try_stop_selector(
                    generation,
                    &selector,
                    Some(&self.working_directory),
                    false,
                )
            });
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = None;
                self.workspace_pending_selector = Some(generation);
                self.status("stopping session…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    /// `:session-stop` without a workspace stops the host this editor runs
    /// in. Its own publication is the target: resolving the project path
    /// again could reach another host serving the same project.
    #[cfg(windows)]
    pub(super) fn stop_current_session(&mut self) {
        let Some(current) = self.current_native_publication.clone() else {
            self.action_failed(if self.persistent_session {
                "this session is not published yet; name the workspace by ID, name, or path"
            } else {
                "session-stop without a workspace needs mux mode; name the workspace by ID, name, or path"
            });
            return;
        };
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| service.try_stop_publication(generation, current.clone(), false));
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selector = None;
                self.workspace_pending_selection = Some((generation, current));
                self.status("stopping session…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn rename_session_selector(&mut self, selector: PathBuf, name: String) {
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| {
                service.try_rename_selector(
                    generation,
                    &selector,
                    Some(&self.working_directory),
                    &name,
                )
            });
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = None;
                self.workspace_pending_selector = Some(generation);
                self.status("renaming session…");
            }
            Err(error) => self.action_failed(error),
        }
    }

    #[cfg(windows)]
    pub(super) fn clean_session_history(&mut self) {
        let generation = self.next_session_request();
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session service is unavailable")
            .and_then(|service| service.try_clean(generation));
        match result {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_clean = Some(generation);
                self.status("cleaning verified stopped session history…");
            }
            Err(error) => self.action_failed(error),
        }
    }
    #[cfg(any(unix, windows))]
    pub fn attach_workspace_service(&mut self, service: WorkspaceServiceHandle) {
        self.ports.workspace_service = Some(service);
    }

    #[cfg(any(unix, windows))]
    pub(super) fn workspace_row_index(
        &self,
        selection: &WorkspaceSelection,
    ) -> Result<Option<usize>, &'static str> {
        let mut matches = self
            .workspace_rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| (row.selection() == *selection).then_some(index));
        let first = matches.next();
        if matches.next().is_some() {
            Err("session list contains duplicate selection identity")
        } else {
            Ok(first)
        }
    }

    #[cfg(any(unix, windows))]
    pub(super) fn selected_workspace_selection(&self) -> Option<WorkspaceSelection> {
        #[cfg(windows)]
        if self.session_manager_selection_lost {
            return None;
        }
        let super::ListAction::Workspace(index) = self.selected_list_action()? else {
            return None;
        };
        self.workspace_rows.get(index).map(|row| row.selection())
    }

    #[cfg(any(unix, windows))]
    fn replace_workspace_rows(&mut self, rows: Vec<crate::workspace::WorkspaceRow>) {
        let visible = rows
            .iter()
            .map(crate::workspace::WorkspaceRow::selection)
            .collect::<std::collections::HashSet<_>>();
        self.workspace_previews
            .retain(|selection, _| visible.contains(selection));
        if self
            .workspace_preview_target
            .as_ref()
            .is_some_and(|selection| !visible.contains(selection))
        {
            self.workspace_preview_target = None;
            self.workspace_preview_generation =
                self.workspace_preview_generation.wrapping_add(1).max(1);
        }
        self.workspace_rows = rows;
    }

    #[cfg(any(unix, windows))]
    pub(super) fn restore_workspace_selection(&mut self, selection: &WorkspaceSelection) -> bool {
        let Ok(Some(row_index)) = self.workspace_row_index(selection) else {
            return false;
        };
        let Some(picker) = self.list.as_mut() else {
            return false;
        };
        let Some(visible_index) = picker
            .visible_indices()
            .iter()
            .position(|index| *index == row_index)
        else {
            return false;
        };
        picker.selected = visible_index;
        true
    }

    /// Whether this answer about a session is still waited for.
    #[cfg(any(unix, windows))]
    fn takes_session_answer<T>(
        &mut self,
        generation: u64,
        path: &std::path::Path,
        selection: Option<&WorkspaceSelection>,
        result: &Result<T, String>,
    ) -> bool {
        let awaited = match selection {
            Some(selection) => self
                .workspace_pending_selection
                .take_if(|(pending, target)| *pending == generation && target == selection)
                .is_some(),
            None => {
                self.workspace_pending_selector
                    .take_if(|pending| *pending == generation)
                    .is_some()
                    || generation == self.workspace_generation
            }
        };
        self.receive_session_answer(generation, Some(path), awaited, result)
    }

    /// Whether this answer about a session record is still waited for.
    #[cfg(any(unix, windows))]
    fn takes_forget_answer(
        &mut self,
        generation: u64,
        path: &std::path::Path,
        result: &Result<bool, String>,
    ) -> bool {
        let awaited = self
            .workspace_pending_forget
            .take_if(|(pending, target)| *pending == generation && target.project_root() == path)
            .is_some();
        self.receive_session_answer(generation, Some(path), awaited, result)
    }

    /// Closes the action menu that asked, and no other. A newer request may
    /// have taken the place of this one. Its failure is still worth knowing,
    /// so it goes to the notifications, with the session it is about. After a
    /// success an open list is read again soon.
    #[cfg(any(unix, windows))]
    fn receive_session_answer<T>(
        &mut self,
        generation: u64,
        session: Option<&std::path::Path>,
        awaited: bool,
        result: &Result<T, String>,
    ) -> bool {
        self.session_action_menu
            .take_if(|menu| menu.request == Some(generation));
        match result {
            _ if awaited => {}
            Ok(_) => self.next_workspace_status_poll = std::time::Instant::now(),
            Err(error) => {
                let message = match session {
                    Some(session) => format!("session for {}: {error}", session.display()),
                    None => error.clone(),
                };
                self.push_notification(crate::notification::NotificationDraft::new(
                    crate::notification::NotificationSeverity::Error,
                    "Host",
                    "Host operation failed",
                    message,
                ));
            }
        }
        awaited
    }

    #[cfg(unix)]
    fn apply_workspace_answer(&mut self, event: WorkspaceEvent) {
        match event {
            WorkspaceEvent::DirectoryWorktrees { generation, result } => {
                if generation == self.session_navigation.generation
                    && self.session_directory_chooser_open()
                    && let Ok(roots) = result
                {
                    self.session_navigation.worktrees = roots;
                    self.refresh_session_directory_chooser();
                }
            }
            WorkspaceEvent::Inventory {
                generation,
                path,
                selection,
                result,
            } => self.finish_session_inventory(generation, path, selection, result),
            WorkspaceEvent::Observed { result } => {
                self.session_navigation.observation_pending = false;
                if std::mem::take(&mut self.session_navigation.observation_invalidated) {
                    // This scan began before the current attachment. Keep the
                    // retained rows until a scan of the new context finishes.
                    self.observe_session_strip();
                    return;
                }
                match result {
                    Ok(mut rows) => {
                        self.session_navigation.health_unknown = false;
                        let none_running = !rows.iter().any(|row| row.running);
                        for row in &mut rows {
                            row.git = self
                                .workspace_rows
                                .iter()
                                .find(|old| old.project_root == row.project_root)
                                .and_then(|old| old.git.clone());
                        }
                        let manager_open = self
                            .list
                            .as_ref()
                            .is_some_and(|picker| picker.title.starts_with("Sessions"));
                        if !manager_open && self.session_navigation.inventory.is_none() {
                            self.replace_workspace_rows(rows);
                            self.sync_workspace_number_from_rows();
                        }
                        if self.session_directory_chooser_open() {
                            self.refresh_session_directory_chooser();
                        }
                        if let Some(next) = self.session_navigation.pending_cycle.take() {
                            if self.workspace_rows.iter().any(|row| {
                                row.running && (cfg!(unix) || row.publication_key.is_some())
                            }) {
                                self.cycle_persistent_session(next);
                            } else if none_running {
                                // An open list keeps its own rows, so they
                                // cannot tell that nothing is running.
                                self.action_failed("no running sessions are available");
                            }
                        }
                    }
                    Err(error) => {
                        self.session_navigation.health_unknown = true;
                        for row in &mut self.workspace_rows {
                            if row.running {
                                row.interactive_attached = None;
                            }
                        }
                        if self.session_navigation.pending_cycle.take().is_some() {
                            self.action_failed(format!(
                                "cannot discover running sessions: {error}"
                            ));
                        }
                    }
                }
            }
            WorkspaceEvent::Inspected {
                generation,
                path,
                result,
            } => self.finish_worktree_session_check(generation, path, *result),
            WorkspaceEvent::Refreshed { generation, result } => {
                if generation != self.workspace_generation {
                    return;
                }
                match result {
                    Ok(rows) => {
                        let selected = self.selected_workspace_selection();
                        let manager_open = self
                            .list
                            .as_ref()
                            .is_some_and(|picker| picker.title.starts_with("Sessions"));
                        self.replace_workspace_rows(rows);
                        // Self-correcting: a swap performed from another
                        // workspace can change this one's number without this
                        // host hearing about it, and every listing carries the
                        // catalog's current answer for every row.
                        self.sync_workspace_number_from_rows();
                        if manager_open {
                            self.rebuild_workspace_picker();
                            if selected
                                .as_ref()
                                .is_none_or(|selection| self.restore_workspace_selection(selection))
                            {
                                self.request_selected_workspace_preview();
                            }
                        }
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Polled { result } => {
                let manager_open = self
                    .list
                    .as_ref()
                    .is_some_and(|picker| picker.title.starts_with("Sessions"));
                if !manager_open {
                    return;
                }
                // Routine observation stays silent on failure. The last
                // complete rows remain visible and the next bounded poll may
                // recover without turning a transient host into an error.
                if let Ok(rows) = result {
                    let selected = self.selected_workspace_selection();
                    self.replace_workspace_rows(rows);
                    self.sync_workspace_number_from_rows();
                    self.rebuild_workspace_picker();
                    if selected
                        .as_ref()
                        .is_none_or(|selection| self.restore_workspace_selection(selection))
                    {
                        self.request_selected_workspace_preview();
                    }
                }
            }
            WorkspaceEvent::Previewed {
                generation,
                path: _,
                selection,
                result,
            } => {
                if generation != self.workspace_preview_generation
                    || self.workspace_preview_target.as_ref() != Some(&selection)
                    || self
                        .workspace_row_index(&selection)
                        .ok()
                        .flatten()
                        .is_none()
                {
                    return;
                }
                self.workspace_preview_target = None;
                self.workspace_previews.insert(selection, result);
                if self
                    .list
                    .as_ref()
                    .is_some_and(|picker| picker.title.starts_with("Sessions"))
                {
                    self.rebuild_workspace_picker();
                }
            }
            WorkspaceEvent::Stopped {
                generation,
                selector,
                selection,
                result,
            } => {
                // A stop that belongs to a compound worktree removal is one
                // step of it, not an answer: reporting "stopped session" and
                // stopping there would leave the worktree standing. Match its
                // own request before the manager's latest-generation gate: a
                // refresh requested while the host is stopping must not make
                // this reply disappear.
                if self.worktree_teardown.as_ref().is_some_and(|teardown| {
                    selection.is_none() && teardown.awaits_stop(generation, &selector)
                }) {
                    match result {
                        Ok(()) => {
                            self.advance_worktree_teardown(super::WorktreeTeardownStage::Removing);
                            self.continue_worktree_teardown_after_stop();
                        }
                        Err(error) => {
                            self.worktree_teardown = None;
                            self.error_from(
                                "Host",
                                "Host operation failed",
                                format!(
                                    "cannot remove this worktree because its session could not be stopped: {error}"
                                ),
                            );
                        }
                    }
                    return;
                }
                if !self.takes_session_answer(generation, &selector, selection.as_ref(), &result) {
                    return;
                }
                match result {
                    Ok(()) => {
                        self.request_workspace_refresh();
                        self.status(format!("stopped session for {}", selector.display()));
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Forgotten {
                generation,
                path,
                result,
            } => {
                // The record is the last level of a compound removal. Whether
                // one was there to remove says nothing about whether the
                // worktree went, which has already happened by now, so the
                // cascade reports what it did either way. As with its stop,
                // this request remains authoritative if an unrelated manager
                // refresh has since advanced the shared generation.
                if self
                    .worktree_teardown
                    .as_ref()
                    .is_some_and(|teardown| teardown.awaits_forget(generation, &path))
                {
                    // Queue the projection refresh before producing the
                    // compound action's final answer. Refresh submission has
                    // its own progress message; doing it afterwards would
                    // overwrite both a successful teardown summary and a
                    // failure to forget the now-removed workspace's record.
                    self.request_workspace_refresh();
                    if let Err(error) = result {
                        // The directory is already gone; a stranded record is
                        // worth saying out loud, because it is what keeps a
                        // number claimed. A branch above it is left intact:
                        // failure at this level stops the cascade here.
                        self.fail_worktree_teardown_after_removal(error);
                    } else {
                        self.finish_worktree_teardown();
                    }
                    return;
                }
                if !self.takes_forget_answer(generation, &path, &result) {
                    return;
                }
                match result {
                    Ok(true) => {
                        self.request_workspace_refresh();
                        self.status(format!("forgot session record for {}", path.display()));
                    }
                    // The row is listed by something other than history, so
                    // nothing was removed and a refresh would still show it.
                    Ok(false) => self.status(format!(
                        "session for {} was not in the recent list",
                        path.display()
                    )),
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Renamed {
                generation,
                path,
                selection,
                name,
                result,
            } => {
                if !self.takes_session_answer(generation, &path, selection.as_ref(), &result) {
                    return;
                }
                match result {
                    Ok(()) => {
                        self.request_workspace_refresh();
                        self.status(format!("renamed session for {} to {name}", path.display()));
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
            WorkspaceEvent::Numbered {
                generation,
                path,
                selection,
                number,
                result,
            } => {
                if !self.takes_session_answer(generation, &path, selection.as_ref(), &result) {
                    return;
                }
                match result {
                    Ok(displaced) => {
                        // Numbering this workspace can change the one the
                        // status line shows, and the recents file is the only
                        // authority on it, so re-read rather than guessing
                        // from the request we sent.
                        self.refresh_workspace_number();
                        let subject = match number {
                            Some(number) => {
                                format!("session for {} is now {number}", path.display())
                            }
                            None => format!("session for {} has no number", path.display()),
                        };
                        self.request_workspace_refresh();
                        match displaced {
                            Some(displaced) => self.status(format!(
                                "{subject}; {} took the number it gave up",
                                displaced.display()
                            )),
                            None => self.status(subject),
                        }
                    }
                    Err(error) => self.error_from("Host", "Host operation failed", error),
                }
            }
        }
    }

    pub(super) fn request_workspace_switch_for_platform(
        &mut self,
        path: PathBuf,
        platform_supports_persistent_sessions: bool,
    ) -> bool {
        if self.reject_unavailable_persistent_session(platform_supports_persistent_sessions, false)
        {
            return false;
        }
        if !self.persistent_session {
            self.action_failed("attaching sessions needs mux mode");
            return false;
        }
        self.invalidate_unsubmitted_merge_review();
        self.workspace_switch = Some(WorkspaceSwitchRequest {
            arrive_in_working_directory: false,
            target: WorkspaceSwitchTarget::UserSelector(path),
            working_directory: self.working_directory.clone(),
            running_only: false,
            visit: None,
        });
        true
    }

    pub(super) fn request_selected_workspace_switch(
        &mut self,
        selection: WorkspaceSelection,
    ) -> bool {
        if self.reject_unavailable_persistent_session(cfg!(any(unix, windows)), false) {
            return false;
        }
        if !self.persistent_session {
            self.action_failed("attaching sessions needs mux mode");
            return false;
        }
        self.invalidate_unsubmitted_merge_review();
        self.workspace_switch = Some(WorkspaceSwitchRequest {
            arrive_in_working_directory: false,
            target: WorkspaceSwitchTarget::Selected(selection),
            working_directory: self.working_directory.clone(),
            running_only: false,
            visit: None,
        });
        true
    }

    /// Visits one selected native row. A live publication retains its key;
    /// a stopped row retains its exact project-only history selection so the
    /// host can prove it again before starting a replacement.
    #[cfg(windows)]
    pub(super) fn visit_selected_native_session(&mut self, selection: WorkspaceSelection) {
        if self.session_manager_selection_lost {
            self.action_failed("selected session changed; choose it again");
            return;
        }
        self.queue_native_selection(selection);
    }

    /// Queues one exact native row that the current catalog rows still show
    /// in the same state, for the manager and the directory chooser's
    /// recent-root shortcuts alike. The host proves it again before attaching.
    #[cfg(windows)]
    pub(super) fn queue_native_selection(&mut self, selection: WorkspaceSelection) -> bool {
        if !self.persistent_session {
            self.action_failed("visiting sessions needs a persistent editor");
            return false;
        }
        let Ok(Some(index)) = self.workspace_row_index(&selection) else {
            self.action_failed("selected session changed; choose it again");
            return false;
        };
        let row = &self.workspace_rows[index];
        if row.running && selection.publication_key().is_none() {
            self.action_failed("selected session changed; choose it again");
            return false;
        }
        if !row.running && selection.publication_key().is_some() {
            self.action_failed("selected session changed; choose it again");
            return false;
        }
        if row.incompatible_protocol.is_some() {
            self.action_failed("this session uses an unsupported protocol");
            return false;
        }
        let running_only = row.running;
        self.invalidate_unsubmitted_merge_review();
        self.workspace_switch = Some(WorkspaceSwitchRequest {
            arrive_in_working_directory: false,
            target: WorkspaceSwitchTarget::Selected(selection),
            working_directory: self.working_directory.clone(),
            running_only,
            visit: None,
        });
        self.list = None;
        self.session_action_menu = None;
        true
    }

    #[cfg(unix)]
    pub(super) fn request_workspace_refresh(&mut self) {
        self.workspace_generation = self.workspace_generation.wrapping_add(1).max(1);
        let generation = self.workspace_generation;
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return;
        };
        match service.try_refresh(generation) {
            Ok(()) => {
                self.next_workspace_status_poll =
                    std::time::Instant::now() + SESSION_STATUS_POLL_INTERVAL;
                self.status("refreshing sessions…");
            }
            Err(error) => self.error_from("Host", "Host operation failed", error),
        }
    }

    #[cfg(any(unix, windows))]
    pub(super) fn rebuild_workspace_picker(&mut self) {
        self.rebuild_workspace_picker_at(session_activity_now());
    }

    #[cfg(any(unix, windows))]
    fn rebuild_workspace_picker_at(&mut self, now: u64) {
        use unicode_width::UnicodeWidthStr as _;

        let (filter, selected, show_preview) = self
            .list
            .as_ref()
            .filter(|picker| picker.title.starts_with("Sessions"))
            .map_or_else(
                || (String::new(), 0, true),
                |picker| {
                    let selected = if cfg!(unix) && picker.title == "Sessions · loading…" {
                        self.workspace_rows
                            .iter()
                            .position(|row| row.project_root == self.project_root)
                            .unwrap_or(0)
                    } else {
                        picker.selected
                    };
                    (picker.filter.clone(), selected, picker.show_preview)
                },
            );
        self.list_actions = (0..self.workspace_rows.len())
            .map(ListAction::Workspace)
            .collect();
        // The manager reads as six columns — number, name, branch, directory,
        // last activity, and protected-work/terminal-output status —
        // padded to the widest value in the list so they line up down it, the
        // way the contextual action menu already lines its own columns up. A
        // row that is not in a Git repository still pays for its branch column
        // and says `-` there. Its directory is always useful session identity,
        // whether or not Git considers that directory a linked worktree.
        let columns = self
            .workspace_rows
            .iter()
            .map(|row| {
                let last_active = if cfg!(unix) && row.project_root == self.project_root {
                    Some(now)
                } else {
                    row.last_active_unix_seconds
                };
                (
                    row.display_name(),
                    Self::session_branch_cell(row),
                    self.session_directory_cell(row),
                    compact_session_elapsed(last_active, now),
                    terminal_output_status(row, now),
                )
            })
            .collect::<Vec<_>>();
        let name_width = columns
            .iter()
            .map(|(name, _, _, _, _)| name.width())
            .max()
            .unwrap_or(0)
            .max("Name".width());
        let branch_width = columns
            .iter()
            .map(|(_, branch, _, _, _)| branch.width())
            .max()
            .unwrap_or(0)
            .max("Branch".width());
        let directory_width = columns
            .iter()
            .map(|(_, _, directory, _, _)| directory.width())
            .max()
            .unwrap_or(0)
            .max("Path".width());
        let activity_width = columns
            .iter()
            .map(|(_, _, _, active, _)| active.width())
            .max()
            .unwrap_or(0)
            .max("Last active".width());
        let status_width = columns
            .iter()
            .map(|(_, _, _, _, status)| status.width())
            .max()
            .unwrap_or(0)
            .max(6);
        let items = self
            .workspace_rows
            .iter()
            .zip(columns.iter())
            .enumerate()
            .map(
                |(index, (row, (name, branch, directory, active, status)))| {
                    let marker = if self.is_current_workspace_row(row) {
                        "* "
                    } else {
                        "  "
                    };
                    // Two display cells whether or not the row has a number, so
                    // the names stay in one column and a numbered row is found by
                    // where the digit is rather than by reading every line.
                    let number = row
                        .number
                        .map_or_else(|| "  ".to_owned(), |number| format!("{number} "));
                    let label = format!(
                        "{number}{marker}{name}{}",
                        " ".repeat(name_width.saturating_sub(name.width()))
                    );
                    let detail = format!(
                        "{branch}{}  {directory}{}",
                        " ".repeat(branch_width.saturating_sub(branch.width())),
                        " ".repeat(directory_width.saturating_sub(directory.width()))
                    );
                    // The padding is presentation, so it is kept out of the
                    // haystack: filtering answers to what the row says, not to how
                    // wide the widest other row happened to be.
                    // Keep the absolute identity searchable even when the visible
                    // directory is shortened through the configured home path.
                    let search = format!(
                        "{name} {} {branch} {directory}",
                        crate::git::display_path(&row.project_root)
                    );
                    PickerItem::searchable(label, detail, search, index)
                        .with_trailing_detail(format!(
                            "{active:<activity_width$}  {status:<status_width$}"
                        ))
                        .with_preview(session_picker_preview(
                            row,
                            self.workspace_previews.get(&row.selection()),
                            self.workspace_preview_target.as_ref() == Some(&row.selection()),
                            active,
                            self.persistent_session,
                        ))
                        // A stopped session is still worth listing and still starts
                        // on Enter, so it stays in place rather than being hidden or
                        // sorted away; dimming is what separates it from the hosts
                        // that are actually up.
                        .dimmed(!row.running)
                },
            )
            .collect();
        // The title names only the keys needed to use the manager at all;
        // the digits and chords are in the legend, which names them only
        // while they act.
        let mut picker = ListPicker::new("Sessions", items)
            .with_column_header(
                format!("No. {:<name_width$}", "Name"),
                format!("{:<branch_width$}  {:<directory_width$}", "Branch", "Path"),
                format!(
                    "{:<activity_width$}  {:<status_width$}",
                    "Last active", "Status"
                ),
            )
            .with_preview("Session")
            .with_key_legend();
        picker.primary_action = (cfg!(unix) || self.persistent_session).then(|| "open".to_owned());
        picker.secondary_action = Some(("Tab".to_owned(), "actions".to_owned()));
        picker.filter = filter;
        picker.selected = selected.min(self.workspace_rows.len().saturating_sub(1));
        picker.show_preview = show_preview;
        let picker = picker.rebuilding(
            self.list
                .as_ref()
                .filter(|picker| picker.title.starts_with("Sessions")),
        );
        self.list = Some(picker);
        self.drop_stale_list_pending();
    }

    /// Advances visible elapsed values without rebuilding the manager on
    /// every host tick. Returns whether the snapshot changed.
    #[cfg(unix)]
    pub(crate) fn refresh_workspace_activity(&mut self) -> bool {
        let changed = self.refresh_workspace_activity_at(session_activity_now());
        self.poll_workspace_statuses_at(std::time::Instant::now());
        self.observe_session_strip();
        changed
    }

    #[cfg(unix)]
    fn poll_workspace_statuses_at(&mut self, now: std::time::Instant) {
        if now < self.next_workspace_status_poll
            || !self
                .list
                .as_ref()
                .is_some_and(|picker| picker.title.starts_with("Sessions"))
        {
            return;
        }
        self.next_workspace_status_poll = now + SESSION_STATUS_POLL_INTERVAL;
        if let Some(service) = self.ports.workspace_service.as_ref() {
            let _ = service.try_poll();
        }
    }

    #[cfg(unix)]
    pub(super) fn refresh_workspace_activity_at(&mut self, now: u64) -> bool {
        let Some(picker) = self
            .list
            .as_ref()
            .filter(|picker| picker.title.starts_with("Sessions"))
        else {
            return false;
        };
        let activity_width = self
            .workspace_rows
            .iter()
            .map(|row| {
                let last_active = if row.project_root == self.project_root {
                    Some(now)
                } else {
                    row.last_active_unix_seconds
                };
                unicode_width::UnicodeWidthStr::width(
                    compact_session_elapsed(last_active, now).as_str(),
                )
            })
            .max()
            .unwrap_or(0)
            .max(unicode_width::UnicodeWidthStr::width("Last active"));
        let status_width = self
            .workspace_rows
            .iter()
            .map(|row| unicode_width::UnicodeWidthStr::width(terminal_output_status(row, now)))
            .max()
            .unwrap_or(0)
            .max(6);
        let changed = picker.items.len() != self.workspace_rows.len()
            || picker
                .items
                .iter()
                .zip(&self.workspace_rows)
                .any(|(item, row)| {
                    let last_active = if row.project_root == self.project_root {
                        Some(now)
                    } else {
                        row.last_active_unix_seconds
                    };
                    item.trailing_detail
                        != format!(
                            "{:<activity_width$}  {:<status_width$}",
                            compact_session_elapsed(last_active, now),
                            terminal_output_status(row, now),
                            activity_width = activity_width,
                        )
                });
        if changed {
            self.rebuild_workspace_picker_at(now);
        }
        changed
    }

    /// The branch column: the checked-out branch, or `-` for a detached
    /// checkout and for a workspace that is not a Git working tree at all.
    #[cfg(any(unix, windows))]
    fn session_branch_cell(row: &crate::workspace::WorkspaceRow) -> String {
        row.git
            .as_ref()
            .and_then(|facts| facts.branch.clone())
            .unwrap_or_else(|| "-".to_owned())
    }

    /// The directory column: this workspace's own path, whether it is a linked
    /// Git worktree, a repository's main checkout, or not a repository at all.
    ///
    /// It remains the widest identity column even though the short activity
    /// column now follows it, so a path under the home directory is written
    /// with `~`. The preview keeps the full path either way.
    #[cfg(any(unix, windows))]
    fn session_directory_cell(&self, row: &crate::workspace::WorkspaceRow) -> String {
        let path = &row.project_root;
        let relative = self
            .home_directory
            .as_deref()
            .and_then(|home| path.strip_prefix(home).ok());
        match relative {
            Some(relative) if relative.as_os_str().is_empty() => "~".to_owned(),
            Some(relative) => format!("~/{}", crate::git::display_path(relative)),
            None => crate::git::display_path(path),
        }
    }

    /// Starts one coalesced control request for the selected running session.
    /// Stopped and incompatible rows have complete static previews, while a
    /// successful live preview remains cached until the manager is reopened.
    #[cfg(any(unix, windows))]
    pub(super) fn request_selected_workspace_preview(&mut self) {
        let Some(ListAction::Workspace(index)) = self.selected_list_action() else {
            return;
        };
        let Some(row) = self.workspace_rows.get(index) else {
            return;
        };
        let selection = row.selection();
        if self.workspace_row_index(&selection).ok() != Some(Some(index)) {
            return;
        }
        if !row.running
            || row.incompatible_protocol.is_some()
            || self.workspace_previews.contains_key(&selection)
            || self.workspace_preview_target.as_ref() == Some(&selection)
        {
            return;
        }
        self.workspace_preview_generation =
            self.workspace_preview_generation.wrapping_add(1).max(1);
        let generation = self.workspace_preview_generation;
        self.workspace_preview_target = Some(selection.clone());
        let result = self
            .ports
            .workspace_service
            .as_ref()
            .ok_or("session preview service is unavailable")
            .and_then(|service| service.try_preview(generation, selection.clone()));
        if let Err(error) = result {
            self.workspace_preview_target = None;
            self.workspace_previews
                .insert(selection, Err(error.to_owned()));
        }
        self.rebuild_workspace_picker();
    }

    /// Moves a confirmed teardown on, so the events that follow are read
    /// against the stage they belong to.
    #[cfg(unix)]
    pub(super) fn advance_worktree_teardown(&mut self, stage: super::WorktreeTeardownStage) {
        if let Some(teardown) = self.worktree_teardown.as_mut() {
            teardown.stage = stage;
        }
    }

    #[cfg(unix)]
    pub(super) fn stop_session(&mut self, selector: PathBuf) {
        if !self.persistent_session {
            self.action_failed("stopping sessions needs mux mode");
            return;
        }
        if let Some(generation) = self.request_session_stop(selector, false) {
            self.session_request_accepted(generation);
            self.workspace_pending_selection = None;
            self.workspace_pending_selector = Some(generation);
        }
    }

    #[cfg(unix)]
    pub(super) fn stop_selected_session(&mut self, selection: WorkspaceSelection, force: bool) {
        if !self.persistent_session {
            self.action_failed("stopping sessions needs mux mode");
            return;
        }
        let Ok(Some(index)) = self.workspace_row_index(&selection) else {
            self.action_failed("selected session changed; choose it again");
            return;
        };
        if !self.workspace_rows[index].running {
            self.status("this session is already stopped");
            return;
        }
        let generation = self.next_session_request();
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return;
        };
        match service.try_stop_selected(
            generation,
            selection.clone(),
            self.working_directory.clone(),
            force,
        ) {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = Some((generation, selection));
                self.status(if force {
                    "force-stopping session and its protected live state…"
                } else {
                    "stopping session…"
                });
            }
            Err(error) => self.error_from("Host", "Host operation failed", error),
        }
    }

    /// Stops a session without the `session` namespace's mode gate.
    ///
    /// That gate belongs to the commands somebody types, not to the host. A
    /// standalone editor still finds a persistent session running on a worktree
    /// it is removing — the session service is attached in either mode — and
    /// refusing to stop it there would abandon a removal already confirmed,
    /// halfway, for a reason that has nothing to do with the action.
    #[cfg(unix)]
    pub(super) fn request_session_stop(&mut self, selector: PathBuf, force: bool) -> Option<u64> {
        let generation = self.next_session_request();
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return None;
        };
        match service.try_stop(generation, selector, self.working_directory.clone(), force) {
            Ok(()) => {
                self.status(if force {
                    "force-stopping session and its protected live state…"
                } else {
                    "stopping session…"
                });
                Some(generation)
            }
            Err(error) => {
                self.error_from("Host", "Host operation failed", error);
                None
            }
        }
    }

    /// Forgets the session that the picker's action menu is about.
    #[cfg(unix)]
    pub(super) fn forget_selected_session(&mut self, selection: WorkspaceSelection) {
        let path = selection.project_root().to_path_buf();
        if let Some(generation) = self.forget_workspace(path) {
            self.session_request_accepted(generation);
            self.workspace_pending_forget = Some((generation, selection));
        }
    }

    /// Drops a stopped session from the visited history behind the picker.
    #[cfg(unix)]
    pub(super) fn forget_workspace(&mut self, path: PathBuf) -> Option<u64> {
        let generation = self.next_session_request();
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return None;
        };
        match service.try_forget(generation, path) {
            Ok(()) => {
                self.status("forgetting session record…");
                Some(generation)
            }
            Err(error) => {
                self.error_from("Host", "Host operation failed", error);
                None
            }
        }
    }

    #[cfg(unix)]
    pub(super) fn rename_session(&mut self, path: PathBuf, name: String) {
        let generation = self.next_session_request();
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return;
        };
        match service.try_rename(generation, path, self.working_directory.clone(), name) {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = None;
                self.workspace_pending_selector = Some(generation);
                self.status("renaming session…");
            }
            Err(error) => self.error_from("Host", "Host operation failed", error),
        }
    }

    #[cfg(unix)]
    pub(super) fn rename_selected_session(&mut self, selection: WorkspaceSelection, name: String) {
        if self
            .workspace_row_index(&selection)
            .ok()
            .flatten()
            .is_none()
        {
            self.action_failed("selected session changed; choose it again");
            return;
        }
        let generation = self.next_session_request();
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return;
        };
        match service.try_rename_selected(
            generation,
            selection.clone(),
            self.working_directory.clone(),
            name,
        ) {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = Some((generation, selection));
                self.status("renaming session…");
            }
            Err(error) => self.error_from("Host", "Host operation failed", error),
        }
    }

    #[cfg(unix)]
    pub(super) fn number_selected_session(
        &mut self,
        selection: WorkspaceSelection,
        number: Option<u8>,
    ) {
        let Ok(Some(index)) = self.workspace_row_index(&selection) else {
            self.action_failed("selected session changed; choose it again");
            return;
        };
        if !self.workspace_rows[index].running {
            self.status("this session is already stopped");
            return;
        }
        let generation = self.next_session_request();
        let Some(service) = self.ports.workspace_service.as_ref() else {
            self.action_failed("session service is unavailable");
            return;
        };
        match service.try_number_selected(
            generation,
            selection.clone(),
            self.working_directory.clone(),
            number,
        ) {
            Ok(()) => {
                self.session_request_accepted(generation);
                self.workspace_pending_selection = Some((generation, selection));
                self.status("numbering session…");
            }
            Err(error) => self.error_from("Host", "Host operation failed", error),
        }
    }

    /// Records the number this workspace answers to, as the catalog reports it.
    ///
    /// Startup and every numbering change route through here so the status
    /// line has one source rather than inferring a number from whichever
    /// request it last sent.
    pub fn note_workspace_number(&mut self, number: Option<u8>) {
        self.workspace_number = number;
    }

    #[cfg(any(unix, windows))]
    fn is_current_workspace_row(&self, row: &crate::workspace::WorkspaceRow) -> bool {
        #[cfg(unix)]
        {
            row.project_root == self.project_root
        }
        #[cfg(windows)]
        {
            self.current_native_publication
                .as_ref()
                .is_some_and(|current| row.selection() == *current)
        }
    }

    #[cfg(any(unix, windows))]
    fn is_current_workspace_selection(&self, selection: &WorkspaceSelection) -> bool {
        #[cfg(unix)]
        {
            selection.project_root() == self.project_root
        }
        #[cfg(windows)]
        {
            self.current_native_publication.as_ref() == Some(selection)
        }
    }

    #[cfg(any(unix, windows))]
    fn sync_workspace_number_from_rows(&mut self) {
        #[cfg(unix)]
        if let Some(number) = self
            .workspace_rows
            .iter()
            .find(|row| row.project_root == self.project_root)
            .map(|row| row.number)
        {
            self.note_workspace_number(number);
        }
        #[cfg(windows)]
        {
            let number = self
                .workspace_rows
                .iter()
                .find(|row| self.is_current_workspace_row(row))
                .and_then(|row| row.number);
            self.note_workspace_number(number);
        }
    }

    /// Re-reads this workspace's number from the per-user catalog.
    #[cfg(unix)]
    fn refresh_workspace_number(&mut self) {
        let number = crate::workspace::recorded_workspace_number(&self.project_root);
        self.note_workspace_number(number);
    }

    /// Enables persistent-session lifecycle and workspace switching.
    pub fn enable_persistent_session(&mut self) {
        self.persistent_session = true;
    }
}

#[cfg(any(unix, windows))]
fn session_activity_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// UI observation is independent from manager request generations and does not
/// retain documents, terminals, or remote contents.
#[derive(Default)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(super) struct SessionNavigationState {
    observation_pending: bool,
    observation_invalidated: bool,
    next_observation: Option<std::time::Instant>,
    health_unknown: bool,
    directory: Option<SessionDirectoryChooser>,
    pub(super) pending_cycle: Option<bool>,
    /// The action that asked for the pending cycle.
    cycle_action: Option<u64>,
    pub(super) generation: u64,
    worktrees: Vec<PathBuf>,
    inventory: Option<SessionInventory>,
}

struct SessionInventory {
    #[cfg(any(unix, windows))]
    path: PathBuf,
    #[cfg(any(unix, windows))]
    selection: WorkspaceSelection,
    #[cfg(any(unix, windows))]
    generation: u64,
    saved_picker: super::ListPicker,
    #[cfg(any(unix, windows))]
    incarnation: Option<String>,
    #[cfg(any(unix, windows))]
    entries: Vec<crate::protocol::OpenDestinationEntry>,
}

struct SessionDirectoryChooser {
    root: PathBuf,
    query: String,
    paths: Vec<PathBuf>,
    /// Parallel to `paths`: the exact native catalog row each Windows
    /// recent-root shortcut opens. Every other row is a directory.
    #[cfg(windows)]
    selections: Vec<Option<WorkspaceSelection>>,
    /// The native catalog rows the chooser opened with, by display name.
    /// Frozen so that a later catalog observation cannot move the selection
    /// from one shortcut onto another row; opening one checks it again.
    #[cfg(windows)]
    recent: Vec<(String, WorkspaceSelection)>,
    previous_mode: super::Mode,
}

/// One chooser row's destination: a directory, and on Windows the exact
/// catalog row when the destination is a recent-root shortcut.
#[derive(Clone, Debug, PartialEq)]
struct SessionDirectoryTarget {
    path: PathBuf,
    #[cfg(windows)]
    selection: Option<WorkspaceSelection>,
}

impl SessionDirectoryChooser {
    fn target(&self, index: usize) -> Option<SessionDirectoryTarget> {
        Some(SessionDirectoryTarget {
            path: self.paths.get(index)?.clone(),
            #[cfg(windows)]
            selection: self.selections.get(index).cloned().flatten(),
        })
    }
}

impl App {
    pub(super) fn session_directory_chooser_open(&self) -> bool {
        self.session_navigation.directory.is_some()
    }

    pub(super) fn open_session_directory_chooser(&mut self) {
        if self.reject_unavailable_persistent_session(cfg!(any(unix, windows)), true) {
            return;
        }
        if !self.persistent_session {
            self.action_failed("opening a persistent session needs mux mode");
            return;
        }
        self.set_session_directory(SessionDirectoryChooser {
            root: self.working_directory.clone(),
            query: String::new(),
            paths: Vec::new(),
            #[cfg(windows)]
            selections: Vec::new(),
            #[cfg(windows)]
            recent: self
                .workspace_rows
                .iter()
                .map(|row| (row.display_name(), row.selection()))
                .collect(),
            previous_mode: self.mode,
        });
        self.session_action_menu = None;
        self.reset_program_input();
        self.session_navigation.generation = self.session_navigation.generation.wrapping_add(1);
        self.session_navigation.worktrees.clear();
        // Discovery failures, including a missing Git, leave the shortcuts out
        // rather than reporting an error over a chooser that still works.
        #[cfg(unix)]
        if let Some(service) = self.ports.workspace_service.as_ref() {
            let _ = service.try_directory_worktrees(
                self.session_navigation.generation,
                self.project_root.clone(),
            );
        }
        #[cfg(windows)]
        if let Some(service) = self.ports.workspace_service.as_ref() {
            let _ = service
                .try_directory_worktrees(self.session_navigation.generation, &self.project_root);
        }
        self.refresh_session_directory_chooser();
    }

    pub(super) fn insert_session_directory_text(&mut self, text: &str) {
        if let Some(chooser) = self.session_navigation.directory.as_mut() {
            chooser.query.push_str(text);
            self.rebuild_session_directory_chooser();
        }
    }

    fn selected_session_directory_target(&self) -> Option<SessionDirectoryTarget> {
        let index = self.list.as_ref()?.selected_item()?.index;
        self.session_navigation.directory.as_ref()?.target(index)
    }

    fn refresh_session_directory_chooser(&mut self) {
        let selected = self.selected_session_directory_target();
        self.rebuild_session_directory_chooser();
        if let Some(target) = selected {
            let index = self
                .session_navigation
                .directory
                .as_ref()
                .and_then(|chooser| {
                    (0..chooser.paths.len())
                        .position(|index| chooser.target(index).as_ref() == Some(&target))
                });
            if let (Some(index), Some(picker)) = (index, self.list.as_mut())
                && let Some(selected) = picker
                    .visible_indices()
                    .iter()
                    .position(|visible| picker.items[*visible].index == index)
            {
                picker.selected = selected;
            }
        }
    }

    fn rebuild_session_directory_chooser(&mut self) {
        use super::{ListPicker, PickerItem};
        let Some(chooser) = self.session_navigation.directory.as_ref() else {
            return;
        };
        let mut root = chooser.root.clone();
        let query = chooser.query.clone();
        let mut filter = query.clone();
        let contains_separator = query.contains('/') || (cfg!(windows) && query.contains('\\'));
        if contains_separator || query.starts_with('~') {
            let expanded = if query == "~"
                || query.starts_with("~/")
                || (cfg!(windows) && query.starts_with("~\\"))
            {
                self.home_directory
                    .as_ref()
                    .map(|home| home.join(home_relative_directory(&query, cfg!(windows))))
                    .unwrap_or_else(|| PathBuf::from(&query))
            } else {
                PathBuf::from(&query)
            };
            let absolute = if expanded.is_absolute() {
                expanded
            } else {
                root.join(expanded)
            };
            if query.ends_with('/') || (cfg!(windows) && query.ends_with('\\')) || query == "~" {
                root = absolute;
                filter.clear();
            } else if let Some(parent) = absolute.parent() {
                root = parent.to_path_buf();
                filter = absolute
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            }
        }
        let mut paths = vec![root.clone()];
        let mut labels = vec!["Open this directory".to_owned()];
        if let Some(parent) = root.parent() {
            paths.push(parent.to_path_buf());
            labels.push(".. · parent directory".to_owned());
        }
        let children_start = paths.len();
        if let Some(entries) = self.path_listings.borrow_mut().read(&root) {
            for entry in entries.iter().filter(|entry| entry.is_directory) {
                paths.push(root.join(&entry.name));
                labels.push(format!("{}{}", entry.name, std::path::MAIN_SEPARATOR));
            }
        }
        let children = children_start..paths.len();
        #[cfg(windows)]
        let mut selections = vec![None; paths.len()];
        #[cfg(unix)]
        if query.is_empty() {
            for row in &self.workspace_rows {
                if !paths.contains(&row.project_root) {
                    paths.push(row.project_root.clone());
                    labels.push(format!("{} · recent root", row.display_name()));
                }
            }
        }
        // A native recent root names one catalog row, not its directory: two
        // live publications may share a project, and its name is display
        // only. The shortcut opens that exact row, and a directory this list
        // already offers keeps its ordinary path row instead.
        #[cfg(windows)]
        if query.is_empty() {
            for (name, selection) in &chooser.recent {
                let path = selection.project_root();
                if !paths[..children.end].iter().any(|listed| listed == path)
                    && !selections
                        .iter()
                        .flatten()
                        .any(|listed| listed == selection)
                {
                    paths.push(path.to_path_buf());
                    selections.push(Some(selection.clone()));
                    labels.push(format!("{name} · recent root"));
                }
            }
        }
        #[cfg(any(unix, windows))]
        if query.is_empty() {
            for path in &self.session_navigation.worktrees {
                if !paths.contains(path) {
                    paths.push(path.clone());
                    #[cfg(windows)]
                    selections.push(None);
                    labels.push("Git worktree".to_owned());
                }
            }
        }
        let items = paths
            .iter()
            .zip(labels)
            .enumerate()
            .map(|(index, (path, label))| PickerItem::new(label, path.display().to_string(), index))
            .collect();
        let mut picker = ListPicker::fuzzy(format!("Open directory · {}", root.display()), items)
            .as_manager("open persistent session", "Tab", "browse directory");
        picker.filter = filter;
        // Rank the whole directory before limiting child results. Root, parent,
        // recent-root and worktree shortcuts keep their own places.
        let visible = picker
            .visible_indices()
            .into_iter()
            .filter(|index| children.contains(index))
            .take(256)
            .collect::<std::collections::HashSet<_>>();
        picker
            .items
            .retain(|item| !children.contains(&item.index) || visible.contains(&item.index));
        self.list = Some(picker);
        self.list_actions.clear();
        let chooser = self.session_navigation.directory.as_mut().unwrap();
        chooser.paths = paths;
        #[cfg(windows)]
        {
            chooser.selections = selections;
        }
    }

    pub(super) fn handle_session_directory_key(
        &mut self,
        key: super::KeyStroke,
    ) -> super::Result<()> {
        let action = self.control_lookup(crate::keymap::ui::Owner::SessionDirectory, key);
        if action.is_none() {
            // The text rule: a key that types a character types it.
            if let Some(character) = crate::keymap::ui::typed_character(key) {
                self.session_navigation
                    .directory
                    .as_mut()
                    .unwrap()
                    .query
                    .push(character);
                self.rebuild_session_directory_chooser();
            }
            return Ok(());
        }
        self.session_directory_step(action)
    }

    /// Runs one action of this session picker.
    pub(super) fn session_directory_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> super::Result<()> {
        use crate::keymap::ui::Action;
        match action {
            Some(Action::Cancel) => {
                let chooser = self.session_navigation.directory.take().unwrap();
                self.set_editing_role(chooser.previous_mode);
                self.list = None;
            }
            Some(Action::Previous) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.up();
                }
            }
            Some(Action::Next) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.down();
                }
            }
            Some(Action::PageUp) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.page_up(10);
                }
            }
            Some(Action::PageDown) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.page_down(10);
                }
            }
            Some(Action::First) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.first();
                }
            }
            Some(Action::Last) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.last();
                }
            }
            Some(Action::EnterDirectory | Action::Accept) => {
                if let Some(target) = self.selected_session_directory_target() {
                    let path = target.path;
                    if !path.is_dir() {
                        self.action_failed("that directory is no longer available");
                        return Ok(());
                    }
                    if action == Some(Action::EnterDirectory) {
                        let chooser = self.session_navigation.directory.as_mut().unwrap();
                        chooser.root = path;
                        chooser.query.clear();
                        self.rebuild_session_directory_chooser();
                        return Ok(());
                    }
                    // Never resolve a recent root again through its directory
                    // or cached name: either would reach whichever publication
                    // holds that directory now.
                    #[cfg(windows)]
                    if let Some(selection) = target.selection {
                        if self.queue_native_selection(selection) {
                            self.session_navigation.directory = None;
                        }
                        return Ok(());
                    }
                    if self.request_workspace_switch_for_platform(path, cfg!(any(unix, windows))) {
                        self.session_navigation.directory = None;
                        self.list = None;
                    }
                }
            }
            Some(Action::Backspace) => {
                self.session_navigation
                    .directory
                    .as_mut()
                    .unwrap()
                    .query
                    .pop();
                self.rebuild_session_directory_chooser();
            }
            _ => {}
        }
        Ok(())
    }

    /// Shared numbered-session action for the leader and the session manager.
    pub(super) fn attach_numbered_session(&mut self, digit: char) {
        if !self.persistent_session {
            self.action_failed("attaching sessions needs mux mode");
            return;
        }
        #[cfg(any(unix, windows))]
        {
            let Some(number) = digit.to_digit(10).map(|number| number as u8) else {
                return;
            };
            let Some(selection) = self
                .workspace_rows
                .iter()
                .find(|row| {
                    row.running
                        && row.number == Some(number)
                        && (cfg!(unix) || row.publication_key.is_some())
                })
                .map(crate::workspace::WorkspaceRow::selection)
            else {
                self.action_failed(format!("no session is numbered {number}"));
                return;
            };
            self.list = None;
            self.session_action_menu = None;
            #[cfg(windows)]
            if self.is_current_workspace_selection(&selection) {
                return;
            }
            if self.request_selected_workspace_switch(selection) {
                self.workspace_switch.as_mut().unwrap().running_only = true;
                if cfg!(unix) {
                    self.should_quit = true;
                }
            }
        }
        #[cfg(not(any(unix, windows)))]
        let _ = digit;
    }

    pub(super) fn previous_persistent_session(&mut self) {
        if self.reject_unavailable_persistent_session(cfg!(any(unix, windows)), false) {
            return;
        }
        if !self.persistent_session {
            self.action_failed("attaching sessions needs mux mode");
            return;
        }
        self.invalidate_unsubmitted_merge_review();
        self.workspace_switch = Some(WorkspaceSwitchRequest {
            arrive_in_working_directory: false,
            target: WorkspaceSwitchTarget::Previous,
            working_directory: self.working_directory.clone(),
            running_only: true,
            visit: None,
        });
    }

    pub(super) fn cycle_persistent_session(&mut self, next: bool) {
        #[cfg(any(unix, windows))]
        {
            if !self.persistent_session {
                self.action_failed("session navigation needs mux mode");
                return;
            }
            let selections = self
                .workspace_rows
                .iter()
                .filter(|row| row.running && (cfg!(unix) || row.publication_key.is_some()))
                .map(crate::workspace::WorkspaceRow::selection)
                .collect::<Vec<_>>();
            if selections.is_empty() {
                if self.ports.workspace_service.is_none() {
                    self.action_failed("session service is unavailable");
                    return;
                }
                self.session_navigation.pending_cycle = Some(next);
                self.session_navigation.cycle_action = self.active_action_id;
                self.session_navigation.next_observation = None;
                self.observe_session_strip();
                return;
            }
            if selections.len() == 1 && self.is_current_workspace_selection(&selections[0]) {
                return;
            }
            let current = selections
                .iter()
                .position(|selection| self.is_current_workspace_selection(selection));
            let index = match (current, next) {
                (Some(index), true) => (index + 1) % selections.len(),
                (Some(index), false) => (index + selections.len() - 1) % selections.len(),
                (None, true) => 0,
                (None, false) => selections.len() - 1,
            };
            if self.request_selected_workspace_switch(selections[index].clone()) {
                self.workspace_switch.as_mut().unwrap().running_only = true;
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = next;
            self.action_failed("persistent sessions are unavailable on this platform");
        }
    }

    #[cfg(unix)]
    pub(super) fn refresh_sessions_on_attachment(&mut self) {
        self.invalidate_unsubmitted_merge_review();
        self.session_navigation.next_observation = None;
        self.session_navigation.observation_invalidated =
            self.session_navigation.observation_pending;
        self.next_workspace_status_poll = std::time::Instant::now();
        self.refresh_workspace_activity();
    }

    /// The host's bound publication is the only current identity on Windows.
    /// A project root alone may name several live publications.
    #[cfg(windows)]
    pub fn note_native_publication(
        &mut self,
        metadata: &crate::workspace::windows_endpoint::EndpointMetadata,
    ) -> anyhow::Result<()> {
        self.current_native_publication = Some(WorkspaceSelection::selected(
            metadata.project_root()?,
            crate::workspace::PublicationKey::from_authenticated_metadata(metadata),
        ));
        Ok(())
    }

    #[cfg(windows)]
    pub fn refresh_sessions_on_attachment(&mut self) {
        self.invalidate_unsubmitted_merge_review();
        self.session_navigation.next_observation = None;
        self.session_navigation.observation_invalidated =
            self.session_navigation.observation_pending;
        self.observe_session_strip();
    }

    #[cfg(windows)]
    fn observe_session_strip(&mut self) {
        let now = std::time::Instant::now();
        if !self.persistent_session
            || self.current_native_publication.is_none()
            || self.session_navigation.observation_pending
            || self
                .session_navigation
                .next_observation
                .is_some_and(|next| now < next)
        {
            return;
        }
        self.session_navigation.next_observation = Some(now + std::time::Duration::from_secs(15));
        if let Some(service) = self.ports.workspace_service.as_ref() {
            self.session_navigation.observation_pending = service.try_observe().is_ok();
        }
    }

    #[cfg(unix)]
    fn observe_session_strip(&mut self) {
        let now = std::time::Instant::now();
        if !self.persistent_session
            || self
                .list
                .as_ref()
                .is_some_and(|picker| picker.title.starts_with("Sessions"))
            || self.session_navigation.observation_pending
            || self
                .session_navigation
                .next_observation
                .is_some_and(|next| now < next)
        {
            return;
        }
        self.session_navigation.next_observation = Some(now + std::time::Duration::from_secs(15));
        if let Some(service) = self.ports.workspace_service.as_ref() {
            self.session_navigation.observation_pending = service
                .try_observe(self.session_strip_snapshot().is_some())
                .is_ok();
        }
    }

    pub(super) fn prepare_session_strip(
        &self,
        mut geometry: super::FrameGeometry,
    ) -> (
        super::FrameGeometry,
        Option<crate::session_strip::PreparedSessionStrip>,
    ) {
        let strip = self
            .session_strip_snapshot()
            .filter(|_| geometry.editor.height > 0)
            .map(|snapshot| {
                let targets = {
                    let mut targets = self
                        .workspace_rows
                        .iter()
                        .filter(|row| row.running && (cfg!(unix) || row.publication_key.is_some()))
                        .map(crate::workspace::WorkspaceRow::selection)
                        .collect::<Vec<_>>();
                    #[cfg(unix)]
                    if !targets
                        .iter()
                        .any(|selection| selection.project_root() == self.project_root)
                    {
                        targets.push(WorkspaceSelection::project_only(self.project_root.clone()));
                    }
                    #[cfg(windows)]
                    if let Some(current) = self.current_native_publication.as_ref()
                        && !targets.contains(current)
                    {
                        targets.push(current.clone());
                    }
                    targets
                };
                crate::session_strip::PreparedSessionStrip { snapshot, targets }
            });
        if strip.is_some() {
            geometry.editor.y = geometry.editor.y.saturating_add(1);
            geometry.editor.height -= 1;
        }
        (geometry, strip)
    }

    pub fn session_strip_snapshot(&self) -> Option<crate::snapshot::SessionStripSnapshot> {
        #[cfg(unix)]
        {
            use crate::{
                config::SessionStripVisibility,
                snapshot::{SessionStripEntry, SessionStripSnapshot},
            };
            if !self.persistent_session
                || self.config.workspace.session_strip == SessionStripVisibility::Hidden
                || self
                    .maximized
                    .is_some_and(|view| view.view == super::MaximizedView::Zen)
            {
                return None;
            }
            let mut entries = self
                .workspace_rows
                .iter()
                .filter(|row| row.running)
                .map(|row| SessionStripEntry {
                    name: row.display_name(),
                    number: row.number,
                    current: row.project_root == self.project_root,
                    unread: row.unread_terminals.is_some_and(|count| count > 0),
                    bell: row.terminal_bell.unwrap_or(false),
                    health_unknown: self.session_navigation.health_unknown
                        || row.incompatible_protocol.is_some()
                        || row.interactive_attached.is_none(),
                })
                .collect::<Vec<_>>();
            if !entries.iter().any(|entry| entry.current) {
                entries.push(SessionStripEntry {
                    name: self.project_root.file_name().map_or_else(
                        || self.project_root.display().to_string(),
                        |name| name.to_string_lossy().into_owned(),
                    ),
                    number: self.workspace_number,
                    current: true,
                    unread: false,
                    bell: false,
                    health_unknown: false,
                });
            }
            if self.config.workspace.session_strip == SessionStripVisibility::Auto
                && entries.len() < 2
            {
                return None;
            }
            Some(SessionStripSnapshot { entries })
        }
        #[cfg(windows)]
        {
            use crate::{
                config::SessionStripVisibility,
                snapshot::{SessionStripEntry, SessionStripSnapshot},
            };
            let current = self.current_native_publication.as_ref()?;
            if !self.persistent_session
                || self.config.workspace.session_strip == SessionStripVisibility::Hidden
                || self
                    .maximized
                    .is_some_and(|view| view.view == super::MaximizedView::Zen)
            {
                return None;
            }
            let mut entries = self
                .workspace_rows
                .iter()
                .filter(|row| row.running && row.publication_key.is_some())
                .map(|row| SessionStripEntry {
                    name: row.display_name(),
                    number: row.number,
                    current: row.selection() == *current,
                    unread: row.unread_terminals.is_some_and(|count| count > 0),
                    bell: row.terminal_bell.unwrap_or(false),
                    health_unknown: self.session_navigation.health_unknown
                        || row.incompatible_protocol.is_some()
                        || row.interactive_attached.is_none(),
                })
                .collect::<Vec<_>>();
            if !entries.iter().any(|entry| entry.current) {
                entries.push(SessionStripEntry {
                    name: self.project_root.file_name().map_or_else(
                        || self.project_root.display().to_string(),
                        |name| name.to_string_lossy().into_owned(),
                    ),
                    number: self.workspace_number,
                    current: true,
                    unread: false,
                    bell: false,
                    health_unknown: self.session_navigation.health_unknown,
                });
            }
            if self.config.workspace.session_strip == SessionStripVisibility::Auto
                && entries.len() < 2
            {
                return None;
            }
            Some(SessionStripSnapshot { entries })
        }
        #[cfg(not(any(unix, windows)))]
        {
            None
        }
    }
}

/// Keep a backslash after `~/` as a Unix filename character. Windows accepts
/// either native or slash separators after the home shorthand.
fn home_relative_directory(query: &str, windows_path_syntax: bool) -> &str {
    let relative = query.trim_start_matches('~');
    if windows_path_syntax {
        relative.trim_start_matches(['/', '\\'])
    } else {
        relative.trim_start_matches('/')
    }
}

impl App {
    pub(crate) fn session_navigation_ui_owner(&self) -> Option<crate::keymap::ui::Owner> {
        if self.session_inventory_open() {
            Some(crate::keymap::ui::Owner::SessionInventory)
        } else if self.session_directory_chooser_open() {
            Some(crate::keymap::ui::Owner::SessionDirectory)
        } else {
            None
        }
    }

    /// Opens the session inventory; see `control_input`'s setters.
    fn set_session_inventory(&mut self, inventory: SessionInventory) {
        self.note_control_opened();
        self.session_navigation.inventory = Some(inventory);
    }

    /// Opens the session directory chooser; see `control_input`'s setters.
    fn set_session_directory(&mut self, chooser: SessionDirectoryChooser) {
        self.note_control_opened();
        self.session_navigation.directory = Some(chooser);
    }

    pub(super) fn session_inventory_open(&self) -> bool {
        self.session_navigation.inventory.is_some()
    }

    #[cfg(all(test, any(unix, windows)))]
    pub(super) fn session_inventory_request(&self) -> Option<(u64, &WorkspaceSelection)> {
        self.session_navigation
            .inventory
            .as_ref()
            .map(|inventory| (inventory.generation, &inventory.selection))
    }

    #[cfg(any(unix, windows))]
    pub(super) fn open_session_inventory(&mut self) {
        #[cfg(windows)]
        if self.session_manager_selection_lost {
            self.action_failed("selected session changed; choose it again");
            return;
        }
        let Some(ListAction::Workspace(index)) = self.selected_list_action() else {
            return;
        };
        let Some(row) = self.workspace_rows.get(index).cloned() else {
            return;
        };
        if self.workspace_row_index(&row.selection()) != Ok(Some(index)) {
            self.action_failed("session list contains duplicate selection identity");
            return;
        }
        let Some(saved_picker) = self.list.take() else {
            return;
        };
        self.session_navigation.generation = self.session_navigation.generation.wrapping_add(1);
        let generation = self.session_navigation.generation;
        self.set_session_inventory(SessionInventory {
            path: row.project_root.clone(),
            selection: row.selection(),
            generation,
            saved_picker,
            incarnation: None,
            entries: Vec::new(),
        });
        self.session_action_menu = None;
        let message = if !row.running {
            "This session is stopped"
        } else if row.incompatible_protocol.is_some() {
            "This host uses an unsupported protocol"
        } else {
            "Loading open destinations…"
        };
        self.list = Some(
            ListPicker::new(
                "Session destinations",
                vec![PickerItem::new(message, "Return to sessions", 0)],
            )
            .as_report(),
        );
        if row.running && row.incompatible_protocol.is_none() {
            let result = self
                .ports
                .workspace_service
                .as_ref()
                .ok_or("session service is unavailable")
                .and_then(|service| service.try_inventory(generation, row.selection()));
            if let Err(error) = result {
                self.list = Some(
                    ListPicker::new(
                        "Session destinations · unavailable",
                        vec![PickerItem::new(error, "Return to sessions", 0)],
                    )
                    .as_report(),
                );
            }
        }
    }

    pub(super) fn handle_session_inventory_key(
        &mut self,
        key: super::KeyStroke,
    ) -> super::Result<()> {
        let action = self.control_lookup(crate::keymap::ui::Owner::SessionInventory, key);
        if action.is_none() {
            // The text rule: a key that types a character types it.
            if let Some(character) = crate::keymap::ui::typed_character(key)
                && let Some(picker) = self.list.as_mut()
                && picker.purpose != super::ListPurpose::Report
            {
                picker.push_filter(character);
            }
            return Ok(());
        }
        self.session_inventory_step(action)
    }

    /// Runs one action of this session picker.
    pub(super) fn session_inventory_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> super::Result<()> {
        use crate::keymap::ui::Action;
        match action {
            Some(Action::Cancel) => {
                let inventory = self.session_navigation.inventory.take().unwrap();
                self.list = Some(inventory.saved_picker);
                #[cfg(any(unix, windows))]
                {
                    self.rebuild_workspace_picker();
                    let restored = self.restore_workspace_selection(&inventory.selection);
                    #[cfg(windows)]
                    {
                        self.session_manager_selection_lost = !restored;
                    }
                    if restored {
                        self.request_selected_workspace_preview();
                    }
                }
            }
            Some(Action::Previous) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.up();
                }
            }
            Some(Action::Next) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.down();
                }
            }
            Some(Action::PageUp) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.page_up(10);
                }
            }
            Some(Action::PageDown) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.page_down(10);
                }
            }
            Some(Action::First) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.first();
                }
            }
            Some(Action::Last) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.last();
                }
            }
            #[cfg(any(unix, windows))]
            Some(Action::Accept) => {
                let inventory = self.session_navigation.inventory.as_ref().unwrap();
                let selected = self
                    .list
                    .as_ref()
                    .and_then(|picker| picker.selected_item())
                    .and_then(|item| inventory.entries.get(item.index));
                if let (Some(entry), Some(incarnation)) = (selected, inventory.incarnation.clone())
                {
                    let selection = inventory.selection.clone();
                    if self
                        .workspace_row_index(&selection)
                        .ok()
                        .flatten()
                        .is_none()
                    {
                        self.action_failed("selected session changed; choose it again");
                        return Ok(());
                    }
                    let destination = match entry.destination {
                        crate::protocol::OpenDestination::Buffer(id) => {
                            let Some(index) = id
                                .checked_sub(1)
                                .and_then(|index| usize::try_from(index).ok())
                            else {
                                self.action_failed("invalid destination identity");
                                return Ok(());
                            };
                            super::OpenDestination::Buffer(index)
                        }
                        crate::protocol::OpenDestination::Terminal(id) => {
                            super::OpenDestination::Terminal(super::TerminalId::from_raw(id))
                        }
                    };
                    if self.request_selected_workspace_switch(selection) {
                        let request = self.workspace_switch.as_mut().unwrap();
                        request.running_only = true;
                        request.visit = Some(super::DestinationVisit {
                            incarnation,
                            destination,
                        });
                        self.session_navigation.inventory = None;
                        self.list = None;
                    }
                }
            }
            Some(Action::Backspace) => {
                if let Some(picker) = self.list.as_mut() {
                    picker.pop_filter();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod home_directory_tests {
    use super::home_relative_directory;

    #[test]
    fn unix_home_path_keeps_literal_backslash_after_slash() {
        assert_eq!(home_relative_directory("~/\\child/", false), "\\child/");
        assert_eq!(home_relative_directory("~\\child\\", true), "child\\");
    }
}
