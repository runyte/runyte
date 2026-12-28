// SPDX-License-Identifier: MPL-2.0
//! Deterministic public configuration for the effective named keymap.
use super::{Binding, BindingAvailability, BindingTarget, Keymap};
use serde_yaml::{Mapping, Value};
use std::collections::BTreeMap;

const HEADER: &str = "# Effective Runyte keymap; load on top of the same preset, platform and fast-pane setting.\n# Planned/unsupported bindings and preset teaching metadata are omitted.\n# Structural UI ownership remains external.\n# Keys plugins register and plugins[].bindings are excluded; table entries naming plugin commands are kept.\n";

/// A binding's keys as written: with the variables they use, as the export
/// loads them back under the variables it writes.
fn keys(binding: &Binding) -> String {
    match &binding.authored {
        Some(authored) => authored.to_string(),
        None => binding.sequence.to_string(),
    }
}

fn value(binding: &Binding) -> Result<Value, String> {
    if let Some(mac) = &binding.macro_binding {
        return Ok(mac.yaml());
    }
    let program = super::program_yaml(&binding.program)?;
    let mut record = Mapping::new();
    record.insert(
        "steps".into(),
        match program {
            Value::Sequence(_) => program,
            step => Value::Sequence(vec![step]),
        },
    );
    record.insert("description".into(), binding.description.to_string().into());
    if let Some(when) = binding.when {
        record.insert("when".into(), when.name().into());
    }
    Ok(record.into())
}

fn implicit_reason(binding: &Binding, preset: &[Binding], map: &Keymap) -> Option<String> {
    if !preset
        .iter()
        .any(|row| super::named::same_row(row, binding))
    {
        return None;
    }
    let owner = binding.binding_mode.as_deref()?;
    let tables = map.overrides.1.as_ref()?;
    let id = tables.graph.id(owner)?;
    let value = value(binding).ok()?;
    tables.contexts(id).into_iter().find_map(|(mode, scope)| {
        super::actions::parse_rule_in(
            mode,
            &binding.sequence.to_string(),
            &value,
            map,
            Some(scope),
        )
        .err()
    })
}

