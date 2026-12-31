// SPDX-License-Identifier: MPL-2.0
//! The effective named table shared by execution and discovery.
use super::{
    Binding, BindingScope, KeySequence,
    mode_graph::{
        BufferTypes, DEFAULT_ROLES, Definitions, EditingRole, ModeGraph, ModeId, RoleNames,
    },
};
use crate::command::{EditorCommand, Mode};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub(super) struct Tables {
    pub graph: ModeGraph,
    pub definitions: Definitions,
    pub buffer_types: BufferTypes,
    /// Exact tombstones block the same inherited key, not descendants.
    pub removed: HashMap<String, HashSet<KeySequence>>,
    /// Those of `removed` that nobody wrote: a longer key took their place.
    pub replaced: Vec<Replaced>,
    pub plugin_modes: HashSet<String>,
    /// The person's own sections, once they can affect the modes.
    pub person: Option<std::sync::Arc<Person>>,
}

/// An action a longer key took away from a table, because the longer key
/// begins with the action's keys.
#[derive(Clone, Debug)]
pub(super) struct Replaced {
    /// The table of the longer key.
    pub table: String,
    pub sequence: KeySequence,
    /// The longer key, as its table spells it.
    pub by: String,
    /// The table the action came from: another one, or `table` itself for a
    /// layered preset's own key there.
    pub from: String,
    pub description: String,
    /// The tables that lost the action, `table` first if it did, without those
    /// that inherit one of them. Empty when a longer key of another table took it already.
    pub lost_in: Vec<String>,
    /// Whether the longer key is a preset file's rather than the person's.
    pub from_file: bool,
}

/// Whether the person wrote `binding`, in their configuration or in a preset
/// file.
fn is_persons(binding: &Binding) -> bool {
    binding.configured_actions && (!binding.from_preset || binding.from_preset_file)
}

/// What the person wrote, which tells their modes, buffer types and keys from
/// a preset's once both are merged.
#[derive(Clone, Debug)]
pub(super) struct Person {
    pub modes: Option<serde_yaml::Value>,
    pub buffer_types: Option<serde_yaml::Value>,
    pub bind: Option<serde_yaml::Value>,
    /// The preset whose tables go under those of `bind`.
    pub preset: Option<super::presets::Overlay>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Section {
    Modes,
    BufferTypes,
}

impl Section {
    pub fn name(self) -> &'static str {
        match self {
            Self::Modes => "key-tables",
            Self::BufferTypes => "buffer-types",
        }
    }

    /// The path of entry `name`, as the document being compiled spells it.
    pub fn path(self, name: &str) -> String {
        match self {
            Self::Modes => super::table_section::table_path(name),
            Self::BufferTypes => format!("{}.{name}", self.name()),
        }
    }
}

/// Whether `section` has an entry at `path`.
fn has(section: &Option<serde_yaml::Value>, path: &[&str]) -> bool {
    section.as_ref().is_some_and(|section| {
        path.iter()
            .try_fold(section, |value, name| value.get(name))
            .is_some()
    })
}

pub(super) fn buffer_type(scope: BindingScope) -> &'static str {
    match scope {
        BindingScope::Global | BindingScope::Plugin(_) | BindingScope::SessionManager => "text",
        _ => scope.name(),
    }
}

pub(super) fn required_buffer_types() -> Vec<&'static str> {
    BindingScope::ALL
        .iter()
        .copied()
        .filter(|s| *s != BindingScope::SessionManager)
        .map(buffer_type)
        .collect()
}

/// Validate only role resolution here; sequential mode flow belongs to stage 5.
/// Effective tables ensure overrides and tombstones hide ancestor bindings.
/// The modes and roles `binding`'s program enters, as `mode-enter` names them.
pub(super) fn mode_entry_targets(binding: &Binding) -> Vec<&str> {
    program_entry_targets(&binding.program)
}

/// The modes and roles `program` enters, as `mode-enter` names them.
pub(super) fn program_entry_targets(program: &super::program::Program) -> Vec<&str> {
    use crate::command::{CommandId, EditorCommand, InvocationParameters};
    program
        .iter()
        .filter_map(|action| {
            let super::actions::Action::Invocation(invocation) = action else {
                return None;
            };
            if invocation.id() != CommandId::Editor(EditorCommand::ModeEnter) {
                return None;
            }
            match invocation.parameters() {
                InvocationParameters::OptionalText(Some(target))
                | InvocationParameters::TemporaryMode(target)
                | InvocationParameters::OneCommandMode(target) => Some(target.as_str()),
                _ => None,
            }
        })
        .collect()
}

pub(super) fn role_target_errors(map: &super::Keymap) -> Vec<String> {
    let Some(tables) = &map.overrides.1 else {
        return Vec::new();
    };
    // Programs can be inherited by many modes and buffer types. Inspect their
    // leaves once, then resolve only entry targets in each reachable context.
    let targets: Vec<Vec<&str>> = map.bindings.iter().map(mode_entry_targets).collect();
    let empty_sequence = KeySequence(Vec::new());
    let mut errors = Vec::new();
    for kind in tables.buffer_types.keys() {
        let mut pending = EditingRole::ALL
            .into_iter()
            .filter_map(|role| tables.graph.role_mode(kind, role))
            .collect::<Vec<_>>();
        let mut seen = HashSet::new();
        while let Some(mode) = pending.pop() {
            if !seen.insert(mode) {
                continue;
            }
            // The empty prefix contains every effective binding, already resolved
            // for execution (including inheritance, overrides and tombstones).
            let effective = map
                .lookup_index
                .get(&super::LookupContext::Named(mode))
                .and_then(|sequences| sequences.get(&empty_sequence));
            for &index in effective.into_iter().flat_map(|entry| &entry.continuations) {
                let binding = &map.bindings[index];
                for &target in &targets[index] {
                    match tables.graph.entry_mode(kind, target) {
                        Some(destination) => pending.push(destination),
                        None => errors.push(format!(
                            "buffer type {kind:?}, mode {:?}, key {:?}: mode-enter role {target:?} is unavailable",
                            tables.graph.get(mode).expect("same graph").name(), binding.sequence.to_string()
                        )),
                    }
                }
            }
        }
    }
    errors
}

impl Tables {
    /// The mode a failure belongs to: the one whose `after-each` failed, or the
    /// one the key was pressed in.
    pub fn mistaken_mode(&self, failure: &super::flow::Failure) -> ModeId {
        failure
            .in_hook()
            .then(|| self.graph.after_each_source(failure.start))
            .flatten()
            .unwrap_or(failure.start)
    }

    /// The person's modes or buffer types that make the key fail. None if the
    /// failure does not come from them.
    pub fn person_sections(&self, failure: &super::flow::Failure) -> Vec<(Section, String)> {
        let Some(person) = &self.person else {
            return Vec::new();
        };
        let name = |id| self.graph.get(id).expect("same graph").name();
        let declares = |id, properties: &[&str]| {
            properties
                .iter()
                .any(|property| has(&person.modes, &[name(id), property]))
        };
        // A key that enters a role the person's buffer type writes `null`
        // is that buffer type's mistake, not the mistake of the table the
        // key is in: the table works in every other buffer type, as a table
        // a merge review reaches keeps the keys that enter its missing roles.
        if failure
            .reason
            .split_once("mode-enter role \"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .is_some_and(|(role, _)| {
                person
                    .buffer_types
                    .as_ref()
                    .and_then(|types| types.get(failure.kind.as_str()))
                    .and_then(|roles| roles.get(role))
                    .is_some_and(serde_yaml::Value::is_null)
            })
        {
            return vec![(Section::BufferTypes, failure.kind.clone())];
        }
        let mode = self.mistaken_mode(failure);
        if (failure.in_hook() && declares(mode, &["after-each"]))
            || (failure.too_large && has(&person.modes, &[name(mode)]))
        {
            return vec![(Section::Modes, name(mode).into())];
        }
        let modes = self
            .graph
            .chain(failure.start)
            .filter(|&id| declares(id, &["inherits", "use-bindings"]))
            .map(|id| (Section::Modes, name(id).to_owned()))
            .collect::<Vec<_>>();
        if modes.is_empty() {
            if has(&person.buffer_types, &[&failure.kind]) {
                return vec![(Section::BufferTypes, failure.kind.clone())];
            }
            if self.role_from_persons_default(person, failure) {
                return vec![(Section::BufferTypes, DEFAULT_ROLES.into())];
            }
        }
        modes
    }

    /// Whether the key fails in a role that a buffer type the person did
    /// not write takes from the person's own `default`.
    fn role_from_persons_default(&self, person: &Person, failure: &super::flow::Failure) -> bool {
        let Some(role) = self.graph.editing_role(&failure.kind, failure.start) else {
            return false;
        };
        let written = person
            .buffer_types
            .as_ref()
            .and_then(|types| types.get(DEFAULT_ROLES))
            .and_then(|default| default.get(role.name()))
            .is_some_and(|name| !name.is_null());
        let left_out = match self.buffer_types.get(&failure.kind) {
            Some(RoleNames::Explicit(roles)) => !roles.contains_key(&role),
            _ => false,
        };
        written && left_out
    }

    /// Whether `binding` comes from a preset and fails because of what the
    /// person's modes or buffer types make of it. The key is fine in the
    /// preset's own modes, so it is not the one to drop.
    pub fn fails_by_modes(&self, binding: &Binding, failure: &super::flow::Failure) -> bool {
        binding.from_preset && !self.person_sections(failure).is_empty()
    }

    pub fn mode_for(&self, mode: Mode, scope: BindingScope) -> Option<ModeId> {
        let role = match mode {
            Mode::Normal => EditingRole::Normal,
            Mode::Select => EditingRole::Select,
            Mode::Insert => EditingRole::Insert,
            Mode::Replace => EditingRole::Replace,
            Mode::Command => return None,
            Mode::List => {
                if scope.is_merge_review() {
                    return None;
                }
                return self.graph.id(if scope == BindingScope::SessionManager {
                    "session-manager"
                } else {
                    "list"
                });
            }
        };
        if let BindingScope::Plugin(plugin) = scope
            && let Some(id) = self.graph.id(&format!("plugin-{plugin}-{}", role.name()))
        {
            return Some(id);
        }
        self.graph.role_mode(buffer_type(scope), role)
    }

    /// Empty children share their ancestor's lookup table, but retain their own
    /// identity and input policy. Keep this cache local to one binding revision.
    pub fn all_indices(&self, bindings: &[Binding]) -> Vec<(ModeId, Vec<usize>)> {
        let owners: HashSet<_> = bindings.iter().flat_map(Binding::owners).collect();
        let mut effective = EffectiveIndices::new(self, bindings);
        self.graph
            .modes()
            .map(|(mode, _)| {
                let owner = self
                    .graph
                    .chain(mode)
                    .find(|&id| {
                        let entry = self.graph.get(id).expect("same graph");
                        entry
                            .authored()
                            .use_bindings
                            .as_ref()
                            .is_some_and(|imports| !imports.is_empty())
                            || owners.contains(entry.name())
                            || self
                                .removed
                                .get(entry.name())
                                .is_some_and(|keys| !keys.is_empty())
                            || entry.parent().is_none()
                    })
                    .expect("chain includes a root");
                (mode, effective.get(owner).to_vec())
            })
            .collect()
    }

    pub fn indices(&self, bindings: &[Binding], mode: ModeId) -> Vec<usize> {
        self.effective(bindings, mode, |name| {
            bindings
                .iter()
                .enumerate()
                .filter(|(_, binding)| binding.owned_by(name))
                .map(|(index, _)| index)
                .collect()
        })
    }

    /// The indices of the bindings `mode` reads, given those each table
    /// owns, in their order in `bindings`.
    fn effective(
        &self,
        bindings: &[Binding],
        mode: ModeId,
        owned: impl Fn(&str) -> Vec<usize>,
    ) -> Vec<usize> {
        #[cfg(test)]
        WORK.with(|work| work.indices.set(work.indices.get() + 1));
        let mut seen = HashSet::new();
        let mut leaves = HashSet::new();
        let mut result = Vec::new();
        for id in self.graph.binding_chain(mode) {
            let name = self.graph.get(id).expect("same graph").name();
            if let Some(removed) = self.removed.get(name) {
                seen.extend(removed.iter());
            }
            let mut own = owned(name)
                .into_iter()
                .map(|index| (index, &bindings[index]))
                .filter(|(_, binding)| {
                    !binding.retained_default
                        || self.graph.chain(mode).any(|ancestor| ancestor == id)
                })
                .collect::<Vec<_>>();
            own.sort_by_key(|(_, binding)| binding.role);
            let mut added = Vec::new();
            for (index, binding) in own {
                if seen.insert(&binding.sequence)
                    && !(1..=binding.sequence.len())
                        .any(|len| leaves.contains(&binding.sequence.as_slice()[..len]))
                {
                    result.push(index);
                    added.push(binding.sequence.as_slice());
                }
            }
            leaves.extend(added);
        }
        result
    }
}

