// SPDX-License-Identifier: MPL-2.0

//! Integrated terminal-session lifecycle, input, review, and list actions.

// Application-module dependencies:
use super::{
    App, ContentAlignment, EditorCommand, GeneratedViewIdentity, HashSet, JumpLabels, KeyStroke,
    Mode, OsString, Path, PathBuf, PromptKind, Range, Register, Result, SearchMode, SentTextUndo,
    TerminalId, TerminalOutput, TerminalRequest, TerminalSession, default_terminal_program,
    program_label,
};

impl App {
    #[cfg(any(unix, windows))]
    pub(crate) fn reserve_plugin_terminal(
        &mut self,
        request: TerminalRequest,
        context: &crate::plugin::application::CapturedContext,
    ) -> std::result::Result<crate::terminal::TerminalPreparation, crate::plugin::application::Error>
    {
        use crate::plugin::application::{Error, ErrorCode};
        self.plugin_foreground(context)?;
        let (columns, rows) = self.pane_cells(context.pane);
        self.terminals
            .prepare_open(request, columns, rows)
            .map_err(|error| {
                let code = match error.kind() {
                    std::io::ErrorKind::WouldBlock => ErrorCode::Busy,
                    std::io::ErrorKind::InvalidInput => ErrorCode::LimitExceeded,
                    _ => ErrorCode::Unavailable,
                };
                Error::new(code, "Terminal handoff could not be reserved")
            })
    }

    #[cfg(any(unix, windows))]
    pub(crate) fn install_plugin_terminal(
        &mut self,
        pending: crate::terminal::PendingTerminal,
        context: &crate::plugin::application::CapturedContext,
    ) -> std::result::Result<TerminalId, crate::plugin::application::Error> {
        use crate::plugin::application::{Error, ErrorCode};
        self.plugin_foreground(context)?;
        let id = self
            .terminals
            .install_prepared(pending)
            .map_err(|_| Error::new(ErrorCode::Cancelled, "Terminal handoff was cancelled"))?;
        self.show_terminal(id);
        self.plugins.presentation_dirty = true;
        Ok(id)
    }

    // -- Terminals ---------------------------------------------------------

    /// The terminal the active pane is showing, if it is showing one.
    pub fn active_terminal(&self) -> Option<TerminalId> {
        self.terminal_of_pane(self.active_pane)
    }

    pub fn terminal_of_pane(&self, pane_id: usize) -> Option<TerminalId> {
        self.panes
            .get(&pane_id)?
            .terminal
            .filter(|id| self.terminals.get(*id).is_some())
    }

    /// The inside of a pane, in cells.
    ///
    /// Geometry is only known once a frame has been prepared, so a terminal
    /// opened before the first one starts at a conventional size and is
    /// resized on the next frame. Guessing is safe here in a way it is not
    /// elsewhere: `TIOCSWINSZ` is the child's only notion of size, and it
    /// arrives before the child has drawn anything.
    pub(super) fn pane_cells(&self, pane_id: usize) -> (usize, usize) {
        match self.areas.get(&pane_id) {
            Some(area) => {
                let (_, _, body) = self.pane_chrome(pane_id, *area);
                let width = usize::from(body.width).max(1);
                let width = self
                    .zen_layout(pane_id)
                    .map_or(width, |layout| layout.width(width));
                (width, usize::from(body.height).max(1))
            }
            _ => (80, 24),
        }
    }

    /// Runs a program in the active pane.
    ///
    /// The argument is a command line, split the way a shell would split it.
    /// With nothing given it runs `$SHELL`, which is what "open a terminal"
    /// means everywhere else.
    pub(super) fn open_terminal(&mut self, command: Option<String>) {
        self.open_terminal_at(command, self.working_directory.clone());
    }

    pub(super) fn open_terminal_at(&mut self, command: Option<String>, directory: PathBuf) {
        // Every way of starting a terminal ends here, including the explorer
        // and context actions that are not commands of their own.
        if self.is_editor_mode() {
            self.mark_unavailable(crate::service_health::EDITOR_MODE_REASON);
            return;
        }
        let request = match self.terminal_request(command, directory) {
            Ok(request) => request,
            Err(error) => {
                self.action_failed(error);
                return;
            }
        };
        let (columns, rows) = self.pane_cells(self.active_pane);
        let label = request.label.clone();
        match self.terminals.open(request, columns, rows) {
            Ok(id) => {
                self.show_terminal(id);
                self.status(format!(
                    "{label} · Ctrl-\\ leaves input, {} returns to the buffer",
                    self.binding_label(EditorCommand::LeaveTerminal)
                ));
            }
            Err(error) => {
                // A session that never started is the terminal failure the
                // exit record cannot cover, because there is no child to exit.
                // The message names the program, not its arguments.
                crate::log_warn!("terminal", "cannot start a terminal session: {error}");
                self.error_from(
                    "Terminal",
                    "Terminal process failed",
                    format!("cannot start {label}: {error}"),
                );
            }
        }
    }

