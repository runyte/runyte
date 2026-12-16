// SPDX-License-Identifier: MPL-2.0

//! Bounded semantic programs, independent of their preset authoring format.

use super::{BindingScope, BindingTarget, actions::Action};
use crate::command::Mode;

pub const MAX_STEPS: usize = 16;
pub const MAX_DEPTH: usize = 4;

/// Conditions shared by embedded and configured programs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Condition {
    Mode(Mode),
    NamedMode(String),
    BufferType(String),
    SelectionHasText,
    MultipleSelections,
    SelectionLinewise,
    RegisterEmpty,
    ReadOnly,
    RecordingMacro,
    ListFilterEmpty,
    TreeEntryExpanded,
    TreeEntryIsDirectory,
    TreeEntryIsRoot,
    MediaAtFit,
    MediaHasSelection,
}

impl Condition {
    pub fn matches_buffer_type(&self, scope: BindingScope) -> bool {
        matches!(self, Self::BufferType(name) if name == super::named::buffer_type(scope))
    }

    pub fn applicable_in(&self, scope: BindingScope) -> bool {
        match self {
            Self::Mode(_)
            | Self::NamedMode(_)
            | Self::BufferType(_)
            | Self::RegisterEmpty
            | Self::ReadOnly
            | Self::SelectionLinewise
            | Self::RecordingMacro => true,
            Self::SelectionHasText | Self::MultipleSelections => !matches!(
                scope,
                BindingScope::Media | BindingScope::DirectoryTree | BindingScope::SessionManager
            ),
            Self::MediaAtFit | Self::MediaHasSelection => scope == BindingScope::Media,
            Self::ListFilterEmpty => false,
            _ => scope == BindingScope::DirectoryTree,
        }
    }

    /// Whether the condition can be asked in a merge review.
    pub fn applicable_in_review(&self) -> bool {
        matches!(self, Self::RegisterEmpty | Self::RecordingMacro)
    }

    /// Whether the condition can be asked in `mode`. In a list, what the pane
    /// under it shows and how it is being edited is no answer.
    pub fn applicable_to(&self, scope: BindingScope, mode: Mode) -> bool {
        if mode == Mode::List {
            return matches!(
                self,
                Self::RegisterEmpty | Self::RecordingMacro | Self::ListFilterEmpty
            );
        }
        self.applicable_in(scope)
    }

    pub fn label(&self) -> String {
        match self {
            Self::Mode(mode) => format!("mode: {}", super::actions::mode_name(*mode)),
            Self::NamedMode(name) => format!("mode: {name}"),
            Self::BufferType(name) => format!("buffer-type: {name}"),
            Self::SelectionHasText => "selection-has-text".into(),
            Self::MultipleSelections => "multiple-selections".into(),
            Self::SelectionLinewise => "selection-linewise".into(),
            Self::RegisterEmpty => "register-empty".into(),
            Self::ReadOnly => "read-only".into(),
            Self::RecordingMacro => "recording-macro".into(),
            Self::ListFilterEmpty => "list-filter-empty".into(),
            Self::TreeEntryExpanded => "tree-entry-expanded".into(),
            Self::TreeEntryIsDirectory => "tree-entry-is-directory".into(),
            Self::TreeEntryIsRoot => "tree-entry-is-root".into(),
            Self::MediaAtFit => "media-at-fit".into(),
            Self::MediaHasSelection => "media-has-selection".into(),
        }
    }
}

/// The condition an entry holds under, its `when:` member: while it does
/// not hold, the table has no entry for the key, which is then unbound there
/// and typed if it is text, with no inherited entry taking its place.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntryCondition {
    /// The surface reading the key has no text field, or an empty one.
    InputEmpty,
    /// The editor runs in a persistent session.
    PersistentSession,
}