/// The effective table of each mode over one list of bindings, each computed
/// once. The bindings are grouped by the tables that own them first, so a
/// mode's table reads the bindings of the tables in its chain rather than
/// every binding once per table.
pub(super) struct EffectiveIndices<'a> {
    tables: &'a Tables,
    bindings: &'a [Binding],
    /// The bindings each table owns, in their order in `bindings`.
    owned: HashMap<&'a str, Vec<usize>>,
    computed: HashMap<ModeId, Vec<usize>>,
}

impl<'a> EffectiveIndices<'a> {
    pub fn new(tables: &'a Tables, bindings: &'a [Binding]) -> Self {
        let mut owned = HashMap::<&str, Vec<usize>>::new();
        for (index, binding) in bindings.iter().enumerate() {
            for owner in binding.owners() {
                let indices = owned.entry(owner).or_default();
                // A table named twice owns the binding once.
                if indices.last() != Some(&index) {
                    indices.push(index);
                }
            }
        }
        Self {
            tables,
            bindings,
            owned,
            computed: HashMap::new(),
        }
    }

    pub fn tables(&self) -> &'a Tables {
        self.tables
    }

    pub fn bindings(&self) -> &'a [Binding] {
        self.bindings
    }

    /// The indices of the bindings `mode` reads, as [`Tables::indices`].
    pub fn get(&mut self, mode: ModeId) -> &[usize] {
        if !self.computed.contains_key(&mode) {
            let owned = &self.owned;
            let indices = self.tables.effective(self.bindings, mode, |name| {
                owned.get(name).cloned().unwrap_or_default()
            });
            self.computed.insert(mode, indices);
        }
        &self.computed[&mode]
    }
}

impl Tables {
    pub fn contexts(&self, id: ModeId) -> Vec<(Mode, BindingScope)> {
        let mut result = Vec::new();
        for &scope in BindingScope::ALL {
            for mode in [
                Mode::Normal,
                Mode::Select,
                Mode::Insert,
                Mode::Replace,
                Mode::List,
            ] {
                if self.mode_for(mode, scope).is_some_and(|start| {
                    self.graph
                        .binding_chain(start)
                        .any(|ancestor| ancestor == id)
                }) {
                    result.push((mode, scope));
                }
            }
        }
        result
    }
}

const APPROVE_FIRST: &str = "git-review-approve must be the first step";

