// SPDX-License-Identifier: MPL-2.0
//! View names and compatibility action admission during the mode migration.

use super::{BindingAvailability, BindingScope, BindingTarget, actions};
use crate::command::Mode;

impl BindingScope {
    pub fn name(self) -> &'static str {
        match self {
            Self::Plugin(_) => "plugin",
            Self::Global => "global",
            Self::Media => "media",
            Self::PdfPages => "pdf-pages",
            Self::Directory => "directory",
            Self::DirectoryTree => "directory-tree",
            Self::Settings => "settings",
            Self::GitStatus => "git-status",
            Self::GitBranches => "git-branches",
            Self::GitConflicts => "git-conflicts",
            Self::GitConflictFile => "git-conflict-file",
            Self::GitConflictMarkdown => "git-conflict-markdown",
            Self::GitMergeReview => "git-merge-review",
            Self::GitMergeDetail => "git-merge-detail",
            Self::GitMergeInput => "git-merge-input",
            Self::GitWorktrees => "git-worktrees",
            Self::GitComparison => "git-comparison",
            Self::GitRevisionDiff => "git-revision-diff",
            Self::GitLog => "git-log",
            Self::GitNetwork => "git-network",
            Self::GitBlame => "git-blame",
            Self::GitStash => "git-stash",
            Self::WorkspaceSearch => "workspace-search",
            Self::Help => "help",
            Self::CommitMessage => "commit-message",
            Self::Diff => "diff",
            Self::Markdown => "markdown",
            Self::Terminal => "terminal",
            Self::SessionManager => "session-manager",
        }
    }
}

pub(crate) fn admit(scope: BindingScope, mode: Mode, name: &str) -> Option<BindingTarget> {
    use std::{collections::HashMap, sync::LazyLock};
    type Inventory = HashMap<(BindingScope, Mode), HashMap<&'static str, BindingTarget>>;
    static INVENTORY: LazyLock<Inventory> = LazyLock::new(|| {
        let defaults = super::default_keymap();
        let mut inventory = HashMap::new();
        for &scope in BindingScope::ALL {
            for mode in [
                Mode::Normal,
                Mode::Select,
                Mode::Insert,
                Mode::Replace,
                Mode::List,
            ] {
                let mut actions = defaults
                    .bindings_for_scope(mode, scope)
                    .filter(|binding| binding.availability == BindingAvailability::Implemented)
                    .flat_map(|binding| {
                        std::iter::once(binding.target)
                            .chain(binding.program.iter().map(|action| action.target()))
                            .map(|target| (target.name(), target))
                    })
                    .collect::<HashMap<_, _>>();
                if matches!(mode, Mode::Normal | Mode::Select) {
                    actions.extend(
                        defaults
                            .context_actions(scope)
                            .map(|action| (action.target.name(), action.target)),
                    );
                    actions.extend(
                        super::admission::keyless(scope)
                            .iter()
                            .map(|&command| (command.metadata().name, command.into())),
                    );
                }
                if !scope.owns_modal_input()
                    && mode != Mode::List
                    && !(scope == BindingScope::Terminal && mode == Mode::Insert)
                {
                    for &command in crate::command::EditorCommand::ALL {
                        if super::actions::editor_modes(command).contains(&mode) {
                            actions
                                .entry(command.metadata().name)
                                .or_insert(BindingTarget::Editor(command));
                        }
                    }
                }
                if mode == Mode::List {
                    let command = crate::command::EditorCommand::ListClearFilter;
                    actions.insert(command.metadata().name, BindingTarget::Editor(command));
                }
                // Inherited document defaults are not terminal/tree capabilities.
                // Runtime refusal and configured admission must agree even when
                // a refused document key remains inherited.
                if matches!(scope, BindingScope::Terminal | BindingScope::DirectoryTree) {
                    actions.retain(|_, target| super::admission::admits(scope, *target));
                }
                actions.retain(|_, target| match target {
                    BindingTarget::Editor(command) => {
                        !crate::command::INTERNAL_EDITOR_COMMANDS.contains(command)
                    }
                    _ => true,
                });
                inventory.insert((scope, mode), actions);
            }
        }
        inventory
    });
    INVENTORY.get(&(scope, mode))?.get(name).copied()
}

