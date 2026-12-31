// SPDX-License-Identifier: MPL-2.0

//! Validation shared by built-in and configured keymaps.

use std::collections::{HashMap, HashSet};

use crate::command::Mode;
use crate::input::KeyCode;

use super::{Binding, BindingNamespace, BindingScope, ContextAction, KeySequence};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum ViolationKind {
    InvalidProgram,
    ReservedGrammarKey,
    /// A binding while typing that starts with a key that types text.
    TextKeyWhileTyping,
    DuplicateEffectiveSequence,
    ExactAndPrefix,
    GlobalScopedShadowing,
    NamespaceDuplicate,
    NamespaceUnreachable,
    NamespaceExecutable,
    AliasBroken,
    ContextActionDuplicate,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Violation {
    pub named_mode: Option<super::mode_graph::ModeId>,
    pub kind: ViolationKind,
    pub mode: Mode,
    pub scope: BindingScope,
    pub sequences: Vec<KeySequence>,
    pub message: String,
}

const MODES: [Mode; 6] = [
    Mode::Normal,
    Mode::Insert,
    Mode::Replace,
    Mode::Select,
    Mode::Command,
    Mode::List,
];

/// Where a namespace check applies, spelled as configuration spells it: the
/// named mode a buffer type's role resolves to, when there is a mode graph.
fn namespace_place(
    overrides: &super::effective::Overrides,
    mode: Mode,
    scope: BindingScope,
) -> String {
    let role = match mode {
        Mode::Normal => "normal",
        Mode::Select => "select",
        Mode::Insert => "insert",
        Mode::Replace => "replace",
        Mode::Command => "command",
        Mode::List => "list",
    };
    let buffer_type = super::named::buffer_type(scope);
    let named = overrides.1.as_ref().and_then(|tables| {
        tables
            .mode_for(mode, scope)
            .and_then(|id| tables.graph.get(id))
            .map(|named| named.name().to_owned())
    });
    match named {
        Some(name) => format!("in mode {name}, the {role} role of buffer type {buffer_type}"),
        None => format!("in {role} {buffer_type}"),
    }
}

pub fn validate(
    bindings: &[Binding],
    namespaces: &[BindingNamespace],
    actions: &[ContextAction],
) -> Vec<Violation> {
    with_overrides(
        bindings,
        namespaces,
        actions,
        &super::effective::Overrides::default(),
    )
}

/// The bindings whose advertised alias does not reach their command, as
/// pairs of the binding's sequence and the alias: the alias part of
/// [`with_input_policy`] alone, for removing such advertisements without
/// validating everything else again.
pub(super) fn broken_aliases(
    bindings: &[Binding],
    overrides: &super::effective::Overrides,
) -> HashSet<(KeySequence, KeySequence)> {
    let mut views: HashMap<(Mode, BindingScope), Vec<usize>> = HashMap::new();
    let mut effective = super::effective::Views::new(bindings, overrides);
    alias_violations(bindings, overrides, |mode, scope| {
        views
            .entry((mode, scope))
            .or_insert_with(|| effective.indices(mode, scope))
            .iter()
            .map(|&index| &bindings[index])
            .collect::<Vec<_>>()
            .into_iter()
    })
    .into_iter()
    .filter_map(
        |violation| match <[KeySequence; 2]>::try_from(violation.sequences) {
            Ok([sequence, alias]) => Some((sequence, alias)),
            Err(_) => None,
        },
    )
    .collect()
}

/// An alias advertises another spelling of its binding's command in each of
/// its modes, so it must reach that command there.
fn alias_violations<'a, V: Iterator<Item = &'a Binding>>(
    bindings: &[Binding],
    overrides: &super::effective::Overrides,
    mut view: impl FnMut(Mode, BindingScope) -> V,
) -> Vec<Violation> {
    let mut violations = Vec::new();
    for binding in bindings {
        let Some(alias) = &binding.alias else {
            continue;
        };
        for &mode in binding.alias_modes.unwrap_or(binding.modes) {
            if overrides
                .1
                .as_ref()
                .is_some_and(|tables| tables.mode_for(mode, binding.scope).is_none())
            {
                continue;
            }
            let reached = view(mode, binding.scope)
                .find(|candidate| candidate.sequence == *alias)
                .map(|candidate| candidate.target);
            if reached != Some(binding.target)
                && !overrides.affects(mode, binding.scope, alias, false)
            {
                violations.push(Violation {
                    named_mode: None,
                    kind: ViolationKind::AliasBroken,
                    mode,
                    scope: binding.scope,
                    sequences: vec![binding.sequence.clone(), alias.clone()],
                    message: format!(
                        "{} advertises alias {}, which does not reach {}",
                        binding.sequence,
                        alias,
                        binding.target.name()
                    ),
                });
            }
        }
    }
    violations
}

pub(super) fn with_overrides(
    bindings: &[Binding],
    namespaces: &[BindingNamespace],
    actions: &[ContextAction],
    overrides: &super::effective::Overrides,
) -> Vec<Violation> {
    with_input_policy(
        bindings,
        namespaces,
        actions,
        overrides,
        Some(&super::ui::Bindings::default()),
    )
}

/// A missing policy defers only dynamic ownership checks until all candidate
/// removals have applied. Structural counts and registry collisions still apply.
pub(super) fn with_input_policy(
    bindings: &[Binding],
    namespaces: &[BindingNamespace],
    actions: &[ContextAction],
    overrides: &super::effective::Overrides,
    policy: Option<&super::ui::Bindings>,
) -> Vec<Violation> {
    let mut violations = Vec::new();
    let mut effective_views = super::effective::Views::new(bindings, overrides);
    if let Some(tables) = &overrides.1 {
        let mut owners = HashSet::new();
        for binding in bindings {
            for owner in binding.owners() {
                if owners.insert((owner, &binding.sequence)) {
                    continue;
                }
                violations.push(Violation {
                    named_mode: tables.graph.id(owner),
                    kind: ViolationKind::DuplicateEffectiveSequence,
                    mode: Mode::Normal,
                    scope: binding.scope,
                    sequences: vec![binding.sequence.clone()],
                    message: format!("duplicate {} in table {owner}", binding.sequence),
                });
            }
        }
        // A conflict between two tables is met in every mode that reads both.
        // One within a table says more to whoever wrote it, so it goes first.
        let mut across_tables = Vec::new();
        for (id, mode) in tables.graph.modes() {
            let effective = effective_views.named(id);
            // By their keys, which every sequence holds canonical, so that a
            // prefix is copied only when it is a conflict.
            let exact: HashSet<&[super::Key]> = effective
                .iter()
                .map(|&index| bindings[index].sequence.as_slice())
                .collect();
            for &index in effective {
                let binding = &bindings[index];
                for length in 1..binding.sequence.len() {
                    let keys = &binding.sequence.as_slice()[..length];
                    if exact.contains(keys) {
                        let prefix = KeySequence::new(keys.iter().copied());
                        // The table both keys are written in, where there is
                        // one, rather than the first table that reads them.
                        let shorter = effective
                            .iter()
                            .map(|&other| &bindings[other])
                            .filter(|other| other.sequence == prefix)
                            .collect::<Vec<_>>();
                        let table = shorter
                            .iter()
                            .copied()
                            .flat_map(Binding::owners)
                            .find(|owner| binding.owned_by(owner));
                        let found = if table.is_some() {
                            &mut violations
                        } else {
                            &mut across_tables
                        };
                        let message = match table {
                            Some(table) => format!(
                                "{prefix} is executable and prefixes {} in table {table}",
                                binding.sequence,
                            ),
                            None => {
                                let owner = |binding: &Binding| {
                                    binding
                                        .owner_in(&tables.graph, id)
                                        .unwrap_or(mode.name())
                                        .to_owned()
                                };
                                across_tables_message(
                                    (&prefix, &owner(shorter[0])),
                                    (&binding.sequence, &owner(binding)),
                                )
                            }
                        };
                        found.push(Violation {
                            named_mode: Some(id),
                            kind: ViolationKind::ExactAndPrefix,
                            mode: Mode::Normal,
                            scope: binding.scope,
                            sequences: vec![prefix.clone(), binding.sequence.clone()],
                            message,
                        });
                    }
                }
            }
        }
        violations.append(&mut across_tables);
    }
    let mut views: HashMap<(Mode, BindingScope), Vec<&Binding>> = HashMap::new();
    let mut scopes = BindingScope::ALL.to_vec();
    for scope in bindings
        .iter()
        .map(|b| b.scope)
        .chain(actions.iter().map(|a| a.scope))
        .chain(namespaces.iter().map(|n| n.scope))
    {
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    for mode in MODES {
        let globals = bindings
            .iter()
            .filter(|binding| binding.is_active_in(mode) && binding.scope == BindingScope::Global)
            .collect::<Vec<_>>();
        for &scope in &scopes {
            let globals = globals
                .iter()
                .copied()
                .filter(|binding| binding.visible_in(mode, scope))
                .collect::<Vec<_>>();
            let effective = effective_views
                .indices(mode, scope)
                .into_iter()
                .map(|index| &bindings[index])
                .collect::<Vec<_>>();

            let mut by_sequence: HashMap<&KeySequence, &Binding> = HashMap::new();
            for binding in &effective {
                if let Err(message) = if binding.binding_mode.is_some() {
                    binding.program.validate_structure()
                } else if binding.macro_binding.is_some() {
                    Ok(())
                } else {
                    binding.program.validate(scope)
                } {
                    violations.push(Violation {
                        named_mode: None,
                        kind: ViolationKind::InvalidProgram,
                        mode,
                        scope,
                        sequences: vec![binding.sequence.clone()],
                        message: message.into(),
                    });
                }
                let modal_reservation = matches!(mode, Mode::Normal | Mode::Select)
                    && !scope.is_merge_review()
                    && binding
                        .sequence
                        .as_slice()
                        .iter()
                        .enumerate()
                        .any(|(index, key)| {
                            (index > 0
                                && policy.is_some_and(|ui| {
                                    ui.lookup_unconditional(super::ui::Owner::GrammarPrefix, *key)
                                        .is_some()
                                }))
                                || (index == 0
                                    && !scope.is_tree()
                                    && key.modifiers.is_empty()
                                    && matches!(key.code, KeyCode::Char('1'..='9')))
                        });
                // Typed text stays text: a key that types a character can't
                // start a binding while typing, where it would be lost.
                if matches!(mode, Mode::Insert | Mode::Replace)
                    && binding.sequence.as_slice().first().is_some_and(|key| {
                        matches!(key.code, KeyCode::Char(_))
                            && !key.modifiers.intersects(
                                crate::input::Modifiers::CONTROL
                                    | crate::input::Modifiers::ALT
                                    | crate::input::Modifiers::SUPER,
                            )
                    })
                {
                    violations.push(Violation {
                        named_mode: None,
                        kind: ViolationKind::TextKeyWhileTyping,
                        mode,
                        scope,
                        sequences: vec![binding.sequence.clone()],
                        // The path the configuration reports names the table.
                        message: format!(
                            "{} starts with a key that types text, which can't start a binding in a typing table",
                            binding.sequence,
                        ),
                    });
                }
                // Discovery observes every prefix of the editing modes, while
                // typing too, so its scroll keys are reserved after the first
                // key of any there. A list's prefix hints do not scroll, and
                // a merge review reads its own keys.
                let hint_reservation = mode != Mode::List
                    && !scope.is_merge_review()
                    && binding.sequence.as_slice().iter().skip(1).any(|key| {
                        policy.is_some_and(|ui| ui.unconditional_hint_action(*key).is_some())
                    });
                if modal_reservation || hint_reservation {
                    violations.push(Violation {
                        named_mode: None,
                        kind: ViolationKind::ReservedGrammarKey,
                        mode,
                        scope,
                        sequences: vec![binding.sequence.clone()],
                        message: reserved_key_message(&binding.sequence, scope, policy),
                    });
                }
                if let Some(previous) = by_sequence.insert(&binding.sequence, binding) {
                    violations.push(Violation {
                        named_mode: None,
                        kind: ViolationKind::DuplicateEffectiveSequence,
                        mode,
                        scope,
                        sequences: vec![previous.sequence.clone(), binding.sequence.clone()],
                        message: format!(
                            "{} reaches both {} and {} in {}",
                            binding.sequence,
                            previous.target.name(),
                            binding.target.name(),
                            place(mode, scope, &[binding, previous])
                        ),
                    });
                }
            }

            let mut proper_prefixes: HashMap<&[super::Key], &KeySequence> = HashMap::new();
            for binding in &effective {
                for length in 1..binding.sequence.len() {
                    proper_prefixes
                        .entry(&binding.sequence.as_slice()[..length])
                        .or_insert(&binding.sequence);
                }
            }
            for binding in &effective {
                if let Some(&longer) = proper_prefixes.get(binding.sequence.as_slice()) {
                    let longer_binding = effective.iter().find(|other| other.sequence == *longer);
                    let pair = std::iter::once(*binding)
                        .chain(longer_binding.copied())
                        .collect::<Vec<_>>();
                    violations.push(Violation {
                        named_mode: None,
                        kind: ViolationKind::ExactAndPrefix,
                        mode,
                        scope,
                        sequences: vec![binding.sequence.clone(), longer.clone()],
                        message: overrides
                            .1
                            .as_ref()
                            .and_then(|tables| {
                                let id = tables.mode_for(mode, scope)?;
                                let owner = |binding: &Binding| {
                                    Some(binding.owner_in(&tables.graph, id)?.to_owned())
                                };
                                let (shorter, longer) =
                                    (owner(binding)?, owner(longer_binding.copied()?)?);
                                (shorter != longer).then_some((shorter, longer))
                            })
                            .map_or_else(
                                || {
                                    format!(
                                        "{} is executable and prefixes {} in {}",
                                        binding.sequence,
                                        longer,
                                        place(mode, scope, &pair)
                                    )
                                },
                                |owners| {
                                    across_tables_message(
                                        (&binding.sequence, &owners.0),
                                        (longer, &owners.1),
                                    )
                                },
                            ),
                    });
                }
            }
            // Sidebars, merge review and media surfaces own their input independently
            // of ordinary text. Their scoped keys may replace text commands;
            // ordinary buffer scopes still may only add bindings.
            if overrides.1.is_none() && scope != BindingScope::Global && !scope.owns_modal_input() {
                let globals_by_sequence = globals
                    .iter()
                    .map(|binding| (&binding.sequence, *binding))
                    .collect::<HashMap<_, _>>();
                for scoped in effective
                    .iter()
                    .filter(|binding| super::scope_includes(scope, binding.scope))
                {
                    if let Some(global) = globals_by_sequence.get(&scoped.sequence)
                        && !overrides.contains(mode, scoped.scope, &scoped.sequence)
                    {
                        violations.push(Violation {
                            named_mode: None,
                            kind: ViolationKind::GlobalScopedShadowing,
                            mode,
                            scope,
                            sequences: vec![scoped.sequence.clone(), global.sequence.clone()],
                            message: format!(
                                "{} shadows global command {} in {}",
                                scoped.sequence,
                                global.target.name(),
                                place(mode, scope, &[scoped])
                            ),
                        });
                    }
                }
            }
            views.insert((mode, scope), effective);
        }
    }

    let mut seen_namespaces = HashSet::new();
    // A table's titles are checked against the modes that read the table.
    let mut seen_titles = HashSet::new();
    if let Some(tables) = &overrides.1 {
        let titled = namespaces
            .iter()
            .filter_map(|namespace| {
                Some((tables.graph.id(namespace.table.as_deref()?)?, namespace))
            })
            .collect::<Vec<_>>();
        let super::effective::Views::Named(effective) = &mut effective_views else {
            unreachable!("the views of a named graph");
        };
        let index = super::named::MenuIndex::with(
            effective,
            titled
                .iter()
                .map(|(table, namespace)| (*table, &namespace.sequence)),
        );
        for (table, namespace) in titled {
            let name = namespace.table.as_deref().unwrap_or_default();
            // Copies of a title for other buffer types, as `preset: null`
            // makes, differ in their modes or scope.
            let kind = if !seen_titles.insert((
                namespace.modes,
                namespace.scope,
                &namespace.sequence,
                &namespace.table,
            )) {
                Some((ViolationKind::NamespaceDuplicate, "is titled twice"))
            } else if index.runs(table, &namespace.sequence) {
                Some((ViolationKind::NamespaceExecutable, "also runs an action"))
            } else if !index.opens(table, &namespace.sequence) {
                Some((ViolationKind::NamespaceUnreachable, "has no key under it"))
            } else {
                None
            };
            if let Some((kind, what)) = kind {
                violations.push(Violation {
                    named_mode: Some(table),
                    kind,
                    mode: Mode::Normal,
                    scope: namespace.scope,
                    sequences: vec![namespace.sequence.clone()],
                    message: format!("menu {} {what} in table {name}", namespace.sequence),
                });
            }
        }
    }
    for namespace in namespaces {
        if overrides.1.is_some() && namespace.table.is_some() {
            continue;
        }
        for &mode in namespace.modes {
            if overrides
                .1
                .as_ref()
                .is_some_and(|tables| tables.mode_for(mode, namespace.scope).is_none())
            {
                continue;
            }
            // Tables give titles one over another; one table gives one.
            if !seen_namespaces.insert((
                mode,
                namespace.scope,
                namespace.sequence.clone(),
                namespace.table.clone(),
            )) {
                violations.push(Violation {
                    named_mode: None,
                    kind: ViolationKind::NamespaceDuplicate,
                    mode,
                    scope: namespace.scope,
                    sequences: vec![namespace.sequence.clone()],
                    message: format!("duplicate menu {}", namespace.sequence),
                });
            }
            let effective = &views[&(mode, namespace.scope)];
            let exact = effective
                .iter()
                .any(|binding| binding.sequence == namespace.sequence);
            let descendant = effective.iter().any(|binding| {
                binding.sequence != namespace.sequence
                    && binding.sequence.starts_with(&namespace.sequence)
            });
            if exact {
                violations.push(Violation {
                    named_mode: None,
                    kind: ViolationKind::NamespaceExecutable,
                    mode,
                    scope: namespace.scope,
                    sequences: vec![namespace.sequence.clone()],
                    message: format!(
                        "menu {} also runs an action {}",
                        namespace.sequence,
                        namespace_place(overrides, mode, namespace.scope)
                    ),
                });
            } else if !descendant
                && !overrides.affects(mode, namespace.scope, &namespace.sequence, true)
            {
                violations.push(Violation {
                    named_mode: None,
                    kind: ViolationKind::NamespaceUnreachable,
                    mode,
                    scope: namespace.scope,
                    sequences: vec![namespace.sequence.clone()],
                    message: format!(
                        "menu {} has no key under it {}",
                        namespace.sequence,
                        namespace_place(overrides, mode, namespace.scope)
                    ),
                });
            }
        }
    }

    violations.extend(alias_violations(bindings, overrides, |mode, scope| {
        views[&(mode, scope)].iter().copied()
    }));

    let mut seen_actions = HashSet::new();
    for action in actions {
        if !seen_actions.insert((action.scope, action.mnemonic)) {
            violations.push(Violation {
                named_mode: None,
                kind: ViolationKind::ContextActionDuplicate,
                mode: Mode::Normal,
                scope: action.scope,
                sequences: vec![KeySequence::from(action.mnemonic)],
                message: format!("duplicate contextual action {}", action.mnemonic),
            });
        }
    }
    violations
}

pub fn assert_valid(keymap: &super::Keymap) {
    let violations = with_input_policy(
        keymap.bindings(),
        keymap.namespaces(),
        keymap.all_context_actions(),
        &keymap.overrides,
        Some(keymap.ui()),
    );
    assert!(
        violations.is_empty(),
        "invalid keymap: {}",
        violations
            .iter()
            .map(|violation| violation.message.as_str())
            .collect::<Vec<_>>()
            .join("; ")
    );
}

/// A key and a longer one that begins with it, in two tables a mode reads.
fn across_tables_message(shorter: (&KeySequence, &str), longer: (&KeySequence, &str)) -> String {
    format!(
        "{} is executable in table {} and prefixes {} in table {}",
        shorter.0, shorter.1, longer.0, longer.1
    )
}

/// Where a conflict is, as a person reads it: the table its keys are written
/// in, the one they share where there is one, or else the mode's label and
/// the buffer type.
fn place(mode: Mode, scope: BindingScope, bindings: &[&Binding]) -> String {
    let shared = bindings.first().and_then(|first| {
        first
            .owners()
            .find(|owner| bindings.iter().all(|binding| binding.owned_by(owner)))
    });
    if let Some(table) =
        shared.or_else(|| bindings.iter().flat_map(|binding| binding.owners()).next())
    {
        return format!("table {table}");
    }
    if scope == BindingScope::Global {
        format!("{} mode", mode.label())
    } else {
        format!("{} mode of {} buffers", mode.label(), scope.name())
    }
}

/// Why `sequence` cannot have a key the editor reserves while a key
/// sequence is pending, and what the person can do instead.
fn reserved_key_message(
    sequence: &KeySequence,
    scope: BindingScope,
    policy: Option<&super::ui::Bindings>,
) -> String {
    use super::ui::{Action, Owner};
    let keys = sequence.as_slice();
    if !scope.is_tree()
        && keys.first().is_some_and(|key| {
            key.modifiers.is_empty() && matches!(key.code, KeyCode::Char('1'..='9'))
        })
    {
        return format!(
            "{sequence}: a digit first starts a count in Normal and Select; begin the sequence with another key"
        );
    }
    let found = keys.iter().skip(1).find_map(|key| {
        let ui = policy?;
        let what = match ui.lookup_unconditional(Owner::GrammarPrefix, *key) {
            Some(Action::Cancel) => "cancels an unfinished key sequence",
            Some(Action::Back) => "steps back in an unfinished key sequence",
            _ => match ui.unconditional_hint_action(*key)? {
                Action::Next | Action::Previous => "scrolls the key hints",
                _ => return None,
            },
        };
        Some((*key, what))
    });
    match found {
        Some((key, what)) => format!(
            "{sequence}: after the first key, {key} {what}; use another key there, or give that role another key in key-tables.prefix.bind"
        ),
        None => {
            format!("{sequence} uses a key the editor reserves while a key sequence is pending")
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        command::EditorCommand,
        keymap::{BindingTarget, Key},
    };

    use super::*;

    const NORMAL: &[Mode] = &[Mode::Normal];

    fn binding(sequence: impl Into<KeySequence>, command: EditorCommand) -> Binding {
        Binding::implemented(NORMAL, sequence, command)
    }

    fn kinds(
        bindings: &[Binding],
        namespaces: &[BindingNamespace],
        actions: &[ContextAction],
    ) -> HashSet<ViolationKind> {
        validate(bindings, namespaces, actions)
            .into_iter()
            .map(|violation| violation.kind)
            .collect()
    }

    #[test]
    fn every_structural_violation_class_is_detected() {
        let duplicate = binding(Key::char('a'), EditorCommand::OpenExplorer);
        assert!(
            kinds(&[duplicate.clone(), duplicate], &[], &[])
                .contains(&ViolationKind::DuplicateEffectiveSequence)
        );

        assert!(
            kinds(
                &[
                    binding(Key::char('a'), EditorCommand::OpenExplorer),
                    binding(
                        [Key::char('a'), Key::char('b')],
                        EditorCommand::OpenFilePicker,
                    ),
                ],
                &[],
                &[],
            )
            .contains(&ViolationKind::ExactAndPrefix)
        );

        let mut scoped = binding(Key::char('a'), EditorCommand::OpenExplorer);
        scoped.scope = BindingScope::Help;
        assert!(
            kinds(
                &[
                    scoped,
                    binding(Key::char('a'), EditorCommand::OpenFilePicker),
                ],
                &[],
                &[],
            )
            .contains(&ViolationKind::GlobalScopedShadowing)
        );

        let namespace = BindingNamespace::global(NORMAL, Key::char('a'), "test");
        assert!(
            kinds(
                &[binding(Key::char('a'), EditorCommand::OpenExplorer)],
                &[namespace],
                &[],
            )
            .contains(&ViolationKind::NamespaceExecutable)
        );
        let namespace = BindingNamespace::global(NORMAL, Key::char('a'), "test");
        assert!(
            kinds(&[], std::slice::from_ref(&namespace), &[])
                .contains(&ViolationKind::NamespaceUnreachable)
        );
        assert!(
            kinds(&[], &[namespace.clone(), namespace], &[])
                .contains(&ViolationKind::NamespaceDuplicate)
        );

        let advertised =
            binding(Key::char('a'), EditorCommand::OpenExplorer).with_alias(Key::char('b'));
        let other = binding(Key::char('b'), EditorCommand::OpenFilePicker);
        assert!(kinds(&[advertised, other], &[], &[]).contains(&ViolationKind::AliasBroken));

        let actions = [
            ContextAction::row(
                BindingScope::Help,
                Key::char('a'),
                "open",
                BindingTarget::Editor(EditorCommand::OpenExplorer),
            ),
            ContextAction::row(
                BindingScope::Help,
                Key::char('a'),
                "find",
                BindingTarget::Editor(EditorCommand::OpenFilePicker),
            ),
        ];
        assert!(kinds(&[], &[], &actions).contains(&ViolationKind::ContextActionDuplicate));
    }

    #[test]
    fn both_built_in_variants_satisfy_the_shared_validator() {
        for fast in [false, true] {
            assert_valid(&crate::keymap::keymap_for(fast));
        }
    }
}