    fn terminal_request(
        &self,
        command: Option<String>,
        directory: PathBuf,
    ) -> std::result::Result<TerminalRequest, String> {
        let Some(command) = command
            .map(|command| command.trim().to_owned())
            .filter(|command| !command.is_empty())
        else {
            let program = default_terminal_program();
            let label = program_label(&program);
            return Ok(TerminalRequest {
                program,
                // A login shell would re-read the person's profile inside an
                // editor that already inherited it: from the shell it was
                // started in, or, for a LaunchServices launch, from the login
                // shell the macOS launcher asked (`login_environment`). An
                // interactive one is what a terminal pane is for.
                arguments: Vec::new(),
                directory,
                label,
            });
        };
        let Some(words) = crate::terminal::split_command(&command) else {
            return Err(format!("cannot read {command} as a command line"));
        };
        let Some((program, arguments)) = words.split_first() else {
            return Err("no command to run".to_owned());
        };
        Ok(TerminalRequest {
            program: OsString::from(program),
            arguments: arguments.to_vec(),
            directory,
            label: program_label(&OsString::from(program)),
        })
    }

    pub(super) fn open_terminal_file_directory(&mut self, command: Option<String>) {
        let Some(path) = self.active_buffer().path.as_deref() else {
            self.action_failed("the active view has no file directory");
            return;
        };
        if self.active_buffer().is_directory() {
            self.action_failed("use :terminal-directory-root for a directory view");
            return;
        }
        let Some(directory) = path.parent().map(Path::to_path_buf) else {
            self.action_failed("the active file has no parent directory");
            return;
        };
        self.open_terminal_at(command, directory);
    }

    pub(super) fn open_terminal_directory_root(&mut self, command: Option<String>) {
        if !self.active_buffer().is_directory() {
            self.action_failed("the active pane is not showing a directory buffer");
            return;
        }
        let directory = self
            .active_buffer()
            .path
            .clone()
            .expect("directory buffers have paths");
        self.open_terminal_at(command, directory);
    }

    pub(super) fn open_terminal_selected_directory(&mut self, command: Option<String>) {
        let selected = match self.selected_directory_entry() {
            Ok(Some(path)) => path,
            Ok(None) => {
                self.action_failed("there is no directory entry on this row");
                return;
            }
            Err(error) => {
                self.action_failed(error.to_string());
                return;
            }
        };
        if !selected.is_dir() {
            self.action_failed("the selected entry is not a directory");
            return;
        }
        self.open_terminal_at(command, selected);
    }

    pub(super) fn open_terminal_session_directory(&mut self, target: &str) {
        let id = match self.terminals.resolve(target) {
            Ok(id) => id,
            Err(error) => {
                self.action_failed(error);
                return;
            }
        };
        let directory = self
            .terminals
            .get(id)
            .expect("resolved terminal exists")
            .directory()
            .to_path_buf();
        self.open_terminal_at(None, directory);
    }

    /// Points the active pane at a terminal without disturbing its buffer.
    pub(super) fn show_terminal(&mut self, id: TerminalId) {
        if self.terminals.get(id).is_none() {
            self.action_failed("that terminal is gone");
            return;
        }
        if self.active_terminal() != Some(id) {
            self.push_jump();
        }
        self.move_terminal_to_pane(id, self.active_pane);
        // Showing a terminal changes which content the pane owns; it is not
        // itself an input command. Preserve a review captured before the
        // session was hidden or moved, while a still-live terminal starts in
        // its natural input mode.
        self.settle_terminal_focus(id);
    }

    /// Makes one pane the sole visible owner of a terminal session.
    ///
    /// The other arrangement of panes keeps its own view of the session. Only
    /// one of the two is on the screen, so the session still has one size.
    ///
    /// A PTY has one authoritative cell size. Rendering the same session in
    /// two differently sized panes would resize its emulator and child twice
    /// per frame, destructively retiring or truncating rows. Showing it here
    /// therefore moves the view and reveals every previous pane's underlying
    /// buffer instead of cloning the view.
    pub(super) fn move_terminal_to_pane(&mut self, id: TerminalId, pane_id: usize) -> bool {
        if self.terminals.get(id).is_none() || !self.panes.contains_key(&pane_id) {
            return false;
        }
        let previous_floats: Vec<_> = self
            .floating
            .panes
            .iter()
            .filter(|f| f.pane != pane_id && self.terminal_of_pane(f.pane) == Some(id))
            .map(|f| f.pane)
            .collect();
        self.reveal_moved_terminal(id, pane_id);
        for previous in previous_floats {
            self.remove_pane(previous);
        }
        if !self.is_floating(pane_id) {
            self.floating.terminals.retain(|other| *other != id);
            self.floating.terminal_panes.remove(&id);
        } else {
            if !self.floating.terminals.contains(&id) {
                self.floating.terminals.push(id);
            }
            self.floating.last_terminal = Some(id);
            self.floating.terminal_panes.insert(id, pane_id);
        }
        // A pane without an area isn't on the screen. The size it will have is
        // not known, and a guess would cut the retained lines to it.
        let cells = self
            .areas
            .contains_key(&pane_id)
            .then(|| self.pane_cells(pane_id));
        let pane = self.panes.get_mut(&pane_id).unwrap();
        pane.remember_destination(super::OpenDestination::Terminal(id));
        pane.terminal = Some(id);
        // A pane showing a terminal has nothing left to uncover.
        pane.covered_terminal = None;
        let session = self.terminals.get_mut(id).unwrap();
        let resized = cells.is_some_and(|(columns, rows)| session.resize(columns, rows));
        session.mark_viewed();
        if resized {
            self.note_terminal_finder_change(id);
        }
        if pane_id == self.active_pane {
            self.note_terminal_focused(id);
        }
        true
    }

