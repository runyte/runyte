// SPDX-License-Identifier: MPL-2.0
//! Abstract execution of programs after effective lookup has been constructed.
use super::{
    actions::Action,
    mode_graph::{EditingRole, ModeId},
    program::{Condition, Program, Step},
    *,
};
use crate::command::{
    ColonCommand as CC, CommandId, EditorCommand as C, InvocationParameters as P,
    descriptor::ActionEffect,
};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct CommandReturn {
    role: Mode,
    origin: ModeId,
    entry: ModeId,
    fresh: bool,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct State {
    kind: usize,
    mode: ModeId,
    temporary: Option<(Mode, ModeId)>,
    command_return: Option<CommandReturn>,
    tree_return: Option<(usize, ModeId)>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct CountState {
    body_action: bool,
    /// A step of the binding failed and let it go on, which leaves out its hook.
    failed: bool,
    pending: bool,
    original: Option<bool>,
}
impl CountState {
    fn entry(inherits_count: bool, state: State) -> Vec<(State, Self)> {
        if inherits_count {
            [false, true]
                .into_iter()
                .map(|present| {
                    (
                        state,
                        Self {
                            pending: true,
                            body_action: false,
                            failed: false,
                            original: Some(present),
                        },
                    )
                })
                .collect()
        } else {
            vec![(
                state,
                Self {
                    pending: true,
                    body_action: false,
                    failed: false,
                    original: None,
                },
            )]
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct HookInput {
    mode: ModeId,
    owner: BindingScope,
    configured: bool,
    /// Whether a list or a merge review runs the binding, which decides
    /// whether a step it refuses is an error.
    owned_start: bool,
    retain_static_output: bool,
    states: Vec<(State, CountState)>,
}

/// The growing sets a program read, one bit per buffer type.
#[derive(Clone, Copy, Debug, Default)]
struct Reads {
    destinations: u64,
    history: u64,
}
impl Reads {
    fn bit(kind: usize) -> u64 {
        // Sharing a bit can only repeat work.
        1 << (kind % 64)
    }
    fn is_empty(self) -> bool {
        self.destinations == 0 && self.history == 0
    }
    fn and(self, other: Self) -> Self {
        Self {
            destinations: self.destinations | other.destinations,
            history: self.history | other.history,
        }
    }
}

/// When a program was followed, and what its result depends on. Until one of
/// those sets grows, following it again gives the same result.
#[derive(Clone, Copy, Debug)]
struct Followed {
    at: usize,
    reads: Reads,
}

type HookResult = Result<Vec<(State, CountState)>, String>;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Failure {
    pub binding: usize,
    pub start: ModeId,
    pub kind: String,
    pub reason: String,
    /// The analysis gave up in `start`, so it says nothing about any one key.
    pub too_large: bool,
}
impl Failure {
    /// Whether a step of the mode's `after-each` failed, or the program is too
    /// long with it.
    pub fn in_hook(&self) -> bool {
        !self.too_large
            && (self.reason.starts_with("step after-each.") || !self.reason.starts_with("step "))
    }
    pub fn message(&self, map: &Keymap) -> String {
        if self.too_large {
            return format!(
                "mode {:?} {}",
                map.mode_graph().unwrap().get(self.start).unwrap().name(),
                self.reason
            );
        }
        format!(
            "buffer type {:?}, mode {:?}, key {:?}: {}",
            self.kind,
            map.mode_graph().unwrap().get(self.start).unwrap().name(),
            map.bindings[self.binding].sequence.to_string(),
            self.reason
        )
    }
    pub fn violation(&self, map: &Keymap) -> validate::Violation {
        validate::Violation {
            named_mode: Some(self.start),
            kind: validate::ViolationKind::InvalidProgram,
            mode: map
                .mode_graph()
                .unwrap()
                .editing_role(&self.kind, self.start)
                .unwrap()
                .editing_mode(),
            scope: map.bindings[self.binding].scope,
            sequences: vec![map.bindings[self.binding].sequence.clone()],
            message: self.message(map),
        }
    }
}
struct Analysis<'a> {
    map: &'a Keymap,
    admitted: std::sync::Arc<AdmissionInventory>,
    kinds: Vec<&'a str>,
    destinations: Vec<Vec<ModeId>>,
    work: usize,
    work_limit: usize,
    owner: BindingScope,
    configured: bool,
    history: BTreeSet<State>,
    changed_history: HashSet<usize>,
    observed: Vec<State>,
    destinations_changed: bool,
    /// Counts the additions to `destinations` and `history`.
    additions: usize,
    /// The last addition to each set, by buffer type.
    destinations_grew: Vec<usize>,
    history_grew: Vec<usize>,
    /// What the program being followed has read of them.
    reads: std::cell::Cell<Reads>,
    retain_static_output: bool,
    /// The binding is one action, which a merge review accepts and ignores
    /// when it is not one of its own.
    plain: bool,
    /// The binding belongs to a list or merge review.
    owned_start: bool,
    /// The mode whose `after-each` follows the step being checked, the last of
    /// its binding.
    hook_mode: Option<ModeId>,
    memoize: bool,
}
/// The states an analysis may go through. The Vim preset needs about 375,000,
/// and a mode that inherits all its Normal keys about 130,000 more.
pub(super) const MAX_WORK: usize = 2_000_000;

impl Analysis<'_> {
    fn graph(&self) -> &mode_graph::ModeGraph {
        self.map.mode_graph().unwrap()
    }
    fn role(&self, s: State) -> Mode {
        if matches!(
            self.graph().get(s.mode).unwrap().name(),
            "list" | "session-manager"
        ) {
            return Mode::List;
        }
        self.graph()
            .editing_role(self.kinds[s.kind], s.mode)
            .unwrap()
            .editing_mode()
    }
    fn scope(&self, s: State) -> BindingScope {
        if self.graph().get(s.mode).unwrap().name() == "session-manager" {
            return BindingScope::SessionManager;
        }
        BindingScope::ALL
            .iter()
            .copied()
            .find(|scope| named::buffer_type(*scope) == self.kinds[s.kind])
            .unwrap_or(BindingScope::Global)
    }
    /// Whether a list or a merge review runs the binding in this state.
    fn owned(&self, s: State) -> bool {
        self.role(s) == Mode::List || self.reviews(s)
    }
    fn reviews(&self, s: State) -> bool {
        self.owner.is_merge_review() && self.scope(s).is_merge_review()
    }
    /// How a message names the list or merge review of `s`.
    fn owner_name(&self, s: State) -> &'static str {
        if self.role(s) == Mode::List {
            actions::list_name(self.scope(s))
        } else {
            self.scope(s).name()
        }
    }
    /// Where a step was impossible. A list or review binding that may have
    /// closed its owner is checked in a text buffer, whatever opens.
    fn place(&self, s: State, otherwise: &str) -> String {
        if self.owned(s) {
            self.owner_name(s).into()
        } else if self.owned_start && self.kinds[s.kind] == "text" {
            let mode = actions::mode_name(self.role(s));
            let (first, rest) = mode.split_at(1);
            format!(
                "an ordinary text buffer in {}{rest}",
                first.to_ascii_uppercase()
            )
        } else {
            otherwise.into()
        }
    }
    fn plain_state(&self, buffer_type: &str) -> Option<State> {
        Some(State {
            kind: self.kinds.iter().position(|kind| *kind == buffer_type)?,
            mode: self.graph().role_mode(buffer_type, EditingRole::Normal)?,
            temporary: None,
            command_return: None,
            tree_return: None,
        })
    }
    /// The parts of a merge review an action can leave open, and a text buffer
    /// where it can close the review.
    fn review_parts(&self, s: State, command: C) -> Vec<State> {
        let detail = self.scope(s) == BindingScope::GitMergeDetail;
        let moves = matches!(
            command,
            C::MergeReviewNext | C::MergeReviewPrevious | C::MergeReviewLeft | C::MergeReviewRight
        );
        let parts: &[BindingScope] = match command {
            _ if moves && detail => &[BindingScope::GitMergeDetail],
            _ if moves => &[BindingScope::GitMergeReview, BindingScope::GitMergeInput],
            C::MergeReviewEnter | C::MergeReviewBack if detail => {
                &[BindingScope::GitMergeReview, BindingScope::GitMergeInput]
            }
            C::MergeReviewEnter => &[
                BindingScope::GitMergeReview,
                BindingScope::GitMergeInput,
                BindingScope::GitMergeDetail,
            ],
            _ => &[],
        };
        let closes = matches!(
            command,
            C::MergeReviewCancel | C::MergeReviewBack | C::MergeReviewEnter
        );
        parts
            .iter()
            .map(|scope| scope.name())
            .chain(closes.then_some("text"))
            .filter_map(|kind| self.plain_state(kind))
            .collect()
    }
    fn enter(&self, mut s: State, name: &str, temporary: bool) -> Result<State, String> {
        if self.role(s) == Mode::List {
            return Err("UI list modes cannot enter editor modes".into());
        }
        let destination = self
            .graph()
            .entry_mode(self.kinds[s.kind], name)
            .ok_or_else(|| format!("mode-enter role {name:?} is unavailable"))?;
        s.temporary = if temporary {
            s.temporary.or(Some((self.role(s), s.mode)))
        } else {
            None
        };
        s.mode = destination;
        Ok(s)
    }
    fn finish_command(&self, mut state: State) -> State {
        let Some(mut frame) = state.command_return else {
            return state;
        };
        if frame.fresh {
            frame.fresh = false;
            state.command_return = Some(frame);
            return state;
        }
        let kind = self.kinds[state.kind];
        let root = EditingRole::ALL
            .into_iter()
            .any(|role| self.graph().role_mode(kind, role) == Some(state.mode));
        if self.role(state) == Mode::Select {
            return state;
        }
        if state.mode == frame.entry
            || root
            || matches!(self.role(state), Mode::Insert | Mode::Replace)
        {
            state.command_return = None;
            if !matches!(self.role(state), Mode::Insert | Mode::Replace) {
                state.mode = frame.origin;
                state.temporary = None;
            }
        }
        state
    }

    fn restore_temporary(&self, mut state: State) -> State {
        let Some((editing, name)) = state.temporary.take() else {
            return state;
        };
        let role = EditingRole::ALL
            .into_iter()
            .find(|role| role.editing_mode() == editing)
            .unwrap_or(EditingRole::Normal);
        let kind = self.kinds[state.kind];
        let available = self.graph().role_mode(kind, role);
        let effective = if available.is_some() {
            role
        } else {
            EditingRole::Normal
        };
        state.mode =
            if available.is_some() && self.graph().editing_role(kind, name) == Some(effective) {
                name
            } else {
                self.graph().role_mode(kind, effective).unwrap()
            };
        state
    }
    fn destination(&self, source: State, kind: usize, mode: ModeId, may_reuse: bool) -> Vec<State> {
        let output = State {
            kind,
            mode,
            temporary: None,
            command_return: None,
            tree_return: None,
        };
        let mut states = vec![output];
        // Only an origin surviving dispatch can survive reopening the same
        // view. Creating a new destination always ends the gesture.
        if may_reuse
            && kind == source.kind
            && (source.temporary.is_some() || source.command_return.is_some())
        {
            states.push(State {
                temporary: source.temporary,
                command_return: source.command_return,
                ..output
            });
        }
        states
    }
    fn dynamic_destination(&self, state: State, follow: bool) -> Vec<State> {
        // At a terminal step these plain destinations have already been
        // seeded and carry no lifetime state. Only the retained source can
        // introduce further work; a tail still needs every destination.
        let mut outputs = if follow {
            self.dynamic(state, false)
        } else {
            Vec::new()
        };
        if state.temporary.is_some() || state.command_return.is_some() {
            outputs.push(state);
        }
        outputs
    }
    fn read(&self, reads: Reads) {
        self.reads.set(self.reads.get().and(reads));
    }
    fn still_holds(&self, followed: Followed) -> bool {
        let grew = |grew: &[usize], read: u64| {
            read != 0
                && grew
                    .iter()
                    .enumerate()
                    .any(|(kind, &at)| at > followed.at && read & Reads::bit(kind) != 0)
        };
        !grew(&self.destinations_grew, followed.reads.destinations)
            && !grew(&self.history_grew, followed.reads.history)
    }
    fn dynamic(&self, s: State, same_kind: bool) -> Vec<State> {
        self.read(Reads {
            destinations: if same_kind { Reads::bit(s.kind) } else { !0 },
            history: 0,
        });
        let command_return = s.command_return.filter(|_| same_kind);
        // An `after-each` runs only where its own mode stays active. The other
        // destinations end the key there, and they are all known already.
        let wanted = |mode: ModeId| {
            command_return.is_some() || self.hook_mode.is_none_or(|hook| hook == mode)
        };
        self.destinations
            .iter()
            .enumerate()
            .filter(|(kind, _)| !same_kind || *kind == s.kind)
            .flat_map(|(kind, modes)| {
                modes
                    .iter()
                    .filter(|&&mode| wanted(mode))
                    .map(move |&mode| State {
                        kind,
                        mode,
                        temporary: None,
                        command_return,
                        tree_return: None,
                    })
            })
            .collect()
    }
    fn step(
        &self,
        action: &Action,
        state: State,
        follow: bool,
        counted: Option<bool>,
    ) -> Result<Vec<State>, String> {
        let boundary = matches!(
            action.target().id(),
            CommandId::Editor(C::MoveFileStart | C::MoveFileEnd)
        );
        if boundary && let Some(counted) = counted {
            return self.step_path(action, state, follow, counted);
        }
        let mut outputs = self.step_path(action, state, follow, false)?;
        if state.temporary.is_some()
            && matches!(
                action.target().id(),
                CommandId::Editor(C::MoveFileStart | C::MoveFileEnd)
            )
        {
            outputs.extend(self.step_path(action, state, follow, true)?);
        }
        Ok(outputs)
    }
    /// The state an action runs in: many end a temporary mode first.
    fn settle_temporary(&self, action: &Action, mut s: State, counted_boundary: bool) -> State {
        let target = action.target();
        if let CommandId::Editor(command) = target.id() {
            let early_tree = matches!(command, C::FocusDirectoryTree | C::ToggleDirectoryTree)
                || (self.scope(s) == BindingScope::DirectoryTree
                    && !admission::TREE_PASSES.contains(&command));
            let default_invocation = target.invocation().ok();
            let parameters = match action {
                Action::Invocation(invocation) => Some(invocation.parameters()),
                _ => default_invocation
                    .as_ref()
                    .map(|invocation| invocation.parameters()),
            };
            let direct_invocation = !command
                .supplied_argument()
                .is_some_and(|arg| arg.replaces_prompt())
                && parameters.is_some_and(|parameters| match parameters {
                    P::None => false,
                    P::OptionalText(None) => command != C::OpenThemeSettings,
                    P::OptionalPath(None) => !matches!(
                        command,
                        C::Save
                            | C::SplitVertical
                            | C::SplitHorizontal
                            | C::OpenWorkingDirectoryExplorer
                    ),
                    P::Help(crate::command::HelpInvocation::ActiveView) => false,
                    _ => true,
                });
            let early_merge = matches!(
                command,
                C::MergeBranch
                    | C::OpenGitConflicts
                    | C::OpenGitConflict
                    | C::ContinueMerge
                    | C::AbortMerge
                    | C::NextConflict
                    | C::PreviousConflict
                    | C::KeepConflictCurrent
                    | C::TakeConflictOther
                    | C::InspectConflictSides
                    | C::ResolveConflictLiteralMarkers
                    | C::ResolveConflict
                    | C::KeepConflictFileCurrent
                    | C::TakeConflictFileOther
                    | C::ReturnToGitConflicts
                    | C::MergeReviewApprove
                    | C::MergeReviewCancel
                    | C::MergeReviewBack
                    | C::MergeReviewEnter
                    | C::MergeReviewNext
                    | C::MergeReviewPrevious
                    | C::MergeReviewLeft
                    | C::MergeReviewRight
            );
            if temporary::discards_temporary(command)
                || matches!(
                    command,
                    C::DeleteSelection
                        | C::DeleteSelectionForChange
                        | C::ReplaceWithRegister
                        | C::CutSelection
                        | C::CutSelectionForChange
                        | C::CutSelectionOrLinesForChange
                )
            {
                s.temporary = None;
            } else if !counted_boundary
                && !matches!(
                    command,
                    C::FindNextChar
                        | C::FindPreviousChar
                        | C::FindTillNextChar
                        | C::FindTillPreviousChar
                        | C::SelectRegister
                        | C::RecordMacro
                )
                && !early_tree
                && !early_merge
                && !direct_invocation
                && !temporary::continues_temporary(command)
            {
                s = self.restore_temporary(s);
            }
        }
        s
    }
    /// The states a step can leave when it fails. It may be refused before it
    /// ends a temporary mode.
    fn failed_step(&self, action: &Action, state: State) -> [State; 2] {
        [state, self.settle_temporary(action, state, false)]
    }
    fn step_path(
        &self,
        action: &Action,
        mut s: State,
        follow: bool,
        counted_boundary: bool,
    ) -> Result<Vec<State>, String> {
        let target = action.target();
        let id = target.id();
        if let Action::Invocation(invocation) = action
            && id == CommandId::Editor(C::ModeEnter)
        {
            return match invocation.parameters() {
                P::OptionalText(Some(name)) => Ok(vec![self.enter(s, name, false)?]),
                P::TemporaryMode(name) => Ok(vec![self.enter(s, name, true)?]),
                P::OneCommandMode(name) => {
                    let mut entered = self.enter(s, name, false)?;
                    let (role, origin) = s
                        .command_return
                        .map_or((self.role(s), s.mode), |frame| (frame.role, frame.origin));
                    entered.command_return = Some(CommandReturn {
                        role,
                        origin,
                        entry: entered.mode,
                        fresh: true,
                    });
                    Ok(vec![entered])
                }
                _ => Err("mode-enter requires an argument".into()),
            };
        }
        s = self.settle_temporary(action, s, counted_boundary);
        let mode = self.role(s);
        let scope = self.scope(s);
        // View capabilities are runtime refusals. Only a step that continues on
        // failure has a tail then, which `walk` adds.
        if !admission::admits(scope, target) {
            return if self.owned_start || (self.configured && scope == self.owner) {
                Err(format!(
                    "{} is unavailable in {}",
                    target.name(),
                    self.place(s, scope.name())
                ))
            } else {
                Ok(Vec::new())
            };
        }
        if self.configured
            && self.owner == BindingScope::Terminal
            && scope == self.owner
            && mode == Mode::Insert
            && super::scopes::admit(scope, mode, target.name()).is_none()
        {
            return Err(format!(
                "{} is unavailable in terminal insert",
                target.name()
            ));
        }
        // A plugin command a table names runs where a colon command does: in
        // the editor's Normal and Select tables, never in a list or a review,
        // which run only their own actions.
        if let CommandId::PluginName(_) = id
            && (!matches!(mode, Mode::Normal | Mode::Select) || self.reviews(s))
        {
            let place = if self.reviews(s) {
                scope.name().to_owned()
            } else {
                format!("{} {}", scope.name(), actions::mode_name(mode))
            };
            return Err(crate::command::PluginCommandName::refused_in(
                target.name(),
                &self.place(s, &place),
            )
            .expect("a plugin command's name"));
        }
        let policy = match id {
            CommandId::Editor(command) => Some(command.action_policy()),
            CommandId::Colon(command) => Some(command.action_policy()),
            CommandId::Plugin(_) | CommandId::PluginName(_) => None,
        };
        if let Some(policy) = policy {
            let scoped = self
                .admitted
                .get(&(scope, mode))
                .is_some_and(|targets| targets.contains(&target));
            if !policy.global_binding_modes.contains(&mode) && !scoped {
                let otherwise = format!("{} {}", scope.name(), actions::mode_name(mode));
                return Err(format!(
                    "{} is unavailable in {}",
                    target.name(),
                    self.place(s, &otherwise)
                ));
            }
        }
        if mode == Mode::List {
            // What opens once a list closes is not known. Steps that continue
            // there are checked against an ordinary text buffer, and again
            // when they run.
            return Ok(match id {
                CommandId::Editor(C::ListClose) => self.plain_state("text").into_iter().collect(),
                CommandId::Editor(C::ListAccept) => [Some(s), self.plain_state("text")]
                    .into_iter()
                    .flatten()
                    .collect(),
                _ => vec![s],
            });
        }
        if self.reviews(s)
            && let CommandId::Editor(command) = id
        {
            if admission::reviews_merge(target) {
                return Ok(self.review_parts(s, command));
            }
            if !self.plain {
                return Err(format!(
                    "{} is unavailable in {}",
                    target.name(),
                    scope.name()
                ));
            }
        }
        // An accepted search prompt ends in Select, as a supplied pattern does.
        // Cancelling it ends the program: no tail runs. Finding nothing is a
        // failure.
        if follow
            && matches!(id, CommandId::Editor(C::Search | C::SearchRegex))
            && !matches!(action, Action::Invocation(invocation)
                if matches!(invocation.parameters(), P::OptionalText(Some(_))))
        {
            let selects = self.graph().entry_mode(self.kinds[s.kind], "select");
            return match selects {
                Some(_) => Ok(vec![self.enter(s, "select", false)?]),
                None => Ok(Vec::new()),
            };
        }
        let fixed = match id {
            CommandId::Editor(C::SelectInsideTag | C::SelectAroundTag) if mode == Mode::Select => {
                Some("select")
            }
            CommandId::Editor(C::Search | C::SearchRegex) if matches!(action, Action::Invocation(invocation) if matches!(invocation.parameters(), P::OptionalText(Some(_)))) => {
                Some("select")
            }
            CommandId::Editor(
                C::InsertCounted
                | C::AppendAfter
                | C::InsertLineStart
                | C::InsertLineEnd
                | C::OpenLineAbove
                | C::OpenLineBelow
                | C::TerminalEnterInput,
            ) => Some("insert"),
            _ => None,
        };
        if let Some(role) = fixed {
            return Ok(vec![self.enter(s, role, false)?]);
        }
        if matches!(id, CommandId::Editor(C::SelectionUndo | C::SelectionRedo)) {
            let mut states: Vec<_> = self
                .dynamic(s, true)
                .into_iter()
                .filter(|state| matches!(self.role(*state), Mode::Normal | Mode::Select))
                .collect();
            self.read(Reads {
                destinations: 0,
                history: Reads::bit(s.kind),
            });
            states.extend(
                self.history
                    .iter()
                    .copied()
                    .filter(|state| state.kind == s.kind)
                    .map(|state| State {
                        command_return: s.command_return,
                        ..state
                    }),
            );
            if !follow {
                states.retain(|state| state.temporary.is_some() || state.command_return.is_some());
            }
            return Ok(states);
        }
        if id == CommandId::Editor(C::ShrinkSyntaxSelection) {
            return Ok(if follow || s.command_return.is_some() {
                self.dynamic(s, true)
            } else {
                Vec::new()
            });
        }
        if !follow
            && s.temporary.is_none()
            && s.command_return.is_none()
            && !self.retain_static_output
        {
            return Ok(Vec::new());
        }
        if id == CommandId::Editor(C::FocusDirectoryTree) {
            if self.scope(s) == BindingScope::DirectoryTree {
                return Ok(vec![s]);
            }
            let kind = self
                .kinds
                .iter()
                .position(|name| *name == "directory-tree")
                .unwrap();
            let mode = self
                .graph()
                .role_mode("directory-tree", EditingRole::Normal)
                .unwrap();
            return Ok(vec![State {
                kind,
                mode,
                temporary: None,
                command_return: None,
                tree_return: Some((s.kind, s.mode)),
            }]);
        }
        let help_macros = matches!(action, Action::Invocation(invocation)
            if id == CommandId::Editor(C::ShowHelp)
                && matches!(invocation.parameters(), P::Help(crate::command::HelpInvocation::Manual(Some(topic))) if topic == "macros"));
        if self.scope(s) == BindingScope::DirectoryTree
            && (help_macros
                || matches!(
                    id,
                    CommandId::Editor(
                        C::DirectoryTreeClose | C::ToggleDirectoryTree | C::CloseWindow
                    )
                ))
        {
            if let Some((kind, mode)) = s.tree_return {
                return Ok(vec![State {
                    kind,
                    mode,
                    temporary: None,
                    command_return: None,
                    tree_return: None,
                }]);
            }
            return Ok(self.dynamic_destination(s, follow));
        }
        if matches!(
            id,
            CommandId::Editor(
                C::OpenTerminal
                    | C::ShowTerminal
                    | C::OpenTerminalFileDirectory
                    | C::OpenTerminalDirectoryRoot
                    | C::OpenTerminalSelectedDirectory
                    | C::OpenTerminalSessionDirectory
            )
        ) {
            let kind = self
                .kinds
                .iter()
                .position(|name| *name == "terminal")
                .unwrap();
            return Ok([EditingRole::Normal, EditingRole::Insert]
                .into_iter()
                .filter_map(|role| self.graph().role_mode("terminal", role))
                .flat_map(|mode| {
                    self.destination(s, kind, mode, id == CommandId::Editor(C::ShowTerminal))
                })
                .collect());
        }
        // Leaving a page shows the PDF's page list or the file's directory;
        // leaving the list shows the directory.
        if id == CommandId::Editor(C::MediaLeave) {
            let names: &[&str] = match scope {
                BindingScope::PdfPages => &["directory"],
                _ => &["pdf-pages", "directory"],
            };
            return Ok(names
                .iter()
                .copied()
                .flat_map(|name| {
                    let kind = self
                        .kinds
                        .iter()
                        .position(|candidate| *candidate == name)
                        .unwrap();
                    [EditingRole::Normal, EditingRole::Select]
                        .into_iter()
                        .filter_map(move |role| self.graph().role_mode(name, role))
                        .flat_map(move |mode| self.destination(s, kind, mode, false))
                })
                .collect());
        }
        if id == CommandId::Editor(C::NewBuffer) {
            let role = EditingRole::ALL
                .into_iter()
                .find(|role| role.editing_mode() == self.role(s))
                .unwrap_or(EditingRole::Normal);
            return Ok(["text", "markdown"]
                .into_iter()
                .map(|name| {
                    let kind = self
                        .kinds
                        .iter()
                        .position(|candidate| *candidate == name)
                        .unwrap();
                    let mode = self
                        .graph()
                        .role_mode(name, role)
                        .or_else(|| self.graph().role_mode(name, EditingRole::Normal))
                        .unwrap();
                    State {
                        kind,
                        mode,
                        temporary: None,
                        command_return: None,
                        tree_return: None,
                    }
                })
                .collect());
        }
        // The macro manager overlays the current view; unlike other manual
        // topics it neither changes its buffer nor enters Normal mode.
        if help_macros {
            return Ok(vec![s]);
        }
        let destination = match id {
            CommandId::Editor(C::ShowHelp) => Some("help"),
            CommandId::Editor(C::OpenSettings) => Some("settings"),
            CommandId::Editor(C::CopyTerminalOutput | C::ShowAbout | C::ShowTutorial)
            | CommandId::Colon(CC::Notifications | CC::LogOpen) => Some("text"),
            _ => None,
        };
        if let Some(kind) = destination {
            let kind = self.kinds.iter().position(|name| *name == kind).unwrap();
            let mode = self
                .graph()
                .role_mode(self.kinds[kind], EditingRole::Normal)
                .ok_or_else(|| {
                    format!(
                        "destination buffer type {:?} has no normal role",
                        self.kinds[kind]
                    )
                })?;
            return Ok(self.destination(s, kind, mode, true));
        }
        // Closing a buffer or pane may reveal a retained destination even though
        // these legacy descriptors do not yet list Mode among their effects.
        if matches!(
            id,
            CommandId::Colon(
                CC::CloseBuffer
                    | CC::ForceCloseBuffer
                    | CC::Quit
                    | CC::ForceQuit
                    | CC::WriteQuit
                    | CC::WriteBufferClose
                    | CC::Open
                    | CC::DiffThis
                    | CC::DiffDisk
                    | CC::DiffRemote
                    | CC::DiffOff
                    | CC::GitDiffSideBySide
                    | CC::GitRefresh
            )
        ) {
            return Ok(self.dynamic_destination(s, follow));
        }
        if matches!(
            id,
            CommandId::Editor(
                C::OpenWorkspaceSearchResult
                    | C::MergeReviewCancel
                    | C::MergeReviewBack
                    | C::MergeReviewEnter
                    | C::MergeReviewNext
                    | C::MergeReviewPrevious
                    | C::MergeReviewLeft
                    | C::MergeReviewRight
            )
        ) {
            return Ok(self.dynamic_destination(s, follow));
        }
        if policy.is_some_and(|p| p.effects.contains(&ActionEffect::Mode)) {
            return Ok(self.dynamic_destination(s, follow));
        }
        Ok(vec![s])
    }
    fn remember_history(&mut self, mut state: State) {
        if self.role(state) == Mode::List {
            return;
        }
        if !self.destinations[state.kind].contains(&state.mode) {
            self.destinations[state.kind].push(state.mode);
            self.destinations_changed = true;
            self.additions += 1;
            self.destinations_grew[state.kind] = self.additions;
            self.observed.push(State {
                command_return: None,
                ..state
            });
        }
        state.command_return = None;
        if state.temporary.is_none() {
            return;
        }
        if self
            .graph()
            .get(state.mode)
            .is_some_and(|mode| mode.unbound_keys() != super::mode_graph::UnboundKeys::Report)
        {
            let Some(mode) = self
                .graph()
                .role_mode(self.kinds[state.kind], EditingRole::Normal)
            else {
                return;
            };
            state.mode = mode;
        }
        if self.history.insert(state) {
            self.changed_history.insert(state.kind);
            self.additions += 1;
            self.history_grew[state.kind] = self.additions;
        }
    }
    fn charge(&mut self, amount: usize) -> Result<(), String> {
        self.work = self.work.saturating_add(amount);
        if self.work > self.work_limit {
            Err("mode-flow analysis exceeds its work bound".into())
        } else {
            Ok(())
        }
    }
    fn append_states(
        &mut self,
        next: &mut Vec<(State, CountState)>,
        seen: &mut HashSet<(State, CountState)>,
        outputs: Vec<(State, CountState)>,
    ) -> Result<(), String> {
        self.charge(outputs.len())?;
        next.extend(outputs.into_iter().filter(|state| seen.insert(*state)));
        Ok(())
    }
    /// Whether a step's options apply in `state`. `Ok(false)` is a refusal left
    /// to run time.
    fn step_options(&self, step: &Step, action: &Action, state: State) -> Result<bool, String> {
        let Step::ActionWithOptions { options, .. } = step else {
            return Ok(true);
        };
        let list = self.role(state) == Mode::List;
        let refused = if options.exclusive.is_some()
            && (list || !program::supports_exclusive(self.scope(state)))
        {
            "exclusive"
        } else if options.extend.is_some()
            && (list
                || !action
                    .target()
                    .id()
                    .descriptor()
                    .is_some_and(|d| d.supports_extend_in(self.scope(state))))
        {
            "extend"
        } else {
            return Ok(true);
        };
        if self.owned_start || (self.configured && self.scope(state) == self.owner) {
            Err(format!(
                "{refused} is unavailable in {}",
                self.place(state, self.kinds[state.kind])
            ))
        } else {
            Ok(false)
        }
    }
    fn walk(
        &mut self,
        program: &Program,
        mut states: Vec<(State, CountState)>,
        prefix: &str,
        first: bool,
        outer_tail: bool,
        hook: Option<ModeId>,
    ) -> Result<Vec<(State, CountState)>, String> {
        for (index, step) in program.steps().iter().enumerate() {
            self.charge(states.len())?;
            let path = format!("{prefix}{}", index + 1);
            let mut next = Vec::new();
            let mut seen = HashSet::new();
            for &(state, _) in &states {
                self.remember_history(state);
            }

            match step {
                Step::Action(action) | Step::ActionWithOptions { action, .. } => {
                    let count = match step {
                        Step::ActionWithOptions { options, .. } => options.count,
                        _ => program::Prefix::Consume,
                    };
                    let tail = outer_tail || index + 1 < program.steps().len();
                    let continues = tail
                        && action.can_continue()
                        && matches!(step, Step::ActionWithOptions { options, .. }
                            if options.continue_on_failure);
                    // A list or review binding may be in one of several places
                    // by now. A step has to be possible in one of them.
                    let lenient =
                        self.owned_start && states.iter().any(|&(state, _)| self.owned(state));
                    let mut refused = None;
                    let mut admitted = false;
                    for (state, mut count_state) in states {
                        use program::Prefix;
                        let counted = match count {
                            Prefix::Fixed(_) => Some(true),
                            Prefix::None => Some(false),
                            Prefix::Inherit => count_state.original,
                            Prefix::Consume => {
                                if count_state.pending {
                                    count_state.original
                                } else {
                                    Some(false)
                                }
                            }
                        };
                        count_state.pending = count_state.pending
                            && !matches!(step, Step::ActionWithOptions {options, ..} if options.keep_count)
                            && !(count == Prefix::Consume
                                && action
                                    .target()
                                    .id()
                                    .descriptor()
                                    .is_some_and(|d| d.policy.count.accepts()));
                        count_state.body_action = true;
                        let failed = if continues {
                            let count = CountState {
                                failed: count_state.failed || hook.is_some(),
                                ..count_state
                            };
                            self.failed_step(action, state)
                                .map(|state| (state, count))
                                .to_vec()
                        } else {
                            Vec::new()
                        };
                        match self.step_options(step, action, state) {
                            Ok(true) => {}
                            Ok(false) => {
                                self.append_states(&mut next, &mut seen, failed)?;
                                continue;
                            }
                            Err(reason) => {
                                let reason = format!("step {path}: {reason}");
                                if !lenient {
                                    return Err(reason);
                                }
                                refused = Some(reason);
                                if self.owned(state) {
                                    self.append_states(&mut next, &mut seen, failed)?;
                                }
                                continue;
                            }
                        }
                        self.hook_mode = hook.filter(|_| self.memoize && !tail);
                        let outputs = match self.step(
                            action,
                            state,
                            tail || (hook.is_some() && action.can_continue()),
                            counted,
                        ) {
                            Ok(outputs) => outputs,
                            Err(reason) => {
                                let reason = format!("step {path}: {reason}");
                                if !lenient {
                                    return Err(reason);
                                }
                                refused = Some(reason);
                                if self.owned(state) {
                                    self.append_states(&mut next, &mut seen, failed)?;
                                }
                                continue;
                            }
                        };
                        admitted = true;
                        if hook.is_none() || action.can_continue() {
                            let outputs = outputs
                                .into_iter()
                                .map(|state| (state, count_state))
                                .collect();
                            self.append_states(&mut next, &mut seen, outputs)?;
                        }
                        self.append_states(&mut next, &mut seen, failed)?;
                    }
                    if let Some(reason) = refused.filter(|_| !admitted) {
                        return Err(reason);
                    }
                }
                Step::If {
                    condition,
                    then,
                    otherwise,
                } => {
                    let mut yes = Vec::new();
                    let mut no = Vec::new();
                    let lenient =
                        self.owned_start && states.iter().any(|&(state, _)| self.owned(state));
                    let mut refused = None;
                    for (mut state, pending) in states {
                        if first && index == 0 {
                            state = self.restore_temporary(state);
                        }
                        let applicable = if self.reviews(state) {
                            condition.applicable_in_review()
                        } else {
                            condition.applicable_to(self.scope(state), self.role(state))
                        };
                        if !applicable {
                            let label = if self.owned_start {
                                condition.label()
                            } else {
                                "condition".into()
                            };
                            let reason = format!(
                                "step {path}: {label} is unavailable in {}",
                                self.place(state, self.kinds[state.kind])
                            );
                            if !lenient {
                                return Err(reason);
                            }
                            refused = Some(reason);
                            continue;
                        }
                        let matches = match condition {
                            Condition::BufferType(kind) => Some(self.kinds[state.kind] == kind),
                            Condition::Mode(mode) => Some(self.role(state) == *mode),
                            Condition::NamedMode(name) => {
                                Some(self.graph().id(name) == Some(state.mode))
                            }
                            _ => None,
                        };
                        if matches != Some(false) {
                            yes.push((state, pending));
                        }
                        if matches != Some(true) {
                            no.push((state, pending));
                        }
                    }
                    if let Some(reason) = refused.filter(|_| yes.is_empty() && no.is_empty()) {
                        return Err(reason);
                    }
                    let outputs = self.walk(
                        then,
                        yes,
                        &format!("{path}.then."),
                        false,
                        outer_tail || index + 1 < program.steps().len(),
                        hook,
                    )?;
                    self.append_states(&mut next, &mut seen, outputs)?;
                    let outputs = self.walk(
                        otherwise,
                        no,
                        &format!("{path}.else."),
                        false,
                        outer_tail || index + 1 < program.steps().len(),
                        hook,
                    )?;
                    self.append_states(&mut next, &mut seen, outputs)?;
                }
            }
            states = next;
        }
        Ok(states)
    }
}

type AdmissionInventory = HashMap<(BindingScope, Mode), HashSet<BindingTarget>>;

fn admission_inventory(admission: &Keymap) -> std::sync::Arc<AdmissionInventory> {
    static DEFAULT: std::sync::OnceLock<std::sync::Arc<AdmissionInventory>> =
        std::sync::OnceLock::new();
    static FAST: std::sync::OnceLock<std::sync::Arc<AdmissionInventory>> =
        std::sync::OnceLock::new();
    if std::ptr::eq(admission, super::default_keymap()) {
        return DEFAULT
            .get_or_init(|| std::sync::Arc::new(build_admission_inventory(admission)))
            .clone();
    }
    if std::ptr::eq(admission, super::keymap_for(true).as_ref()) {
        return FAST
            .get_or_init(|| std::sync::Arc::new(build_admission_inventory(admission)))
            .clone();
    }
    std::sync::Arc::new(build_admission_inventory(admission))
}
fn build_admission_inventory(admission: &Keymap) -> AdmissionInventory {
    let mut admitted = HashMap::new();
    for &scope in BindingScope::ALL {
        for mode in [
            Mode::Normal,
            Mode::Select,
            Mode::Insert,
            Mode::Replace,
            Mode::List,
        ] {
            let mut targets: HashSet<_> = admission
                .bindings_for_scope(mode, scope)
                .filter(|b| b.availability == BindingAvailability::Implemented)
                .flat_map(|b| std::iter::once(b.target).chain(b.program.iter().map(Action::target)))
                .collect();
            if matches!(mode, Mode::Normal | Mode::Select) {
                targets.extend(admission.context_actions(scope).map(|a| a.target));
                targets.extend(
                    super::admission::keyless(scope)
                        .iter()
                        .map(|&c| BindingTarget::Editor(c)),
                );
            }
            if mode == Mode::List {
                targets.insert(C::ListClearFilter.into());
            }
            admitted.insert((scope, mode), targets);
        }
    }
    admitted
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Reachability {
    states: BTreeSet<State>,
    history: BTreeSet<State>,
    destinations: Vec<Vec<ModeId>>,
}

// Bindings without mode-enter cannot create a new named/temporary mode origin.
// Reuse its fixed point only while every effective preset program remains
// available in each mode. Removed transitions require a fresh analysis: a
// superset of reachable states could incorrectly reject a now-valid program.
fn preset_reachability(map: &Keymap, preset: &Keymap) -> Option<Reachability> {
    let fast = if std::ptr::eq(preset, super::default_keymap()) {
        false
    } else if std::ptr::eq(preset, super::keymap_for(true).as_ref()) {
        true
    } else {
        return None;
    };
    if !map.mode_graph()?.same_structure(preset.mode_graph()?)
        || map
            .bindings
            .iter()
            .filter(|b| b.configured_actions)
            .any(|b| {
                b.program
                    .iter()
                    .any(|a| a.target().id() == CommandId::Editor(C::ModeEnter))
            })
    {
        return None;
    }
    // Only known preset programs may be skipped. Index by semantic identity,
    // not key spelling: prefix remapping and fast-pane aliases change keys.
    type Identity = (BindingScope, Option<String>, BindingTarget);
    static PROGRAMS: [std::sync::OnceLock<HashMap<Identity, Vec<usize>>>; 2] =
        [const { std::sync::OnceLock::new() }; 2];
    let programs = PROGRAMS[usize::from(fast)].get_or_init(|| {
        let mut result: HashMap<Identity, Vec<usize>> = HashMap::new();
        for (index, binding) in preset.bindings.iter().enumerate() {
            result
                .entry((
                    binding.scope,
                    binding.binding_mode.as_deref().map(str::to_owned),
                    binding.target,
                ))
                .or_default()
                .push(index);
        }
        result
    });
    let identity = |b: &Binding| {
        programs
            .get(&(
                b.scope,
                b.binding_mode.as_deref().map(str::to_owned),
                b.target,
            ))
            .and_then(|indices| {
                indices.iter().copied().find(|&index| {
                    let p = &preset.bindings[index];
                    p.program == b.program
                        && p.macro_binding == b.macro_binding
                        && p.availability == b.availability
                })
            })
    };
    if map
        .bindings
        .iter()
        .filter(|b| !b.configured_actions)
        .any(|b| identity(b).is_none())
    {
        return None;
    }
    let effective = |keymap: &Keymap, mode| -> HashSet<usize> {
        keymap
            .lookup_index
            .get(&LookupContext::Named(mode))
            .and_then(|entries| entries.get(&KeySequence(Vec::new())))
            .into_iter()
            .flat_map(|entry| &entry.continuations)
            .filter_map(|&index| {
                let binding = &keymap.bindings[index];
                (!binding.configured_actions)
                    .then(|| identity(binding))
                    .flatten()
            })
            .collect()
    };
    for (mode, definition) in preset.mode_graph()?.modes() {
        let candidate = map.mode_graph()?.id(definition.name())?;
        if !effective(preset, mode).is_subset(&effective(map, candidate)) {
            return None;
        }
    }
    static PRESET: [std::sync::OnceLock<Option<Reachability>>; 2] =
        [const { std::sync::OnceLock::new() }; 2];
    let seed = PRESET[usize::from(fast)]
        .get_or_init(|| {
            let (failures, reachability) = analyze(preset, preset, MAX_WORK, None);
            failures.is_empty().then_some(reachability)
        })
        .as_ref()?;
    let translate_mode = |id| {
        map.mode_graph()
            .unwrap()
            .id(preset.mode_graph().unwrap().get(id).unwrap().name())
            .unwrap()
    };
    let translate = |state: &State| State {
        mode: translate_mode(state.mode),
        temporary: state
            .temporary
            .map(|(role, mode)| (role, translate_mode(mode))),
        command_return: state.command_return.map(|frame| CommandReturn {
            origin: translate_mode(frame.origin),
            entry: translate_mode(frame.entry),
            ..frame
        }),
        tree_return: state
            .tree_return
            .map(|(kind, mode)| (kind, translate_mode(mode))),
        ..*state
    };
    Some(Reachability {
        states: seed.states.iter().map(translate).collect(),
        history: seed.history.iter().map(translate).collect(),
        destinations: seed
            .destinations
            .iter()
            .map(|modes| modes.iter().copied().map(translate_mode).collect())
            .collect(),
    })
}

/// One analysis of a keymap, kept on it so that checking the finished keymap
/// does not repeat the analysis `bind` already ran on the same bindings.
pub(super) struct Analysed {
    bindings: Vec<Binding>,
    tables: std::sync::Arc<named::Tables>,
    admission: std::sync::Arc<Keymap>,
    failures: Vec<Failure>,
}

impl std::fmt::Debug for Analysed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Analysed")
            .field("failures", &self.failures.len())
            .finish_non_exhaustive()
    }
}

/// Analyses `map` and remembers every failure on it, before any caller
/// filters them, for [`failures_reusing`].
pub(super) fn failures_remembered(
    map: &mut Keymap,
    admission: std::sync::Arc<Keymap>,
    work_limit: usize,
) -> Vec<Failure> {
    let failures = failures_within(map, &admission, work_limit);
    map.analysed = map.overrides.1.clone().map(|tables| {
        std::sync::Arc::new(Analysed {
            bindings: map.bindings.clone(),
            tables,
            admission,
            failures: failures.clone(),
        })
    });
    failures
}

/// The failures of `map`, reused from the analysis remembered on it when
/// that analysed the same bindings and mode tables against the same
/// admission keymap. The analysis reads nothing else, so the result is the
/// one it would compute again.
pub(super) fn failures_reusing(
    map: &Keymap,
    admission: &Keymap,
    work_limit: usize,
) -> Vec<Failure> {
    if let (Some(analysed), Some(tables)) = (&map.analysed, &map.overrides.1)
        && std::sync::Arc::ptr_eq(&analysed.tables, tables)
        && std::ptr::eq(std::sync::Arc::as_ptr(&analysed.admission), admission)
        && analysed.bindings == map.bindings
    {
        return analysed.failures.clone();
    }
    failures_within(map, admission, work_limit)
}

#[cfg(test)]
pub(super) fn failures(map: &Keymap, admission: &Keymap) -> Vec<Failure> {
    failures_within(map, admission, MAX_WORK)
}

fn failures_within(map: &Keymap, admission: &Keymap, work_limit: usize) -> Vec<Failure> {
    #[cfg(feature = "startup-timing")]
    let started = std::time::Instant::now();
    let seed = preset_reachability(map, admission);
    let result = analyze(map, admission, work_limit, seed.as_ref()).0;
    #[cfg(feature = "startup-timing")]
    super::configured::record_mode_flow_time_ns(started.elapsed().as_nanos());
    result
}

#[cfg(test)]
fn failures_with_limit(map: &Keymap, admission: &Keymap, work_limit: usize) -> Vec<Failure> {
    analyze(map, admission, work_limit, None).0
}

/// These actions depend only on immutable graph/admission and their input
/// state. Fixed mode-enter is safe too; other mode/pane/history transitions
/// may read destinations discovered later in the fixed-point iteration.
fn independent_program(program: &Program) -> bool {
    program.iter().all(|action| {
        if matches!(action, Action::Invocation(invocation) if invocation.id() == CommandId::Editor(C::ModeEnter)) {
            return true;
        }
        action.target().id().descriptor().is_some_and(|descriptor| {
            !descriptor.policy.effects.iter().any(|effect| matches!(effect,
                ActionEffect::Mode | ActionEffect::View | ActionEffect::Pane |
                ActionEffect::Background | ActionEffect::Prompt))
        }) && !matches!(action.target().id(), CommandId::Editor(
            C::SelectionUndo | C::SelectionRedo | C::ShrinkSyntaxSelection))
    })
}

fn preserves_command_return(program: &Program) -> bool {
    independent_program(program)
        && program.iter().all(|action| {
            !matches!(action,
        Action::Invocation(invocation) if matches!(invocation.parameters(), P::OneCommandMode(_)))
        })
}

fn analyze(
    map: &Keymap,
    admission: &Keymap,
    work_limit: usize,
    seed: Option<&Reachability>,
) -> (Vec<Failure>, Reachability) {
    let (failures, reachability, _) = analyze_with_cache(map, admission, work_limit, seed, true);
    (failures, reachability)
}

/// The uncached path is also kept available to behavior tests, so caching is
/// checked against the same transition interpreter rather than a second model.
/// It follows every program from every state again whenever a set grows, and
/// every destination of its last step.
fn analyze_with_cache(
    map: &Keymap,
    admission: &Keymap,
    work_limit: usize,
    seed: Option<&Reachability>,
    memoize: bool,
) -> (Vec<Failure>, Reachability, usize) {
    analyze_with_options(map, admission, work_limit, seed, memoize, true)
}

fn analyze_with_options(
    map: &Keymap,
    admission: &Keymap,
    work_limit: usize,
    seed: Option<&Reachability>,
    memoize: bool,
    normalize: bool,
) -> (Vec<Failure>, Reachability, usize) {
    let Some(tables) = &map.overrides.1 else {
        return (Vec::new(), Reachability::default(), 0);
    };
    let kinds: Vec<_> = tables
        .buffer_types
        .keys()
        .map(String::as_str)
        .filter(|kind| *kind != super::mode_graph::DEFAULT_ROLES)
        .collect();
    // Every role is a possible initial state. Named entry expands reachability;
    // inherited bindings and tombstones are read through the completed index.
    let mut destinations = Vec::new();
    let empty = KeySequence(Vec::new());
    let mut indices = HashMap::new();
    for (mode, _) in tables.graph.modes() {
        indices.insert(
            mode,
            map.lookup_index
                .get(&LookupContext::Named(mode))
                .and_then(|entries| entries.get(&empty))
                .map(|entry| entry.continuations.clone())
                .unwrap_or_default(),
        );
    }
    for kind in &kinds {
        destinations.push(
            EditingRole::ALL
                .into_iter()
                .filter_map(|role| tables.graph.role_mode(kind, role))
                .collect(),
        );
    }
    let admitted = admission_inventory(admission);
    let mut analysis = Analysis {
        map,
        admitted,
        additions: 0,
        destinations_grew: vec![0; kinds.len()],
        history_grew: vec![0; kinds.len()],
        reads: Default::default(),
        kinds,
        destinations,
        work: 0,
        work_limit,
        owner: BindingScope::Global,
        configured: false,
        history: BTreeSet::new(),
        changed_history: HashSet::new(),
        observed: Vec::new(),
        destinations_changed: false,
        retain_static_output: false,
        plain: false,
        owned_start: false,
        hook_mode: None,
        memoize,
    };
    let mut pending: BTreeSet<_> = analysis
        .destinations
        .iter()
        .enumerate()
        .flat_map(|(kind, modes)| {
            modes.iter().map(move |&mode| State {
                kind,
                mode,
                temporary: None,
                command_return: None,
                tree_return: None,
            })
        })
        .collect();
    if let Some(kind) = analysis.kinds.iter().position(|name| *name == "text") {
        for name in ["list", "session-manager"] {
            if let Some(mode) = tables.graph.id(name) {
                pending.insert(State {
                    kind,
                    mode,
                    temporary: None,
                    command_return: None,
                    tree_return: None,
                });
            }
        }
    }
    if let Some(seed) = seed {
        pending = seed.states.clone();
        analysis.history = seed.history.clone();
        analysis.destinations = seed.destinations.clone();
    }
    let mut seen = HashSet::new();
    let mut count_metadata: HashMap<(ModeId, usize), Result<bool, String>> = HashMap::new();
    let mut memo: HashMap<(State, usize), Result<Vec<State>, String>> = HashMap::new();
    let mut hooks: HashMap<HookInput, (Followed, HookResult)> = HashMap::new();
    // The same state recurs when a set grows. These are the bindings to follow
    // again from it once what they read has grown, by their position among the
    // mode's. The others, such as fixed mode entry and ordinary actions, read
    // no growing set and gave all their states the first time.
    let mut dependent: HashMap<State, Vec<(usize, Followed)>> = HashMap::new();
    let mut errors = Vec::new();
    let mut failed = HashSet::new();
    // Whether a binding's program and a mode's hook keep command-return
    // ownership, worked out once each rather than for every state.
    let mut preserving: Vec<Option<bool>> = vec![None; map.bindings.len()];
    let mut hooks_preserving: HashMap<ModeId, bool> = HashMap::new();
    let mut work_by_mode: std::collections::BTreeMap<ModeId, usize> = Default::default();
    // States are taken in a fixed order, and `history` is ordered too. The
    // first failure found for a binding is the one reported, and the work
    // spent depends on the order, so a hashed order would let the same
    // configuration report a different reason, or come out on either side
    // of the work bound, from one compile to the next.
    while let Some(state) = pending.pop_first() {
        if !seen.insert(state) {
            continue;
        }
        let state_scope = analysis.scope(state);
        let in_list = analysis.role(state) == Mode::List;
        let due: Vec<(usize, Option<Followed>)> = match dependent.remove(&state) {
            Some(earlier) => earlier
                .into_iter()
                .map(|(position, followed)| (position, Some(followed)))
                .collect(),
            None => (0..indices[&state.mode].len())
                .map(|position| (position, None))
                .collect(),
        };
        let mut again = Vec::new();
        for (position, earlier) in due {
            if let Some(followed) = earlier.filter(|&followed| analysis.still_holds(followed)) {
                again.push((position, followed));
                continue;
            }
            let index = indices[&state.mode][position];
            let binding = &map.bindings[index];
            if binding.macro_binding.is_some()
                || binding.availability != BindingAvailability::Implemented
                || (seed.is_some() && !binding.configured_actions)
            {
                continue;
            }
            // A merge review runs only the bindings of its own tables.
            let in_review = state_scope.is_merge_review();
            if in_review && state_scope != binding.scope {
                continue;
            }
            analysis.owner = binding.scope;
            analysis.configured = binding.configured_actions;
            analysis.plain = binding.is_plain_action();
            analysis.owned_start = in_list || in_review;
            let hook = tables.graph.after_each(state.mode);
            // Static programs preserve command-return ownership. Analyze their
            // raw result once, retaining final states for both ordinary and
            // one-command inputs, then apply lifetime settlement outside cache.
            let canonical = normalize
                && *preserving[index]
                    .get_or_insert_with(|| preserves_command_return(&binding.program))
                && hook.is_none_or(|hook| {
                    *hooks_preserving
                        .entry(state.mode)
                        .or_insert_with(|| preserves_command_return(hook))
                });
            analysis.retain_static_output = canonical;
            let input_state = if canonical {
                State {
                    command_return: None,
                    ..state
                }
            } else {
                state
            };
            let started = analysis.additions;
            let spent = analysis.work;
            analysis.reads.take();
            let result = if let Some(cached) = memo.get(&(input_state, index)) {
                cached.clone()
            } else {
                let result = (|| {
                    // This metadata is identical across buffer types and
                    // history passes. Retain the combined program's length /
                    // depth validation, but clone it only once per recipient.
                    let inherits_count = count_metadata
                        .entry((state.mode, index))
                        .or_insert_with(|| {
                            if let Some(hook) = hook {
                                Program::from_steps(
                                    binding
                                        .program
                                        .steps()
                                        .iter()
                                        .chain(hook.steps())
                                        .cloned()
                                        .collect(),
                                )
                                .map(|program| program.inherits_count())
                                .map_err(str::to_owned)
                            } else {
                                Ok(binding.program.inherits_count())
                            }
                        })
                        .clone()?;
                    let states = analysis.walk(
                        &binding.program,
                        CountState::entry(inherits_count, input_state),
                        "",
                        true,
                        false,
                        hook.map(|_| state.mode),
                    )?;
                    if let Some(hook) = hook {
                        let (continuing, mut departed): (Vec<_>, Vec<_>) =
                            states.into_iter().partition(|(output, count)| {
                                output.mode == state.mode && count.body_action && !count.failed
                            });
                        // Different motions often feed exactly the same state
                        // into one operator hook. Reuse that first-pass work,
                        // including count and admission ownership, separately
                        // from the complete binding's history-pass cache.
                        let key = memoize.then(|| HookInput {
                            mode: state.mode,
                            owner: analysis.owner,
                            configured: analysis.configured,
                            owned_start: analysis.owned_start,
                            retain_static_output: analysis.retain_static_output,
                            states: continuing.clone(),
                        });
                        let known = key
                            .as_ref()
                            .and_then(|key| hooks.get(key))
                            .filter(|(followed, _)| analysis.still_holds(*followed));
                        let result = if let Some((followed, result)) = known {
                            analysis.read(followed.reads);
                            result.clone()
                        } else {
                            analysis.plain = false;
                            let before = analysis.reads.take();
                            let at = analysis.additions;
                            let result =
                                analysis.walk(hook, continuing, "after-each.", false, false, None);
                            let reads = analysis.reads.get();
                            analysis.reads.set(reads.and(before));
                            if let Some(key) = key {
                                hooks.insert(key, (Followed { at, reads }, result.clone()));
                            }
                            result
                        };
                        departed.extend(result?);
                        Ok(departed)
                    } else {
                        Ok(states)
                    }
                })()
                .map(|states| {
                    states
                        .into_iter()
                        .map(|(state, _)| state)
                        .collect::<Vec<_>>()
                });
                // Inputs that differ only in their command return share this.
                if memoize && canonical {
                    debug_assert!(analysis.reads.get().is_empty());
                    memo.insert((input_state, index), result.clone());
                }
                result
            };
            let result = result.map(|outputs| {
                outputs
                    .into_iter()
                    .map(|mut output| {
                        if canonical {
                            debug_assert!(output.command_return.is_none());
                            output.command_return = state.command_return;
                        }
                        analysis.finish_command(output)
                    })
                    .collect::<Vec<_>>()
            });
            match result {
                Ok(outputs) => {
                    for &output in &outputs {
                        analysis.remember_history(output);
                    }
                    // All ordinary role states were seeded; newly observed named
                    // states are queued below. Only temporary gestures carry
                    // additional state from one key program into the next.
                    pending.extend(outputs.into_iter().filter(|state| {
                        (state.temporary.is_some() || state.command_return.is_some())
                            && !seen.contains(state)
                    }))
                }
                Err(reason) if failed.insert((index, state.kind, state.mode)) => {
                    errors.push(Failure {
                        binding: index,
                        start: state.mode,
                        kind: analysis.kinds[state.kind].into(),
                        reason,
                        too_large: false,
                    })
                }
                Err(_) => {}
            }
            let reads = analysis.reads.get();
            if !reads.is_empty() {
                again.push((position, Followed { at: started, reads }));
            }
            *work_by_mode.entry(state.mode).or_default() += analysis.work - spent;
            if analysis.work > analysis.work_limit {
                // Which key was being followed says nothing. The person can
                // change their own modes, so the largest of those comes first.
                let own = |mode| {
                    let name = tables.graph.get(mode).expect("same graph").name();
                    tables.graph.configuration_properties.contains_key(name)
                };
                let (&mode, _) = work_by_mode
                    .iter()
                    .max_by_key(|&(&mode, &work)| (own(mode), work))
                    .expect("this binding's mode");
                let too_large = Failure {
                    binding: index,
                    start: mode,
                    kind: analysis.kinds[state.kind].into(),
                    reason: "is too large to check; bind or inherit fewer keys in it".into(),
                    too_large: true,
                };
                return (vec![too_large], Reachability::default(), analysis.work);
            }
        }
        if memoize {
            dependent.insert(state, again);
        }
        pending.extend(analysis.observed.drain(..));
        if pending.is_empty()
            && (analysis.destinations_changed || !analysis.changed_history.is_empty())
        {
            // Only consumers in the same buffer type can restore these states.
            seen.retain(|state| {
                if analysis.destinations_changed || analysis.changed_history.contains(&state.kind) {
                    pending.insert(*state);
                    false
                } else {
                    true
                }
            });
            analysis.changed_history.clear();
            analysis.destinations_changed = false;
        }
    }
    (
        errors,
        Reachability {
            states: seen.into_iter().collect(),
            history: analysis.history,
            destinations: analysis.destinations,
        },
        analysis.work,
    )
}

#[cfg(test)]
mod tests {
    use super::{Analysed, Failure};
    use crate::config::Config;
    use std::sync::Arc;

    fn failures_reusing(map: &super::Keymap, admission: &super::Keymap) -> Vec<Failure> {
        super::failures_reusing(map, admission, super::MAX_WORK)
    }

    fn failures_remembered(map: &mut super::Keymap, admission: Arc<super::Keymap>) -> Vec<Failure> {
        super::failures_remembered(map, admission, super::MAX_WORK)
    }

    #[test]
    fn a_rejected_program_reports_the_same_reason_every_time() {
        for program in [
            "[{action: mode-enter, arg: normal}, insert-newline]",
            "[insert-newline, {action: mode-enter, arg: insert}]",
        ] {
            let config: Config = serde_yaml::from_str(&format!(
                "key-tables:\n  text-normal:\n    bind:\n      F6: {program}\n"
            ))
            .unwrap();
            let compile = || {
                super::super::configured::compile_configuration(
                    &config,
                    super::super::default_keymap(),
                )
                .errors
            };
            let first = compile();
            assert!(!first.is_empty(), "{program}");
            for _ in 0..5 {
                assert_eq!(compile(), first, "{program}");
            }
        }
    }

    #[test]
    fn the_finished_keymap_reuses_the_bind_analysis_only_for_what_it_analysed() {
        let config: Config = serde_yaml::from_str(include_str!(
            "../../tests/fixtures/keymap/vim-acceptance.yaml"
        ))
        .unwrap();
        // The tables as the compiler reads them: mode properties and keys.
        let (config, errors) = super::super::table_section::normalised(&config);
        assert!(errors.is_empty(), "{errors:?}");
        let section = config.keys.clone().unwrap();
        let preset = super::super::keymap_for(false);
        let base = super::super::named::configure_graph(
            &preset,
            config.table_properties.as_ref(),
            config.table_properties.as_ref(),
            config.buffer_types.as_ref(),
            section.get("bind"),
            None,
            false,
        )
        .unwrap();
        let compiled = super::super::configured::compile_section(&section, &base);
        let analysed = compiled
            .keymap
            .analysed
            .as_ref()
            .expect("bind analysed the keymap it built");
        assert_eq!(
            failures_reusing(&compiled.keymap, &preset),
            super::failures(&compiled.keymap, &preset)
        );

        // A remembered result stands for exactly the bindings, tables and
        // admission keymap it analysed.
        let marker = Failure {
            binding: 0,
            start: analysed.tables.graph.modes().next().unwrap().0,
            kind: "text".into(),
            reason: "remembered".into(),
            too_large: false,
        };
        let mut remembered = (*compiled.keymap).clone();
        remembered.analysed = Some(Arc::new(Analysed {
            bindings: analysed.bindings.clone(),
            tables: analysed.tables.clone(),
            admission: analysed.admission.clone(),
            failures: vec![marker.clone()],
        }));
        assert_eq!(failures_reusing(&remembered, &preset), vec![marker.clone()]);
        let other_admission = super::super::keymap_for(true);
        assert!(!failures_reusing(&remembered, &other_admission).contains(&marker));
        let mut changed = remembered.clone();
        changed.bindings[0].retained_default = !changed.bindings[0].retained_default;
        assert!(!failures_reusing(&changed, &preset).contains(&marker));
        let mut retabled = remembered.clone();
        retabled.overrides.1 = Some(Arc::new((*analysed.tables).clone()));
        assert!(!failures_reusing(&retabled, &preset).contains(&marker));

        // Nothing is kept once the configuration has been checked.
        assert!(
            super::super::configured::compile_configuration(&config, &preset)
                .keymap
                .analysed
                .is_none()
        );
    }

    #[test]
    fn changing_retained_recipients_invalidates_remembered_flow() {
        let config: Config = serde_yaml::from_str(
            "keys:\n  preset: null\nkey-tables:\n  common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-normal: {bind: {':': open-command-palette}}\n",
        )
        .unwrap();
        let preset = super::super::keymap_for(false);
        let compiled = super::super::configured::compile_configuration(&config, &preset);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let mut map = (*compiled.keymap).clone();
        // Namespace naming can replace tables after bind validation; capture
        // the final map so only recipient membership changes below.
        assert!(failures_remembered(&mut map, preset.clone()).is_empty());
        let analysed = map.analysed.as_ref().unwrap();
        let marker = Failure {
            binding: 0,
            start: analysed.tables.graph.modes().next().unwrap().0,
            kind: "text".into(),
            reason: "remembered".into(),
            too_large: false,
        };
        map.analysed = Some(Arc::new(Analysed {
            bindings: analysed.bindings.clone(),
            tables: analysed.tables.clone(),
            admission: analysed.admission.clone(),
            failures: vec![marker.clone()],
        }));
        assert_eq!(failures_reusing(&map, &preset), vec![marker.clone()]);
        let binding = map
            .bindings
            .iter_mut()
            .find(|binding| {
                binding
                    .retained_modes
                    .as_ref()
                    .is_some_and(|modes| modes.len() > 1)
            })
            .expect("stock defaults are grouped across recipients");
        let recipients = binding.retained_modes.as_ref().unwrap();
        binding.retained_modes = Some(recipients[1..].into());
        map.rebuild_lookup_index();
        let fresh = super::failures(&map, &preset);
        assert!(!fresh.contains(&marker));
        assert_eq!(failures_reusing(&map, &preset), fresh);
    }

    #[test]
    fn exhausted_work_budget_rejects_instead_of_accepting_partial_analysis() {
        let map = super::super::default_keymap();
        let failures = super::failures_with_limit(map, map, 0);
        assert_eq!(failures.len(), 1);
        assert!(
            failures[0]
                .message(map)
                .ends_with("is too large to check; bind or inherit fewer keys in it")
        );
        assert!(!failures[0].kind.is_empty());
    }

    #[test]
    fn dynamic_expansion_is_charged_before_accumulation() {
        use super::*;
        let map = super::super::default_keymap();
        let modes: Vec<_> = EditingRole::ALL
            .into_iter()
            .filter_map(|role| map.mode_graph().unwrap().role_mode("text", role))
            .collect();
        let initial = State {
            kind: 0,
            mode: modes[0],
            temporary: None,
            command_return: None,
            tree_return: None,
        };
        let mut analysis = Analysis {
            map,
            admitted: std::sync::Arc::new(HashMap::new()),
            additions: 0,
            destinations_grew: vec![0],
            history_grew: vec![0],
            reads: Default::default(),
            kinds: vec!["text"],
            destinations: vec![modes],
            work: 0,
            work_limit: 3,
            owner: BindingScope::Global,
            configured: false,
            history: BTreeSet::new(),
            changed_history: HashSet::new(),
            observed: Vec::new(),
            destinations_changed: false,
            retain_static_output: false,
            plain: false,
            owned_start: false,
            hook_mode: None,
            memoize: true,
        };
        let framed = State {
            command_return: Some(CommandReturn {
                role: Mode::Insert,
                origin: analysis.destinations[0][2],
                entry: initial.mode,
                fresh: false,
            }),
            ..initial
        };
        assert_eq!(analysis.dynamic_destination(framed, false), vec![framed]);
        let with_tail = analysis.dynamic_destination(framed, true);
        assert_eq!(with_tail.len(), analysis.destinations[0].len() + 1);
        assert_eq!(with_tail.last(), Some(&framed));
        assert!(with_tail[..with_tail.len() - 1].iter().all(|state| {
            state.command_return.is_none()
                && state.temporary.is_none()
                && analysis.destinations[state.kind].contains(&state.mode)
        }));
        assert!(analysis.dynamic_destination(initial, false).is_empty());
        let program = Program::new(vec![Action::Editor(C::NextWindow)]).unwrap();
        let error = analysis
            .walk(
                &program,
                CountState::entry(program.inherits_count(), initial),
                "",
                true,
                true,
                None,
            )
            .unwrap_err();
        assert!(error.contains("work bound"), "{error}");
        assert_eq!(
            analysis.work, 5,
            "one input plus four generated destinations"
        );
    }

    #[test]
    fn incremental_admission_matches_full_analysis_for_changed_programs() {
        use super::*;
        let preset = super::super::default_keymap();
        for source in [
            "[move-right, yank]",
            "[insert-newline]",
            "[pane-focus-right, yank]",
            "[selection-undo, insert-newline]",
            "[{if: {mode: select}, then: [yank], else: [insert-newline]}]",
        ] {
            let definitions: Vec<super::super::step::StepDef> =
                serde_yaml::from_str(source).unwrap();
            let program = super::super::step::compile(&definitions, 0, false).unwrap();
            let mut map = preset.clone();
            let mut binding = map
                .bindings
                .iter()
                .find(|b| b.sequence.to_string() == "j" && b.scope == BindingScope::Global)
                .unwrap()
                .clone();
            binding.sequence = KeySequence::parse("F6").unwrap();
            binding.program = program;
            binding.configured_actions = true;
            map.bindings.push(binding);
            map.rebuild_lookup_index();
            let seed =
                preset_reachability(&map, preset).expect("non-expanding override is incremental");
            let normalize = |failures: Vec<Failure>| {
                let mut messages: Vec<_> = failures
                    .into_iter()
                    .map(|failure| {
                        (
                            failure.binding,
                            map.mode_graph()
                                .unwrap()
                                .get(failure.start)
                                .unwrap()
                                .name()
                                .to_owned(),
                            failure.kind,
                        )
                    })
                    .collect();
                messages.sort();
                messages.dedup();
                messages
            };
            assert_eq!(
                normalize(analyze(&map, preset, MAX_WORK, Some(&seed)).0),
                normalize(analyze(&map, preset, MAX_WORK, None).0),
                "{source}"
            );
        }
    }

    #[test]
    fn removed_preset_transitions_require_full_analysis() {
        use super::*;
        let preset = super::super::default_keymap();
        for key in ["x", "X", "v"] {
            let mut map = preset.clone();
            let before = map.bindings.len();
            map.bindings
                .retain(|binding| binding.sequence.to_string() != key);
            assert!(map.bindings.len() < before);
            map.rebuild_lookup_index();
            assert!(preset_reachability(&map, preset).is_none(), "removed {key}");
        }
    }

    #[test]
    fn preview_fixture_preserves_preset_reachability() {
        use super::*;
        let config = serde_yaml::from_str(
            "editor:\n  fast_pane_keys: true\nkey-tables:\n  text-normal:\n    bind:\n      Ctrl-Left: pane-focus-left\n      Ctrl-Right: pane-focus-right\n      Ctrl-Up: pane-focus-up\n      Ctrl-Down: pane-focus-down\n",
        ).unwrap();
        for fast in [false, true] {
            let preset = super::super::keymap_for(fast);
            let result = configured::compile_configuration(&config, &preset);
            assert!(result.errors.is_empty(), "{:?}", result.errors);
            assert!(
                preset_reachability(&result.keymap, &preset).is_some(),
                "fast={fast}"
            );
        }
    }

    #[test]
    fn cached_operator_flow_matches_uncached_reachability_and_has_headroom() {
        use super::*;
        let config: Config = serde_yaml::from_str("keys:\n  preset: vim\n").unwrap();
        for fast in [false, true] {
            let preset = super::super::keymap_for(fast);
            let compiled = configured::compile_configuration(&config, &preset);
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            let (cached_errors, cached_states, cached_work) =
                analyze_with_cache(&compiled.keymap, &preset, MAX_WORK, None, true);
            let (plain_errors, plain_states, plain_work) =
                analyze_with_cache(&compiled.keymap, &preset, usize::MAX, None, false);
            assert_eq!(cached_errors, plain_errors, "fast={fast}");
            assert_eq!(cached_states, plain_states, "fast={fast}");
            eprintln!(
                "Vim preset flow fast={fast}: cached={cached_work}, uncached={plain_work}, limit={MAX_WORK}"
            );
            assert!(cached_work < plain_work);
            assert!(
                cached_work < MAX_WORK / 2,
                "flow must retain substantial headroom: {cached_work}"
            );
            let first = analyze_with_cache(&compiled.keymap, &preset, 3, None, true);
            let second = analyze_with_cache(&compiled.keymap, &preset, 3, None, true);
            assert_eq!(first, second);
            assert!(first.0.iter().any(|error| error.too_large));
        }
    }

    /// Programs after each key of a mode, entered in every way, against the
    /// analysis that repeats everything. A few keys of each kind are enough,
    /// and all the default ones take minutes.
    #[test]
    fn cached_analysis_matches_the_full_one_in_every_kind_of_mode() {
        use super::*;
        const ENTERS: &str = "common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {bind: {':': open-command-palette, l: move-right, G: move-file-end, u: undo, v: {action: mode-enter, arg: select}, d: cut-selection, n: new-buffer, i: {action: mode-enter, arg: insert}, F6: {action: mode-enter, arg: pending}, F7: {action: mode-enter, arg: pending, temporary: true}}}, \
             text-insert: {bind: {F6: {action: mode-enter, arg: pending, temporary: command}}}, \
             directory-normal: {bind: {F6: {action: mode-enter, arg: pending}}}";
        let keys = "F8: [pane-focus-right, selection-undo], F9: {action: mode-enter, arg: normal, keep-count: true}, \
             F10: [{action: cut-selection, continue-on-failure: true}, pane-focus-left], \
             F11: {if: selection-linewise, then: [selection-undo], else: [move-left]}";
        let mut sources = [
            "{if: {mode: normal}, then: [selection-undo], else: [{action: mode-enter, arg: insert}]}",
            "{action: pane-focus-right, continue-on-failure: true}, selection-undo",
            // This fails in some of the states.
            "pane-focus-right, insert-newline",
        ]
        .map(|hook| {
            format!(
                "key-tables: {{{ENTERS}, pending: {{inherits: text-normal, after-each: [{hook}], bind: {{{keys}}}}}}}\n\
                 keys: {{preset: null}}"
            )
        })
        .to_vec();
        sources.extend(
            [
                // Merge reviews refuse steps that a text buffer lets pass.
                "key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: git-merge-review-normal}}}, git-merge-review-normal: {after-each: [selection-undo], bind: {F7: pane-focus-right}}}",
                // Modes and temporary origins found late change what a program
                // that was followed before can do.
                "key-tables: {text-normal: {bind: {F5: {action: mode-enter, arg: mb, temporary: true}}}, ma: {bind: {F5: [selection-collapse, syntax-shrink-selection, {action: mode-enter, arg: mb, temporary: command}, yank]}}, mb: {bind: {F6: [yank, pane-focus-right]}}, mc: {bind: {F6: [{action: move-file-end, count: inherit}, view-page-down, selection-redo, view-page-down]}}, text-insert: {bind: {F5: {action: mode-enter, arg: mb, temporary: true}}}, directory-normal: {after-each: [{if: {mode: select}, then: [yank], else: [selection-undo]}, move-file-end]}}",
            ]
            .map(str::to_owned),
        );
        let preset = super::super::default_keymap();
        let check = |source: &String| {
            let config: Config = serde_yaml::from_str(source).unwrap();
            let compiled = configured::compile_configuration_checked(
                &config,
                preset,
                &mut configured::FlowCheck::Trusted,
            );
            assert!(
                compiled.errors.is_empty(),
                "{source}: {:?}",
                compiled.errors
            );
            let cached = analyze_with_cache(&compiled.keymap, preset, usize::MAX, None, true);
            let plain = analyze_with_cache(&compiled.keymap, preset, usize::MAX, None, false);
            assert_eq!(cached.0, plain.0, "{source}");
            assert_eq!(cached.1, plain.1, "{source}");
            assert!(cached.2 < plain.2, "{source}");
            !cached.0.is_empty()
        };
        let failing = sources.iter().filter(|source| check(source)).count();
        assert!(failing >= 3, "only {failing} of them fail");
    }

    /// A mode of the person's that inherits all of the Vim preset's Normal keys
    /// and stays active after each of them.
    fn large_mode(hook: &str) -> Config {
        serde_yaml::from_str(&format!(
            "key-tables: {{vim-normal: {{bind: {{F10: {{action: mode-enter, arg: mine}}}}}}, mine: {{inherits: vim-normal, after-each: [{hook}], bind: {{F5: undo}}}}}}\n\
             keys: {{preset: vim}}"
        ))
        .unwrap()
    }

    #[test]
    fn a_hook_that_stays_in_a_large_mode_is_followed_once_with_the_same_result() {
        use super::*;
        for hook in ["move-right", "selection-undo"] {
            for fast in [false, true] {
                let preset = super::super::keymap_for(fast);
                let compiled = configured::compile_configuration_checked(
                    &large_mode(hook),
                    &preset,
                    &mut configured::FlowCheck::Trusted,
                );
                assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
                let cached = analyze_with_cache(&compiled.keymap, &preset, MAX_WORK, None, true);
                eprintln!("{hook} in a large mode, fast={fast}: {}", cached.2);
                assert!(cached.0.is_empty(), "{:?}", cached.0);
                assert!(cached.2 < MAX_WORK / 3, "{}", cached.2);
                if !fast {
                    let plain =
                        analyze_with_cache(&compiled.keymap, &preset, usize::MAX, None, false);
                    assert_eq!(cached.0, plain.0);
                    assert_eq!(cached.1, plain.1);
                }
            }
        }
    }

    #[test]
    fn exceeding_the_limit_names_the_large_mode_once_and_keeps_every_other_key() {
        use super::super::configured::{FlowCheck, compile_configuration_checked};
        let config = large_mode("move-right");
        for fast in [false, true] {
            let preset = super::super::keymap_for(fast);
            // Enough for the Vim preset, not for the mode as well.
            let mut flow = FlowCheck::verifying_within(450_000);
            let compiled = compile_configuration_checked(&config, &preset, &mut flow);
            assert_eq!(
                compiled.errors,
                [
                    "key-tables.mine rejected: mode \"mine\" is too large to check; bind or inherit fewer keys in it",
                    "key-tables.vim-normal.bind.F10: unknown editor mode \"mine\"",
                ]
            );
            assert!(!flow.recordable());
            let mut without = config.clone();
            let tables = without.tables.as_mut().unwrap();
            tables.as_mapping_mut().unwrap().remove("mine");
            let expected =
                compile_configuration_checked(&without, &preset, &mut FlowCheck::Trusted);
            assert_eq!(compiled.keymap.bindings(), expected.keymap.bindings());
        }
        // Without modes of the person's, the keys are what is too large.
        let config: Config = serde_yaml::from_str(
            "key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: mine}}}, mine: {bind: {F7: move-left}}}",
        )
        .unwrap();
        let compiled = compile_configuration_checked(
            &config,
            super::super::default_keymap(),
            &mut FlowCheck::verifying_within(1),
        );
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0]
                .starts_with("bindings in key-tables rejected; Runyte preset restored: mode ")
                && compiled.errors[0].contains("too large to check"),
            "{:?}",
            compiled.errors
        );
        assert_eq!(
            compiled.keymap.bindings(),
            super::super::default_keymap().bindings()
        );
    }

    #[test]
    fn command_return_normalization_matches_original_interpreter() {
        use super::*;
        let preset = super::super::default_keymap();
        for body in [
            "move-right",
            "pane-focus-up",
            "[pane-focus-up, insert-newline]",
            "selection-undo",
            "{action: mode-enter, arg: select, temporary: true}",
        ] {
            for hook in [
                "",
                "after-each: [yank, {action: mode-enter, arg: normal}], ",
            ] {
                let source = format!(
                    "key-tables: {{text-insert: {{bind: {{F6: {{action: mode-enter, arg: normal, temporary: command}}}}}}, text-normal: {{bind: {{F7: {{action: mode-enter, arg: pending}}, F8: {body}}}}}, pending: {{{hook}bind: {{F9: {body}}}}}}}"
                );
                let config: Config = serde_yaml::from_str(&source).unwrap();
                let compiled = configured::compile_configuration_checked(
                    &config,
                    preset,
                    &mut configured::FlowCheck::Trusted,
                );
                assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
                let normalized =
                    analyze_with_options(&compiled.keymap, preset, usize::MAX, None, true, true);
                let original =
                    analyze_with_options(&compiled.keymap, preset, usize::MAX, None, false, false);
                assert_eq!(normalized.0, original.0, "{source}");
                assert_eq!(normalized.1, original.1, "{source}");
            }
        }
    }

    #[test]
    fn cached_operator_flow_preserves_combined_program_validation() {
        use super::*;
        let config: Config = serde_yaml::from_str("key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: pending}}}, pending: {after-each: [yank, {action: mode-enter, arg: normal}], bind: {F7: move-right}}}").unwrap();
        let preset = super::super::default_keymap();
        let compiled = configured::compile_configuration(&config, preset);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        for program in [
            Program::new(vec![Action::Editor(C::MoveRight); 16]).unwrap(),
            Program::new(vec![
                Action::Editor(C::SelectionUndo),
                Action::Editor(C::InsertNewline),
            ])
            .unwrap(),
        ] {
            let mut map = (*compiled.keymap).clone();
            let binding = map
                .bindings
                .iter_mut()
                .find(|binding| binding.sequence.to_string() == "F7" && binding.configured_actions)
                .unwrap();
            binding.program = program;
            let cached = analyze_with_cache(&map, preset, usize::MAX, None, true);
            let plain = analyze_with_cache(&map, preset, usize::MAX, None, false);
            assert!(!cached.0.is_empty());
            assert_eq!(cached.0, plain.0);
            assert_eq!(cached.1, plain.1);
        }
    }

    #[test]
    fn cached_hooks_preserve_counts_ownership_temporary_origins_and_dynamic_paths() {
        use super::*;
        let preset = super::super::default_keymap();
        for hook in [
            "[{action: move-file-end, count: inherit}, {action: mode-enter, arg: normal}]",
            "[{action: mode-enter, arg: select, temporary: true}, yank]",
            "[selection-undo]",
            "[new-buffer]",
        ] {
            let source = "key-tables: {text-normal: {bind: {F6: {action: mode-enter, arg: pending}}}, pending: {after-each: HOOK, bind: {F7: move-right, F8: selection-collapse, F9: move-left, F10: selection-collapse-start}}, directory-normal: {bind: {F6: {action: mode-enter, arg: pending}}}}".replace("HOOK", hook);
            let config: Config = serde_yaml::from_str(&source).unwrap();
            let compiled = configured::compile_configuration(&config, preset);
            assert!(compiled.errors.is_empty(), "{hook}: {:?}", compiled.errors);
            for explicit_owner in [false, true] {
                let mut map = (*compiled.keymap).clone();
                if explicit_owner {
                    // The same hook now receives an explicitly owned path as
                    // well as inherited paths; admission must not be shared.
                    let binding = map
                        .bindings
                        .iter_mut()
                        .find(|binding| {
                            binding.configured_actions && binding.sequence.to_string() == "F7"
                        })
                        .unwrap();
                    binding.scope = BindingScope::Media;
                }
                let cached = analyze_with_cache(&map, preset, usize::MAX, None, true);
                let plain = analyze_with_cache(&map, preset, usize::MAX, None, false);
                assert_eq!(cached.0, plain.0, "{hook}, explicit={explicit_owner}");
                assert_eq!(cached.1, plain.1, "{hook}, explicit={explicit_owner}");
            }
        }
    }

    #[test]
    fn cached_hooks_keep_explicit_refusals_separate_from_inherited_paths() {
        use super::*;
        let preset = super::super::default_keymap();
        let config: Config = serde_yaml::from_str("key-tables: {media-normal: {bind: {F6: {action: mode-enter, arg: pending}}}, pending: {after-each: [reindent], bind: {F7: move-right, F8: move-left, F9: move-up}}}").unwrap();
        let compiled = configured::compile_configuration(&config, preset);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let mut map = (*compiled.keymap).clone();
        let mut explicit = 0;
        let mut inherited = 0;
        for (index, binding) in map.bindings.iter_mut().enumerate() {
            if !binding.configured_actions {
                continue;
            }
            match binding.sequence.to_string().as_str() {
                "F7" => {
                    binding.scope = BindingScope::Media;
                    explicit = index;
                }
                "F8" => {
                    binding.scope = BindingScope::Media;
                    binding.configured_actions = false;
                    inherited = index;
                }
                _ => {}
            }
        }
        let cached = analyze_with_cache(&map, preset, usize::MAX, None, true);
        let plain = analyze_with_cache(&map, preset, usize::MAX, None, false);
        assert_eq!(cached.0, plain.0);
        assert_eq!(cached.1, plain.1);
        assert!(
            cached
                .0
                .iter()
                .any(|failure| failure.binding == explicit && failure.kind == "media")
        );
        assert!(!cached.0.iter().any(|failure| failure.binding == inherited));
    }

    #[test]
    fn shipped_preset_has_no_invalid_mode_paths() {
        let map = super::super::default_keymap();
        let failures = super::failures(map, map);
        let mut lines = failures
            .iter()
            .map(|f| {
                format!(
                    "{} {:?} {}: {}",
                    f.kind,
                    map.mode_graph().unwrap().get(f.start).unwrap().name(),
                    map.bindings[f.binding].sequence,
                    f.reason
                )
            })
            .collect::<Vec<_>>();
        lines.sort();
        lines.dedup();
        assert!(lines.is_empty(), "{}", lines.join("\n"));
    }
}
