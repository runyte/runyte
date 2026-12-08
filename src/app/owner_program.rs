// SPDX-License-Identifier: MPL-2.0
//! Programs bound in lists and merge reviews, which read their own keys.
//!
//! The editor's program engine belongs to the pane under them: it holds that
//! pane's undo group, its submode and what `.` repeats. A binding of a list or
//! a review touches none of those, so its steps run here instead, each through
//! its owner's dispatch, and after each step this asks who reads the keys now.

use super::*;
use crate::keymap::{
    Binding, BindingTarget,
    cursor::{ProgramCursor, Progress, step_count},
    mode_graph::ModeId,
    program::Condition,
};

/// Whose binding runs. The parts of a merge review are one owner.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Owner {
    List,
    Review,
}

impl App {
    /// Runs a binding of the open list.
    pub(super) fn run_list_program(&mut self, binding: &Binding) -> Result<()> {
        self.run_owner_program(Owner::List, binding)
    }

    /// Runs a binding of the open merge review.
    pub(super) fn run_merge_program(&mut self, binding: &Binding) -> Result<()> {
        self.run_owner_program(Owner::Review, binding)
    }

    fn run_owner_program(&mut self, owner: Owner, binding: &Binding) -> Result<()> {
        let list = self.list.as_ref().map(ListPicker::id);
        let mode = self.owner_mode(owner);
        let hook = mode.and_then(|mode| self.keymap.mode_graph()?.after_each(mode));
        let mut cursor = ProgramCursor::with_hook(&binding.program, hook);
        let mut follows = false;
        // The first failure of a step that lets the program go on.
        let mut failure = None;
        while let Some(progress) = cursor.advance() {
            match progress {
                // Reached only while what the binding started in is open.
                Progress::BodyDone
                    if follows
                        && !cursor.failed()
                        && self.owner_mode(owner) == mode
                        && cursor.begin_hook() => {}
                Progress::BodyDone => break,
                Progress::Condition(condition) => match self.owner_condition(owner, &condition) {
                    Some(value) => cursor.resolve_condition(value),
                    None => {
                        self.action_failed(format!("{} is unavailable here", condition.label()));
                        break;
                    }
                },
                Progress::Action(action, options) => {
                    let count = step_count(&action, options, &mut None, None).unwrap_or(1);
                    let target = action.target();
                    let goes_on = self.owner_step_goes_on(owner, target);
                    if !self.owner_step_succeeds(owner, target, count, follows)? {
                        if self.macro_replay_aborted() || !cursor.continue_after_failure() {
                            break;
                        }
                        failure.get_or_insert_with(|| self.status.clone());
                        self.status_error = false;
                    }
                    // A key press approves only what its first action asks.
                    self.plugin_physical_input = false;
                    follows = true;
                    if !goes_on || !self.owner_reads_keys(owner, list) {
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

    /// The table the next key of `owner` is looked up in.
    fn owner_mode(&self, owner: Owner) -> Option<ModeId> {
        match owner {
            Owner::List => self
                .keymap
                .named_mode_for(Mode::List, self.list_binding_scope()),
            Owner::Review => self
                .keymap
                .named_mode_for(Mode::Normal, self.merge_scope()?),
        }
    }

    fn owner_step_succeeds(
        &mut self,
        owner: Owner,
        target: BindingTarget,
        count: usize,
        follows: bool,
    ) -> Result<bool> {
        let unavailable = self.unavailable_revision;
        self.status_error = false;
        self.sequence_halted = false;
        let refusal = follows
            .then(|| self.refuse_following_step(owner, target))
            .flatten();
        if let Some(reason) = refusal {
            self.action_failed(reason);
            return Ok(false);
        }
        if !self.reserve_macro_replay_range_work(count) {
            return Ok(false);
        }
        match owner {
            Owner::List if self.refuse_lost_list_selection(target) => return Ok(false),
            Owner::List => self.run_list_binding(target, count)?,
            Owner::Review if !self.run_merge_step(target, count) => return Ok(false),
            Owner::Review => {}
        }
        Ok(!self.status_error && !self.sequence_halted && self.unavailable_revision == unavailable)
    }

    /// Why a step after a binding's first action may not run.
    ///
    /// The frame a person answered is the one the key was pressed over, and
    /// earlier steps have since changed it. Only a first action may approve.
    fn refuse_following_step(&self, owner: Owner, target: BindingTarget) -> Option<String> {
        let (scope, mode) = match owner {
            Owner::List => (self.list_binding_scope(), Mode::List),
            Owner::Review => (self.merge_scope()?, Mode::Normal),
        };
        if crate::keymap::admits_scoped_action(scope, mode, target.name()) != Some(target)
            || (owner == Owner::Review && !crate::keymap::admission::reviews_merge(target))
        {
            return Some(format!("{} is unavailable here", target.name()));
        }
        let approves = match owner {
            Owner::List => {
                target == BindingTarget::Editor(EditorCommand::ListAccept)
                    && self
                        .list_actions
                        .iter()
                        .any(|action| matches!(action, ListAction::LspTrust { .. }))
            }
            Owner::Review => self.approves_merge(target),
        };
        approves.then(|| {
            format!(
                "{} approves this choice and must be the binding's first step",
                target.name()
            )
        })
    }

    fn approves_merge(&self, target: BindingTarget) -> bool {
        match target {
            BindingTarget::Editor(EditorCommand::MergeReviewApprove) => true,
            BindingTarget::Editor(EditorCommand::MergeReviewEnter) => self
                .merge_ui
                .review
                .as_ref()
                .is_some_and(git_merge_review::MergeReview::approval_focused),
            _ => false,
        }
    }

    /// Whether a binding goes on once `target` has run, whoever then reads the
    /// keys. It ends with what only begins something, such as a merge.
    fn owner_step_goes_on(&self, owner: Owner, target: BindingTarget) -> bool {
        match owner {
            Owner::List => {
                target != BindingTarget::Editor(EditorCommand::ListAccept)
                    || self.list_choice_goes_on()
            }
            Owner::Review => !self.approves_merge(target),
        }
    }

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
        self.owner_binding_action(Owner::List, binding)
    }

    /// The same for a merge review binding's key.
    pub(super) fn merge_binding_action(&self, binding: &Binding) -> Option<BindingTarget> {
        self.owner_binding_action(Owner::Review, binding)
    }

    fn owner_binding_action(&self, owner: Owner, binding: &Binding) -> Option<BindingTarget> {
        let mut cursor = ProgramCursor::new(&binding.program);
        let mut found = None;
        while let Some(progress) = cursor.advance() {
            match progress {
                Progress::BodyDone => break,
                Progress::Condition(condition) => {
                    cursor.resolve_condition(self.owner_condition(owner, &condition)?);
                }
                Progress::Action(..) if found.is_some() => return None,
                Progress::Action(action, _) => found = Some(action.target()),
            }
        }
        found
    }

    /// Whether the next key goes where the binding's did: to the same list, or
    /// to the merge review.
    fn owner_reads_keys(&self, owner: Owner, list: Option<u64>) -> bool {
        !self.should_quit
            && self.workspace_switch.is_none()
            && match owner {
                Owner::List => {
                    self.list.as_ref().map(ListPicker::id) == list
                        && self.list_layer_reads_keys()
                        && self.list_menu_ui_owner().is_none()
                }
                Owner::Review => self.merge_ui.review.is_some(),
            }
    }

    /// The answer to a condition, or `None` for one that asks about the pane
    /// underneath.
    fn owner_condition(&self, owner: Owner, condition: &Condition) -> Option<bool> {
        match condition {
            Condition::RecordingMacro => Some(self.recording_macro.is_some()),
            Condition::RegisterEmpty => Some(self.register_is_empty('"')),
            Condition::ListFilterEmpty if owner == Owner::List => {
                self.list.as_ref().map(|list| list.filter.is_empty())
            }
            _ => None,
        }
    }
}