    /// Reveals the documents covered by a terminal that `target` now shows, in
    /// the arrangement `target` is in.
    fn reveal_moved_terminal(&mut self, id: TerminalId, target: usize) {
        let parked = self.is_parked(target);
        let covered = self
            .panes
            .iter()
            .filter(|(pane_id, pane)| {
                **pane_id != target
                    && pane.terminal == Some(id)
                    && self.is_parked(**pane_id) == parked
            })
            .map(|(pane_id, pane)| (*pane_id, pane.buffer))
            .collect();
        self.reveal_buffers(covered);
    }

    /// Reveals the documents covered by a terminal that has ended, wherever it
    /// was shown.
    fn reveal_terminal_buffers(&mut self, id: TerminalId) {
        let covered = self
            .panes
            .iter()
            .filter(|(_, pane)| pane.terminal == Some(id))
            .map(|(pane_id, pane)| (*pane_id, pane.buffer))
            .collect();
        self.reveal_buffers(covered);
    }

    fn reveal_buffers(&mut self, covered: Vec<(usize, usize)>) {
        for (pane_id, buffer) in covered {
            self.refresh_background_buffer(buffer);
            self.panes.get_mut(&pane_id).unwrap().terminal = None;
        }
    }

    /// Records that `id` now holds focus, making it the first answer to a
    /// send that names no terminal.
    pub(super) fn note_terminal_focused(&mut self, id: TerminalId) {
        self.focused_terminals.retain(|other| *other != id);
        self.focused_terminals.push(id);
    }

    /// The terminal most recently focused that still exists and satisfies
    /// `accept`.
    fn last_focused_terminal(
        &self,
        accept: impl Fn(&TerminalSession) -> bool,
    ) -> Option<TerminalId> {
        self.focused_terminals
            .iter()
            .rev()
            .copied()
            .find(|id| self.terminals.get(*id).is_some_and(&accept))
    }

    /// Shows the pane's buffer again, leaving the child running.
    pub(super) fn leave_terminal(&mut self) {
        if self.is_floating(self.active_pane) && self.active_terminal().is_some() {
            self.hide_float(self.active_pane);
            return;
        }
        let Some(id) = self.active_terminal() else {
            self.action_failed("this pane is not showing a terminal");
            return;
        };
        self.refresh_background_buffer(self.active().buffer);
        self.push_jump();
        if let Some(pane) = self.panes.get_mut(&self.active_pane) {
            pane.remember_destination(super::OpenDestination::Buffer(pane.buffer));
            pane.terminal = None;
        }
        self.set_editing_role(Mode::Normal);
        let name = self
            .terminals
            .get(id)
            .map_or_else(|| "terminal".to_owned(), TerminalSession::name);
        self.status(format!(
            "{name} is still running · {} lists it",
            self.binding_label(EditorCommand::OpenTerminalList)
        ));
    }

    /// The terminal `pane_id` returns to when it is finished with `document`.
    ///
    /// The return is owed for that document alone, so a pane showing anything
    /// else owes nothing. The session also has to have outlived the document,
    /// and no other pane may have taken it in the meantime: moving a terminal
    /// out from under the pane now showing it is not a return.
    pub(super) fn covered_terminal(&self, pane_id: usize, document: usize) -> Option<TerminalId> {
        let pane = self.panes.get(&pane_id)?;
        let (covered, id) = pane.covered_terminal.filter(|_| pane.terminal.is_none())?;
        if covered != document {
            return None;
        }
        self.terminals.get(id)?;
        self.panes_beside(pane_id)
            .all(|pane| pane.terminal != Some(id))
            .then_some(id)
    }

    /// Shows the terminal this pane covered with `document` again, if it still
    /// has one to return to.
    ///
    /// Reported so a caller that would otherwise close the pane can leave it
    /// standing: the pane is the terminal's, and the document was the detour.
    /// Either way the claim is answered: a terminal that has ended, or that
    /// another pane has taken, is no longer one this pane owes a return to.
    /// Naming the document is what keeps a spent claim from being read again;
    /// dropping it here is the same rule stated where it is decided.
    pub(super) fn uncover_terminal(&mut self, pane_id: usize, document: usize) -> bool {
        if let Some(id) = self.covered_terminal(pane_id, document)
            && self.in_arrangement_of(pane_id, |app| app.move_terminal_to_pane(id, pane_id))
        {
            if pane_id == self.active_pane {
                self.settle_terminal_focus(id);
            }
            return true;
        }
        if let Some(pane) = self.panes.get_mut(&pane_id)
            && pane
                .covered_terminal
                .is_some_and(|(covered, _)| covered == document)
        {
            pane.covered_terminal = None;
        }
        false
    }