impl EntryCondition {
    pub const NAMES: &[&str] = &["input-empty", "persistent-session"];

    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "input-empty" => Ok(Self::InputEmpty),
            "persistent-session" => Ok(Self::PersistentSession),
            _ => Err(format!(
                "unknown condition {name:?} for when; use {}",
                Self::NAMES.join(", ")
            )),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::InputEmpty => "input-empty",
            Self::PersistentSession => "persistent-session",
        }
    }

    /// Why the condition can't be written on an entry of `mode` with
    /// `keys` many keys, if it can't: each is read only where a later stage
    /// has not yet given it a meaning elsewhere. `input-empty` holds in the
    /// overlay lists, and `persistent-session` on a one-key entry of a
    /// typing table, where it is read when the key is pressed.
    pub fn refused_in(self, mode: Mode, keys: usize) -> Option<&'static str> {
        match self {
            Self::InputEmpty if mode != Mode::List => Some(
                "when: input-empty is read only in the overlay lists for now: list, session-manager and tables that inherit them",
            ),
            Self::PersistentSession if !matches!(mode, Mode::Insert | Mode::Replace) => Some(
                "when: persistent-session is read only in the typing tables for now: typing and the tables that inherit it",
            ),
            Self::PersistentSession if keys != 1 => {
                Some("when: persistent-session is read only on an entry of one key for now")
            }
            _ => None,
        }
    }
}

/// The step `terminal-send-key` sending `key`.
fn send_key(key: crate::input::KeyStroke) -> Option<Action> {
    crate::command::CommandInvocation::from_parts(
        crate::command::CommandId::Editor(crate::command::EditorCommand::TerminalSendKey),
        crate::command::InvocationParameters::OptionalText(Some(key.label())),
        crate::command::CommandExecutionContext::default(),
    )
    .ok()
    .map(Action::Invocation)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Step {
    Action(Action),
    ActionWithOptions {
        action: Action,
        options: StepOptions,
    },
    If {
        condition: Condition,
        then: Box<Program>,
        otherwise: Box<Program>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Steps {
    One(Step),
    Many(Box<[Step]>),
}

/// Empty branch bodies are permitted; a binding still requires a nonempty root.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Program(Steps);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Prefix<T> {
    #[default]
    Consume,
    Inherit,
    None,
    Fixed(T),
}

/// Whether an extended motion excludes its destination endpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Exclusivity {
    Inclusive,
    Exclusive,
    Backward,
}

impl std::fmt::Display for Exclusivity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Inclusive => "false",
            Self::Exclusive => "true",
            Self::Backward => "backward",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct StepOptions {
    pub keep_count: bool,
    pub keep_register: bool,
    pub count: Prefix<usize>,
    pub register: Prefix<char>,
    pub extend: Option<bool>,
    pub exclusive: Option<Exclusivity>,
    /// The rest of the program runs even when this step fails. The binding
    /// still fails, and a hook it has not reached does not run.
    pub continue_on_failure: bool,
}

impl StepOptions {
    pub fn validate(self, action: &Action) -> Result<(), &'static str> {
        use crate::command::EditorCommand;
        let mode_enter = action.target() == BindingTarget::Editor(EditorCommand::ModeEnter);
        let register_select =
            action.target() == BindingTarget::Editor(EditorCommand::SelectRegister);
        if self.keep_count && !mode_enter && !register_select {
            return Err("keep-count requires mode-enter or register-select");
        }
        if self.keep_register && !mode_enter {
            return Err("keep-register requires mode-enter");
        }
        if matches!(self.count, Prefix::Fixed(n) if !(1..=999_999).contains(&n)) {
            return Err("count must be between 1 and 999999");
        }
        if matches!(self.register, Prefix::Fixed(c) if c.is_control()) {
            return Err("invalid register name");
        }
        let descriptor = action.target().id().descriptor();
        if self.count != Prefix::Consume && !descriptor.is_some_and(|d| d.policy.count.accepts()) {
            return Err("count requires an action that accepts a count");
        }
        if self.register != Prefix::Consume && !descriptor.is_some_and(|d| d.uses_register) {
            return Err("register requires an action that uses a register");
        }
        if self.extend.is_some() && !descriptor.is_some_and(|d| d.supports_extend) {
            return Err("extend requires a supported motion");
        }
        if self.exclusive == Some(Exclusivity::Backward)
            && !matches!(action.target(), BindingTarget::Editor(command) if command.motion_direction().is_some())
        {
            return Err("exclusive: backward requires a direction-known motion");
        }
        if self.exclusive.is_some() && !descriptor.is_some_and(|d| d.supports_extend) {
            return Err("exclusive requires a supported motion");
        }
        Ok(())
    }
}

/// These scopes own non-text selections; pane half-open spans do not apply.
pub(crate) fn supports_exclusive(scope: BindingScope) -> bool {
    !matches!(
        scope,
        BindingScope::Media | BindingScope::Terminal | BindingScope::DirectoryTree
    )
}