/// `authored` is the person's own `modes` section. It differs from `modes`
/// when an embedded preset layers its modes underneath, and only the
/// person's properties are reported as configuration. `preset_default` is
/// whether the embedded preset's `buffer-types.default` applies: not under
/// `keys.preset: null`, where a buffer type has only the roles written for
/// it there, as in 0.5.
pub(super) fn configure_graph(
    base: &super::Keymap,
    modes: Option<&serde_yaml::Value>,
    authored: Option<&serde_yaml::Value>,
    buffer_types: Option<&serde_yaml::Value>,
    bind: Option<&serde_yaml::Value>,
    sources: Option<&crate::config::KeySources>,
    preset_default: bool,
) -> Result<super::Keymap, String> {
    let Some(tables) = &base.overrides.1 else {
        return Ok(base.clone());
    };
    let mut definitions = tables.definitions.clone();
    let mut starts = tables.buffer_types.clone();
    // Under `keys.preset: null` the embedded preset's `default` gives roles
    // only to its own buffer types, below a `default` written there.
    let embedded_default = if preset_default {
        None
    } else {
        starts.remove(DEFAULT_ROLES)
    };
    let mut written = std::collections::BTreeSet::new();
    if let Some(modes) = modes {
        let mapping = modes.as_mapping().ok_or("key-tables must be a mapping")?;
        if mapping.len() > super::mode_graph::MAX_MODES {
            return Err("too many tables".into());
        }
        for (name, properties) in mapping {
            let name = name.as_str().ok_or("table names must be strings")?;
            let properties = properties
                .as_mapping()
                .ok_or("table properties must be a mapping")?;
            let mut merged =
                serde_yaml::to_value(definitions.get(name).cloned().unwrap_or_default())
                    .expect("mode schema");
            merged.as_mapping_mut().unwrap().extend(properties.clone());
            let properties = serde_yaml::from_value(merged)
                .map_err(|e| format!("{}: {e}", super::table_section::table_path(name)))?;
            definitions.insert(name.into(), properties);
        }
    }
    if let Some(buffer_types) = buffer_types {
        if let Some(error) = buffer_types
            .get(DEFAULT_ROLES)
            .and_then(super::mode_graph::default_shape_error)
        {
            return Err(error);
        }
        let declared: BufferTypes = serde_yaml::from_value(buffer_types.clone())
            .map_err(|e| format!("buffer-types: {e}"))?;
        for (kind, names) in declared {
            // `default` merges role by role over the preset's, and an empty
            // role keeps the preset's, as in a layered preset. A buffer type
            // replaces the preset's whole.
            if kind == DEFAULT_ROLES
                && let (Some(RoleNames::Explicit(base)), RoleNames::Explicit(own)) =
                    (starts.get_mut(DEFAULT_ROLES), &names)
            {
                for (role, name) in own {
                    if name.is_some() {
                        base.insert(*role, name.clone());
                    }
                }
                continue;
            }
            written.insert(kind.clone());
            starts.insert(kind, names);
        }
    }
    if let Some(RoleNames::Explicit(embedded)) = embedded_default {
        let given = match starts.get(DEFAULT_ROLES) {
            Some(RoleNames::Explicit(roles)) => roles.clone(),
            _ => Default::default(),
        };
        for (kind, names) in &mut starts {
            let RoleNames::Explicit(roles) = names else {
                continue;
            };
            if kind == DEFAULT_ROLES || written.contains(kind) {
                continue;
            }
            for (role, name) in &embedded {
                if !roles.contains_key(role) && !matches!(given.get(role), Some(Some(_))) {
                    roles.insert(*role, name.clone());
                }
            }
        }
    }
    let mut names = tables
        .graph
        .modes()
        .map(|(_, mode)| mode.name())
        .collect::<Vec<_>>();
    if let Some(bind) = bind.and_then(serde_yaml::Value::as_mapping) {
        for name in bind.keys() {
            let name = name.as_str().ok_or("table names must be strings")?;
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    if modes.is_none()
        && definitions == tables.definitions
        && starts == tables.buffer_types
        && names.len() == tables.graph.modes().count()
    {
        return Ok(base.clone());
    }
    let mut graph =
        ModeGraph::compile(&definitions, &names, &[], &starts, &required_buffer_types())?;
    graph.configuration_properties = tables.graph.configuration_properties.clone();
    graph.motion_shorthand_modes = tables.graph.motion_shorthand_modes.clone();
    // A preset that sets a mode's motions has decided them, as the person
    // would: the editor.selecting_motions shorthand no longer reaches that
    // mode, and its diagnostic does not mention it.
    let declares_motions = |modes: Option<&serde_yaml::Value>, name: &str| {
        modes
            .and_then(|modes| modes.get(name))
            .and_then(|properties| properties.get("motions"))
            .is_some_and(|motions| !motions.is_null())
    };
    graph
        .motion_shorthand_modes
        .retain(|name| !declares_motions(modes, name) || declares_motions(authored, name));
    let layered = !matches!((modes, authored), (Some(modes), Some(authored)) if std::ptr::eq(modes, authored))
        && modes.is_some();
    if let Some(modes) = authored.and_then(serde_yaml::Value::as_mapping) {
        for (mode, properties) in modes {
            if let (Some(mode), Some(properties)) = (mode.as_str(), properties.as_mapping()) {
                // Under a layered preset an empty value keeps the preset's,
                // so it is not the person's.
                for property in properties
                    .iter()
                    .filter(|(_, value)| !layered || !value.is_null())
                    .filter_map(|(property, _)| property.as_str())
                {
                    graph
                        .configuration_properties
                        .entry(mode.into())
                        .or_default()
                        .insert(
                            property.into(),
                            sources
                                .and_then(|sources| {
                                    sources.location(&[
                                        "modes".into(),
                                        mode.into(),
                                        property.into(),
                                    ])
                                })
                                .cloned(),
                        );
                }
            }
        }
    }
    let mut candidate = base.clone();
    candidate.overrides.1 = Some(std::sync::Arc::new(Tables {
        graph,
        definitions,
        buffer_types: starts,
        removed: tables.removed.clone(),
        replaced: tables.replaced.clone(),
        plugin_modes: tables.plugin_modes.clone(),
        person: tables.person.clone(),
    }));
    let tables = candidate.overrides.1.as_ref().unwrap();
    for (id, mode) in tables.graph.modes() {
        if tables.graph.after_each(id).is_some_and(|hook| {
            hook.iter()
                .any(|action| action.target() == EditorCommand::MergeReviewApprove.into())
        }) && tables.contexts(id).iter().any(|(mode, scope)| {
            scope.is_merge_review() && tables.mode_for(*mode, *scope) == Some(id)
        }) {
            return Err(format!(
                "{}: {APPROVE_FIRST}",
                super::table_section::property_path(mode.name(), "after-each")
            ));
        }
    }
    drop_unreachable_aliases(&mut candidate);
    candidate.rebuild_lookup_index();
    Ok(candidate)
}

/// An alias is teaching metadata: another spelling worth mentioning. A
/// configured graph can give a role a mode that never reaches that spelling,
/// as a preset of its own does, and the advertisement is then dropped rather
/// than the graph rejected.
pub(super) fn drop_unreachable_aliases(candidate: &mut super::Keymap) {
    let broken = super::validate::broken_aliases(&candidate.bindings, &candidate.overrides);
    if broken.is_empty() {
        return;
    }
    for binding in &mut candidate.bindings {
        if let Some(alias) = &binding.alias
            && broken.contains(&(binding.sequence.clone(), alias.clone()))
        {
            binding.alias = None;
            binding.alias_modes = None;
            binding.alias_authored = None;
        }
    }
}

/// Whether two rows bind the same key of a table to the same program.
pub(super) fn same_row(a: &Binding, b: &Binding) -> bool {
    a.binding_mode == b.binding_mode
        && a.sequence == b.sequence
        && a.description == b.description
        && a.macro_binding == b.macro_binding
        && (a.program == b.program
            || super::program_yaml(&a.program)
                .is_ok_and(|yaml| super::program_yaml(&b.program) == Ok(yaml)))
}

pub(super) fn apply(
    section: Option<&serde_yaml::Value>,
    base: super::Keymap,
    errors: &mut Vec<String>,
    defer_policy: bool,
    flow: &mut super::configured::FlowCheck,
) -> super::Keymap {
    let mut remaining = section.cloned();
    let mut dropped = HashSet::new();
    loop {
        let mut applied = Vec::new();
        let mut diagnostics = Vec::new();
        let result = apply_candidate(
            remaining.as_ref(),
            &dropped,
            base.clone(),
            &mut diagnostics,
            defer_policy,
            &mut applied,
            flow,
        );
        for diagnostic in diagnostics {
            if !errors.contains(&diagnostic) {
                errors.push(diagnostic);
            }
        }
        let (candidate, violations) = match result {
            Ok(candidate) => return candidate,
            Err(failure) => *failure,
        };
        let tables = candidate.overrides.1.as_ref().expect("named graph");
        let mut effective_tables = EffectiveIndices::new(tables, &candidate.bindings);
        let conflicts = conflicts(&violations, &mut effective_tables);
        // The longer key is refused for every mode as soon as the shorter one
        // is a way out of one, as in [`replace_inherited_prefixes`].
        let kept = conflicts
            .iter()
            .flatten()
            .filter(|conflict| conflict.way_out)
            .map(|conflict| (conflict.longer_table, &conflict.shorter.sequence))
            .collect::<HashSet<_>>();
        let mut rejected = false;
        // Without the person's keys that are rejected here, a preset's key may
        // no longer be in conflict. It is dropped only if none of them is.
        let mut presets = Vec::new();
        for Applied {
            owner,
            source,
            sequence,
            from_preset,
        } in applied
        {
            let mut concerns = |violation: &super::validate::Violation| {
                violation.sequences.contains(&sequence)
                    && violation
                        .named_mode
                        .or_else(|| tables.mode_for(violation.mode, violation.scope))
                        .is_some_and(|id| {
                            let effective = effective_tables.get(id);
                            if let Some(binding) = effective
                                .iter()
                                .map(|&index| &candidate.bindings[index])
                                .find(|binding| binding.sequence == sequence)
                            {
                                return binding.binding_mode.as_deref() == Some(owner.as_str());
                            }
                            tables.graph.binding_chain(id).find_map(|ancestor| {
                                let name = tables.graph.get(ancestor).unwrap().name();
                                tables
                                    .removed
                                    .get(name)
                                    .is_some_and(|removed| removed.contains(&sequence))
                                    .then_some(name)
                            }) == Some(owner.as_str())
                        })
            };
            // A way out is not the one to go when the person's longer key
            // meets it, and it says best why the longer key is refused.
            let mut found = None;
            for (index, violation) in violations.iter().enumerate() {
                let way_out = conflicts[index]
                    .as_ref()
                    .is_some_and(|conflict| conflict.way_out);
                let longer = violation.sequences.last() == Some(&sequence);
                if found.is_some() && !(way_out && longer) {
                    continue;
                }
                let excused = !longer
                    && conflicts[index].as_ref().is_some_and(|conflict| {
                        is_persons(conflict.longer)
                            && kept.contains(&(conflict.longer_table, &conflict.shorter.sequence))
                    });
                if !excused && concerns(violation) {
                    found = Some(index);
                    if way_out && longer {
                        break;
                    }
                }
            }
            if let Some(found) = found {
                let violation = &violations[found];
                let message = format!(
                    "{}: {}{}",
                    super::table_section::key_path(&owner, &source),
                    violation.message,
                    conflicts[found]
                        .as_ref()
                        .filter(|_| !from_preset)
                        .map_or_else(String::new, |conflict| {
                            conflict.remedy(&owner, &sequence, &conflicts)
                        })
                );
                if from_preset {
                    presets.push(((owner, source), message));
                    continue;
                }
                if let Some(entries) = remaining
                    .as_mut()
                    .and_then(|section| section.get_mut(&owner))
                    .and_then(serde_yaml::Value::as_mapping_mut)
                {
                    rejected |= entries
                        .remove(serde_yaml::Value::String(source.clone()))
                        .is_some();
                }
                errors.push(message);
            }
        }
        if !rejected {
            for (key, message) in presets {
                rejected |= dropped.insert(key);
                errors.push(message);
            }
        }
        // Every retry removes at least one authored rule; the assignment cap
        // therefore bounds rollback, including conflicts exposed by a removal.
        if !rejected {
            errors.push(format!(
                "{} rejected: {}",
                super::table_section::ALL_KEYS,
                violations[0].message
            ));
            return base;
        }
    }
}

/// A key of `bind` that went into a candidate keymap.
struct Applied {
    /// The mode whose table has it, and how that spells it.
    owner: String,
    source: String,
    sequence: KeySequence,
    from_preset: bool,
}

/// `dropped` are the keys of a layered preset, by mode and spelling, to leave
/// out.
fn apply_candidate(
    section: Option<&serde_yaml::Value>,
    dropped: &HashSet<(String, String)>,
    base: super::Keymap,
    errors: &mut Vec<String>,
    defer_policy: bool,
    applied: &mut Vec<Applied>,
    flow: &mut super::configured::FlowCheck,
) -> Result<super::Keymap, Box<(super::Keymap, Vec<super::validate::Violation>)>> {
    use super::{BindingTarget, actions};
    let Some(section) = section else {
        return Ok(base);
    };
    let Some(modes) = section.as_mapping() else {
        errors.push(format!(
            "{} rejected: expected a mapping of table names",
            super::table_section::ALL_KEYS
        ));
        return Ok(base);
    };
    if modes.len() > super::mode_graph::MAX_MODES
        || modes
            .values()
            .filter_map(serde_yaml::Value::as_mapping)
            .map(|m| m.len())
            .sum::<usize>()
            > actions::max_bindings()
    {
        errors.push(format!(
            "{} rejected: at most {} keys and {} tables",
            super::table_section::ALL_KEYS,
            actions::max_bindings(),
            super::mode_graph::MAX_MODES
        ));
        return Ok(base);
    }
    let tables = base.overrides.1.as_ref().expect("named graph");
    let mut candidate = base.clone();
    let mut additions = Vec::new();
    let mut menus = Vec::new();
    for (name, entries) in modes {
        let Some(name) = name.as_str() else {
            continue;
        };
        let Some(id) = tables.graph.id(name) else {
            errors.push(format!(
                "{}: unknown table",
                super::table_section::keys_path(name)
            ));
            continue;
        };
        // A layered preset's keys go under those of the person's that are
        // valid, so a mistake leaves the preset's key in place.
        let person = tables.person.as_ref();
        let preset_table =
            person.and_then(|person| person.preset.as_ref()?.bind()?.get(name)?.as_mapping());
        let preset = preset_table.into_iter().flatten();
        let authored = person.is_none_or(|person| {
            person.preset.is_none()
                || person
                    .bind
                    .as_ref()
                    .and_then(|bind| bind.get(name))
                    .is_some_and(|table| !table.is_null())
        });
        let entries = entries.as_mapping().filter(|_| authored);
        if authored && entries.is_none() {
            errors.push(format!(
                "{}: expected key mappings",
                super::table_section::keys_path(name)
            ));
        }
        let mut contexts = tables.contexts(id);
        let owners = tables
            .graph
            .chain(id)
            .find_map(|ancestor| {
                let scopes: HashSet<_> = BindingScope::ALL
                    .iter()
                    .copied()
                    .filter(|&scope| {
                        [
                            Mode::Normal,
                            Mode::Select,
                            Mode::Insert,
                            Mode::Replace,
                            Mode::List,
                        ]
                        .into_iter()
                        .any(|mode| tables.mode_for(mode, scope) == Some(ancestor))
                    })
                    .collect();
                (!scopes.is_empty()).then_some(scopes)
            })
            .unwrap_or_default();
        let owner_scope = if owners.len() == 1 {
            *owners.iter().next().unwrap()
        } else {
            BindingScope::Global
        };
        if contexts.is_empty() {
            let mode = tables
                .graph
                .editing_role(buffer_type(owner_scope), id)
                .map_or(Mode::Normal, EditingRole::editing_mode);
            contexts.push((mode, owner_scope));
        }
        let contexts = contexts.as_slice();
        // The layered preset's own rows of this table, by key, read only when
        // the person writes the table: a row of the person's identical to one
        // of them is the preset's, as an export writes it.
        let preset_rows = if entries.is_some() {
            preset_table
                .into_iter()
                .flatten()
                .filter(|(_, value)| !is_menu(value))
                .filter_map(|(source, value)| {
                    let rule = actions::parse_rule_in(
                        contexts[0].0,
                        source.as_str()?,
                        value,
                        &base,
                        Some(owner_scope),
                    )
                    .ok()?;
                    Some((rule.sequence.clone(), rule))
                })
                .collect::<HashMap<_, _>>()
        } else {
            HashMap::new()
        };
        let mut seen = HashSet::new();
        let mut own = Vec::<KeySequence>::new();
        let mut own_menus = Vec::<KeySequence>::new();
        let mut own_removed = Vec::<KeySequence>::new();
        for ((source, value), from_preset) in entries
            .into_iter()
            .flatten()
            .map(|entry| (entry, false))
            .chain(preset.map(|entry| (entry, true)))
        {
            let Some(source) = source.as_str().filter(|s| s.len() <= 512) else {
                errors.push(format!(
                    "{}: key must be a string of at most 512 bytes",
                    super::table_section::keys_path(name)
                ));
                continue;
            };
            if is_menu(value) {
                let path = super::table_section::key_path(name, source);
                match menu_entry(value, source, &base) {
                    Err(reason) => errors.push(format!("{path}: {reason}")),
                    // A layered preset's title goes under the person's entry
                    // for the same key.
                    Ok((sequence, _))
                        if from_preset
                            && (own.contains(&sequence)
                                || own_removed.contains(&sequence)
                                || own_menus.contains(&sequence)) => {}
                    Ok((sequence, _)) if own_menus.contains(&sequence) => {
                        errors.push(format!("{path}: duplicate normalized key"));
                    }
                    Ok((sequence, title)) => {
                        if !from_preset {
                            own_menus.push(sequence.clone());
                        }
                        menus.push(Menu {
                            table: name.into(),
                            authored: actions::parse_keys(source, &base)
                                .ok()
                                .and_then(|(_, authored)| authored),
                            sequence,
                            title,
                            path,
                        });
                    }
                }
                continue;
            }
            // A key the person binds, in any spelling, also takes the place of
            // the preset's keys that it begins or that begin it, as a binding
            // does over the built-in keys. A null binds nothing, so it takes
            // the place of the same key alone, as it does over the built-in
            // keys: the keys of a menu stay when its prefix is nulled.
            if from_preset {
                if dropped.contains(&(name.into(), source.into())) {
                    continue;
                }
                // One that begins a key of the person's goes on, since it may be
                // a way out: [`replace_inherited_prefixes`] decides. The
                // built-in key it covers in the same table would come back.
                let covers_built_in = |sequence: &KeySequence| {
                    base.bindings
                        .iter()
                        .any(|binding| binding.owned_by(name) && binding.sequence == *sequence)
                };
                if actions::sequence_for(source, &base).is_some_and(|sequence| {
                    own_removed.contains(&sequence)
                        || own.iter().any(|own| sequence.starts_with(own))
                        || (own.iter().any(|own| own.starts_with(&sequence))
                            && covers_built_in(&sequence))
                }) {
                    continue;
                }
            }
            // A merge review runs only the bindings of its own tables.
            let runs = |scope: BindingScope| !scope.is_merge_review() || scope == owner_scope;
            if let Some(reason) =
                contexts
                    .iter()
                    .filter(|(_, scope)| runs(*scope))
                    .find_map(|&(mode, scope)| {
                        actions::validate_owner_binding(value, mode, scope).err()
                    })
            {
                errors.push(format!(
                    "{}: {reason}",
                    super::table_section::key_path(name, source)
                ));
                continue;
            }
            // Parse without assuming the entry mode remains active. Completed
            // effective tables supply every starting context to flow analysis.
            let mut parsed = contexts.iter().map(|&(mode, _)| {
                actions::parse_rule_in(mode, source, value, &base, Some(owner_scope))
            });
            let first = parsed.next().expect("at least one context");
            let parsed = if first.is_ok() {
                first
            } else {
                parsed.find(Result::is_ok).unwrap_or(first)
            };
            let rule = match parsed {
                Ok(rule) => rule,
                Err(error) => {
                    errors.push(format!(
                        "{}: {error}",
                        super::table_section::key_path(name, source)
                    ));
                    continue;
                }
            };
            let rule = &rule;
            if owner_scope.is_merge_review()
                && rule
                    .program
                    .runs_after_another(EditorCommand::MergeReviewApprove)
            {
                errors.push(format!(
                    "{}: {APPROVE_FIRST}",
                    super::table_section::key_path(name, source)
                ));
                continue;
            }
            // The person's row is the layered preset's own, unchanged: the
            // preset's row applies, as the preset's.
            if !from_preset
                && preset_rows.get(&rule.sequence).is_some_and(|preset| {
                    preset.description == rule.description
                        && preset.when == rule.when
                        && preset.macro_binding == rule.macro_binding
                        && super::program_yaml(&preset.program)
                            == super::program_yaml(&rule.program)
                })
            {
                continue;
            }
            if !seen.insert(rule.sequence.clone()) {
                errors.push(format!(
                    "{}: duplicate normalized key",
                    super::table_section::key_path(name, source)
                ));
                continue;
            }
            if !from_preset {
                if rule.program.is_empty() {
                    own_removed.push(rule.sequence.clone());
                } else {
                    own.push(rule.sequence.clone());
                }
            }
            // A row as the export writes it, unchanged from the preset's, is
            // the preset's: it names no key the person chose, which hints
            // would then spell out and which could answer an approval, and it
            // keeps what the export leaves out, such as the action that names
            // a program of several.
            if value.get("steps").is_some()
                && value.get("description").is_some()
                && candidate.bindings.iter().any(|binding| {
                    !binding.configured_actions
                        && binding.binding_mode.as_deref() == Some(name)
                        && binding.sequence == rule.sequence
                        && binding.description == rule.description
                        && binding.when == rule.when
                        && binding.macro_binding.is_none()
                        && super::program_yaml(&binding.program)
                            == super::program_yaml(&rule.program)
                })
            {
                continue;
            }
            applied.push(Applied {
                owner: name.into(),
                source: source.into(),
                sequence: rule.sequence.clone(),
                from_preset,
            });
            candidate.bindings.retain(|b| {
                b.retained_modes.is_some()
                    || b.binding_mode.as_deref() != Some(name)
                    || b.sequence != rule.sequence
            });
            let tables = std::sync::Arc::make_mut(candidate.overrides.1.as_mut().unwrap());
            if rule.program.is_empty() {
                tables
                    .removed
                    .entry(name.into())
                    .or_default()
                    .insert(rule.sequence.clone());
                // A null on a prefix also removes the title the table gave it.
                candidate.namespaces.retain(|namespace| {
                    namespace.table.as_deref() != Some(name) || namespace.sequence != rule.sequence
                });
            } else {
                tables
                    .removed
                    .entry(name.into())
                    .or_default()
                    .remove(&rule.sequence);
                let target = rule
                    .program
                    .iter()
                    .next()
                    .map(actions::Action::target)
                    .unwrap_or(BindingTarget::Editor(
                        crate::command::EditorCommand::ModeEnter,
                    ));
                let mut binding = Binding::implemented_in(
                    actions::mode_slice(rule.mode),
                    owner_scope,
                    rule.sequence.clone(),
                    target,
                );
                binding.binding_mode = Some(name.into());
                binding.authored = rule.authored.clone();
                binding.program = rule.program.clone();
                binding.macro_binding = rule.macro_binding.clone();
                binding.description = rule.description.clone().into();
                binding.when = rule.when;
                binding.configured_actions = true;
                binding.source_paths = vec![vec!["bind".into(), name.into(), source.into()]];
                binding.from_preset = from_preset;
                binding.from_preset_file = from_preset
                    && person
                        .and_then(|person| person.preset.as_ref())
                        .is_some_and(|preset| preset.file_has(name, source));
                additions.push(binding);
            }
            // Compatibility provenance for view-based teaching metadata only.
            for &(mode, scope) in contexts {
                candidate
                    .overrides
                    .0
                    .entry((mode, scope))
                    .or_default()
                    .insert(rule.sequence.clone(), !rule.program.is_empty());
            }
        }
    }
    // Without the defaults, a specialized buffer type keeps the built-in keys
    // it inherited in its own table. What `bind` assigns in that table or one
    // it inherits, such as `modal`, takes their place as it would with
    // the defaults: the same key, and the keys it begins or ends. A null there
    // removes only that exact key, as it does with the defaults.
    if candidate
        .bindings
        .iter()
        .any(|binding| binding.retained_default)
    {
        let tables = std::sync::Arc::clone(candidate.overrides.1.as_ref().unwrap());
        split_shared_defaults(&mut candidate, &base, &additions, applied);
        candidate.bindings.retain_mut(|binding| {
            if !binding.retained_default {
                return true;
            }
            let keep = |owner: &str| {
                let Some(id) = tables.graph.id(owner) else {
                    return true;
                };
                !tables.graph.binding_chain(id).any(|ancestor| {
                    let table = tables.graph.get(ancestor).expect("same graph").name();
                    additions.iter().any(|assigned| {
                        assigned.binding_mode.as_deref() == Some(table)
                            && (assigned.sequence.starts_with(&binding.sequence)
                                || binding.sequence.starts_with(&assigned.sequence))
                    }) || applied
                        .iter()
                        .any(|key| key.owner == table && key.sequence == binding.sequence)
                })
            };
            if let Some(modes) = &binding.retained_modes {
                let remaining: std::sync::Arc<[_]> =
                    modes.iter().filter(|owner| keep(owner)).cloned().collect();
                let nonempty = !remaining.is_empty();
                binding.retained_modes = Some(remaining);
                nonempty
            } else {
                binding.binding_mode.as_deref().is_none_or(keep)
            }
        });
    }
    additions
        .sort_by_cached_key(|binding| (binding.binding_mode.clone(), binding.sequence.to_string()));
    candidate.bindings.extend(additions);
    replace_inherited_prefixes(&mut candidate);
    add_menus(&mut candidate, &base, menus, errors);
    // A table's title stays while a mode that reads the table has keys under
    // it and the table does not run it, which the person's keys can change.
    // It applies where its table is read, so its scope is not narrowed.
    let (titled, namespaces): (Vec<_>, Vec<_>) = std::mem::take(&mut candidate.namespaces)
        .into_iter()
        .partition(|namespace| namespace.table.is_some());
    let index = MenuIndex::new(
        tables_of(&candidate),
        &candidate.bindings,
        titled.iter().filter_map(|namespace| {
            Some((
                tables_of(&candidate)
                    .graph
                    .id(namespace.table.as_deref()?)?,
                &namespace.sequence,
            ))
        }),
    );
    let titled = titled
        .into_iter()
        .filter(|namespace| {
            tables_of(&candidate)
                .graph
                .id(namespace.table.as_deref().expect("partitioned"))
                .is_some_and(|table| {
                    index.opens(table, &namespace.sequence)
                        && !index.runs(table, &namespace.sequence)
                })
        })
        .collect::<Vec<_>>();
    let mut views = super::effective::Views::new(&candidate.bindings, &candidate.overrides);
    let namespaces = namespaces
        .into_iter()
        .flat_map(|namespace| {
            namespace
                .modes
                .iter()
                .copied()
                .flat_map(|mode| {
                    let mut reachable = |scope| {
                        views.indices(mode, scope).into_iter().any(|index| {
                            let binding = &candidate.bindings[index];
                            binding.sequence.len() > namespace.sequence.len()
                                && binding.sequence.starts_with(&namespace.sequence)
                        })
                    };
                    let scopes = if reachable(namespace.scope) {
                        vec![namespace.scope]
                    } else if namespace.scope == BindingScope::Global {
                        // A text-mode leaf can replace this menu while another
                        // buffer type (notably live terminals) still owns it.
                        BindingScope::ALL
                            .iter()
                            .copied()
                            .filter(|&scope| scope != BindingScope::Global && reachable(scope))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    scopes
                        .into_iter()
                        .map(|scope| {
                            let mut copy = namespace.clone();
                            copy.modes = super::actions::mode_slice(mode);
                            copy.scope = scope;
                            copy
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        })
        .chain(titled)
        .collect();
    candidate.namespaces = namespaces;
    let violations = super::validate::with_input_policy(
        &candidate.bindings,
        &candidate.namespaces,
        &candidate.context_actions,
        &candidate.overrides,
        (!defer_policy).then_some(candidate.ui()),
    );
    if !violations.is_empty() {
        return Err(Box::new((candidate, violations)));
    }
    candidate.rebuild_lookup_index();
    let flow = if applied.is_empty() {
        Vec::new()
    } else {
        let admission = super::keymap_for(candidate.fast_pane_keys());
        flow.remembered(&mut candidate, admission)
    }
    .into_iter()
    .filter(|failure| {
        // What remains is found again once `bind` is done, and the modes are
        // rejected for it.
        let binding = &candidate.bindings[failure.binding];
        let tables = candidate.overrides.1.as_ref().expect("named graph");
        !failure.too_large && binding.configured_actions && !tables.fails_by_modes(binding, failure)
    })
    .map(|failure| failure.violation(&candidate))
    .collect::<Vec<_>>();
    if !flow.is_empty() {
        return Err(Box::new((candidate, flow)));
    }
    Ok(candidate)
}

/// Lets each longer key a person binds replace the action on the keys it begins
/// with, where its table only inherits that action or has it from a layered
/// preset, as if they had written `null` there. A key either runs an action or
/// starts longer keys, and a table's own key wins over what it inherits.
///
/// One rule for every preset. What it leaves alone stays a conflict, which is
/// reported: a shorter key the same table has from the person or from Runyte,
/// and a way out of the mode or to the command palette ([`is_way_out`]), which
/// nobody should lose without asking.
fn replace_inherited_prefixes(candidate: &mut super::Keymap) {
    // Nearly every configuration has no such key, which this finds out
    // without computing a table.
    let exact: HashSet<&[super::Key]> = candidate
        .bindings
        .iter()
        .map(|binding| binding.sequence.as_slice())
        .collect();
    let longer = candidate
        .bindings
        .iter()
        .enumerate()
        .filter(|(_, binding)| {
            is_persons(binding)
                && (1..binding.sequence.len())
                    .any(|length| exact.contains(&binding.sequence.as_slice()[..length]))
        })
        .map(|(index, _)| index)
        .collect::<HashSet<_>>();
    if longer.is_empty() {
        return;
    }
    // A longer key that a still longer one of its table hides takes nothing
    // that the other does not.
    let hidden = longer
        .iter()
        .map(|&index| &candidate.bindings[index])
        .flat_map(|binding| {
            (1..binding.sequence.len()).map(|length| {
                (
                    binding.binding_mode.as_deref(),
                    &binding.sequence.as_slice()[..length],
                )
            })
        })
        .collect::<HashSet<_>>();
    let tables = tables_of(candidate);
    let mut effective = EffectiveIndices::new(tables, &candidate.bindings);
    let mut replaced = Vec::<Replaced>::new();
    // By the longer key's table, the keys, and the action's table.
    let mut known = HashMap::<(&str, &KeySequence, &str), usize>::new();
    let mut lost = Vec::<Vec<ModeId>>::new();
    let mut kept = HashSet::<(&str, &KeySequence)>::new();
    for (mode, _) in tables.graph.modes() {
        let read = effective.get(mode).to_vec();
        let mut runs = HashMap::<&[super::Key], &Binding>::new();
        for &index in &read {
            let binding = &candidate.bindings[index];
            runs.entry(binding.sequence.as_slice()).or_insert(binding);
        }
        let distance = |table: &str| {
            tables.graph.binding_chain(mode).position(|id| {
                tables
                    .graph
                    .get(id)
                    .is_some_and(|mode| mode.name() == table)
            })
        };
        // Of several longer keys, the one in the table nearest to the action
        // is what took it.
        let mut nearest = HashMap::<&KeySequence, (Option<usize>, usize)>::new();
        for index in read.iter().filter(|index| longer.contains(index)) {
            let binding = &candidate.bindings[*index];
            let Some(table) = binding.owner_in(&tables.graph, mode) else {
                continue;
            };
            if hidden.contains(&(Some(table), binding.sequence.as_slice())) {
                continue;
            }
            for length in 1..binding.sequence.len() {
                let Some(shorter) = runs.get(&binding.sequence.as_slice()[..length]).copied()
                else {
                    continue;
                };
                let layered = shorter.from_preset && !shorter.from_preset_file
                    || shorter.from_preset && !binding.from_preset;
                let Some(from) = shorter
                    .owner_in(&tables.graph, mode)
                    .filter(|&from| from != table || layered)
                else {
                    continue;
                };
                if is_way_out(tables, &candidate.bindings, &read, shorter) {
                    kept.insert((table, &shorter.sequence));
                    continue;
                }
                let one = *known
                    .entry((table, &shorter.sequence, from))
                    .or_insert_with(|| {
                        replaced.push(Replaced {
                            table: table.to_owned(),
                            sequence: shorter.sequence.clone(),
                            by: binding
                                .source_paths
                                .first()
                                .and_then(|path| path.last())
                                .cloned()
                                .unwrap_or_else(|| binding.sequence.to_string()),
                            from: from.to_owned(),
                            description: shorter.description.to_string(),
                            lost_in: Vec::new(),
                            from_file: binding.from_preset,
                        });
                        lost.push(Vec::new());
                        replaced.len() - 1
                    });
                let place = (distance(table), one);
                let best = nearest.entry(&shorter.sequence).or_insert(place);
                if place.0 > best.0 {
                    *best = place;
                }
            }
        }
        for (_, one) in nearest.into_values() {
            lost[one].push(mode);
        }
    }
    for (one, modes) in replaced.iter_mut().zip(&lost) {
        let own = tables.graph.id(&one.table);
        let names = |id: ModeId| tables.graph.get(id).expect("same graph").name().to_owned();
        let topmost = modes.iter().copied().filter(|&mode| {
            Some(mode) != own
                && !tables
                    .graph
                    .chain(mode)
                    .skip(1)
                    .any(|ancestor| modes.contains(&ancestor))
        });
        one.lost_in = own
            .filter(|own| modes.contains(own))
            .into_iter()
            .chain(topmost)
            .map(names)
            .collect();
    }
    replaced.retain(|one| !kept.contains(&(one.table.as_str(), &one.sequence)));
    // The preset's own rows go. Inherited ones stay for the other tables.
    candidate.bindings.retain(|binding| {
        !binding.from_preset
            || !replaced.iter().any(|one| {
                one.from == one.table
                    && binding.sequence == one.sequence
                    && binding.binding_mode.as_deref() == Some(one.table.as_str())
            })
    });
    let overrides = &mut candidate.overrides;
    let tables = std::sync::Arc::make_mut(overrides.1.as_mut().expect("named graph"));
    for one in &replaced {
        tables
            .removed
            .entry(one.table.clone())
            .or_default()
            .insert(one.sequence.clone());
        // As for a null, so that a removed alias is not taken for a broken one.
        let id = tables.graph.id(&one.table).expect("same graph");
        for context in tables.contexts(id) {
            let entries = overrides.0.entry(context).or_default();
            if one.from == one.table {
                entries.insert(one.sequence.clone(), false);
            } else {
                entries.entry(one.sequence.clone()).or_insert(false);
            }
        }
    }
    tables.replaced = replaced;
}

/// Whether `binding` is a way out of a mode whose effective table is `read`,
/// or to the command palette. The keymap says which those are: every key that
/// opens the palette, every key that only goes back to Normal, whatever it does
/// to the selection on the way, and `Esc` with every key that does the same as
/// `Esc` does in the mode, such as closing a list, a tree or a review.
fn is_way_out(tables: &Tables, bindings: &[Binding], read: &[usize], binding: &Binding) -> bool {
    use super::{BindingTarget, actions::Action};
    use crate::command::{CommandCategory, InvocationParameters};
    let targets = |binding: &Binding| {
        std::iter::once(binding.target)
            .chain(binding.program.iter().map(Action::target))
            .collect::<Vec<_>>()
    };
    if targets(binding).contains(&BindingTarget::Editor(EditorCommand::OpenCommandPalette)) {
        return true;
    }
    let escape = [super::Key::new(
        crate::input::KeyCode::Escape,
        crate::input::Modifiers::NONE,
    )];
    if binding.sequence.as_slice() == escape
        || read
            .iter()
            .map(|&index| &bindings[index])
            .filter(|other| other.sequence.as_slice() == escape)
            .any(|other| {
                super::program_yaml(&other.program)
                    .is_ok_and(|yaml| super::program_yaml(&binding.program) == Ok(yaml))
            })
    {
        return true;
    }
    // By the role, or by the name of a mode that has it.
    let is_normal = |name: &str| {
        tables.buffer_types.keys().any(|kind| {
            tables
                .graph
                .entry_mode(kind, name)
                .is_some_and(|target| tables.graph.starting_mode(kind) == Some(target))
        })
    };
    let mut leaves = false;
    for action in binding.program.iter() {
        if let Action::Invocation(invocation) = action
            && action.target() == BindingTarget::Editor(EditorCommand::ModeEnter)
        {
            match invocation.parameters() {
                InvocationParameters::OptionalText(Some(name)) if is_normal(name) => leaves = true,
                _ => return false,
            }
        } else if !matches!(
            action.target().id().category(),
            CommandCategory::Selection | CommandCategory::Movement
        ) {
            return false;
        }
    }
    leaves
}

/// A shorter and a longer key that a mode reads both of.
struct Conflict<'a> {
    shorter: &'a Binding,
    longer: &'a Binding,
    /// The tables that supply them in that mode.
    shorter_table: &'a str,
    longer_table: &'a str,
    /// Whether the shorter key is a way out of that mode, by [`is_way_out`].
    way_out: bool,
}

/// The conflict behind each violation, for those that are one.
fn conflicts<'a>(
    violations: &[super::validate::Violation],
    effective: &mut EffectiveIndices<'a>,
) -> Vec<Option<Conflict<'a>>> {
    let (tables, bindings) = (effective.tables(), effective.bindings());
    let mut rows = HashMap::<ModeId, HashMap<&KeySequence, &Binding>>::new();
    let mut ways_out = HashMap::<(ModeId, &KeySequence), bool>::new();
    violations
        .iter()
        .map(|violation| {
            if violation.kind != super::validate::ViolationKind::ExactAndPrefix {
                return None;
            }
            let [shorter, longer] = violation.sequences.as_slice() else {
                return None;
            };
            let mode = violation
                .named_mode
                .or_else(|| tables.mode_for(violation.mode, violation.scope))?;
            let read = effective.get(mode);
            let row = rows.entry(mode).or_insert_with(|| {
                read.iter()
                    .map(|&index| (&bindings[index].sequence, &bindings[index]))
                    .collect()
            });
            let (shorter, longer) = (*row.get(shorter)?, *row.get(longer)?);
            Some(Conflict {
                shorter,
                longer,
                shorter_table: shorter.owner_in(&tables.graph, mode)?,
                longer_table: longer.owner_in(&tables.graph, mode)?,
                way_out: *ways_out
                    .entry((mode, &shorter.sequence))
                    .or_insert_with(|| is_way_out(tables, bindings, read, shorter)),
            })
        })
        .collect()
}

impl Conflict<'_> {
    /// What to write about it for `sequence`, one of the two keys, which the
    /// person binds in `owner`.
    fn remedy(&self, owner: &str, sequence: &KeySequence, all: &[Option<Self>]) -> String {
        let shorter = &self.shorter.sequence;
        let null = |table: &str| format!("key-tables.{table}.bind");
        // Quoted where YAML needs it, as it does for a colon.
        let written = serde_yaml::to_string(&shorter.to_string()).unwrap_or_default();
        let written = written.trim_end();
        if self.longer.sequence == *sequence {
            if !self.way_out {
                return String::new();
            }
            let stays =
                format!("; {shorter} leads out of a mode or to the command palette, so it stays");
            // One table of one file cannot have both a key and its null.
            let same_file = self.shorter.configured_actions && !self.shorter.from_preset;
            return if self.shorter_table == owner && same_file {
                stays
            } else {
                format!(
                    "{stays} unless you write {written}: null in {}",
                    null(owner)
                )
            };
        }
        // Every table that needs it, so that the next one is not found out
        // after the first is mended.
        let others = all
            .iter()
            .flatten()
            .filter(|other| other.shorter_table == owner && other.shorter.sequence == *shorter)
            .map(|other| other.longer_table)
            .collect::<std::collections::BTreeSet<_>>();
        if others.is_empty() || others.contains(owner) {
            return String::new();
        }
        let others = others.into_iter().map(null).collect::<Vec<_>>();
        let (last, rest) = others.split_last().expect("not empty");
        let places = if rest.is_empty() {
            last.clone()
        } else {
            format!("{} and {last}", rest.join(", "))
        };
        format!("; to bind {shorter} here, write {written}: null in {places}")
    }
}

/// A `{ menu: TITLE }` entry of a table, read but not yet checked against the
/// keys the table and the tables that inherit it have.
struct Menu {
    table: String,
    sequence: KeySequence,
    /// The prefix as written, when it uses a variable.
    authored: Option<super::variables::Authored>,
    title: String,
    /// Where it is written, as messages name it.
    path: String,
}

/// Whether `value` is a menu entry rather than a binding.
fn is_menu(value: &serde_yaml::Value) -> bool {
    value
        .as_mapping()
        .is_some_and(|mapping| mapping.contains_key("menu"))
}

/// The keys and the title of the menu entry `value` on key `source`.
fn menu_entry(
    value: &serde_yaml::Value,
    source: &str,
    keymap: &super::Keymap,
) -> Result<(KeySequence, String), String> {
    let mapping = value.as_mapping().expect("a menu entry is a mapping");
    if mapping.contains_key("capability") {
        return Err("capability belongs to the built-in presets".into());
    }
    if mapping.len() != 1 {
        return Err("a menu entry has only menu".into());
    }
    let title = mapping
        .get("menu")
        .and_then(serde_yaml::Value::as_str)
        .ok_or("menu must be the menu's title, a text")?;
    valid_title(title)?;
    let sequence = super::actions::parse_sequence(source, keymap)?;
    Ok((sequence, title.to_owned()))
}

/// Whether `title` can be a menu's title, by the rule a mode's display name
/// follows.
pub(crate) fn valid_title(title: &str) -> Result<(), String> {
    if !super::mode_graph::readable_label(title) {
        return Err(format!(
            "a menu title is {}",
            super::mode_graph::READABLE_LABEL
        ));
    }
    Ok(())
}

/// How much work the keymap did on this thread, for tests that bound it by
/// the structure of the work rather than by time, which a loaded machine
/// stretches.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct Work {
    /// Effective-table computations.
    pub indices: std::cell::Cell<usize>,
    /// Prefix lookups made to find the menus open in a context.
    pub menu_lookups: std::cell::Cell<usize>,
}

#[cfg(test)]
thread_local! {
    pub(crate) static WORK: Work = Work::default();
}

fn tables_of(keymap: &super::Keymap) -> &Tables {
    keymap.overrides.1.as_ref().expect("named graph")
}

/// What the keys of each table make of the prefixes some tables title:
/// whether the titling table runs the prefix, and whether a mode that reads
/// the table has a longer key that begins with it. Built once, so that each
/// title is answered in constant time however many there are.
pub(super) struct MenuIndex {
    words: usize,
    /// For each titled prefix, the modes with a longer key that begins with it.
    opened: HashMap<KeySequence, Vec<u64>>,
    /// For each titling table, the modes that read it.
    reads: HashMap<ModeId, Vec<u64>>,
    /// For each titling table, the keys that run an action in it.
    exact: HashMap<ModeId, HashSet<KeySequence>>,
}

impl MenuIndex {
    pub(super) fn new<'a>(
        tables: &Tables,
        bindings: &[Binding],
        titles: impl IntoIterator<Item = (ModeId, &'a KeySequence)>,
    ) -> Self {
        Self::with(&mut EffectiveIndices::new(tables, bindings), titles)
    }

    /// [`MenuIndex::new`] over the effective tables of `effective`.
    pub(super) fn with<'a>(
        effective: &mut EffectiveIndices<'_>,
        titles: impl IntoIterator<Item = (ModeId, &'a KeySequence)>,
    ) -> Self {
        let tables = effective.tables();
        let bindings = effective.bindings();
        let modes = tables.graph.modes().map(|(id, _)| id).collect::<Vec<_>>();
        let words = modes.len().div_ceil(64).max(1);
        let mut opened = HashMap::new();
        let mut reads = HashMap::new();
        for (table, sequence) in titles {
            opened
                .entry(sequence.clone())
                .or_insert_with(|| vec![0; words]);
            reads.entry(table).or_insert_with(|| vec![0; words]);
        }
        let exact = reads
            .keys()
            .map(|&table| {
                let keys = effective
                    .get(table)
                    .iter()
                    .map(|&index| bindings[index].sequence.clone())
                    .collect();
                (table, keys)
            })
            .collect();
        for (bit, &mode) in modes.iter().enumerate() {
            let mut relevant = false;
            for ancestor in tables.graph.binding_chain(mode) {
                if let Some(bits) = reads.get_mut(&ancestor) {
                    bits[bit / 64] |= 1 << (bit % 64);
                    relevant = true;
                }
            }
            if !relevant {
                continue;
            }
            for &index in effective.get(mode) {
                let keys = bindings[index].sequence.as_slice();
                for length in 1..keys.len() {
                    if let Some(bits) = opened.get_mut(&keys[..length]) {
                        bits[bit / 64] |= 1 << (bit % 64);
                    }
                }
            }
        }
        Self {
            words,
            opened,
            reads,
            exact,
        }
    }

    /// Whether `sequence` runs an action in `table`.
    pub(super) fn runs(&self, table: ModeId, sequence: &KeySequence) -> bool {
        self.exact
            .get(&table)
            .is_some_and(|keys| keys.contains(sequence))
    }

    /// Whether a mode that reads `table` has a key longer than `sequence`
    /// that begins with it.
    pub(super) fn opens(&self, table: ModeId, sequence: &KeySequence) -> bool {
        match (self.opened.get(sequence), self.reads.get(&table)) {
            (Some(opened), Some(reads)) => {
                (0..self.words).any(|word| opened[word] & reads[word] != 0)
            }
            _ => false,
        }
    }
}

/// Gives each menu entry its title, once the keys of every table are known.
/// A title goes on a key that begins a key of its table, or of a table that
/// inherits it, and that runs nothing in its table. One that does not is
/// left out and reported.
fn add_menus(
    candidate: &mut super::Keymap,
    base: &super::Keymap,
    menus: Vec<Menu>,
    errors: &mut Vec<String>,
) {
    if menus.is_empty() {
        return;
    }
    let tables = std::sync::Arc::clone(candidate.overrides.1.as_ref().expect("named graph"));
    let ids = menus
        .iter()
        .map(|menu| tables.graph.id(&menu.table).expect("a table of the graph"))
        .collect::<Vec<_>>();
    let index = MenuIndex::new(
        &tables,
        &candidate.bindings,
        ids.iter()
            .copied()
            .zip(menus.iter().map(|menu| &menu.sequence)),
    );
    // The preset's capabilities, by the keys they mark.
    let mut capabilities =
        HashMap::<&KeySequence, Vec<(ModeId, crate::command::CommandCapability)>>::new();
    for namespace in &base.namespaces {
        if let (Some(table), Some(capability)) = (&namespace.table, namespace.capability)
            && let Some(table) = tables.graph.id(table)
        {
            capabilities
                .entry(&namespace.sequence)
                .or_default()
                .push((table, capability));
        }
    }
    let mut reached = HashMap::new();
    let mut added = Vec::new();
    for (menu, id) in menus.into_iter().zip(ids) {
        let sequence = &menu.sequence;
        if index.runs(id, sequence) {
            errors.push(format!(
                "{}: {sequence} runs an action in table {}; a key that runs an action is no menu",
                menu.path, menu.table
            ));
            continue;
        }
        if !index.opens(id, sequence) {
            errors.push(format!(
                "{}: no key of table {} or of a table that inherits it begins with {sequence}; the title is left out",
                menu.path, menu.table
            ));
            continue;
        }
        let Ok((scope, modes)) = *reached
            .entry(id)
            .or_insert_with(|| super::presets::reach(&menu.table, &tables))
        else {
            continue;
        };
        // A capability is the preset's: the menu keeps the one the preset's
        // title for these keys has, in the table or one it inherits.
        let capability = capabilities.get(sequence).and_then(|marked| {
            tables.graph.binding_chain(id).find_map(|ancestor| {
                marked
                    .iter()
                    .find(|(table, _)| *table == ancestor)
                    .map(|(_, capability)| *capability)
            })
        });
        added.push(super::BindingNamespace {
            modes,
            scope,
            sequence: menu.sequence,
            authored: menu.authored,
            description: menu.title.into(),
            table: Some(menu.table.as_str().into()),
            capability,
        });
    }
    let replaced = added
        .iter()
        .map(|menu| (menu.table.clone(), menu.sequence.clone()))
        .collect::<HashSet<_>>();
    candidate.namespaces.retain(|namespace| {
        !replaced.contains(&(namespace.table.clone(), namespace.sequence.clone()))
    });
    candidate.namespaces.extend(added);
}

/// Without the defaults, a built-in key that every specialized buffer type
/// under a shared table keeps can stay in that table, such as `modal`,
/// instead of being copied into each of them. What `bind` assigns or removes
/// in a table under it, a buffer type's own among them, would have replaced
/// that buffer type's copy alone, so the key is copied after all to the
/// buffer types that keep it, and the copies are pruned as usual. So is every
/// key in a table that a mode `bind` enters reaches other than through those
/// buffer types.
fn split_shared_defaults(
    candidate: &mut super::Keymap,
    base: &super::Keymap,
    additions: &[Binding],
    applied: &[Applied],
) {
    let Some(tables) = base.overrides.1.as_ref() else {
        return;
    };
    let graph = &tables.graph;
    let recipients = super::actions::copy_recipients(tables);
    let below = |table: Option<&str>, owner: ModeId| {
        table
            .and_then(|table| graph.id(table))
            .is_some_and(|table| table != owner && super::actions::inherits(graph, table, owner))
    };
    let touched = |owner: ModeId, sequence: &KeySequence| {
        additions.iter().any(|assigned| {
            below(assigned.binding_mode.as_deref(), owner)
                && (assigned.sequence.starts_with(sequence)
                    || sequence.starts_with(&assigned.sequence))
        }) || applied
            .iter()
            .any(|key| below(Some(&key.owner), owner) && key.sequence == *sequence)
    };
    // A mode `bind` enters by name that reaches the table other than through
    // a recipient would see every key kept there, as no copy did.
    let entered = additions
        .iter()
        .flat_map(|binding| program_entry_targets(&binding.program))
        .filter(|target| EditingRole::named(target).is_none())
        .filter_map(|target| graph.id(target))
        .collect::<HashSet<_>>();
    let reentered = |owner: ModeId| {
        entered.iter().any(|&mode| {
            super::actions::inherits(graph, mode, owner)
                && !graph
                    .chain(mode)
                    .take_while(|&id| id != owner)
                    .any(|id| recipients.contains(&id))
        })
    };
    let shared_owner = |binding: &Binding| {
        (binding.retained_default && binding.retained_modes.is_none())
            .then_some(binding.binding_mode.as_deref())
            .flatten()
            .and_then(|owner| graph.id(owner))
            .filter(|owner| !recipients.contains(owner))
    };
    let split = candidate
        .bindings
        .iter()
        .filter_map(|binding| {
            let owner = shared_owner(binding)?;
            (reentered(owner) || touched(owner, &binding.sequence))
                .then(|| (owner, binding.sequence.clone()))
        })
        .collect::<Vec<_>>();
    if split.is_empty() {
        return;
    }
    let visible = recipients
        .iter()
        .map(|&mode| {
            let keys = tables
                .indices(&base.bindings, mode)
                .into_iter()
                .map(|index| &base.bindings[index])
                .filter_map(|binding| Some((shared_owner(binding)?, binding.sequence.clone())))
                .collect::<HashSet<_>>();
            (mode, keys)
        })
        .collect::<Vec<_>>();
    let mut copies = Vec::new();
    candidate.bindings.retain(|binding| {
        let Some(owner) = shared_owner(binding) else {
            return true;
        };
        let key = (owner, binding.sequence.clone());
        if !split.contains(&key) {
            return true;
        }
        for (mode, keys) in &visible {
            if keys.contains(&key) {
                let mut copy = binding.clone();
                copy.binding_mode = Some(graph.get(*mode).expect("same graph").name().into());
                copies.push(copy);
            }
        }
        false
    });
    candidate.bindings.extend(copies);
}

/// The tables some mode reads: those the role modes of every buffer type
/// reach through inheritance and imports, and those a `mode-enter` anywhere
/// in `bindings` enters, with what they reach.
pub(super) fn read_tables(tables: &Tables, bindings: &[Binding]) -> HashSet<String> {
    use crate::command::{CommandId, InvocationParameters as P};
    let mut starts = Vec::new();
    for &scope in BindingScope::ALL {
        for mode in [
            Mode::Normal,
            Mode::Select,
            Mode::Insert,
            Mode::Replace,
            Mode::List,
        ] {
            starts.extend(tables.mode_for(mode, scope));
        }
    }
    for binding in bindings {
        for action in binding.program.iter() {
            if let super::actions::Action::Invocation(invocation) = action
                && invocation.id() == CommandId::Editor(EditorCommand::ModeEnter)
                && let P::OptionalText(Some(name))
                | P::TemporaryMode(name)
                | P::OneCommandMode(name) = invocation.parameters()
            {
                starts.extend(tables.graph.id(name));
            }
        }
    }
    starts
        .into_iter()
        .flat_map(|start| tables.graph.binding_chain(start).collect::<Vec<_>>())
        .filter_map(|id| tables.graph.get(id).map(|mode| mode.name().to_owned()))
        .collect()
}

/// Runtime plugin views get ordinary named children, never a scope overlay.
pub(super) fn plugin_bindings(
    map: &mut super::Keymap,
    bindings: Vec<(Binding, Option<String>)>,
) -> anyhow::Result<Vec<Binding>> {
    let Some(base) = map.overrides.1.as_ref() else {
        return Ok(bindings.into_iter().map(|(binding, _)| binding).collect());
    };
    let mut tables = (**base).clone();
    let mut definitions = tables.definitions.clone();
    definitions.retain(|name, _| !tables.plugin_modes.contains(name));
    for (_, mode) in tables.graph.modes() {
        if !tables.plugin_modes.contains(mode.name()) {
            definitions.entry(mode.name().to_owned()).or_default();
        }
    }
    let previous_plugin_modes = std::mem::take(&mut tables.plugin_modes);
    let mut result = Vec::new();
    for (binding, command) in bindings {
        let mut owners = HashSet::new();
        for &mode in binding.modes {
            if let BindingScope::Plugin(plugin) = binding.scope {
                let Some(parent) = tables
                    .mode_for(mode, BindingScope::Global)
                    .and_then(|id| tables.graph.get(id))
                else {
                    continue;
                };
                let name = format!("plugin-{plugin}-{}", super::actions::mode_name(mode));
                anyhow::ensure!(
                    tables.graph.id(&name).is_none() || previous_plugin_modes.contains(&name),
                    "plugin mode name {name} is reserved"
                );
                tables.plugin_modes.insert(name.clone());
                definitions.insert(
                    name.clone(),
                    super::mode_graph::Properties {
                        inherits: Some(parent.name().to_owned()),
                        unbound_keys: Some(parent.unbound_keys()),
                        display_name: Some(parent.display_name().into()),
                        motions: None,
                        selection_extent: None,
                        include_empty_row_break: None,
                        stop_at_final_line_break: None,
                        after_each: None,
                        leave_on_failure: None,
                        insert_exit_previous: None,
                        collapse_on_prompt_cancel: None,
                        escape_runs_after_count: None,
                        use_bindings: None,
                    },
                );
                owners.insert(name);
            } else {
                for &scope in BindingScope::ALL {
                    if scope.is_merge_review() || scope == BindingScope::SessionManager {
                        continue;
                    }
                    if let Some(id) = tables.mode_for(mode, scope) {
                        owners.insert(tables.graph.get(id).expect("same graph").name().to_owned());
                    }
                }
            }
        }
        for owner in owners {
            let mut copy = binding.clone();
            copy.binding_mode = Some(owner.into());
            result.push((copy, command.clone()));
        }
    }
    let configuration_properties = tables.graph.configuration_properties.clone();
    let motion_shorthand_modes = tables.graph.motion_shorthand_modes.clone();
    tables.graph = ModeGraph::compile(
        &definitions,
        &[],
        &[],
        &tables.buffer_types,
        &required_buffer_types(),
    )
    .map_err(anyhow::Error::msg)?;
    tables.graph.configuration_properties = configuration_properties;
    tables.graph.motion_shorthand_modes = motion_shorthand_modes;
    tables.definitions = definitions;
    // Reject collisions before inheritance suppresses duplicates. A table
    // entry that binds the same keys to the same command alone, and is read
    // in this owner, is the person's spelling of the registered key: the
    // registered copy yields to it here and stays everywhere else.
    let mut kept = Vec::with_capacity(result.len());
    for (binding, command) in result {
        let id = tables
            .graph
            .id(binding
                .binding_mode
                .as_deref()
                .expect("named plugin binding"))
            .expect("declared plugin mode");
        let colliding = tables
            .indices(&map.bindings, id)
            .iter()
            .map(|&index| &map.bindings[index])
            .filter(|other| {
                binding.sequence.starts_with(&other.sequence)
                    || other.sequence.starts_with(&binding.sequence)
            })
            .collect::<Vec<_>>();
        if colliding.is_empty() {
            kept.push(binding);
            continue;
        }
        let same_entry = |other: &&Binding| {
            other.configured_actions
                && other.sequence == binding.sequence
                && other.program.len() == 1
                && matches!(
                    other.program.get(0).map(super::actions::Action::target),
                    Some(super::BindingTarget::PluginName(name))
                        if command.as_deref() == Some(name.as_str())
                )
        };
        anyhow::ensure!(
            colliding.iter().all(same_entry),
            "plugin binding collision: {}",
            binding.sequence
        );
    }
    let result = kept;
    for (index, binding) in result.iter().enumerate() {
        for other in &result[..index] {
            let (global, scoped) = match (binding.scope, other.scope) {
                (BindingScope::Global, BindingScope::Plugin(_)) => (binding, other),
                (BindingScope::Plugin(_), BindingScope::Global) => (other, binding),
                _ => continue,
            };
            let global_mode = tables
                .graph
                .id(global.binding_mode.as_deref().unwrap())
                .unwrap();
            let scoped_mode = tables
                .graph
                .id(scoped.binding_mode.as_deref().unwrap())
                .unwrap();
            let shadows = tables
                .graph
                .binding_chain(scoped_mode)
                .any(|id| id == global_mode)
                && (scoped.sequence.starts_with(&global.sequence)
                    || global.sequence.starts_with(&scoped.sequence));
            anyhow::ensure!(
                !shadows,
                "plugin binding collision: {} shadows global command {}",
                scoped.sequence,
                global.target.name()
            );
        }
        anyhow::ensure!(
            !result[..index]
                .iter()
                .any(|other| other.binding_mode == binding.binding_mode
                    && (binding.sequence.starts_with(&other.sequence)
                        || other.sequence.starts_with(&binding.sequence))),
            "plugin binding collision: {}",
            binding.sequence
        );
    }
    map.overrides.1 = Some(std::sync::Arc::new(tables));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{Lookup, configured, default_keymap};
    fn compile(source: &str) -> super::super::configured::CompiledKeymap {
        let config = serde_yaml::from_str(source).unwrap();
        configured::compile_configuration(&config, default_keymap())
    }
    #[test]
    fn retained_supplier_ignores_imported_only_owners() {
        let definitions =
            serde_yaml::from_str("a: {}\nb: {}\nc: {inherits: a, use-bindings: [b]}").unwrap();
        let graph = ModeGraph::compile(&definitions, &[], &[], &Default::default(), &[]).unwrap();
        let child = graph.id("c").unwrap();
        let mut binding = Binding::implemented(
            &[Mode::Normal],
            super::super::Key::char('h'),
            crate::command::EditorCommand::MoveLeft,
        );
        binding.retained_default = true;
        binding.retained_modes = Some(std::sync::Arc::from([
            std::sync::Arc::from("a"),
            std::sync::Arc::from("b"),
        ]));
        assert_eq!(binding.owner_in(&graph, child), Some("a"));
        let tables = Tables {
            graph,
            definitions,
            buffer_types: Default::default(),
            removed: Default::default(),
            replaced: Default::default(),
            plugin_modes: Default::default(),
            person: None,
        };
        assert_eq!(tables.indices(&[binding], child), [0]);
    }

    #[test]
    fn direct_imports_do_not_leak_retained_defaults_from_other_buffer_types() {
        let map = compile(
            "key-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {inherits: null, use-bindings: [source], bind: {':': open-command-palette}}, source: {inherits: modal}}\nbuffer-types: {text: {normal: text-normal}, directory: {normal: source, select: directory-select, insert: text-insert, replace: text-replace}}\nkeys: {preset: null}",
        );
        assert!(map.errors.is_empty(), "{:?}", map.errors);
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("j").unwrap()),
            Lookup::NoMatch
        ));
        assert!(matches!(
            map.keymap.lookup_in(
                Mode::Normal,
                BindingScope::Directory,
                &KeySequence::parse("j").unwrap()
            ),
            Lookup::Exact(_)
        ));
    }

    #[test]
    fn direct_imports_resolve_precedence_removals_and_export_without_properties() {
        use crate::command::EditorCommand as C;
        use crate::keymap::BindingTarget;
        let source = r#"
key-tables:
  extra: {bind: {F9: move-down}}
  first:
    inherits: extra
    use-bindings: [second]
    motions: extend
    after-each: [move-left]
    bind: {F6: move-left, F7: move-right, F8: null}
  second: {bind: {F6: move-right, F10: move-up}}
  custom: {inherits: text-normal, use-bindings: [first, second], bind: {F7: move-up}}
  text-normal: {bind: {F8: move-right}}
  child: {inherits: custom}
buffer-types:
  text: {normal: child, select: text-select, insert: text-insert, replace: text-replace}
"#;
        let compiled = compile(source);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let exported = super::super::export::yaml(&compiled.keymap).unwrap();
        let copy = compile(&exported);
        assert!(copy.errors.is_empty(), "{:?}", copy.errors);
        for map in [&compiled.keymap, &copy.keymap] {
            for (key, command) in [("F6", C::MoveLeft), ("F7", C::MoveUp), ("F10", C::MoveUp)] {
                assert!(
                    matches!(map.lookup(Mode::Normal, &KeySequence::parse(key).unwrap()),
                    Lookup::Exact(binding) if binding.target == BindingTarget::Editor(command))
                );
            }
            for key in ["F8", "F9"] {
                assert!(matches!(
                    map.lookup(Mode::Normal, &KeySequence::parse(key).unwrap()),
                    Lookup::NoMatch
                ));
            }
            let graph = map.mode_graph().unwrap();
            let child = graph.id("child").unwrap();
            assert!(graph.after_each(child).is_none());
            assert_eq!(
                graph.motions(child),
                super::super::mode_graph::Motions::Select
            );
            let tables = map.overrides.1.as_ref().unwrap();
            for (mode, cached) in tables.all_indices(&map.bindings) {
                assert_eq!(cached, tables.indices(&map.bindings, mode));
            }
        }
        // Importing first alone must not import its own second-table import.
        let direct = compile(&source.replace("[first, second]", "[first]"));
        assert!(direct.errors.is_empty(), "{:?}", direct.errors);
        assert!(matches!(
            direct
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F10").unwrap()),
            Lookup::NoMatch
        ));
    }

    #[test]
    fn retained_scope_menus_have_one_effective_label() {
        let map = compile(
            "key-tables: {custom: {bind: {':': open-command-palette}}}\nbuffer-types: {text: {normal: custom, select: text-select, insert: text-insert, replace: text-replace}}",
        );
        assert!(map.errors.is_empty(), "{:?}", map.errors);
        let prefix = KeySequence::parse("Space b").unwrap();
        assert_eq!(
            map.keymap
                .namespaces_for_scope(Mode::Normal, BindingScope::GitConflictMarkdown)
                .filter(|namespace| namespace.sequence == prefix)
                .count(),
            1
        );
    }

    #[test]
    fn insert_leaf_replaces_only_its_inherited_window_menu() {
        use crate::command::EditorCommand;
        use crate::keymap::BindingTarget;
        for window in ["Ctrl-w", "Ctrl-a"] {
            let source = format!(
                "key-tables:\n  scribe: {{inherits: text-insert, unbound-keys: pass-to-buffer, bind: {{Ctrl-w: delete-word-backward}}}}\nbuffer-types:\n  text: {{normal: text-normal, select: text-select, insert: scribe, replace: text-replace}}\nkeys:\n  variables: {{Window: {window}}}\n"
            );
            let compiled = compile(&source);
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            let exported = super::super::export::yaml(&compiled.keymap).unwrap();
            let copy = compile(&exported);
            assert!(copy.errors.is_empty(), "{:?}", copy.errors);
            for map in [&compiled.keymap, &copy.keymap] {
                assert!(
                    matches!(map.lookup(Mode::Insert, &KeySequence::parse("Ctrl-w").unwrap()),
                    Lookup::Exact(binding) if binding.target == BindingTarget::Editor(EditorCommand::DeleteWordBackward))
                );
                let prefix = KeySequence::parse(window).unwrap();
                for (mode, scope) in [
                    (Mode::Normal, BindingScope::Global),
                    (Mode::Select, BindingScope::Global),
                    (Mode::Insert, BindingScope::Terminal),
                ] {
                    assert!(matches!(
                        map.lookup_in(mode, scope, &prefix),
                        Lookup::Prefix(_)
                    ));
                    assert!(
                        map.namespaces_for_scope(mode, scope)
                            .any(|namespace| namespace.sequence == prefix)
                    );
                }
            }
        }
        // A preset already containing the leaf keeps its physical command
        // when a user's window setting moves only the menu prefixes.
        let preset = compile("key-tables: {text-insert: {bind: {Ctrl-w: delete-word-backward}}}");
        assert!(preset.errors.is_empty(), "{:?}", preset.errors);
        let remap = serde_yaml::from_str("keys: {variables: {Window: Ctrl-a}}").unwrap();
        let remapped = configured::compile_configuration(&remap, &preset.keymap);
        assert!(remapped.errors.is_empty(), "{:?}", remapped.errors);
        assert!(
            matches!(remapped.keymap.lookup(Mode::Insert, &KeySequence::parse("Ctrl-w").unwrap()),
            Lookup::Exact(binding) if binding.target == BindingTarget::Editor(EditorCommand::DeleteWordBackward))
        );
        assert!(matches!(
            remapped
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Ctrl-a").unwrap()),
            Lookup::Prefix(_)
        ));
        let conflict = compile(
            "key-tables: {text-insert: {bind: {Ctrl-w: delete-word-backward, 'Ctrl-w z': move-left}}}",
        );
        assert!(!conflict.errors.is_empty());
    }

    #[test]
    fn missing_roles_are_checked_after_effective_removals_and_replacements() {
        let builtin = default_keymap();
        let normal = builtin
            .named_mode_for(Mode::Normal, BindingScope::Global)
            .unwrap();
        let mut bindings = serde_yaml::Mapping::new();
        for binding in builtin.bindings_for_named_mode(normal) {
            if binding.program.iter().any(|action| {
                matches!(
                    action.target(),
                    crate::keymap::BindingTarget::Editor(
                        crate::command::EditorCommand::ModeEnter
                            | crate::command::EditorCommand::AppendAfter
                            | crate::command::EditorCommand::InsertLineStart
                            | crate::command::EditorCommand::InsertLineEnd
                            | crate::command::EditorCommand::OpenLineAbove
                            | crate::command::EditorCommand::OpenLineBelow
                    )
                )
            }) {
                bindings.insert(binding.sequence.to_string().into(), serde_yaml::Value::Null);
            }
        }
        bindings.insert("F6".into(), "yank".into());
        let source = format!(
            "buffer-types:\n  text: {{normal: text-normal, insert: null, replace: null}}\nkey-tables:\n  text-normal: {{bind: {}}}",
            serde_json::to_string(&bindings).unwrap()
        );
        let result = compile(&source);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(
            result
                .keymap
                .named_mode_for(Mode::Insert, BindingScope::Global)
                .is_none()
        );
        // An unrelated valid key survives rollback of a broken role map.
        let rejected = compile(
            "buffer-types:\n  text: {normal: text-normal, insert: null, replace: null}\nkey-tables:\n  text-normal: {bind: {F6: yank}}\n",
        );
        assert!(
            rejected
                .errors
                .iter()
                .any(|e| e.contains("buffer type \"text\"")
                    && e.contains("mode \"text-normal\"")
                    && e.contains("key")
                    && e.contains("role")),
            "{:?}",
            rejected.errors
        );
        assert!(
            rejected
                .keymap
                .named_mode_for(Mode::Insert, BindingScope::Global)
                .is_some()
        );
        assert!(
            matches!(rejected.keymap.lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()), Lookup::Exact(binding) if binding.target == crate::command::EditorCommand::Yank.into())
        );
    }

    #[test]
    fn role_validation_traverses_conditional_branches_and_named_destinations() {
        use crate::command::{
            CommandExecutionContext, CommandId, CommandInvocation, EditorCommand as C,
            InvocationParameters,
        };
        use crate::keymap::{
            actions::Action,
            program::{Condition, Program},
        };
        let result = compile(
            "key-tables:\n  common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-normal: {bind: {F6: open-command-palette}}\n  extra: {bind: {F7: yank}}\nbuffer-types:\n  text: {normal: text-normal, insert: null, replace: null}\nkeys:\n  preset: null\n",
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        let mut map = (*result.keymap).clone();
        let enter = |name: &str| {
            Program::new(vec![Action::Invocation(
                CommandInvocation::from_parts(
                    CommandId::Editor(C::ModeEnter),
                    InvocationParameters::OptionalText(Some(name.into())),
                    CommandExecutionContext::default(),
                )
                .unwrap(),
            )])
            .unwrap()
        };
        let extra = map
            .bindings
            .iter()
            .position(|b| b.binding_mode.as_deref() == Some("extra"))
            .unwrap();
        map.bindings[extra].program = Program::conditional(
            Condition::RecordingMacro,
            Program::single(C::Yank.into()),
            enter("insert"),
        );
        assert!(
            role_target_errors(&map).is_empty(),
            "unreachable mode is not an active role"
        );
        let normal = map
            .bindings
            .iter()
            .position(|b| b.binding_mode.as_deref() == Some("text-normal"))
            .unwrap();
        map.bindings[normal].program = enter("extra");
        let errors = role_target_errors(&map);
        assert!(
            errors.iter().any(|e| e.contains("text")
                && e.contains("extra")
                && e.contains("F7")
                && e.contains("insert")),
            "{errors:?}"
        );
    }

    #[test]
    fn cached_empty_children_preserve_tombstones_and_ancestor_prefixes() {
        let map = compile(
            "key-tables:
  ancestor: {inherits: text-normal, bind: {'F6 z': move-left}}
  parent: {inherits: ancestor, bind: {F6: move-right}}
  child: {inherits: parent, bind: {F6: null}}
  empty-child: {inherits: child, unbound-keys: pass-to-buffer}
buffer-types:
  text: {normal: empty-child, select: text-select, insert: text-insert, replace: text-replace}
",
        );
        assert!(map.errors.is_empty(), "{:?}", map.errors);
        let tables = map.keymap.overrides.1.as_ref().unwrap();
        for (mode, indices) in tables.all_indices(&map.keymap.bindings) {
            assert_eq!(indices, tables.indices(&map.keymap.bindings, mode));
        }
        // The child's tombstone removes the parent leaf and exposes a longer
        // grandparent sequence. Filtering the parent's effective table loses it.
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6 z").unwrap()),
            Lookup::Exact(_)
        ));
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()),
            Lookup::Prefix(_)
        ));
        let id = tables.graph.id("empty-child").unwrap();
        assert_eq!(
            tables.graph.get(id).unwrap().unbound_keys(),
            super::super::mode_graph::UnboundKeys::PassToBuffer
        );
    }

    #[test]
    fn cached_default_tables_match_full_inheritance_walks() {
        let map = default_keymap();
        let tables = map.overrides.1.as_ref().unwrap();
        for (mode, indices) in tables.all_indices(&map.bindings) {
            assert_eq!(indices, tables.indices(&map.bindings, mode));
        }
    }

    #[test]
    fn normal_is_text_only_and_common_reaches_terminal() {
        let map = compile(
            "key-tables:\n  text-normal: {bind: {F6: move-left}}\n  common: {bind: {F7: save}}\n",
        );
        assert!(map.errors.is_empty(), "{:?}", map.errors);
        let key = KeySequence::parse("F6").unwrap();
        assert!(matches!(
            map.keymap
                .lookup_in(Mode::Normal, BindingScope::Global, &key),
            Lookup::Exact(_)
        ));
        assert!(matches!(
            map.keymap
                .lookup_in(Mode::Normal, BindingScope::Terminal, &key),
            Lookup::NoMatch
        ));
        let key = KeySequence::parse("F7").unwrap();
        assert!(matches!(
            map.keymap
                .lookup_in(Mode::Normal, BindingScope::Terminal, &key),
            Lookup::Exact(_)
        ));
    }
    #[test]
    fn custom_start_inherits_and_exact_null_does_not_reveal_parent() {
        let map = compile(
            "key-tables:\n  custom: {inherits: text-normal, bind: {h: null, F6: move-up}}\nbuffer-types:\n  text: custom\n",
        );
        assert!(map.errors.is_empty(), "{:?}", map.errors);
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("h").unwrap()),
            Lookup::NoMatch
        ));
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("l").unwrap()),
            Lookup::Exact(_)
        ));
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()),
            Lookup::Exact(_)
        ));
    }
    #[test]
    fn property_overlay_preserves_parent_and_old_scopes_are_reported() {
        let map = compile(
            "key-tables:\n  text-normal: {unbound-keys: pass-to-buffer}\nkeys:\n  scopes: {markdown: {normal: {F6: move-left}}}\n",
        );
        assert_eq!(map.errors.len(), 1, "{:?}", map.errors);
        assert!(map.errors[0].contains("removed in 0.5"));
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("h").unwrap()),
            Lookup::Exact(_)
        ));
        let graph = map.keymap.mode_graph().unwrap();
        assert_eq!(
            graph
                .get(graph.id("text-normal").unwrap())
                .unwrap()
                .unbound_keys(),
            super::super::mode_graph::UnboundKeys::PassToBuffer
        );
    }
    #[test]
    fn normal_only_mapping_can_replace_defaults_without_unavailable_role_exits() {
        let map = compile(
            "buffer-types:\n  text: {normal: text-normal, insert: null, replace: null}\nkeys:\n  preset: null\nkey-tables:\n  common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-normal: {bind: {F6: open-command-palette}}\n",
        );
        assert!(map.errors.is_empty(), "{:?}", map.errors);
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()),
            Lookup::Exact(_)
        ));
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse("h").unwrap()),
            Lookup::NoMatch
        ));
        assert!(
            map.keymap
                .named_mode_for(Mode::Insert, BindingScope::Global)
                .is_none()
        );
    }

    #[test]
    fn editor_modes_cannot_enter_ui_owned_list_tables() {
        for source in [
            "buffer-types: {text: {normal: list}}",
            "buffer-types: {text: {normal: session-manager}}",
            "key-tables: {custom: {inherits: list}}",
            "key-tables: {custom: {inherits: session-manager}}",
        ] {
            let map = compile(source);
            assert!(!map.errors.is_empty(), "{source}");
            assert!(
                map.errors
                    .iter()
                    .any(|error| error.contains("overlay list")),
                "{:?}",
                map.errors
            );
            assert!(matches!(
                map.keymap
                    .lookup(Mode::Normal, &KeySequence::parse("h").unwrap()),
                Lookup::Exact(_)
            ));
        }
    }
    #[test]
    fn invalid_rule_keeps_independent_rules_in_other_inheritance_chains() {
        let map = compile(
            "key-tables:\n  text-normal: {bind: {F6: move-left, ': z': move-right}}\n  directory-normal: {bind: {'h z': move-right, h: null}}\n",
        );
        assert_eq!(map.errors.len(), 1, "{:?}", map.errors);
        assert!(map.errors[0].contains("key-tables.text-normal.bind.: z"));
        assert!(
            matches!(map.keymap.lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()), Lookup::Exact(binding) if binding.target == super::super::BindingTarget::Editor(crate::command::EditorCommand::MoveLeft))
        );
        assert!(matches!(
            map.keymap.lookup_in(
                Mode::Normal,
                BindingScope::Directory,
                &KeySequence::parse("h z").unwrap()
            ),
            Lookup::Exact(_)
        ));
        assert!(matches!(
            map.keymap
                .lookup(Mode::Normal, &KeySequence::parse(":").unwrap()),
            Lookup::Exact(_)
        ));
    }
    #[test]
    fn child_conflict_does_not_reject_a_shadowed_ancestor_rule() {
        let map = compile(
            "key-tables:\n  text-normal: {bind: {F6: move-left}}\n  text-select: {bind: {F6: move-up, 'F6 z': move-right}}\n",
        );
        assert_eq!(map.errors.len(), 2, "{:?}", map.errors);
        assert!(
            map.errors
                .iter()
                .all(|error| error.starts_with("key-tables.text-select.bind."))
        );
        for mode in [Mode::Normal, Mode::Select] {
            assert!(
                matches!(map.keymap.lookup(mode, &KeySequence::parse("F6").unwrap()), Lookup::Exact(binding) if binding.target == super::super::BindingTarget::Editor(crate::command::EditorCommand::MoveLeft))
            );
        }
    }
}