    pub(super) fn show_terminal_target(&mut self, target: &str) {
        match self.terminals.resolve(target) {
            Ok(id) => self.show_terminal(id),
            Err(error) => self.action_failed(error),
        }
    }

    pub(super) fn rename_active_terminal(&mut self, name: &str) {
        let Some(id) = self.active_terminal() else {
            self.action_failed("this pane is not showing a terminal");
            return;
        };
        self.rename_terminal_id(id, name);
    }

    /// Names one terminal session, whether or not any pane is showing it.
    pub(super) fn rename_terminal_id(&mut self, id: TerminalId, name: &str) {
        let name = name.trim();
        let Some(session) = self.terminals.get_mut(id) else {
            self.action_failed("that terminal is gone");
            return;
        };
        let number = session.number();
        match session.rename(Some(name.to_owned())) {
            Ok(()) => self.status(match number {
                Some(number) => format!("terminal {number} named {name}"),
                None => format!("terminal named {name}"),
            }),
            Err(error) => self.action_failed(error),
        }
    }

    /// Opens the rename prompt for one listed terminal.
    ///
    /// Naming a terminal is not a way of reaching it: the list stays the thing
    /// in front of the person, and the panes keep showing whatever they showed
    /// before the prompt opened.
    pub(super) fn open_listed_terminal_rename_prompt(&mut self, id: TerminalId) {
        let Some(session) = self.terminals.get(id) else {
            self.action_failed("that terminal is gone");
            return;
        };
        let current = session.user_name().unwrap_or_default().to_owned();
        self.list = None;
        self.terminal_rename_target = Some(id);
        self.open_prompt_with_value(PromptKind::TerminalRename, current);
    }

    pub(super) fn open_terminal_rename_prompt(&mut self) {
        if self.active_terminal().is_none() {
            self.action_failed("this pane is not showing a terminal");
            return;
        }
        self.open_prompt(PromptKind::Command);
        self.command = "terminal-rename ".to_owned();
        self.command_cursor = self.command.chars().count();
    }

    pub(super) fn close_terminal_id(&mut self, id: TerminalId) {
        let name = self
            .terminals
            .get(id)
            .map_or_else(|| "terminal".to_owned(), TerminalSession::name);
        self.remove_terminal_float(id);
        self.terminals.close(id);
        self.close_review_terminal(id);
        self.forget_feedback_recipient(id);
        self.reveal_terminal_buffers(id);
        self.focused_terminals.retain(|other| *other != id);
        if self.active_terminal().is_none() {
            self.set_editing_role(Mode::Normal);
        }
        self.status(format!("{name} ended"));
    }

    pub(super) fn open_terminal_list(&mut self) {
        if self.terminals.is_empty() {
            self.status(format!(
                "no terminals · {} starts one",
                self.binding_label(EditorCommand::OpenTerminal)
            ));
            return;
        }
        self.open_destination_list(super::DestinationScope::Terminals);
    }

    /// Freezes the session's output into an ordinary read-only buffer.
    ///
    /// This is what Normal mode over a terminal honestly offers. A live grid
    /// cannot be searched, selected, or yanked with Runyte's own semantics —
    /// the cells are a picture of the child's text, not the text — but a
    /// frozen copy is real text, and everything works on it.
    /// The terminal whose output `copy_terminal_output` would freeze: the
    /// one in this pane, otherwise the one focused most recently.
    pub(super) fn terminal_output_target(&self) -> Option<TerminalId> {
        self.active_terminal()
            .or_else(|| self.last_focused_terminal(|_| true))
    }

    pub(super) fn copy_terminal_output(&mut self) {
        let Some(id) = self.terminal_output_target() else {
            self.action_failed("no terminal to copy output from");
            return;
        };
        let Some(session) = self.terminals.get(id) else {
            self.action_failed("that terminal is gone");
            return;
        };
        let name = session.name();
        let text = session.plain_text();
        let truncated = session.alternate_screen();
        self.open_virtual_page(
            GeneratedViewIdentity::Named(format!("terminal-output:{id}")),
            format!("[{name} output]"),
            &text,
            ContentAlignment::default(),
        );
        if truncated {
            self.status("full-screen program · only the visible screen has text behind it");
        } else {
            self.status(format!("{name} output copied into a buffer"));
        }
    }

