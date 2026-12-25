// SPDX-License-Identifier: MPL-2.0

//! Descriptive action contracts shared by configuration and discovery.
//!
//! Effects govern program continuation. Bundled actions can still change modes
//! until the atomic-action migration.
//! Scoped admission is independent of global binding modes until stage 4.

mod classification;
mod editor;
mod hints;
mod views;

use super::{
    ColonCommand, CommandCategory, CommandContext, CommandId, CommandMetadata, CommandSpec,
    EditorCommand, Mode,
};
use crate::keymap::{BindingScope, BindingTarget, admission};

/// The semantic operation after any explicitly pending migration is complete.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SemanticClass {
    Atomic,
    Decision(&'static str),
    ModeAction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SplitStage {
    Stage3,
    Stage4,
    Stage5,
}

/// A pending split takes precedence: such an action is still bundled today,
/// even when its underlying semantic operation is classified Atomic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActionClassification {
    pub semantic: SemanticClass,
    pub pending_split: Option<SplitStage>,
}

impl ActionClassification {
    pub fn description(self) -> String {
        let semantic = match self.semantic {
            SemanticClass::Atomic => "atomic operation".to_owned(),
            SemanticClass::ModeAction => "mode action".to_owned(),
            SemanticClass::Decision(reason) => format!("decision: {reason}"),
        };
        match self.pending_split {
            None => semantic,
            Some(stage) => format!(
                "pending stage {} split; then {semantic}",
                match stage {
                    SplitStage::Stage3 => 3,
                    SplitStage::Stage4 => 4,
                    SplitStage::Stage5 => 5,
                }
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionEffect {
    Selection,
    Text,
    Mode,
    View,
    Pane,
    File,
    Operand,
    Prompt,
    Background,
    Register,
    SearchState,
    Configuration,
    Macro,
    History,
    TerminalInput,
    Application,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountBehavior {
    /// No semantic count; invocation validation still accepts an identity count of one.
    Reject,
    /// Repeat the operation (possibly combined into one transaction).
    Repeat,
    /// Interpret an address or a selection extent; not repeated invocation.
    Interpret,
}

impl CountBehavior {
    pub const fn accepts(self) -> bool {
        !matches!(self, Self::Reject)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OperandArity {
    Zero,
    One,
    Two,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BufferMutation {
    Unchanged,
    /// May reach a text transaction, including after an operand, prompt or
    /// asynchronous result. This is not a writable-buffer admission check.
    MayMutate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActionPolicy {
    /// Only admission under `bind` in a table. Empty for scope-only/internal actions.
    /// Never combine this with the views as a Cartesian admission table.
    pub global_binding_modes: &'static [Mode],
    /// Possible semantic effects across supported views, including bundled
    /// steps and owned continuations, but not unrelated later picker actions
    /// or ubiquitous normalization/redraw bookkeeping. Blocking effects determine continuation;
    /// view descriptions explain differences between implementations. Generic
    /// dispatchers such as ListAccept describe only dispatch itself: callers
    /// must consult the selected action for its effects.
    pub effects: &'static [ActionEffect],
    /// Semantic count support; the physical input grammar has its own policy.
    pub count: CountBehavior,
    /// Interactive character operands, independent of palette arguments.
    pub operands: OperandArity,
    pub buffer_mutation: BufferMutation,
    /// The existing read-only text-buffer gate, after specialized interception.
    pub requires_writable_buffer: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ViewBehavior {
    pub scope: BindingScope,
    pub description: &'static str,
}

/// What an accepted palette argument supplies today. Character operands are
/// deliberately not supplied this way until the argument stage of the plan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArgumentDelivery {
    Invocation,
    ReplacesPrompt,
}

#[derive(Clone, Copy, Debug)]
pub struct ActionArgument {
    pub syntax: super::CommandArguments,
    pub usage: &'static str,
    pub delivery: ArgumentDelivery,
}

#[derive(Clone, Copy, Debug)]
pub struct ActionDescriptor {
    pub id: CommandId,
    /// Canonical action name, prose and capability (not palette aliases).
    pub metadata: CommandMetadata,
    pub category: CommandCategory,
    pub policy: ActionPolicy,
    pub classification: ActionClassification,
    pub uses_register: bool,
    pub supports_extend: bool,
    pub supports_crossed_selection: bool,
    /// The existing palette spelling, aliases, argument format and requirement.
    /// `usage` records formats more precise than Path/FreeText. Presence of
    /// interactive operands never grants a new palette argument form.
    pub palette: Option<&'static CommandSpec>,
    /// Palette discovery context only; keys still reach their workflow guards.
    pub palette_context: Option<CommandContext>,
    /// Overrides to ordinary action prose for specialized view implementations.
    pub view_overrides: &'static [ViewBehavior],
}

impl ActionDescriptor {
    pub fn supports_crossed_selection_in(self, scope: BindingScope) -> bool {
        self.supports_crossed_selection
            && self.supports_extend_in(scope)
            && scope != BindingScope::Terminal
    }

    /// Extension must be implemented by the visible view, not its hidden buffer.
    pub fn supports_extend_in(self, scope: BindingScope) -> bool {
        self.supports_extend
            && match scope {
                BindingScope::DirectoryTree
                | BindingScope::ChangesTree
                | BindingScope::SessionManager => false,
                BindingScope::Media => matches!(
                    self.id,
                    CommandId::Editor(
                        EditorCommand::MoveLeft
                            | EditorCommand::MoveRight
                            | EditorCommand::MoveUp
                            | EditorCommand::MoveDown
                            | EditorCommand::MediaMoveUp
                            | EditorCommand::MediaMoveDown
                    )
                ),
                _ => true,
            }
    }

    /// Continue only when no input owner or deferred work remains. Supplying
    /// prompt input removes that prompt, never independent background work.
    pub fn can_continue(self, parameters: &super::InvocationParameters) -> bool {
        if self.continues_by_outcome() {
            return true;
        }
        let supplies_prompt = matches!(self.id, CommandId::Editor(command)
            if command.supplied_argument().is_some_and(|arg| arg.replaces_prompt()))
            && matches!(
                parameters,
                super::InvocationParameters::OptionalText(Some(_))
            )
            || self.argument().is_some_and(|argument| {
                argument.delivery == ArgumentDelivery::ReplacesPrompt
                    && matches!(
                        parameters,
                        super::InvocationParameters::OptionalText(Some(_))
                            | super::InvocationParameters::OptionalPath(Some(_))
                    )
            });
        !self.policy.effects.iter().any(|effect| match effect {
            ActionEffect::Background => true,
            ActionEffect::Prompt => !supplies_prompt && !self.resumable_prompt(),
            _ => false,
        })
    }

    /// What these actions of a list or a merge review do depends on the
    /// selected row. A binding goes on after them unless they begin something,
    /// or something else then reads the keys.
    fn continues_by_outcome(self) -> bool {
        matches!(
            self.id,
            CommandId::Editor(
                EditorCommand::ListAccept
                    | EditorCommand::ListOpenActions
                    | EditorCommand::ListCloseTarget
                    | EditorCommand::MergeReviewEnter
            )
        )
    }

    /// Accepting one of these prompts resumes the program that opened it, with
    /// the typed text as the step's argument. Other prompts end the program.
    pub fn resumable_prompt(self) -> bool {
        matches!(
            self.id,
            CommandId::Editor(
                EditorCommand::SearchCursorForward
                    | EditorCommand::SearchCursorBackward
                    | EditorCommand::Search
                    | EditorCommand::SearchRegex
                    | EditorCommand::KeepMatchingSelections
                    | EditorCommand::RemoveMatchingSelections
                    | EditorCommand::JoinSelections
                    | EditorCommand::TerminalSearch
                    | EditorCommand::TerminalSearchRegex
                    | EditorCommand::DirectoryTreeSearch
            )
        )
    }

    pub fn argument(self) -> Option<ActionArgument> {
        let spec = self.palette?;
        spec.arguments
            .accepts_arguments()
            .then_some(ActionArgument {
                syntax: spec.arguments,
                usage: spec.usage,
                delivery: if matches!(
                    self.id,
                    CommandId::Editor(
                        EditorCommand::OpenPathFilePicker | EditorCommand::RenameTerminal
                    )
                ) {
                    ArgumentDelivery::ReplacesPrompt
                } else {
                    ArgumentDelivery::Invocation
                },
            })
    }

    /// Description in an admitted view, using the existing scope gate. This
    /// does not grant a binding in any mode or bypass runtime context checks.
    pub fn view(self, scope: BindingScope) -> Option<ViewBehavior> {
        let target = match self.id {
            CommandId::Editor(c) => BindingTarget::Editor(c),
            CommandId::Colon(c) => BindingTarget::Colon(c),
            CommandId::Plugin(_) | CommandId::PluginName(_) => return None,
        };
        admission::admits(scope, target).then(|| {
            self.view_overrides
                .iter()
                .copied()
                .find(|v| v.scope == scope)
                .unwrap_or(ViewBehavior {
                    scope,
                    description: self.metadata.description,
                })
        })
    }
}

/// Semantic motion direction, independent of a selection's orientation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MotionDirection {
    Forward,
    Backward,
    LastFind,
    ReverseLastFind,
}

impl EditorCommand {
    pub const fn motion_direction(self) -> Option<MotionDirection> {
        use MotionDirection::*;
        match self {
            Self::FindNextChar
            | Self::FindTillNextChar
            | Self::FindNextCharOnLine
            | Self::FindTillNextCharOnLine => Some(Forward),
            Self::FindPreviousChar
            | Self::FindTillPreviousChar
            | Self::FindPreviousCharOnLine
            | Self::FindTillPreviousCharOnLine => Some(Backward),
            Self::RepeatFind => Some(LastFind),
            Self::RepeatFindReverse => Some(ReverseLastFind),
            _ => None,
        }
    }

    /// Whether an exclusive step of this motion that cannot move is an empty
    /// operand rather than a no-op, so an operator still runs on it: Vim's
    /// `ch` at a row's first column enters Insert mode. Vim cancels the
    /// operator for the motions not listed, such as `b`.
    pub(crate) const fn takes_empty_operand(self) -> bool {
        matches!(
            self,
            Self::MoveLeftOnLine
                | Self::MoveRightOnLine
                | Self::MoveLineStart
                | Self::MoveFirstNonWhitespace
                | Self::MoveFirstNonBlank
        )
    }

    pub const fn action_policy(self) -> ActionPolicy {
        editor::editor_policy(self)
    }

    pub fn descriptor(self) -> ActionDescriptor {
        CommandId::Editor(self)
            .descriptor()
            .expect("built-in action descriptor")
    }

    fn build_descriptor(self) -> ActionDescriptor {
        let id = CommandId::Editor(self);
        ActionDescriptor {
            id,
            metadata: self.metadata(),
            category: self.category(),
            policy: self.action_policy(),
            classification: classification::editor_classification(self),
            uses_register: matches!(
                self,
                EditorCommand::RepeatLastChange
                    | EditorCommand::RepeatLastChangeCommand
                    | EditorCommand::Yank
                    | EditorCommand::YankLine
                    | EditorCommand::YankLines
                    | EditorCommand::CutCharacters
                    | EditorCommand::CutCharactersForChange
                    | EditorCommand::CutSelection
                    | EditorCommand::CutSelectionForChange
                    | EditorCommand::CutSelectionOrLinesForChange
                    | EditorCommand::BlockCut
                    | EditorCommand::BlockChange
                    | EditorCommand::BlockYank
                    | EditorCommand::BlockPut
                    | EditorCommand::PasteAfter
                    | EditorCommand::PasteBefore
                    | EditorCommand::PasteAfterOrReplace
                    | EditorCommand::PasteBeforeOrReplace
                    | EditorCommand::ReplaceWithRegister
                    | EditorCommand::DirectoryPaste
                    | EditorCommand::TerminalPaste
            ),
            supports_crossed_selection: matches!(
                self,
                EditorCommand::MoveWordForward
                    | EditorCommand::MoveWordBackward
                    | EditorCommand::MoveWordEnd
                    | EditorCommand::MoveLongWordForward
                    | EditorCommand::MoveLongWordBackward
                    | EditorCommand::MoveLongWordEnd
                    | EditorCommand::FindNextChar
                    | EditorCommand::FindPreviousChar
                    | EditorCommand::FindTillNextChar
                    | EditorCommand::FindTillPreviousChar
            ),
            supports_extend: matches!(
                self,
                EditorCommand::MediaMoveUp
                    | EditorCommand::MediaMoveDown
                    | EditorCommand::MoveLeft
                    | EditorCommand::MoveRight
                    | EditorCommand::MoveUp
                    | EditorCommand::MoveDown
                    | EditorCommand::MoveLineStart
                    | EditorCommand::MoveLineEnd
                    | EditorCommand::MoveLineEndDown
                    | EditorCommand::MoveFirstNonWhitespace
                    | EditorCommand::MoveFirstNonBlank
                    | EditorCommand::GotoCountedLine
                    | EditorCommand::MoveFirstNonBlankDown
                    | EditorCommand::MoveFileStart
                    | EditorCommand::MoveLastLine
                    | EditorCommand::MoveFileEnd
                    | EditorCommand::MoveWordForward
                    | EditorCommand::MoveWordBackward
                    | EditorCommand::MoveWordEnd
                    | EditorCommand::MoveWordEndBackward
                    | EditorCommand::MoveLongWordEndBackward
                    | EditorCommand::MoveLongWordForward
                    | EditorCommand::MoveLongWordBackward
                    | EditorCommand::MoveLongWordEnd
                    | EditorCommand::MoveLeftOnLine
                    | EditorCommand::MoveRightOnLine
                    | EditorCommand::MoveWordOrEmptyRowForward
                    | EditorCommand::MoveWordOrEmptyRowBackward
                    | EditorCommand::MoveLongWordOrEmptyRowForward
                    | EditorCommand::MoveLongWordOrEmptyRowBackward
                    | EditorCommand::MoveWordEndForward
                    | EditorCommand::MoveLongWordEndForward
                    | EditorCommand::GotoNextParagraphBoundary
                    | EditorCommand::GotoPreviousParagraphBoundary
                    | EditorCommand::GotoNextParagraph
                    | EditorCommand::GotoPreviousParagraph
                    | EditorCommand::PageUp
                    | EditorCommand::PageDown
                    | EditorCommand::HalfPageUp
                    | EditorCommand::HalfPageDown
                    | EditorCommand::GotoWindowTop
                    | EditorCommand::GotoWindowCenter
                    | EditorCommand::GotoWindowBottom
                    | EditorCommand::FindNextCharOnLine
                    | EditorCommand::FindPreviousCharOnLine
                    | EditorCommand::FindTillNextCharOnLine
                    | EditorCommand::FindTillPreviousCharOnLine
                    | EditorCommand::SearchCursorForward
                    | EditorCommand::SearchCursorBackward
                    | EditorCommand::SearchCursorWordForward
                    | EditorCommand::SearchCursorWordBackward
                    | EditorCommand::SearchCursorRepeat
                    | EditorCommand::SearchCursorReverse
                    | EditorCommand::RepeatFind
                    | EditorCommand::RepeatFindReverse
                    | EditorCommand::FindNextChar
                    | EditorCommand::FindPreviousChar
                    | EditorCommand::FindTillNextChar
                    | EditorCommand::FindTillPreviousChar
                    | EditorCommand::MatchBracket
                    | EditorCommand::MatchPair
            ),
            palette: palette(id),
            palette_context: id.context(),
            view_overrides: views::editor_views(self),
        }
    }
}

impl ColonCommand {
    pub fn descriptor(self) -> ActionDescriptor {
        CommandId::Colon(self)
            .descriptor()
            .expect("built-in action descriptor")
    }

    fn build_descriptor(self) -> ActionDescriptor {
        let id = CommandId::Colon(self);
        let spec = palette(id).expect("every colon action has a palette specification");
        ActionDescriptor {
            id,
            metadata: CommandMetadata {
                name: spec.name,
                description: spec.description,
                capability: id.capability(),
            },
            category: self.category(),
            policy: self.action_policy(),
            classification: classification::colon_classification(self),
            uses_register: false,
            supports_extend: false,
            supports_crossed_selection: false,
            palette: Some(spec),
            palette_context: id.context(),
            view_overrides: &[],
        }
    }

    pub const fn action_policy(self) -> ActionPolicy {
        use ActionEffect::*;
        use ColonCommand as C;
        let effects: &[ActionEffect] = match self {
            C::ChangeDirectory => &[File, Configuration, Prompt, Background, View, Application],
            C::InitializeWorkspace => &[File, Configuration, Background, View, Application],
            C::CloseBuffer | C::ForceCloseBuffer => &[View],
            C::DescribeKey => &[Prompt, View, Mode],
            C::ActionBrowser | C::DescribeMode => &[View, Mode],
            C::CopyBinding | C::CopyMacro => &[Register],
            C::DiffDisk => &[File, View],
            C::DiffRemote => &[Background, View],
            C::DiffOff | C::DiffThis => &[View],
            C::Format => &[Background, Text],
            C::GitDiffSideBySide | C::GitRefresh | C::GitSearchCommits => &[Background, View],
            C::GitIndex => &[Background, View, Mode],
            C::GitDiff => &[Background, View, Mode],
            C::GitCompare => &[Background, View, Mode],
            C::GitBranches
            | C::GitBlame
            | C::GitBlameFile
            | C::GitLog
            | C::GitNetwork
            | C::GitNetworkHead
            | C::GitNetworkAll
            | C::GitNetworkRef
            | C::GitStatus
            | C::GitStashes
            | C::GitWorktrees => &[Background, View, Mode],
            C::GitNetworkChooseRef => &[View],
            C::GitCommit => &[Prompt, Background, File, View, Mode],
            C::GitDiscard
            | C::GitStashTracked
            | C::GitStashAll
            | C::GitStashUntracked
            | C::GitStashApply
            | C::GitStashDrop => &[Prompt, Background, File],
            C::GitStage
            | C::GitStageHunk
            | C::GitUnstageHunk
            | C::GitStageLines
            | C::GitUnstage => &[Background, File],
            C::GitCancel | C::PipeCancel | C::PluginStop | C::PluginRestart | C::LspRestart => {
                &[Background]
            }
            C::ConfigReload => &[Configuration, Background],
            C::Grammar => &[Configuration, Mode, Selection],
            C::MacroSave | C::KeymapExport | C::WriteConfig | C::ForceWriteConfig => &[File],
            C::LspStatus => &[Background, View],
            C::AgentChannel => &[Background, View, Mode],
            C::Notifications => &[View, Mode],
            C::ServiceHealth | C::Plugins | C::Path => &[View],
            C::LogOpen => &[View, Mode],
            C::LspTrust | C::ContextAccess => &[Prompt, Configuration, Background],
            C::Open => &[File, View, Prompt, Background],
            C::Quit | C::ForceQuit => &[Pane, View, Application],
            C::Detach
            | C::QuitAll
            | C::ForceQuitAll
            | C::TerminateQuitAll
            | C::QuitHere
            | C::ForceQuitHere => &[Application],
            C::Reload => &[Prompt, Background, File, Text],
            C::Resize => &[Pane, Prompt, Mode],
            C::Pipe => &[Background, Text],
            C::WriteQuit => &[File, Text, View, Application, Prompt, Background],
            C::WriteBufferClose => &[File, Text, View, Prompt, Background],
            C::SessionAttach | C::SessionList => &[Background, View],
            C::SessionStop | C::SessionClean => &[Background],
            C::SessionRename => &[Background, Configuration],
        };
        ActionPolicy {
            global_binding_modes: &[super::Mode::Normal, super::Mode::Select],
            effects,
            count: CountBehavior::Reject,
            operands: OperandArity::Zero,
            buffer_mutation: if matches!(
                self,
                C::Format | C::Pipe | C::Reload | C::WriteQuit | C::WriteBufferClose
            ) {
                BufferMutation::MayMutate
            } else {
                BufferMutation::Unchanged
            },
            requires_writable_buffer: false,
        }
    }
}

impl CommandId {
    /// Plugins have runtime metadata and are not part of the built-in catalog.
    pub fn descriptor(self) -> Option<ActionDescriptor> {
        static DESCRIPTORS: std::sync::LazyLock<
            std::collections::HashMap<CommandId, ActionDescriptor>,
        > = std::sync::LazyLock::new(|| {
            EditorCommand::ALL
                .iter()
                .copied()
                .map(|c| (CommandId::Editor(c), c.build_descriptor()))
                .chain(
                    ColonCommand::ALL
                        .iter()
                        .copied()
                        .map(|c| (CommandId::Colon(c), c.build_descriptor())),
                )
                .collect()
        });
        DESCRIPTORS.get(&self).copied()
    }
}

fn palette(id: CommandId) -> Option<&'static CommandSpec> {
    super::command_spec(id)
}

#[cfg(test)]
mod indexed_tests {
    use super::*;
    #[test]
    fn cached_descriptors_retain_every_action_contract() {
        for &command in EditorCommand::ALL {
            assert_eq!(
                format!("{:?}", command.descriptor()),
                format!("{:?}", command.build_descriptor())
            );
        }
        for &command in ColonCommand::ALL {
            assert_eq!(
                format!("{:?}", command.descriptor()),
                format!("{:?}", command.build_descriptor())
            );
        }
        assert!(CommandId::Plugin(42).descriptor().is_none());
        for spec in super::super::COMMANDS {
            for name in spec.names() {
                let expected = super::super::COMMANDS
                    .iter()
                    .find(|s| s.name == name || s.aliases.contains(&name))
                    .unwrap();
                assert_eq!(
                    format!("{:?}", super::super::resolve_command(name).unwrap()),
                    format!("{expected:?}")
                );
            }
        }
        assert!(super::super::resolve_command("not-a-command").is_none());
    }
}
