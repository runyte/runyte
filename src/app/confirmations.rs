// SPDX-License-Identifier: MPL-2.0

//! Key handling for the confirmation questions that own input.

// Application-module dependencies:
use super::{
    App, DeletionAuthorization, DeletionMode, FileObservation, GitMutation, GitOperation,
    GitStashConfirmation, KeyStroke, Result, StashMutation,
};

impl App {
    pub(super) fn handle_fs_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.fs_confirmation_step(self.confirmation_action(key))
    }

    /// Runs one action of the filesystem confirmation.
    pub(super) fn fs_confirmation_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        use crate::keymap::ui::Action;
        match action {
            Some(Action::Cancel) => {
                self.fs_confirmation = None;
                self.status("filesystem plan cancelled");
            }
            Some(Action::Accept) => self.apply_fs_confirmation(DeletionMode::Trash),
            Some(Action::AcceptPermanent) => self.apply_fs_confirmation(DeletionMode::Permanent),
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
            _ => {}
        }
        Ok(())
    }

    pub(super) fn handle_directory_reload_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.directory_reload_step(self.confirmation_action(key))
    }

    /// Runs one action of this confirmation.
    pub(super) fn directory_reload_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        match action {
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

    pub(super) fn handle_git_discard_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.git_discard_step(self.confirmation_action(key))
    }

    /// Runs one action of this confirmation.
    pub(super) fn git_discard_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        match action {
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

    pub(super) fn handle_branch_deletion_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.branch_deletion_input(self.confirmation_action(key), Some(key))
    }

    /// Runs one action of this typed confirmation. A step brings no key, so
    /// it types nothing: the name is typed, never a step, and accepting
    /// still requires it.
    pub(super) fn branch_deletion_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        self.branch_deletion_input(action, None)
    }

    fn branch_deletion_input(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
        key: Option<KeyStroke>,
    ) -> Result<()> {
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

    pub(super) fn handle_branch_switch_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.branch_switch_input(self.confirmation_action(key), Some(key))
    }

    /// Runs one action of this typed confirmation. A step brings no key, so
    /// it types nothing: the name is typed, never a step, and accepting
    /// still requires it.
    pub(super) fn branch_switch_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        self.branch_switch_input(action, None)
    }

    fn branch_switch_input(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
        key: Option<KeyStroke>,
    ) -> Result<()> {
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

    pub(super) fn handle_pull_rebase_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.pull_rebase_step(self.confirmation_action(key))
    }

    /// Runs one action of the pull-rebase confirmation.
    pub(super) fn pull_rebase_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        let cancelled = match action {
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

    pub(super) fn handle_worktree_removal_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.worktree_removal_input(self.confirmation_action(key), Some(key))
    }

    /// Runs one action of this typed confirmation. A step brings no key, so
    /// it types nothing: the name is typed, never a step, and accepting
    /// still requires it.
    pub(super) fn worktree_removal_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        self.worktree_removal_input(action, None)
    }

    fn worktree_removal_input(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
        key: Option<KeyStroke>,
    ) -> Result<()> {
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

    pub(super) fn handle_buffer_discard_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.buffer_discard_step(self.confirmation_action(key))
    }

    /// Runs one action of the buffer discard confirmation.
    pub(super) fn buffer_discard_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        match action {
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

    pub(super) fn handle_file_reload_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.file_reload_step(self.confirmation_action(key))
    }

    /// Runs one action of this confirmation.
    pub(super) fn file_reload_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        match action {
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
                        self.set_file_reload_confirmation(confirmation);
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

    pub(super) fn handle_git_stash_confirmation(&mut self, key: KeyStroke) -> Result<()> {
        self.git_stash_step(self.confirmation_action(key))
    }

    /// Runs one action of the stash confirmation.
    pub(super) fn git_stash_step(
        &mut self,
        action: Option<crate::keymap::ui::Action>,
    ) -> Result<()> {
        match action {
            Some(crate::keymap::ui::Action::Cancel) => {
                self.git_stash_confirmation = None;
                self.status("stash action cancelled");
            }
            Some(crate::keymap::ui::Action::Accept) => {
                let Some(confirmation) = self.git_stash_confirmation.take() else {
                    return Ok(());
                };
                let GitStashConfirmation {
                    repository: expected_repository,
                    mutation,
                    ..
                } = confirmation;
                let Some(repository) = self.git.repository().cloned() else {
                    return Ok(());
                };
                if repository != expected_repository {
                    self.action_failed(
                        "stash confirmation belongs to a different repository; retry",
                    );
                    return Ok(());
                }
                let action = match mutation {
                    StashMutation::Create { .. } => "create a stash",
                    StashMutation::Apply { .. } => "apply a stash",
                    StashMutation::Drop { .. } => "drop a stash",
                };
                if !matches!(mutation, StashMutation::Drop { .. })
                    && !self.repository_buffers_clean(&repository, action)
                {
                    return Ok(());
                }
                let mut refresh = self.git_refresh_spec(&repository);
                refresh.stashes = true;
                let _ = self.request_git(GitOperation::Mutate {
                    repository,
                    mutation: GitMutation::Stash(mutation),
                    refresh,
                });
            }
            _ => {}
        }
        Ok(())
    }
}

fn edit_confirmation_text(
    input: &mut String,
    cursor: &mut usize,
    action: Option<crate::keymap::ui::Action>,
    key: Option<KeyStroke>,
) {
    use crate::keymap::ui::Action;
    let mut characters = input.chars().collect::<Vec<_>>();
    *cursor = (*cursor).min(characters.len());
    match (action, key.and_then(crate::keymap::ui::typed_character)) {
        (None, Some(character)) => {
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