    /// Sends the selection — or the whole buffer, when nothing is selected —
    /// to a terminal as one bracketed paste.
    ///
    /// The point of composing in a buffer rather than in the terminal: a
    /// prompt written with multiple cursors is real Runyte text right up until
    /// it is sent, which is the one way modal editing can reach a program that
    /// owns its own input area.
    pub(super) fn send_to_terminal(&mut self) {
        self.send_to_terminal_target(None);
    }

    pub(super) fn send_to_terminal_target(&mut self, target: Option<&str>) {
        let id = if let Some(target) = target {
            match self.terminals.resolve(target) {
                Ok(id) => id,
                Err(error) => {
                    self.action_failed(error);
                    return;
                }
            }
        } else if let Some(id) = self.send_target_terminal() {
            id
        } else {
            self.action_failed(format!(
                "no terminal to send to · {} starts one",
                self.binding_label(EditorCommand::OpenTerminal)
            ));
            return;
        };
        if self.active_terminal() == Some(id) {
            self.action_failed("that is the terminal you are in");
            return;
        }
        let text = if self.active().selection.ranges().iter().all(Range::is_empty) {
            self.active_buffer().text().to_string()
        } else {
            self.selection_text("\n")
        };
        if text.trim().is_empty() {
            self.action_failed("nothing to send");
            return;
        }
        let characters = text.chars().count();
        let Some(session) = self.terminals.get_mut(id) else {
            self.action_failed("that terminal is gone");
            return;
        };
        if !session.live() {
            self.action_failed("that terminal's program has exited");
            return;
        }
        let name = session.name();
        if session.send_text(&text) {
            self.status(format!("sent {characters} characters to {name}"));
        } else {
            self.action_failed("terminal input queue is full or the paste exceeds 1 MiB");
        }
    }

    /// Which terminal a send that names none goes to.
    ///
    /// A terminal on screen is the one being worked with, so the only one
    /// visible in another pane wins; otherwise the one focused most recently,
    /// and otherwise the single terminal in the editor. An exited program
    /// cannot take a paste, so every rule looks past it rather than choosing
    /// a target only to refuse it: only a send that names one reaches that
    /// refusal.
    fn send_target_terminal(&self) -> Option<TerminalId> {
        let live = |id: &TerminalId| self.terminals.get(*id).is_some_and(TerminalSession::live);
        let mut visible = self
            .arranged_panes()
            .filter(|(pane_id, _)| *pane_id != self.active_pane)
            .filter_map(|(_, pane)| pane.terminal)
            .filter(live);
        if let Some(id) = visible.next()
            && visible.next().is_none()
        {
            return Some(id);
        }
        self.last_focused_terminal(TerminalSession::live)
            .or_else(|| {
                let mut running = self.terminals.ids().into_iter().filter(live);
                running.next().filter(|_| running.next().is_none())
            })
    }

    /// Applies output a child produced.
    pub fn apply_terminal_output(&mut self, output: TerminalOutput) {
        self.apply_terminal_output_observed(output, true);
    }

    /// Applies child output while distinguishing a visible attached frontend
    /// from a headless persistent host. A pane association alone is not proof
    /// that anyone saw output while its client was detached.
    pub fn apply_terminal_output_observed(&mut self, output: TerminalOutput, observed: bool) {
        let id = output.id();
        let ended = matches!(output, TerminalOutput::Exited { .. });
        self.terminals.apply(output);
        if ended {
            self.finish_terminal(id);
            self.refresh_navigator();
            return;
        }
        let visible = self
            .visible_pane_ids()
            .into_iter()
            .any(|pane| self.terminal_of_pane(pane) == Some(id));
        if observed
            && visible
            && let Some(session) = self.terminals.get_mut(id)
        {
            session.mark_viewed();
        }
        self.note_terminal_finder_change(id);
    }

    /// Reveals the covered buffer and applies the configured exit retention.
    fn finish_terminal(&mut self, id: TerminalId) {
        let Some(session) = self.terminals.get(id) else {
            return;
        };
        let name = session.name();
        let exit_code = session.exit_code();
        let message = match exit_code {
            Some(Some(code)) if code != 0 => format!("{name} exited with {code}"),
            _ => format!("{name} exited"),
        };
        // Keep the exit reason in the diagnostic log: the pane reveals its
        // buffer again, and the interaction-line status is transient.
        match exit_code {
            Some(Some(code)) if code != 0 => crate::log_warn!(
                "terminal",
                "terminal child exited unsuccessfully";
                "session" => id,
                "code" => code
            ),
            _ => crate::log_debug!("terminal", "terminal child exited"; "session" => id),
        }
        let was_active = self.active_terminal() == Some(id);
        if self.config.editor.auto_close_terminal {
            self.remove_terminal_float(id);
        }
        self.close_review_terminal(id);
        self.forget_feedback_recipient(id);
        self.reveal_terminal_buffers(id);
        if was_active && self.active_terminal().is_none() {
            if self.mode == Mode::Command {
                self.close_prompt();
            }
            self.set_editing_role(Mode::Normal);
        }
        if self.config.editor.auto_close_terminal {
            self.terminals.close(id);
            self.focused_terminals.retain(|other| *other != id);
        }
        self.note_terminal_finder_change(id);
        self.refresh_finder_terminals();
        self.refresh_navigator();
        self.status(message);
    }