/// Additional owner-specific action names, generated from admission metadata.
pub(super) fn reference() -> String {
    use std::{collections::BTreeMap, fmt::Write};
    let mut out = String::from(
        "\n## Scoped actions\n\nUse an action name or null in `key-tables.<mode>.bind`. Named modes also support\nthe applicable shared actions above. These additional actions belong to the\nindicated buffer owner; raw UI input remains under `keys.ui`.\n\n",
    );
    let defaults = super::default_keymap();
    for &scope in BindingScope::ALL {
        let mut extra = BTreeMap::<&str, Vec<&str>>::new();
        for mode in [
            Mode::Normal,
            Mode::Select,
            Mode::Insert,
            Mode::Replace,
            Mode::List,
        ] {
            if ((scope == BindingScope::Global || scope == BindingScope::SessionManager)
                != (mode == Mode::List))
                || (scope.is_merge_review() && mode != Mode::Normal)
                || (scope == BindingScope::Terminal && mode == Mode::Replace)
            {
                continue;
            }
            let targets = defaults
                .bindings_for_scope(mode, scope)
                .flat_map(|binding| {
                    std::iter::once(binding.target)
                        .chain(binding.program.iter().map(|action| action.target()))
                })
                .chain(defaults.context_actions(scope).map(|action| action.target))
                .chain(
                    super::admission::keyless(scope)
                        .iter()
                        .map(|&command| command.into()),
                )
                .chain((mode == Mode::List).then_some(BindingTarget::Editor(
                    crate::command::EditorCommand::ListClearFilter,
                )));
            for target in targets {
                if admit(scope, mode, target.name()).is_none() {
                    continue;
                }
                if matches!(target, BindingTarget::Editor(command) if actions::editor_modes(command).contains(&mode))
                    || matches!(target, BindingTarget::Colon(_))
                {
                    continue;
                }
                let modes = extra.entry(target.name()).or_default();
                if !modes.contains(&actions::mode_name(mode)) {
                    modes.push(actions::mode_name(mode));
                }
            }
        }
        if extra.is_empty() {
            continue;
        }
        let _ = writeln!(out, "### {}\n", scope.name());
        for (name, modes) in extra {
            let _ = writeln!(out, "- `{name}`: {}", modes.join(", "));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
#[path = "../tests/scoped_bindings.rs"]
mod tests;

/// The rule for the keys of an entry in a list table, `list` and
/// `session-manager` and the tables that inherit them: at most
/// [`super::ui::MAX_SEQUENCE`] keys, the controls' limit, and no key that
/// types filter text (`ui::typed_character`), but for an entry of one key
/// that holds only while the filter is empty (`when: input-empty`). `Esc`
/// and `Backspace` after the first key are refused as in the other tables.
pub(super) fn list_entry_rule(
    sequence: &super::KeySequence,
    input_empty: bool,
) -> Result<(), String> {
    let keys = sequence.as_slice();
    if keys.len() > super::ui::MAX_SEQUENCE {
        return Err(format!(
            "a list entry has at most {} keys",
            super::ui::MAX_SEQUENCE
        ));
    }
    let Some(text) = keys
        .iter()
        .find(|key| super::ui::typed_character(**key).is_some())
    else {
        return Ok(());
    };
    let text = text.label();
    if keys.len() == 1 {
        if input_empty {
            return Ok(());
        }
        return Err(format!(
            "{text} is filter text in a list; write {{ steps: [...], when: input-empty }} so the \
             entry holds only while the filter is empty, or null to remove the preset's entry"
        ));
    }
    Err(format!(
        "{text} is filter text in a list, so an entry of several keys can't have it"
    ))
}

pub(super) fn validate_keys(
    scope: BindingScope,
    mode: Mode,
    sequence: &super::KeySequence,
    value: &serde_yaml::Value,
    base: &super::Keymap,
) -> Result<(), String> {
    use crate::input::{KeyCode, Modifiers};
    let first = sequence.as_slice()[0];

    if matches!(mode, Mode::Normal | Mode::Select)
        && !scope.is_merge_review()
        && scope != BindingScope::DirectoryTree
        && first.modifiers.is_empty()
        && matches!(first.code, KeyCode::Char('1'..='9'))
    {
        return Err("leading counts remain structural input".into());
    }

    if sequence.as_slice().iter().skip(1).any(|key| {
        if scope.is_merge_review() {
            base.ui()
                .lookup_unconditional(super::ui::Owner::MergePrefix, *key)
                .is_some()
        } else {
            !value.is_null()
                && if matches!(mode, Mode::Normal | Mode::Select) {
                    base.ui()
                        .lookup_unconditional(super::ui::Owner::GrammarPrefix, *key)
                        .is_some()
                } else {
                    matches!(key.code, KeyCode::Escape | KeyCode::Backspace)
                }
        }
    }) {
        return Err("key is owned by overlay dismissal or prefix cancellation".into());
    }

    // Digits are the structural session numbers.
    let unmodified = !first
        .modifiers
        .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER);
    if mode == Mode::List && matches!(first.code, KeyCode::Char('1'..='9')) && unmodified {
        return Err("key is owned by structural input or an unmigrated UI action".into());
    }
    // A list takes a key that types as filter text; `null` removes an entry.
    if mode == Mode::List && !value.is_null() {
        let input_empty = value.get("when").and_then(serde_yaml::Value::as_str)
            == Some(super::program::EntryCondition::InputEmpty.name());
        list_entry_rule(sequence, input_empty)?;
    }
    if (mode == Mode::List
                    && matches!(first.code, KeyCode::Char('1'..='9'))
                    && unmodified)
                    || (matches!(mode, Mode::Normal | Mode::Select)
                        && !scope.is_merge_review()
                        && scope != BindingScope::DirectoryTree
                        && first.code == KeyCode::Tab
                        && first.modifiers.is_empty()
                        && base.ui().lookup_unconditional(super::ui::Owner::ContextLauncher, first).is_some())
                    || (scope == BindingScope::GitMergeInput
                        && sequence.as_slice().iter().any(|key| {
                            base.ui().lookup_unconditional(super::ui::Owner::MergeAcknowledgment, *key).is_some()
                                || matches!(key.code, KeyCode::Char(c) if c.is_control() || key.modifiers.is_empty() || key.modifiers == Modifiers::SHIFT)
                        }))
                {
                    return Err(
                        "key is owned by structural input or an unmigrated UI action".into(),
                    );
                }
    Ok(())
}
