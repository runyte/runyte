// SPDX-License-Identifier: MPL-2.0
//! Programs bound in lists and merge reviews, which read their own keys.
//!
//! The editor's program engine belongs to the pane under them: it holds that
//! pane's undo group, its submode and what `.` repeats. A binding of a list or
//! a review touches none of those, so its steps run here instead, each through
//! its owner's dispatch, and after each step this asks who reads the keys now.
//! Once that is the editor, it runs the rest.

use super::*;
use crate::keymap::{
    Binding, BindingTarget,
    cursor::{ProgramCursor, Progress, step_count},
    mode_graph::ModeId,
    program::{Condition, Program, Step},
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
        self.run_owner_program(Owner::List, binding, None)
    }

    /// Runs a binding of several keys typed at the list `instance`, whose
    /// rows were `rows` at its first key: a step in a list only while that
    /// same list reads keys, and a step that acts on the selected row only
    /// while its rows are those, so that it never acts on a row the person
    /// did not see. Once the list closes, the rest run in the editor, as for
    /// a binding of one key.
    pub(super) fn run_typed_list_program(
        &mut self,
        binding: &Binding,
        instance: super::control_input::ControlInstance,
        rows: u64,
    ) -> Result<()> {
        self.run_owner_program(Owner::List, binding, Some((instance, rows)))
    }

    /// Runs a binding of the open merge review.
    pub(super) fn run_merge_program(&mut self, binding: &Binding) -> Result<()> {
        self.run_owner_program(Owner::Review, binding, None)
    }

    fn run_owner_program(
        &mut self,
        owner: Owner,
        binding: &Binding,
        typed: Option<(super::control_input::ControlInstance, u64)>,
    ) -> Result<()> {
        let list = self.list.as_ref().map(ListPicker::id);
        let mode = self.owner_mode(owner);
        let hook = mode.and_then(|mode| self.keymap.mode_graph()?.after_each(mode));
        let mut cursor = ProgramCursor::with_hook(&binding.program, hook);
        let mut follows = false;
        // An action ran that is not part of typing a filter.
        let mut acted = false;
        // The first failure of a step that lets the program go on.
        let mut failure = None;
        while let Some(progress) = cursor.advance() {
            match progress {
                // Reached only while what the binding started in is open.
                Progress::BodyDone
                    if acted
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
                    if let Some((_, rows)) = typed
                        && super::language_workflows::acts_on_list_selection(target)
                        && rows != self.list_rows()
                    {
                        self.action_failed(
                            "the list changed while the keys were typed; choose again",
                        );
                        break;
                    }
                    let mut goes_on = self.owner_step_goes_on(owner, target);
                    let grants = owner == Owner::List
                        && target == BindingTarget::Editor(EditorCommand::ListAccept)
                        && matches!(
                            self.selected_list_action(),
                            Some(ListAction::LspTrust { allowed: true, .. })
                        );
                    let asked = self.list.as_ref().map(ListPicker::id);
                    let succeeded = self.owner_step_succeeds(owner, target, count, follows)?;
                    // Giving a language server permission ends the binding, as
                    // approving does at every other control, also when the
                    // step counts as failed because the language server
                    // manager then refused work. The grant answered the list;
                    // a refused accept leaves it open and grants nothing.
                    // Keeping it off goes on.
                    if grants
                        && self.lsp_workspace_allowed
                        && self.list.as_ref().map(ListPicker::id) != asked
                    {
                        goes_on = false;
                    }
                    if !succeeded {
                        if self.macro_replay_aborted() || !cursor.continue_after_failure() {
                            break;
                        }
                        failure.get_or_insert_with(|| self.status.clone());
                        self.status_error = false;
                    }
                    // A key press approves only what its first action asks.
                    self.plugin_physical_input = false;
                    follows = true;
                    acted |= !matches!(
                        target,
                        BindingTarget::Editor(
                            EditorCommand::ListBackspace | EditorCommand::ListClearFilter
                        )
                    );
                    if goes_on && self.owner_reads_keys(owner, list) {
                        // A list that reads keys runs the rest only if it is
                        // the one the keys were typed at.
                        if let Some((instance, _)) = typed
                            && self.control_instance(super::control_input::Surface::List, None)
                                != instance
                        {
                            break;
                        }
                        continue;
                    }
                    if goes_on
                        && self.editor_reads_keys()
                        && let Some(rest) = cursor.rest()
                    {
                        self.continue_in_editor(&rest, binding)?;
                    }
                    break;
                }
            }
        }
        if let Some(status) = failure
            && self.prompt_continuation.is_none()
            && self.grammar.awaiting_character().is_none()
        {
            self.status = status;
            self.status_error = true;
        }
        Ok(())
    }

    /// Runs the steps left of a binding whose list or review has closed.
    fn continue_in_editor(&mut self, rest: &Program, binding: &Binding) -> Result<()> {
        // Nothing an earlier binding left pending resumes here.
        self.reset_program_input();
        let intent = self
            .grammar
            .continue_program(rest, binding.description.clone())?;
        let output = GrammarOutput {
            intents: intent.into_iter().collect(),
            ..Default::default()
        };
        self.run_editor_program(output, None, Some(&binding.description), false)
            .map(|_| ())
    }

    /// The action about to run, if it continues a list or review binding and
    /// is impossible in what that opened. Loading could only check it against
    /// an ordinary text buffer.
    pub(super) fn refused_continued_step(&self, intent: &EditorIntent) -> Option<BindingTarget> {
        if matches!(intent, EditorIntent::EvaluateCondition(_)) {
            return None;
        }
        let target = self.grammar.continued_step()?;
        let scope = self.key_binding_scope();
        let modes = match target.id() {
            CommandId::Editor(EditorCommand::ModeEnter) => return None,
            CommandId::Editor(command) => command.action_policy().global_binding_modes,
            CommandId::Colon(command) => command.action_policy().global_binding_modes,
            CommandId::Plugin(_) | CommandId::PluginName(_) => return Some(target),
        };
        let admitted = |mode: Mode| {
            modes.contains(&mode)
                || crate::keymap::admits_scoped_action(scope, mode, target.name()) == Some(target)
        };
        // A temporary mode ends before the action does.
        let returns = self.line_select.as_ref().map(|origin| origin.mode);
        (!crate::keymap::admission::admits(scope, target)
            || !(admitted(self.mode) || returns.is_some_and(admitted)))
        .then_some(target)
    }

    /// Whether the next key goes to the editor.
    pub(super) fn editor_reads_keys(&self) -> bool {
        !self.should_quit
            && self.workspace_switch.is_none()
            && !self.has_input_overlay()
            && self.jump.is_none()
            && !self.session_inventory_open()
            && !self.session_directory_chooser_open()
            && !matches!(self.mode, Mode::Command | Mode::List)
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
            Owner::List => self.list_step_approves(target),
            Owner::Review => self.approves_merge(target),
        };
        approves.then(|| {
            format!(
                "{} approves this choice and must be the binding's first step",
                target.name()
            )
        })
    }

    /// Whether `target` approves at the open list: accepting a row of the
    /// language server permission list grants or refuses it with no
    /// further question. Only ever a first step.
    fn list_step_approves(&self, target: BindingTarget) -> bool {
        target == BindingTarget::Editor(EditorCommand::ListAccept)
            && self
                .list_actions
                .iter()
                .any(|action| matches!(action, ListAction::LspTrust { .. }))
    }

    /// Whether `binding`'s first step approves or decides at the open list:
    /// it accepts a language server permission or a plugin lifecycle row. A
    /// held key does not complete such a binding of several keys.
    pub(super) fn list_binding_approves(&self, binding: &Binding) -> bool {
        self.list_binding_first_action(binding)
            .is_some_and(|target| self.list_step_approves(target))
            || self.list_binding_first_action(binding)
                == Some(BindingTarget::Editor(EditorCommand::ListAccept))
                && matches!(
                    self.selected_list_action(),
                    Some(ListAction::PluginLifecycle(_))
                )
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
                | ListAction::WorktreeGitBranch(_)
                | ListAction::ReviewComparison(_)
                | ListAction::ReviewWorktree(_),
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
                | ListAction::ReviewTerminal(_)
                | ListAction::FeedbackRecipient(_)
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

    /// The first action it would run now, whatever follows.
    pub(super) fn list_binding_first_action(&self, binding: &Binding) -> Option<BindingTarget> {
        self.owner_binding_first_action(Owner::List, binding)
    }

    fn owner_binding_first_action(&self, owner: Owner, binding: &Binding) -> Option<BindingTarget> {
        let mut cursor = ProgramCursor::new(&binding.program);
        loop {
            match cursor.advance()? {
                Progress::BodyDone => return None,
                Progress::Condition(condition) => {
                    cursor.resolve_condition(self.owner_condition(owner, &condition)?);
                }
                Progress::Action(action, _) => return Some(action.target()),
            }
        }
    }

    /// Whether `key` would approve the open merge review.
    pub(super) fn merge_review_key_approves(&self, key: KeyStroke) -> bool {
        // Only a first action can.
        self.merge_review_reads_keys()
            && self
                .merge_review_binding(key)
                .and_then(|binding| self.owner_binding_first_action(Owner::Review, binding))
                .is_some_and(|target| self.approves_merge(target))
    }

    /// Whether `key` could choose a row of the open list that decides
    /// something, at any step or in the list's completion program.
    pub(super) fn list_key_decides(&self, key: KeyStroke) -> bool {
        let decides = |action: &ListAction| matches!(action, ListAction::PluginLifecycle(_));
        if !self.list_input_active() || !self.list_actions.iter().any(decides) {
            return false;
        }
        let Some(binding) = self.list_key_binding(key) else {
            return false;
        };
        let accept = BindingTarget::Editor(EditorCommand::ListAccept);
        if self.list_binding_first_action(binding) == Some(accept) {
            // The row chosen ends the binding.
            return self.selected_list_action().as_ref().is_some_and(decides);
        }
        let hook = self
            .owner_mode(Owner::List)
            .and_then(|mode| self.keymap.mode_graph()?.after_each(mode));
        binding
            .program
            .iter()
            .chain(hook.into_iter().flat_map(Program::iter))
            .any(|action| action.target() == accept)
    }

    /// The one action pressing a merge review binding's key would run now.
    pub(super) fn merge_binding_action(&self, binding: &Binding) -> Option<BindingTarget> {
        self.owner_binding_action(Owner::Review, binding)
    }

    fn owner_binding_action(&self, owner: Owner, binding: &Binding) -> Option<BindingTarget> {
        // Nearly every binding, and this is asked for each of them to draw a list.
        if let [Step::Action(action) | Step::ActionWithOptions { action, .. }] =
            binding.program.steps()
        {
            return Some(action.target());
        }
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