    /// Marks only sessions whose output is present in the frame an attached
    /// observer is about to receive. Hidden sessions retain their activity.
    pub fn mark_visible_terminals_viewed(&mut self) {
        let visible = self
            .visible_pane_ids()
            .into_iter()
            .filter_map(|id| self.panes.get(&id).and_then(|pane| pane.terminal))
            .collect::<HashSet<_>>();
        for id in visible {
            if let Some(session) = self.terminals.get_mut(id) {
                session.mark_viewed();
            }
        }
    }

    /// Routes one keystroke to the child of a terminal in Insert mode.
    pub(super) fn handle_terminal_key(&mut self, id: TerminalId, key: KeyStroke) -> Result<()> {
        let Some(session) = self.terminals.get_mut(id) else {
            self.set_editing_role(Mode::Normal);
            return Ok(());
        };
        if !session.live() {
            self.set_editing_role(Mode::Normal);
            self.action_failed("this terminal's program has exited");
            return Ok(());
        }
        // A key with no tty encoding — a bare modifier, a media key — is not
        // an error and not an edit. Dropping it is what a terminal does.
        let _ = session.send_key(key);
        Ok(())
    }

    /// What a Normal-mode command does when the pane is showing a terminal.
    ///
    /// Returns whether the terminal consumed it. Everything a terminal has no
    /// answer for is refused rather than allowed to reach the pane's buffer:
    /// the buffer is the document behind the terminal, and editing it from a
    /// view that does not show it would be an invisible change to a file.
    pub(super) fn execute_terminal_command_count(
        &mut self,
        id: TerminalId,
        command: EditorCommand,
        linewise_extent: bool,
        count: usize,
    ) -> bool {
        use EditorCommand as Command;

        let (_, rows) = self.pane_cells(self.active_pane);
        let page = rows.max(1);
        let scroll_offset = self.config.editor.scroll_offset;
        let extend = self.motion_extends();
        let linewise_mode = self.mode_forces_linewise_extent();
        let child_input =
            self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer;
        let Some(session) = self.terminals.get_mut(id) else {
            return false;
        };
        match command {
            Command::FitSelectionForNormalMode => {
                if child_input {
                    session.scroll_to_live();
                } else {
                    session.begin_review();
                    session.collapse_review_selection();
                    session.focus_review_selection(page, scroll_offset);
                }
                self.dismiss_popups();
                true
            }
            Command::SelectAll => {
                session.select_all_review();
                session.focus_review_selection(page, scroll_offset);
                let _ = session;
                true
            }
            Command::CollapseSelection => {
                session.collapse_review_selection();
                session.focus_review_selection(page, scroll_offset);
                let _ = session;
                true
            }
            Command::ExtendByCount => {
                session.extend_review_by(count.saturating_sub(1), linewise_mode);
                session.focus_review_selection(page, scroll_offset);
                true
            }
            // Its count is resolved before this. Without one it does nothing.
            Command::GotoCountedLine => true,
            Command::KeepPrimarySelection => {
                session.keep_primary_review_selection();
                session.focus_review_selection(page, scroll_offset);
                let _ = session;
                self.status("kept primary selection");
                true
            }
            Command::SelectLine
            | Command::SelectLineUp
            | Command::ExtendLineAbove
            | Command::ExtendLineBelow => {
                let linewise = session
                    .review_selection_state()
                    .is_some_and(|(_, selection)| selection.is_linewise());
                if command != Command::SelectLineUp {
                    session.extend_review_line(
                        matches!(command, Command::SelectLine | Command::ExtendLineBelow),
                        linewise,
                    );
                } else {
                    session.select_review_line(false, linewise);
                }
                session.focus_review_selection(page, scroll_offset);
                let _ = session;
                true
            }
            Command::CopySelectionDown | Command::CopySelectionUp => {
                let copied = session.copy_review_selection(command == Command::CopySelectionDown);
                session.focus_review_selection(page, scroll_offset);
                let _ = session;
                if !copied {
                    self.action_failed("no room for another cursor");
                }
                true
            }
            Command::GotoFile => {
                let inferred = session.review_navigation_target_is_inferred();
                let target = session.review_navigation_target();
                let directory = session.directory().to_path_buf();
                if let Err(error) = self.open_navigation_target(target, Some(directory), inferred) {
                    self.action_failed(error.to_string());
                }
                true
            }
            Command::GotoWord => {
                let targets = session.visible_review_word_targets(page);
                let _ = session;
                match JumpLabels::with_visible_lengths(targets) {
                    Some(labels) => {
                        self.status(format!("jump to word: {} labels", labels.len()));
                        self.jump = Some(labels);
                    }
                    None => self.action_failed("no words on screen to jump to"),
                }
                true
            }
            Command::MoveLeft
            | Command::MoveRight
            | Command::MoveLeftOnLine
            | Command::MoveRightOnLine
            | Command::MoveUp
            | Command::MoveDown
            | Command::MoveLineStart
            | Command::MoveLineEnd
            | Command::MoveLineEndDown
            | Command::MoveFirstNonWhitespace
            | Command::MoveFirstNonBlank
            | Command::MoveFileStart
            | Command::MoveFileEnd
            | Command::MoveWordForward
            | Command::MoveWordBackward
            | Command::MoveWordEnd
            | Command::MoveLongWordForward
            | Command::MoveLongWordBackward
            | Command::MoveLongWordEnd
            | Command::MoveWordOrEmptyRowForward
            | Command::MoveWordOrEmptyRowBackward
            | Command::MoveLongWordOrEmptyRowForward
            | Command::MoveLongWordOrEmptyRowBackward
            | Command::MoveWordEndForward
            | Command::MoveLongWordEndForward
            | Command::GotoNextParagraph
            | Command::GotoPreviousParagraph
            | Command::PageUp
            | Command::PageDown
            | Command::HalfPageUp
            | Command::HalfPageDown
            | Command::GotoWindowTop
            | Command::GotoWindowCenter
            | Command::GotoWindowBottom => {
                use crate::terminal::ReviewMotion;
                let motion = match command {
                    Command::MoveLeft | Command::MoveLeftOnLine => ReviewMotion::Left,
                    Command::MoveRight | Command::MoveRightOnLine => ReviewMotion::Right,
                    Command::MoveUp => ReviewMotion::Up,
                    Command::MoveDown => ReviewMotion::Down,
                    Command::MoveLineStart => ReviewMotion::LineStart,
                    Command::MoveLineEnd | Command::MoveLineEndDown => ReviewMotion::LineEnd,
                    Command::MoveFirstNonWhitespace | Command::MoveFirstNonBlank => {
                        ReviewMotion::FirstNonWhitespace
                    }
                    Command::MoveFileStart => ReviewMotion::FileStart,
                    Command::MoveFileEnd => ReviewMotion::FileEnd,
                    Command::MoveWordForward | Command::MoveWordOrEmptyRowForward => {
                        ReviewMotion::WordForward
                    }
                    Command::MoveWordBackward | Command::MoveWordOrEmptyRowBackward => {
                        ReviewMotion::WordBackward
                    }
                    Command::MoveWordEnd | Command::MoveWordEndForward => ReviewMotion::WordEnd,
                    Command::MoveLongWordForward | Command::MoveLongWordOrEmptyRowForward => {
                        ReviewMotion::LongWordForward
                    }
                    Command::MoveLongWordBackward | Command::MoveLongWordOrEmptyRowBackward => {
                        ReviewMotion::LongWordBackward
                    }
                    Command::MoveLongWordEnd | Command::MoveLongWordEndForward => {
                        ReviewMotion::LongWordEnd
                    }
                    Command::GotoNextParagraph => ReviewMotion::NextParagraph,
                    Command::GotoPreviousParagraph => ReviewMotion::PreviousParagraph,
                    Command::PageUp => ReviewMotion::PageUp,
                    Command::PageDown => ReviewMotion::PageDown,
                    Command::HalfPageUp => ReviewMotion::HalfPageUp,
                    Command::HalfPageDown => ReviewMotion::HalfPageDown,
                    Command::GotoWindowTop => ReviewMotion::WindowTop,
                    Command::GotoWindowCenter => ReviewMotion::WindowCenter,
                    Command::GotoWindowBottom => ReviewMotion::WindowBottom,
                    _ => unreachable!(),
                };
                session.move_review(motion, extend);
                session.focus_review_selection(page, scroll_offset);
                let _ = session;
                true
            }
            Command::TerminalEnterInput => {
                session.scroll_to_live();
                self.set_editing_role(Mode::Insert);
                self.status("terminal input · Ctrl-\\ returns to normal mode");
                true
            }
            Command::ScrollViewUp => {
                session.begin_review();
                session.scroll_back(1);
                let _ = session;
                true
            }
            Command::ScrollViewDown => {
                session.begin_review();
                session.scroll_forward(1);
                let _ = session;
                true
            }
            Command::TerminalSearch => {
                self.open_step_prompt(command, PromptKind::TerminalSearch(SearchMode::Insensitive));
                true
            }
            Command::TerminalSearchRegex => {
                self.open_step_prompt(command, PromptKind::TerminalSearch(SearchMode::Regex));
                true
            }
            Command::TerminalSearchNext => {
                if !session.step_review_match(true) {
                    self.action_failed("terminal review has no search matches");
                } else {
                    session.focus_review_selection(page, scroll_offset);
                }
                true
            }
            Command::TerminalSearchPrevious => {
                if !session.step_review_match(false) {
                    self.action_failed("terminal review has no search matches");
                } else {
                    session.focus_review_selection(page, scroll_offset);
                }
                true
            }
            Command::Yank | Command::YankLine => {
                let linewise_extent = linewise_extent || command == Command::YankLine;
                let mut text = if command == Command::YankLine {
                    session.review_selected_lines_text()
                } else {
                    session.review_selection_text()
                };
                if linewise_extent && !text.ends_with('\n') {
                    text.push('\n');
                }
                let _ = session;
                self.write_selected_register(Register {
                    text,
                    linewise: linewise_extent,
                    directory: None,
                    block: None,
                    literal_returns: false,
                });
                self.status("terminal review selection yanked");
                true
            }
            Command::ClipboardYank => {
                if child_input && !session.reviewing() {
                    self.status("no terminal review selection to copy");
                    return true;
                }
                let mut text = session.review_selection_text();
                if linewise_extent && !text.ends_with('\n') {
                    text.push('\n');
                }
                let _ = session;
                match self.ports.clipboard().write(&text) {
                    Ok(()) => self.status("terminal review selection yanked to system clipboard"),
                    Err(error) => self.error_from(
                        "Clipboard",
                        "Clipboard operation failed",
                        error.to_string(),
                    ),
                }
                true
            }
            Command::TerminalPaste => {
                let _ = session;
                let register = self.read_selected_register();
                if register.text.is_empty() {
                    self.status("Runyte register is empty");
                    self.sequence_halted = true;
                    return true;
                }
                let Some(register) = self.counted_register(register, count) else {
                    return true;
                };
                let sent = self
                    .terminals
                    .get_mut(id)
                    .is_some_and(|session| session.send_text(&register.text));
                if sent {
                    self.status("pasted Runyte register to terminal");
                } else {
                    self.action_failed("terminal input queue is full or the paste exceeds 1 MiB");
                }
                true
            }
            Command::TerminalClipboardPasteText => {
                let _ = session;
                match self.ports.clipboard().read() {
                    Ok(text) if text.is_empty() => {
                        self.status("system clipboard is empty");
                        self.sequence_halted = true;
                    }
                    Ok(text) => {
                        let Some(register) = self.counted_register(
                            Register {
                                text,
                                linewise: false,
                                directory: None,
                                block: None,
                                literal_returns: false,
                            },
                            count,
                        ) else {
                            return true;
                        };
                        if let Some(session) = self.terminals.get_mut(id)
                            && !session.send_text(&register.text)
                        {
                            self.action_failed(
                                "terminal input queue is full or the paste exceeds 1 MiB",
                            );
                        }
                    }
                    Err(error) => self.error_from(
                        "Clipboard",
                        "Clipboard operation failed",
                        error.to_string(),
                    ),
                }
                true
            }
            Command::TerminalUndoPaste => {
                let outcome = session.undo_sent_text();
                let _ = session;
                match outcome {
                    SentTextUndo::Erased(characters) => self.status(format!(
                        "asked the child to erase {characters} pasted character{}",
                        if characters == 1 { "" } else { "s" }
                    )),
                    SentTextUndo::NothingSent => {
                        self.status("nothing Runyte sent is still this child's last input")
                    }
                    SentTextUndo::AlreadyRun => self
                        .action_failed("the paste ended a line and the child has already run it"),
                    SentTextUndo::Refused => self.action_failed("terminal input queue is full"),
                }
                true
            }
            Command::SelectionUndo | Command::SelectionRedo => {
                let _ = session;
                self.restore_selection_history(command == Command::SelectionRedo);
                true
            }
            Command::JumpBackward
            | Command::JumpForward
            | Command::JumpBackwardBuffer
            | Command::JumpForwardBuffer => false,
            _ if !crate::keymap::admission::admits_command(
                crate::keymap::BindingScope::Terminal,
                command,
            ) =>
            {
                self.action_failed(format!(
                    "{} needs a buffer · {} shows this pane's again",
                    command.metadata().description.to_lowercase(),
                    self.binding_label(EditorCommand::LeaveTerminal)
                ));
                true
            }
            _ => false,
        }
    }

    pub(super) fn search_terminal_review(&mut self, pattern: &str, mode: SearchMode) -> bool {
        let Some(id) = self.active_terminal() else {
            self.action_failed("this pane is not showing a terminal");
            return false;
        };
        let (_, rows) = self.pane_cells(self.active_pane);
        let scroll_offset = self.config.editor.scroll_offset;
        let session = self.terminals.get_mut(id).expect("active terminal exists");
        let result = session.search_review(pattern, mode == SearchMode::Regex);
        if result.as_ref().is_ok_and(|count| *count > 0) {
            session.focus_review_selection(rows.max(1), scroll_offset);
        }
        let found = result.as_ref().is_ok_and(|count| *count > 0);
        match result {
            Ok(0) => self.status("no terminal review matches"),
            Ok(count) => self.status(format!(
                "terminal review · {count} match{} · i returns to live output",
                if count == 1 { "" } else { "es" }
            )),
            Err(error) => self.action_failed(format!("invalid terminal search: {error}")),
        }
        found
    }
}