impl Program {
    pub fn conditional(condition: Condition, then: Self, otherwise: Self) -> Self {
        Self::from_steps(vec![Step::If {
            condition,
            then: Box::new(then),
            otherwise: Box::new(otherwise),
        }])
        .expect("bounded built-in conditional")
    }

    pub fn validate(&self, scope: BindingScope) -> Result<(), &'static str> {
        if self.is_empty() {
            return Err("binding program must not be empty");
        }
        self.validate_paths(Some(scope), false)
    }

    pub(super) fn validate_structure(&self) -> Result<(), &'static str> {
        if self.is_empty() {
            return Err("binding program must not be empty");
        }
        self.validate_paths(None, false)
    }

    fn validate_paths(
        &self,
        scope: Option<BindingScope>,
        outer_tail: bool,
    ) -> Result<(), &'static str> {
        for (index, step) in self.steps().iter().enumerate() {
            if let Step::ActionWithOptions { action, options } = step {
                options.validate(action)?;
                if options.exclusive.is_some()
                    && scope.is_some_and(|scope| !supports_exclusive(scope))
                {
                    return Err("exclusive is unavailable for this buffer type");
                }
                if options.extend.is_some()
                    && scope.is_some_and(|scope| {
                        !action
                            .target()
                            .id()
                            .descriptor()
                            .is_some_and(|d| d.supports_extend_in(scope))
                    })
                {
                    return Err("extend is unavailable for this buffer type");
                }
            }
            let tail = outer_tail || index + 1 < self.steps().len();
            match step {
                Step::Action(action) | Step::ActionWithOptions { action, .. }
                    if tail && !action.can_continue() =>
                {
                    return Err("prompt, background or plugin action must end every program path");
                }
                Step::Action(_) | Step::ActionWithOptions { .. } => {}
                Step::If {
                    condition,
                    then,
                    otherwise,
                } => {
                    if scope.is_some_and(|scope| !condition.applicable_in(scope)) {
                        return Err("condition is not available for this buffer type");
                    }
                    then.validate_paths(scope, tail)?;
                    otherwise.validate_paths(scope, tail)?;
                }
            }
        }
        Ok(())
    }

    pub fn single(target: BindingTarget) -> Self {
        Self(Steps::One(Step::Action(match target {
            BindingTarget::Editor(command) => Action::Editor(command),
            _ => Action::Target(target),
        })))
    }

    pub fn new(actions: Vec<Action>) -> Result<Self, &'static str> {
        if actions.is_empty() {
            return Err("expected 1 through 16 program steps");
        }
        Self::from_steps(actions.into_iter().map(Step::Action).collect())
    }

    pub fn from_steps(mut steps: Vec<Step>) -> Result<Self, &'static str> {
        let program = match steps.len() {
            1 => Self(Steps::One(steps.pop().unwrap())),
            _ => Self(Steps::Many(steps.into_boxed_slice())),
        };
        if program.len() > MAX_STEPS || program.depth() > MAX_DEPTH {
            return Err("program exceeds 16 total steps or 4 nesting levels");
        }
        Ok(program)
    }

    /// This program with every `terminal-send-key` that sends `old` sending
    /// `new` instead.
    pub(super) fn respell_send_key(
        &self,
        old: crate::input::KeyStroke,
        new: crate::input::KeyStroke,
    ) -> Self {
        let sends_old = |action: &Action| {
            matches!(action, Action::Invocation(invocation)
                if invocation.id() == crate::command::CommandId::Editor(crate::command::EditorCommand::TerminalSendKey)
                    && matches!(invocation.parameters(), crate::command::InvocationParameters::OptionalText(Some(key)) if *key == old.label()))
        };
        if !self.iter().any(sends_old) {
            return self.clone();
        }
        self.map_actions(&|action| {
            if sends_old(action) {
                send_key(new).unwrap_or_else(|| action.clone())
            } else {
                action.clone()
            }
        })
    }

    /// This program with `change` applied to each action.
    fn map_actions(&self, change: &dyn Fn(&Action) -> Action) -> Self {
        let steps = self
            .steps()
            .iter()
            .map(|step| match step {
                Step::Action(action) => Step::Action(change(action)),
                Step::ActionWithOptions { action, options } => Step::ActionWithOptions {
                    action: change(action),
                    options: *options,
                },
                Step::If {
                    condition,
                    then,
                    otherwise,
                } => Step::If {
                    condition: condition.clone(),
                    then: Box::new(then.map_actions(change)),
                    otherwise: Box::new(otherwise.map_actions(change)),
                },
            })
            .collect();
        Self::from_steps(steps).unwrap_or_else(|_| self.clone())
    }

    /// This program with every `terminal-send-key` written without a key
    /// sending `key`, the key that completes its binding.
    pub(super) fn with_send_key(&self, key: crate::input::KeyStroke) -> Self {
        let unsent = |action: &Action| match action {
            Action::Editor(command) => *command == crate::command::EditorCommand::TerminalSendKey,
            Action::Invocation(invocation) => {
                invocation.id()
                    == crate::command::CommandId::Editor(
                        crate::command::EditorCommand::TerminalSendKey,
                    )
                    && !matches!(
                        invocation.parameters(),
                        crate::command::InvocationParameters::OptionalText(Some(_))
                    )
            }
            _ => false,
        };
        if !self.iter().any(unsent) {
            return self.clone();
        }
        self.map_actions(&|action| {
            if unsent(action) {
                send_key(key).unwrap_or_else(|| action.clone())
            } else {
                action.clone()
            }
        })
    }

    pub fn steps(&self) -> &[Step] {
        match &self.0 {
            Steps::One(step) => std::slice::from_ref(step),
            Steps::Many(steps) => steps,
        }
    }

    fn depth(&self) -> usize {
        self.steps()
            .iter()
            .map(|step| match step {
                Step::Action(_) | Step::ActionWithOptions { .. } => 0,
                Step::If {
                    then, otherwise, ..
                } => 1 + then.depth().max(otherwise.depth()),
            })
            .max()
            .unwrap_or(0)
    }

    pub fn inherits_count(&self) -> bool {
        self.steps().iter().any(|step| match step {
            Step::Action(_) => false,
            Step::ActionWithOptions { options, .. } => options.count == Prefix::Inherit,
            Step::If {
                then, otherwise, ..
            } => then.inherits_count() || otherwise.inherits_count(),
        })
    }

    pub fn has_options(&self) -> bool {
        self.steps().iter().any(|step| match step {
            Step::Action(_) => false,
            Step::ActionWithOptions { .. } => true,
            Step::If {
                then, otherwise, ..
            } => then.has_options() || otherwise.has_options(),
        })
    }

    pub fn has_conditions(&self) -> bool {
        self.depth() > 0
    }

    /// Visit every action in both branches for metadata, never for execution.
    pub fn iter(&self) -> impl Iterator<Item = &Action> {
        let mut current = self.steps().iter();
        let mut stack = Vec::new();
        std::iter::from_fn(move || {
            loop {
                match current.next() {
                    Some(Step::Action(action) | Step::ActionWithOptions { action, .. }) => {
                        return Some(action);
                    }
                    Some(Step::If {
                        then, otherwise, ..
                    }) => {
                        stack.push(current.clone());
                        stack.push(otherwise.steps().iter());
                        current = then.steps().iter();
                    }
                    None => current = stack.pop()?,
                }
            }
        })
    }

    /// The actions this program can run first, one for every path through its
    /// conditions.
    pub fn first_actions(&self) -> Vec<&Action> {
        fn collect<'a>(program: &'a Program, actions: &mut Vec<&'a Action>) -> bool {
            for step in program.steps() {
                match step {
                    Step::Action(action) | Step::ActionWithOptions { action, .. } => {
                        actions.push(action);
                        return false;
                    }
                    Step::If {
                        then, otherwise, ..
                    } => {
                        let passes = [collect(then, actions), collect(otherwise, actions)];
                        if passes == [false, false] {
                            return false;
                        }
                    }
                }
            }
            true
        }
        let mut actions = Vec::new();
        collect(self, &mut actions);
        actions
    }

    /// Whether some path runs `command` after another action.
    pub fn runs_after_another(&self, command: crate::command::EditorCommand) -> bool {
        // Returns whether an action may have run once `program` has.
        fn walk(program: &Program, mut ran: bool, target: BindingTarget, found: &mut bool) -> bool {
            for step in program.steps() {
                match step {
                    Step::Action(action) | Step::ActionWithOptions { action, .. } => {
                        *found |= ran && action.target() == target;
                        ran = true;
                    }
                    Step::If {
                        then, otherwise, ..
                    } => {
                        let taken = walk(then, ran, target, found);
                        ran = walk(otherwise, ran, target, found) || taken;
                    }
                }
            }
            ran
        }
        let mut found = false;
        walk(self, false, command.into(), &mut found);
        found
    }

    pub fn len(&self) -> usize {
        self.steps()
            .iter()
            .map(|step| match step {
                Step::Action(_) | Step::ActionWithOptions { .. } => 1,
                Step::If {
                    then, otherwise, ..
                } => 1 + then.len() + otherwise.len(),
            })
            .sum()
    }
    pub fn is_empty(&self) -> bool {
        self.steps().is_empty()
    }
    pub fn get(&self, index: usize) -> Option<&Action> {
        self.iter().nth(index)
    }
    pub fn last(&self) -> &Action {
        self.iter().last().expect("binding has an action")
    }
    pub fn count_step(&self) -> Option<usize> {
        self.iter().position(|step| {
            step.target()
                .id()
                .descriptor()
                .is_some_and(|d| d.policy.count.accepts())
        })
    }
}

