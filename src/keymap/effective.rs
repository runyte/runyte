// SPDX-License-Identifier: MPL-2.0
//! One effective view for dispatch, discovery, and validation.

use super::{Binding, BindingScope, KeySequence, scope_includes};
use crate::command::Mode;
use std::collections::{HashMap, HashSet};

/// True is an explicit assignment, false an exact inherited-key suppression.
/// Keep identity rather than binding indices so plugin rebuilds retain it.
#[derive(Clone, Debug, Default)]
pub(super) struct Overrides(
    pub HashMap<(Mode, BindingScope), HashMap<KeySequence, bool>>,
    pub Option<std::sync::Arc<super::named::Tables>>,
);

impl Overrides {
    pub fn governing(
        &self,
        mode: Mode,
        scope: BindingScope,
    ) -> HashMap<&KeySequence, (BindingScope, bool)> {
        let mut result = HashMap::new();
        for &parent in BindingScope::ALL {
            if parent != scope
                && scope_includes(scope, parent)
                && let Some(entries) = self.0.get(&(mode, parent))
            {
                for (sequence, &assigned) in entries {
                    result.insert(sequence, (parent, assigned));
                }
            }
        }
        if let Some(entries) = self.0.get(&(mode, scope)) {
            for (sequence, &assigned) in entries {
                result.insert(sequence, (scope, assigned));
            }
        }
        result
    }

    pub fn affects(
        &self,
        mode: Mode,
        scope: BindingScope,
        sequence: &KeySequence,
        descendants: bool,
    ) -> bool {
        self.0.iter().any(|(&(entry_mode, owner), entries)| {
            entry_mode == mode
                && (owner == BindingScope::Global || scope_includes(scope, owner))
                && entries.iter().any(|(changed, &assigned)| {
                    changed == sequence
                        || (assigned && sequence.starts_with(changed))
                        || (descendants && changed.starts_with(sequence))
                })
        })
    }

    pub fn contains(&self, mode: Mode, scope: BindingScope, sequence: &KeySequence) -> bool {
        self.0
            .get(&(mode, scope))
            .is_some_and(|entries| entries.contains_key(sequence))
    }
}

/// The effective views of one list of bindings. Under a named graph many
/// buffer types and roles are in one mode, whose effective table is computed
/// once for all of them.
pub(super) enum Views<'a> {
    Named(super::named::EffectiveIndices<'a>),
    Legacy(&'a [Binding], &'a Overrides),
}

impl<'a> Views<'a> {
    pub fn new(bindings: &'a [Binding], overrides: &'a Overrides) -> Self {
        match &overrides.1 {
            Some(tables) => Self::Named(super::named::EffectiveIndices::new(tables, bindings)),
            None => Self::Legacy(bindings, overrides),
        }
    }

    /// [`indices`] of `mode` in `scope`.
    pub fn indices(&mut self, mode: Mode, scope: BindingScope) -> Vec<usize> {
        match self {
            Self::Named(effective) => effective
                .tables()
                .mode_for(mode, scope)
                .map(|id| effective.get(id).to_vec())
                .unwrap_or_default(),
            Self::Legacy(bindings, overrides) => indices(bindings, overrides, mode, scope),
        }
    }

    /// The effective table of mode `id` of the named graph.
    pub fn named(&mut self, id: super::mode_graph::ModeId) -> &[usize] {
        match self {
            Self::Named(effective) => effective.get(id),
            Self::Legacy(..) => &[],
        }
    }
}

pub(super) fn indices(
    bindings: &[Binding],
    overrides: &Overrides,
    mode: Mode,
    scope: BindingScope,
) -> Vec<usize> {
    if let Some(tables) = &overrides.1 {
        return tables
            .mode_for(mode, scope)
            .map(|id| tables.indices(bindings, id))
            .unwrap_or_default();
    }
    let governing = overrides.governing(mode, scope);
    let admitted = |binding: &Binding| {
        governing
            .get(&binding.sequence)
            .is_none_or(|&(owner, assigned)| assigned && owner == binding.scope)
    };
    let mut scoped = bindings
        .iter()
        .enumerate()
        .filter(|(_, binding)| {
            scope != BindingScope::Global
                && binding.is_active_in(mode)
                && scope_includes(scope, binding.scope)
                && admitted(binding)
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    scoped.sort_by_key(|&index| bindings[index].role);
    let shadowed = scoped
        .iter()
        .map(|&index| &bindings[index].sequence)
        .collect::<HashSet<_>>();
    let mut global = bindings
        .iter()
        .enumerate()
        .filter(|(_, binding)| {
            binding.scope == BindingScope::Global
                && binding.visible_in(mode, scope)
                && admitted(binding)
                && !shadowed.contains(&binding.sequence)
                && !(scope == BindingScope::DirectoryTree
                    && shadowed
                        .iter()
                        .any(|sequence| binding.sequence.starts_with(sequence)))
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    global.sort_by_key(|&index| bindings[index].role);
    scoped.extend(global);
    scoped
}
