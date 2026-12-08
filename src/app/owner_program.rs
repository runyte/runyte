// SPDX-License-Identifier: MPL-2.0
//! Programs bound in lists, which read their own keys.
//!
//! The editor's program engine belongs to the pane under the list: it holds
//! that pane's undo group, its submode and what `.` repeats. A list binding
//! touches none of those, so its steps run here instead, each through the
//! list's own dispatch, and after each step this asks who reads the keys now.

use super::*;
use crate::keymap::{
    Binding, BindingTarget,
    cursor::{ProgramCursor, Progress, step_count},
    program::Condition,
};

impl App {
    /// Runs a binding of the open list.
    pub(super) fn run_list_program(&mut self, binding: &Binding) -> Result<()> {
        let Some(list) = self.list.as_ref().map(ListPicker::id) else {
            return Ok(());
        };
        let hook = self
            .keymap
            .named_mode_for(Mode::List, self.list_binding_scope())
            .and_then(|mode| self.keymap.mode_graph()?.after_each(mode));
        let mut cursor = ProgramCursor::with_hook(&binding.program, hook);
        let mut follows = false;
        // The first failure of a step that lets the program go on.
        let mut failure = None;
        while let Some(progress) = cursor.advance() {
            match progress {
                // Reached only while the list the binding started in is open.
                Progress::BodyDone if follows && !cursor.failed() && cursor.begin_hook() => {}
                Progress::BodyDone => break,
                Progress::Condition(condition) => match self.list_condition(&condition) {
                    Some(value) => cursor.resolve_condition(value),
                    None => {
                        self.action_failed(format!("{} is unavailable here", condition.label()));
                        break;
                    }
                },
                Progress::Action(action, options) => {
                    let count = step_count(&action, options, &mut None, None).unwrap_or(1);
                    let target = action.target();
                    let goes_on = target != BindingTarget::Editor(EditorCommand::ListAccept)
                        || self.list_choice_goes_on();
                    if !self.list_step_succeeds(target, count, follows)? {
                        if self.macro_replay_aborted() || !cursor.continue_after_failure() {
                            break;
                        }
                        failure.get_or_insert_with(|| self.status.clone());
                        self.status_error = false;
                    }
                    // A key press approves only what its first action asks.
                    self.plugin_physical_input = false;
                    follows = true;
                    if !goes_on || !self.list_still_reads_keys(list) {
                        break;
                    }
                }
            }
        }
        if let Some(status) = failure {
            self.status = status;
            self.status_error = true;
        }
        Ok(())
    }

    fn list_step_succeeds(
        &mut self,
        target: BindingTarget,
        count: usize,
        follows: bool,
    ) -> Result<bool> {
        let unavailable = self.unavailable_revision;
        self.status_error = false;
        self.sequence_halted = false;
        let refusal = follows
            .then(|| self.refuse_following_list_step(target))
            .flatten();
        if let Some(reason) = refusal {
            self.action_failed(reason);
        } else if !self.refuse_lost_list_selection(target)
            && self.reserve_macro_replay_range_work(count)
        {
            self.run_list_binding(target, count)?;
        } else {
            return Ok(false);
        }
        Ok(!self.status_error && !self.sequence_halted && self.unavailable_revision == unavailable)
    }

    /// Why a step after a binding's first action may not run.
    ///
    /// The frame a person answered is the one the key was pressed over, and
    /// earlier steps have since changed it. Only a first action may approve.
    fn refuse_following_list_step(&self, target: BindingTarget) -> Option<String> {
        let scope = self.list_binding_scope();
        if crate::keymap::admits_scoped_action(scope, Mode::List, target.name()) != Some(target) {
            return Some(format!("{} is unavailable here", target.name()));
        }
        (target == BindingTarget::Editor(EditorCommand::ListAccept)
            && self
                .list_actions
                .iter()
                .any(|action| matches!(action, ListAction::LspTrust { .. })))
        .then(|| {
            format!(
                "{} approves this choice and must be the binding's first step",
                target.name()
            )
        })
    }

    /// Whether a binding goes on once the selected row is accepted. It ends
    /// with a choice that only begins something, and when no row is selected.
    fn list_choice_goes_on(&self) -> bool {
        match self.selected_list_action() {
            Some(
                ListAction::PluginEntry(_)
                | ListAction::PluginLifecycle(_)
                | ListAction::PluginManagerBack
                | ListAction::PluginCommand { .. }
                | ListAction::Macro(_)
                | ListAction::ConfiguredMacro(_)
                | ListAction::SaveMacro(_)
                | ListAction::MacroListBack
                | ListAction::GitNetworkRef(_)
                | ListAction::GitCommit(_)
                | ListAction::CheckoutGitBranch(_)
                | ListAction::WorktreeGitBranch(_),
            )
            | None => false,
            #[cfg(any(unix, windows))]
            Some(ListAction::Workspace(_)) => false,
            Some(ListAction::CodeAction(index)) => self.code_action_is_immediate(index),
            Some(
                ListAction::LspTrust { .. }
                | ListAction::Jump(_)
                | ListAction::OpenPath(_)
                | ListAction::OpenPathAtHeading(..)
                | ListAction::Destination(_)
                | ListAction::SyntaxOutline { .. }
                | ListAction::ActionDetails(_)
                | ListAction::CopyMacro(_)
                | ListAction::TutorialMotionHints(_)
                | ListAction::Indentation(_)
                | ListAction::SettingValue { .. }
                | ListAction::ExplorerSetting { .. },
            ) => true,
        }
    }

    /// The one action pressing a list binding's key would run now. A key that
    /// would run several has no single name.
    pub(super) fn list_binding_action(&self, binding: &Binding) -> Option<BindingTarget> {
        let mut cursor = ProgramCursor::new(&binding.program);
        let mut found = None;
        while let Some(progress) = cursor.advance() {
            match progress {
                Progress::BodyDone => break,
                Progress::Condition(condition) => {
                    cursor.resolve_condition(self.list_condition(&condition)?);
                }
                Progress::Action(..) if found.is_some() => return None,
                Progress::Action(action, _) => found = Some(action.target()),
            }
        }
        found
    }

    /// Whether the next key goes to the list the binding started in.
    fn list_still_reads_keys(&self, list: u64) -> bool {
        !self.should_quit
            && self.workspace_switch.is_none()
            && self.list.as_ref().map(ListPicker::id) == Some(list)
            && self.list_layer_reads_keys()
            && self.list_menu_ui_owner().is_none()
    }

    /// The answer to a list binding's condition, or `None` for one that asks
    /// about the pane under the list.
    fn list_condition(&self, condition: &Condition) -> Option<bool> {
        if !condition.applicable_to(self.list_binding_scope(), Mode::List) {
            return None;
        }
        match condition {
            Condition::RecordingMacro => Some(self.recording_macro.is_some()),
            Condition::RegisterEmpty => Some(self.register_is_empty('"')),
            Condition::ListFilterEmpty => self.list.as_ref().map(|list| list.filter.is_empty()),
            _ => None,
        }
    }
}