/// Public condition inventory used by the generated guide.
pub const CONDITION_DESCRIPTORS: &[(&str, &str, &str)] = &[
    (
        "selection-has-text",
        "At least one range has different anchor and head offsets; a caret is false",
        "Buffer types with ordinary text selections, including generated buffer types and terminal review; excludes media, directory-tree and UI owners",
    ),
    (
        "multiple-selections",
        "Two or more selection ranges",
        "Buffer types with ordinary text selections, including generated buffer types and terminal review; excludes media, directory-tree and UI owners",
    ),
    (
        "selection-linewise",
        "The selection takes whole lines, because of the mode or of the action that made it; false without an ordinary text selection",
        "Everywhere programs execute; excludes UI owners",
    ),
    (
        "register-empty",
        "Pending selected register has no text or directory entries; after consumption, tests the unnamed register",
        "Everywhere programs execute; lists test the unnamed register",
    ),
    (
        "read-only",
        "The active buffer type's text cannot be edited, including terminal and media surfaces",
        "Everywhere programs execute; excludes UI owners",
    ),
    (
        "{mode: <name>}",
        "Role membership for normal/select/insert/replace; exact named mode otherwise",
        "Everywhere programs execute; excludes UI owners",
    ),
    (
        "{buffer-type: <type>}",
        "Exact buffer-types key; unknown names are rejected",
        "Everywhere programs execute; excludes UI owners",
    ),
    (
        "recording-macro",
        "A macro is currently being recorded",
        "Everywhere programs execute",
    ),
    (
        "list-filter-empty",
        "Nothing has been typed to filter the list",
        "list and session-manager",
    ),
    (
        "tree-entry-expanded",
        "The selected tree entry is expanded",
        "directory-tree",
    ),
    (
        "tree-entry-is-directory",
        "The selected tree entry is a directory",
        "directory-tree",
    ),
    (
        "tree-entry-is-root",
        "The selected tree entry is the tree root",
        "directory-tree",
    ),
    (
        "media-at-fit",
        "The image or PDF page is not zoomed beyond fitting its pane",
        "media",
    ),
    (
        "media-has-selection",
        "PDF text or an image region is selected",
        "media",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::EditorCommand as C;

    #[test]
    fn first_actions_follow_every_path_to_its_first_action() {
        let one = |command| Program::single(BindingTarget::Editor(command));
        let none = || Program::from_steps(Vec::new()).unwrap();
        let branch = |then, otherwise| Step::If {
            condition: Condition::RecordingMacro,
            then: Box::new(then),
            otherwise: Box::new(otherwise),
        };
        let action = |command| Step::Action(Action::Editor(command));
        let firsts = |steps| {
            Program::from_steps(steps)
                .unwrap()
                .first_actions()
                .into_iter()
                .map(Action::target)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            firsts(vec![action(C::ListNext), action(C::ListAccept)]),
            [C::ListNext.into()]
        );
        assert_eq!(
            firsts(vec![
                branch(one(C::ListNext), one(C::ListPrevious)),
                action(C::ListAccept),
            ]),
            [C::ListNext.into(), C::ListPrevious.into()]
        );
        // An empty branch reaches what follows the condition.
        assert_eq!(
            firsts(vec![
                branch(one(C::ListNext), none()),
                action(C::ListAccept),
                action(C::ListClose),
            ]),
            [C::ListNext.into(), C::ListAccept.into()]
        );
    }
}