/// Render a fragment against the same built-in preset. No compiler or runtime
/// state is changed; keys hidden by inheritance remain in their owning table.
/// The tables are written under `key-tables`, each with its mode properties and
/// then its keys under `bind`.
pub fn yaml(map: &Keymap) -> Result<String, String> {
    let tables = map
        .overrides
        .1
        .as_ref()
        .ok_or("keymap has no named mode graph")?;
    let preset = super::configured::export_base(map);
    let mut modes = tables.definitions.clone();
    modes.retain(|name, _| !tables.plugin_modes.contains(name));
    let mut bind = BTreeMap::<String, BTreeMap<String, Value>>::new();
    for (_, mode) in tables.graph.modes() {
        if !tables.plugin_modes.contains(mode.name()) {
            modes.entry(mode.name().into()).or_default();
            bind.entry(mode.name().into()).or_default();
        }
    }
    // A moved or removed preset assignment needs an exact tombstone, including
    // aliases and platform-only keys. Inheritance must not resurrect it.
    // Without the defaults there is nothing to resurrect: a removal `bind`
    // made is written from `removed` below, and a tombstone for a dropped
    // default would remove what a specialized buffer type keeps.
    let mut tombstones = std::collections::HashSet::new();
    for binding in preset.iter().filter(|_| !map.defaults_disabled) {
        let Some(owner) = binding.binding_mode.as_deref() else {
            continue;
        };
        if !map
            .bindings
            .iter()
            .any(|b| b.binding_mode.as_deref() == Some(owner) && b.sequence == binding.sequence)
        {
            bind.entry(owner.into())
                .or_default()
                .insert(keys(binding), Value::Null);
            tombstones.insert((owner, &binding.sequence));
        }
    }
    for (owner, sequences) in &tables.removed {
        if tables.plugin_modes.contains(owner) {
            continue;
        }
        // A removal of a preset entry written with a variable is already
        // written as the preset wrote it; the same keys spelled out a second
        // time would be a duplicate entry.
        // One that a longer key replaced is replaced again on loading, and
        // written out it would read as a null of the person's.
        let replaced = |sequence: &super::KeySequence| {
            tables
                .replaced
                .iter()
                .any(|one| one.table == *owner && one.sequence == *sequence)
        };
        for sequence in sequences.iter().filter(|sequence| {
            !tombstones.contains(&(owner.as_str(), *sequence)) && !replaced(sequence)
        }) {
            bind.entry(owner.clone())
                .or_default()
                .insert(sequence.to_string(), Value::Null);
        }
    }
    for binding in &map.bindings {
        let Some(owner) = binding.binding_mode.as_deref() else {
            continue;
        };
        if tables.plugin_modes.contains(owner)
            || matches!(binding.target, BindingTarget::Plugin(_))
            || binding.availability != BindingAvailability::Implemented
        {
            continue;
        }
        if binding.retained_default || implicit_reason(binding, &preset, map).is_some() {
            continue;
        }
        // Loading a row in full gives it the standing of the preset's. One
        // that was bound again on purpose keeps its own.
        let serialized = if binding.configured_actions
            && binding.when.is_none()
            && preset
                .iter()
                .any(|row| super::named::same_row(row, binding))
        {
            super::program_yaml(&binding.program)?
        } else {
            value(binding)?
        };
        bind.entry(owner.into())
            .or_default()
            .insert(keys(binding), serialized);
    }
    // Each table's menu titles, as `{ menu: TITLE }` on the prefix.
    for namespace in &map.namespaces {
        let Some(owner) = namespace.table.as_deref() else {
            continue;
        };
        if tables.plugin_modes.contains(owner) || tables.graph.id(owner).is_none() {
            continue;
        }
        let mut menu = Mapping::new();
        menu.insert("menu".into(), namespace.description.to_string().into());
        let prefix = match &namespace.authored {
            Some(authored) => authored.to_string(),
            None => namespace.sequence.to_string(),
        };
        bind.entry(owner.into())
            .or_default()
            .entry(prefix)
            .or_insert(menu.into());
    }
    let count: usize = bind.values().map(BTreeMap::len).sum();
    let limit = super::actions::max_bindings();
    if count > limit {
        return Err(format!(
            "effective keymap needs {count} assignments; export limit is {limit}; no file written"
        ));
    }
    let mut keys = Mapping::new();
    if map.defaults_disabled {
        keys.insert("preset".into(), Value::Null);
    }
    if !map.macros.is_empty() {
        keys.insert(
            "macros".into(),
            Value::Mapping(
                map.macros
                    .iter()
                    .map(|(name, definition)| (name.clone().into(), definition.yaml()))
                    .collect(),
            ),
        );
    }
    // Every variable as written, so that the keys written with them load
    // back where they are, and a variable written with another still moves
    // with it when the export is edited.
    keys.insert(
        "variables".into(),
        Value::Mapping(
            map.variables()
                .iter()
                .map(|(name, variable)| (name.into(), variable.written.to_string().into()))
                .collect(),
        ),
    );
    let mut document = Mapping::new();
    let mut written = BTreeMap::<String, Mapping>::new();
    for (name, properties) in modes {
        let Value::Mapping(properties) =
            serde_yaml::to_value(properties).map_err(|e| e.to_string())?
        else {
            return Err("mode properties are no mapping".into());
        };
        written.insert(name, properties);
    }
    for (name, entries) in bind {
        if entries.is_empty() {
            continue;
        }
        written.entry(name).or_default().insert(
            "bind".into(),
            serde_yaml::to_value(entries).map_err(|e| e.to_string())?,
        );
    }
    // The control tables a person wrote, each entry as written.
    for (name, entries) in map.ui.export() {
        written
            .entry(name.into())
            .or_default()
            .insert("bind".into(), Value::Mapping(entries));
    }
    document.insert(
        "key-tables".into(),
        serde_yaml::to_value(written).map_err(|e| e.to_string())?,
    );
    // The effective pointer tables, built-in entries included, with null for
    // a built-in entry that was removed.
    document.insert("pointer".into(), map.pointer.export());
    // `default` first: the roles every buffer type below takes from it.
    let mut buffer_types = serde_yaml::Mapping::new();
    let default = super::mode_graph::DEFAULT_ROLES;
    for (kind, roles) in tables
        .buffer_types
        .iter()
        .filter(|(kind, _)| *kind == default)
        .chain(
            tables
                .buffer_types
                .iter()
                .filter(|(kind, _)| *kind != default),
        )
    {
        buffer_types.insert(
            kind.as_str().into(),
            serde_yaml::to_value(roles).map_err(|e| e.to_string())?,
        );
    }
    document.insert("buffer-types".into(), buffer_types.into());
    document.insert("keys".into(), keys.into());
    Ok(format!(
        "{HEADER}{}",
        serde_yaml::to_string(&document).map_err(|e| e.to_string())?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key of every table: what it runs, what it says, and the action
    /// that names it, with the titles of the menus.
    fn every_key(map: &Keymap) -> std::collections::BTreeSet<String> {
        let graph = map.mode_graph().unwrap();
        let mut rows = std::collections::BTreeSet::new();
        for (id, mode) in graph.modes() {
            for binding in map.bindings_for_named_mode(id) {
                rows.insert(format!(
                    "{} | {} | {} | {:?} | {}",
                    mode.name(),
                    binding.sequence,
                    binding.target.name(),
                    super::super::program_yaml(&binding.program),
                    binding.description
                ));
            }
        }
        for menu in &map.namespaces {
            rows.insert(format!(
                "menu {:?} | {} | {} | {:?}",
                menu.table, menu.sequence, menu.description, menu.capability
            ));
        }
        rows
    }

    /// An export loads back to the same keys, as the guide says to load it:
    /// as it is from the Runyte preset, and with `preset: vim` added from the
    /// Vim preset. Each fast-pane setting with its own, with the variables as
    /// the presets have them and moved, and with a variable of one's own.
    #[test]
    fn an_export_loads_back_to_the_same_keys_with_each_preset() {
        const MOVED: &str =
            "variables: {Leader: F12, Window: Ctrl-q, Git: Leader G, Tools: Leader F5}";
        const OWN: &str =
            "key-tables: {text-normal: {bind: {Tools x: select-all, Tools: {menu: Mine}}}}";
        for (source, preset) in [
            ("{}".to_owned(), None),
            ("keys: {preset: vim}".to_owned(), Some("vim")),
            (format!("keys: {{{MOVED}}}\n{OWN}"), None),
            (
                format!("keys: {{preset: vim, {MOVED}}}\n{OWN}"),
                Some("vim"),
            ),
        ] {
            let source = source.as_str();
            for fast in [false, true] {
                let built_in = super::super::keymap_for(fast);
                let config: crate::config::Config = serde_yaml::from_str(source).unwrap();
                let first = super::super::configured::compile_configuration(&config, &built_in);
                assert!(first.errors.is_empty(), "{:?}", first.errors);
                let mut document: Value =
                    serde_yaml::from_str(&yaml(&first.keymap).unwrap()).unwrap();
                if source.contains(MOVED) {
                    // Variables are written with their keys, and keys with
                    // the variables they were written with.
                    let variables = &document["keys"]["variables"];
                    assert_eq!(variables["Leader"], Value::from("F12"));
                    assert_eq!(variables["Tools"], Value::from("Leader F5"));
                    assert_eq!(variables["Git"], Value::from("Leader G"));
                    assert_eq!(variables["LspGoto"], Value::from("Lsp g"));
                    let text = &document["key-tables"]["text-normal"]["bind"];
                    assert!(text.get("Tools x").is_some(), "{text:?}");
                    assert!(text.get("Tools").is_some(), "{text:?}");
                    let modal = &document["key-tables"]["modal"]["bind"];
                    assert!(modal.get("Git g").is_some(), "{modal:?}");
                    assert_eq!(modal["Git"]["menu"], Value::from("Git"));
                }
                if let Some(preset) = preset {
                    document["keys"]["preset"] = preset.into();
                }
                let config: crate::config::Config = serde_yaml::from_value(document).unwrap();
                let second = super::super::configured::compile_configuration(&config, &built_in);
                assert!(second.errors.is_empty(), "{:?}", second.errors);
                let (before, after) = (every_key(&first.keymap), every_key(&second.keymap));
                let lost = before.difference(&after).take(5).collect::<Vec<_>>();
                let gained = after.difference(&before).take(5).collect::<Vec<_>>();
                assert!(
                    lost.is_empty() && gained.is_empty(),
                    "{source} fast={fast}: lost {lost:#?}, gained {gained:#?}"
                );
            }
        }
    }
    fn executable_program(
        program: &super::super::program::Program,
    ) -> super::super::program::Program {
        use super::super::{
            actions::Action,
            program::{Program, Step},
        };
        use crate::command::{CommandId, CommandInvocation, EditorCommand, HelpInvocation};
        let action = |action: &Action| match action {
            Action::Invocation(invocation) => Action::Invocation(invocation.clone()),
            _ if action.target().id() == CommandId::Editor(EditorCommand::ShowHelp) => {
                Action::Invocation(CommandInvocation::help(HelpInvocation::ActiveView))
            }
            _ => action
                .target()
                .invocation()
                .map(Action::Invocation)
                .unwrap_or_else(|_| Action::Target(action.target())),
        };
        Program::from_steps(
            program
                .steps()
                .iter()
                .map(|step| match step {
                    Step::Action(a) => Step::Action(action(a)),
                    Step::ActionWithOptions { action: a, options } => Step::ActionWithOptions {
                        action: action(a),
                        options: *options,
                    },
                    Step::If {
                        condition,
                        then,
                        otherwise,
                    } => Step::If {
                        condition: condition.clone(),
                        then: Box::new(executable_program(then)),
                        otherwise: Box::new(executable_program(otherwise)),
                    },
                })
                .collect(),
        )
        .unwrap()
    }
    type ExecutableBinding = (
        super::super::program::Program,
        String,
        Option<super::super::macros::Binding>,
    );
    fn executable(map: &Keymap) -> BTreeMap<String, BTreeMap<String, ExecutableBinding>> {
        let tables = map.overrides.1.as_ref().unwrap();
        tables
            .graph
            .modes()
            .map(|(id, mode)| {
                let bindings = tables
                    .indices(&map.bindings, id)
                    .into_iter()
                    .map(|i| &map.bindings[i])
                    .filter(|b| b.availability == BindingAvailability::Implemented)
                    .map(|b| {
                        (
                            b.sequence.to_string(),
                            (
                                executable_program(&b.program),
                                b.description.to_string(),
                                b.macro_binding.clone(),
                            ),
                        )
                    })
                    .collect();
                (mode.name().into(), bindings)
            })
            .collect()
    }
    /// An export of the keys in effect reloads, on top of the preset it was
    /// made from, to the same keymap with nothing to report: its rows that
    /// are the preset's own are the preset's.
    #[test]
    fn an_export_reloads_without_errors_or_advice_under_each_preset() {
        for (preset, fast) in [
            ("runyte", false),
            ("runyte", true),
            ("vim", false),
            ("vim", true),
        ] {
            let base = super::super::keymap_for(fast);
            let config: crate::config::Config =
                serde_yaml::from_str(&format!("keys: {{preset: {preset}}}")).unwrap();
            let original = super::super::configured::compile_configuration(&config, &base);
            assert!(
                original.errors.is_empty(),
                "{preset}: {:?}",
                original.errors
            );
            let exported = yaml(&original.keymap).unwrap();
            let mut document: serde_yaml::Value = serde_yaml::from_str(&exported).unwrap();
            // The export does not say what it was made from; the guide asks
            // for `preset:` to be written when it is not the default.
            document["keys"]["preset"] = serde_yaml::Value::from(preset);
            let config: crate::config::Config = serde_yaml::from_value(document).unwrap();
            let loaded = super::super::configured::compile_configuration(&config, &base);
            assert!(
                loaded.errors.is_empty(),
                "{preset} {fast}: {:?}",
                loaded.errors
            );
            assert!(
                loaded.advice.is_empty(),
                "{preset} {fast}: {} advice lines, first {:?}",
                loaded.advice.len(),
                loaded.advice.iter().take(3).collect::<Vec<_>>()
            );
            assert_eq!(
                executable(&original.keymap),
                executable(&loaded.keymap),
                "{preset} {fast}"
            );
        }
    }

    fn round_trip(source: &str, fast: bool) {
        let preset = super::super::keymap_for(fast);
        let config: crate::config::Config = serde_yaml::from_str(source).unwrap();
        let original = super::super::configured::compile_configuration(&config, &preset);
        assert!(original.errors.is_empty(), "{:?}", original.errors);
        let first = yaml(&original.keymap).unwrap();
        let config: crate::config::Config = serde_yaml::from_str(&first).unwrap();
        let loaded = super::super::configured::compile_configuration(&config, &preset);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        assert_eq!(original.keymap.macros, loaded.keymap.macros);
        let before = executable(&original.keymap);
        let after = executable(&loaded.keymap);
        assert_eq!(
            before.keys().collect::<Vec<_>>(),
            after.keys().collect::<Vec<_>>()
        );
        for (mode, entries) in &before {
            for (key, program) in entries {
                assert_eq!(Some(program), after[mode].get(key), "{mode} {key}");
            }
            for key in after[mode].keys() {
                assert!(entries.contains_key(key), "extra binding {mode} {key}");
            }
        }
        assert!(
            original
                .keymap
                .mode_graph()
                .unwrap()
                .same_structure(loaded.keymap.mode_graph().unwrap())
        );
        assert_eq!(
            original.keymap.pointer.masks(),
            loaded.keymap.pointer.masks()
        );
        // The control tables read back to the same keys.
        for owner in super::super::ui::Owner::ALL {
            let keys = |map: &Keymap| {
                map.ui()
                    .keys(owner)
                    .collect::<std::collections::HashSet<_>>()
            };
            assert_eq!(
                keys(&original.keymap),
                keys(&loaded.keymap),
                "{}",
                owner.name()
            );
        }
        assert_eq!(first, yaml(&loaded.keymap).unwrap());
    }
    #[test]
    fn a_list_entry_the_leader_leaves_out_exports_as_removed_and_reloads_quietly() {
        let source = "keys: {variables: {Leader: F12 x}}\n";
        round_trip(source, false);
        let preset = super::super::keymap_for(false);
        let config: crate::config::Config = serde_yaml::from_str(source).unwrap();
        let original = super::super::configured::compile_configuration(&config, &preset);
        assert!(
            original
                .advice
                .iter()
                .any(|line| line.starts_with("Leader in table list would be F12 x")),
            "{:?}",
            original.advice
        );
        let exported = yaml(&original.keymap).unwrap();
        assert!(exported.contains("      Leader: null\n"), "{exported}");
        let config: crate::config::Config = serde_yaml::from_str(&exported).unwrap();
        let loaded = super::super::configured::compile_configuration(&config, &preset);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        assert!(
            !loaded.advice.iter().any(|line| line.contains("F12 x")),
            "{:?}",
            loaded.advice
        );
    }
    #[test]
    fn a_removed_entry_written_with_a_variable_exports_once() {
        round_trip("key-tables: {list: {bind: {Leader: null}}}\n", false);
    }
    #[test]
    fn buffer_types_with_default_and_null_roles_round_trip() {
        round_trip(
            "key-tables: {my-insert: {inherits: text-insert}}\nbuffer-types: {default: {insert: my-insert}, git-merge-detail: {normal: git-merge-detail-normal, select: git-merge-detail-select, insert: null}}\n",
            false,
        );
    }
    #[test]
    fn mode_motion_shorthand_and_explicit_properties_round_trip_without_diagnostics() {
        round_trip("editor: {selecting_motions: false}\n", false);
        round_trip(
            "key-tables: {text-normal: {motions: extend, selection-extent: linewise, leave-on-failure: true, insert-exit-previous: true, include-empty-row-break: true, stop-at-final-line-break: true, collapse-on-prompt-cancel: true, escape-runs-after-count: true}, help-normal: {motions: move, leave-on-failure: false, insert-exit-previous: false, include-empty-row-break: false, stop-at-final-line-break: false, collapse-on-prompt-cancel: false, escape-runs-after-count: false}}\n",
            false,
        );
    }

    #[test]
    fn explicit_mode_property_resets_round_trip() {
        round_trip(
            "key-tables: {text-normal: {display-name: null}, text-insert: {unbound-keys: null, insert-exit-previous: null}}",
            false,
        );
    }

    #[test]
    fn macro_bindings_and_definitions_round_trip() {
        round_trip(
            "keys:\n  macros:\n    hello: {keys: 'ihello<Esc>', description: Greeting}\nkey-tables:\n  text-normal:\n    bind:\n      F6: {macro: hello}\n      F7: {macro-keys: 'miw*n'}\n",
            false,
        );
    }

    /// Every kind of row in every list and merge review table.
    const OWNERS: &str = r#"
key-tables:
  list:
    after-each: [list-first]
    bind:
      F2: [list-next, list-accept]
      F3: { steps: [list-accept, view-align-center], description: Open and center }
      F4: { if: list-filter-empty, then: [list-close], else: [list-clear-filter] }
      F7: { action: list-next, count: 5 }
      F8: { action: list-next, continue-on-failure: true }
      Down: list-previous
      PageDown: null
      # Bound again as the preset has them.
      Ctrl-Enter: list-accept
      Ctrl-n: { action: list-next }
  session-manager:
    bind:
      F2: [list-next, list-accept]
      F3: { steps: [list-first], description: Top }
      Ctrl-o: list-next
      Ctrl-e: null
  git-merge-review-normal:
    bind:
      F2: [git-review-next, git-review-enter]
      F3: { steps: [git-review-approve], description: Merge }
      Down: git-review-previous
      Left: null
      Ctrl-c: git-review-cancel
  git-merge-detail-normal:
    bind:
      F2: { action: git-review-next, count: 5 }
      Down: git-review-previous
      Left: null
  git-merge-input-normal:
    bind:
      F2: { if: recording-macro, then: [], else: [git-review-next] }
      Down: git-review-previous
      Up: null
"#;

    #[test]
    fn list_and_review_rows_round_trip_with_their_standing() {
        use super::super::{BindingRole, BindingScope, Mode};
        type Standing = BTreeMap<(String, String), (BindingRole, bool, bool, String)>;
        let standing = |map: &Keymap| -> Standing {
            let lists = [BindingScope::Global, BindingScope::SessionManager]
                .map(|scope| (Mode::List, scope));
            let reviews = [
                BindingScope::GitMergeReview,
                BindingScope::GitMergeDetail,
                BindingScope::GitMergeInput,
            ]
            .map(|scope| (Mode::Normal, scope));
            lists
                .into_iter()
                .chain(reviews)
                .flat_map(|(mode, scope)| {
                    map.bindings_for_scope(mode, scope)
                        .filter(move |binding| mode == Mode::List || binding.scope == scope)
                        .map(move |binding| {
                            (
                                (scope.name().into(), binding.sequence.to_string()),
                                (
                                    binding.role,
                                    binding.configured_actions,
                                    mode == Mode::List
                                        && map
                                            .list_sequence_is_configured(scope, &binding.sequence),
                                    serde_yaml::to_string(
                                        &super::super::program_yaml(&binding.program).unwrap(),
                                    )
                                    .unwrap()
                                        + &binding.description,
                                ),
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        for fast in [false, true] {
            let preset = super::super::keymap_for(fast);
            for source in ["{}", OWNERS] {
                round_trip(source, fast);
                let config: crate::config::Config = serde_yaml::from_str(source).unwrap();
                let original = super::super::configured::compile_configuration(&config, &preset);
                let exported = yaml(&original.keymap).unwrap();
                let config: crate::config::Config = serde_yaml::from_str(&exported).unwrap();
                let loaded = super::super::configured::compile_configuration(&config, &preset);
                assert_eq!(standing(&original.keymap), standing(&loaded.keymap));
                // The whole table is there, and says what each key does.
                assert!(exported.contains("Ctrl-Alt-Shift-Enter"), "{exported}");
                let document: Value = serde_yaml::from_str(&exported).unwrap();
                let row = &document["key-tables"]["list"]["bind"]["Esc"];
                assert_eq!(row["steps"][0], "list-close");
                assert!(row["description"].is_string());
                // An entry with a condition keeps it.
                let row = &document["key-tables"]["list"]["bind"]["Leader"];
                assert_eq!(row["steps"][0], "list-close");
                assert_eq!(row["when"], "input-empty");
            }
        }
        // Writing the key alone is a choice of it; that is not the preset's row.
        let config: crate::config::Config = serde_yaml::from_str(OWNERS).unwrap();
        let map = super::super::configured::compile_configuration(&config, &preset_map()).keymap;
        for (key, configured) in [
            ("Ctrl-Enter", true),
            ("Alt-Enter", false),
            ("Ctrl-n", true),
            ("Ctrl-p", false),
        ] {
            assert_eq!(
                map.list_sequence_is_configured(
                    BindingScope::Global,
                    &crate::input::KeyStroke::parse(key).unwrap().into()
                ),
                configured,
                "{key}"
            );
        }
    }

    fn preset_map() -> std::sync::Arc<Keymap> {
        super::super::keymap_for(false)
    }

    #[test]
    fn preset_round_trip() {
        for fast in [false, true] {
            round_trip("{}", fast);
        }
    }
    #[test]
    fn implicit_preset_rows_are_an_explicit_inventory() {
        let map = super::super::default_keymap();
        let preset = super::super::configured::export_base(map);
        // Inventory identities are platform-neutral even though exports and
        // help deliberately display Super as Cmd on macOS. Exercise both
        // spellings on every host so Linux CI catches this fixture mismatch.
        for macos_spelling in [false, true] {
            let mut rows = map
                .bindings
                .iter()
                .filter_map(|binding| {
                    implicit_reason(binding, &preset, map).map(|reason| {
                        let displayed = binding.sequence.to_string();
                        let displayed = if macos_spelling {
                            displayed.replace("Super-", "Cmd-")
                        } else {
                            displayed
                        };
                        format!(
                            "{} | {} | {reason}",
                            binding.binding_mode.as_deref().unwrap(),
                            displayed.replace("Cmd-", "Super-")
                        )
                    })
                })
                .collect::<Vec<_>>();
            rows.sort();
            assert_eq!(
                rows,
                include_str!("../../tests/fixtures/keymap/export-implicit.txt")
                    .lines()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn long_generated_descriptions_are_canonical_and_bounded() {
        let argument = format!("\"{}\"", "a".repeat(1100));
        let config = serde_yaml::to_string(
            &serde_yaml::from_str::<Value>(&format!(
                "key-tables: {{text-normal: {{bind: {{F2: {{action: open, arg: '{argument}'}}}}}}}}"
            ))
            .unwrap(),
        )
        .unwrap();
        round_trip(&config, false);
    }

    #[test]
    fn oversized_fragment_is_refused_before_writing() {
        let preset = super::super::default_keymap();
        super::super::actions::with_max_bindings(1, || {
            assert!(
                yaml(preset)
                    .unwrap_err()
                    .contains("export limit is 1; no file written")
            );
        });
    }

    #[test]
    fn plugins_remain_external_and_can_be_registered_after_loading() {
        let preset = super::super::default_keymap();
        let plugin = || {
            Binding::implemented_in(
                super::super::MODAL,
                super::super::BindingScope::Plugin(7),
                super::super::KeySequence::parse("F12").unwrap(),
                BindingTarget::Plugin(1),
            )
        };
        let map = preset.with_plugin_bindings(vec![plugin()]).unwrap();
        let first = yaml(&map).unwrap();
        assert!(!first.contains("plugin-7"));
        let config = serde_yaml::from_str(&first).unwrap();
        let loaded = super::super::configured::compile_configuration(&config, preset);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let registered = loaded.keymap.with_plugin_bindings(vec![plugin()]).unwrap();
        assert_eq!(executable(&map), executable(&registered));
        assert_eq!(first, yaml(&registered).unwrap());
    }

    #[test]
    fn standalone_and_remapped_bindings_round_trip() {
        round_trip(
            r#"
keys:
  preset: null
key-tables:
  text-normal:
    bind:
      ':': open-command-palette
      F5: move-right
  text-select:
    bind:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
  text-insert:
    bind:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
  text-replace:
    bind:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
  terminal-typing:
    bind:
      'Ctrl-\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
"#,
            false,
        );
    }

    #[test]
    fn configured_programs_and_owner_overrides_round_trip() {
        round_trip(
            r#"
key-tables:
  text-normal:
    bind:
      F2: move-right
      F3:
        description: 'A supplied program'
        steps:
          - { action: mode-enter, arg: select, temporary: true }
          - { action: move-right, count: 3, extend: true }
          - { action: yank, register: a }
      F4:
        - if: recording-macro
          then: [{action: move-right, count: inherit}]
          else: [{action: move-left, count: none, extend: false}]
      F5: { action: find-next-char, arg: x }
      F6: { action: open, arg: 'some file.txt' }
      F7: { action: help, arg: key-actions }
      Alt-F7: help
      F8: { action: mode-enter, arg: review, temporary: true }
      Alt-F9: { action: session-rename, arg: '"old session" new name'  }
      Alt-F10: { action: grammar, arg: runyte }
      Alt-F11: { action: write-config }
      Ctrl-Super-F12: move-left
      x: null
      Leader f: null
      F9: open-file-picker
      Tools z: select-all
  review:
    inherits: text-normal
    bind:
      F2: move-left
      F3: null
  text-insert:
    bind:
      F2: { action: insert-text, arg: "hello\nworld" }
  list:
    bind:
      F2: list-next
      Down: list-previous
      Up: null
  context-launcher:
    bind:
      Tab: null
  command-prompt:
    bind:
      F12: cancel
      Any-F11: [first, next]
  list-actions:
    bind:
      Ctrl-F2: { menu: Moves }
      Ctrl-F2 F3: [next, next]
  picker:
    bind:
      x: { steps: [cancel], when: input-empty }
  confirmation:
    bind:
      Leader: null
keys:
  variables: { Leader: Ctrl-x, Window: Ctrl-z, Tools: Leader t }
pointer:
  pane: { Alt-LeftDrag: null, Alt-RightDrag: pane-move }
  media: { Ctrl-LeftDrag: ignore }
"#,
            false,
        );
    }
}
