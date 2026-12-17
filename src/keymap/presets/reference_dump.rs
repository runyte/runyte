// SPDX-License-Identifier: MPL-2.0
//! Reference dumps of the effective embedded keymaps.
//!
//! The key tables plan (#329) rewrites both embedded presets several times:
//! a new section syntax, new table names, key variables, menu entries. Each
//! rewrite must leave every key doing what it did. These tests record what
//! the keys do, as sorted text, and compare the live keymap against that
//! record:
//!
//! - `runyte.txt`, `runyte-fast.txt`, `vim.txt` and `vim-fast.txt` hold the
//!   Runyte and Vim presets with `editor.fast_pane_keys` off and on. Each
//!   has the buffer-type contexts and the mode each resolves to, the resolved
//!   properties of every mode the editor can be in, the effective bindings of
//!   those modes (the key sequence and the program, macro, description and
//!   availability it runs), the titled prefixes each context shows with the
//!   capability their menu needs, and the context actions.
//! - `ui-pointer.txt` holds the built-in control tables as they are written
//!   (`[control-tables]`), what each control's keys do (`[ui]`), and the
//!   pointer gestures (`pointer`). They do not depend on the preset;
//!   the test checks that the Vim preset leaves them as the Runyte preset
//!   has them. `ui-leader-f12.txt` holds what each control's keys do with
//!   the leader on `F12`, where the leader's entries apply.
//!
//! Only modes the editor can be in are recorded: the mode of a context, and
//! every mode a `mode-enter` step or an `after-each` program of such a mode
//! enters, temporary and one-command modes included. A shared table that is
//! never a current mode, such as `common`, is not recorded, so adding,
//! splitting or rearranging shared tables changes nothing here as long as
//! the modes the editor is in keep their keys.
//!
//! What is left out on purpose: binding roles, advertised aliases, the
//! preset's own spellings, provenance and the UI owners' help labels. Later
//! stages are expected to change those without changing what a key does.
//!
//! Platforms: the presets compile for macOS, Windows, Linux and other
//! targets on every host, so each preset dump covers all four. A row that
//! not every platform has ends in the list of platforms that have it, such as
//! `[macos]`. Key spellings name the command modifier `Super` on every host.
//! The UI and pointer defaults are chosen with `cfg!` and cannot be computed
//! for another platform, so `ui-pointer.txt` records them for every platform
//! but macOS, and is neither compared nor written on macOS. There they differ
//! in two places: `Super-v` also pastes in the native window, and `open-link`
//! takes `Super-LeftClick` instead of `Ctrl-LeftClick`.
//!
//! Grouping: each binding row is written once, in a section whose header
//! names every mode that has it, and each prefix row likewise names its
//! contexts. A mode's table is the union of the sections that name it. In an
//! overlay list, a key that does the same with several modifier combinations
//! is one row naming them, as in `ui-pointer.txt`.
//!
//! Renaming modes: fill [`MODE_RENAMES`] with each old name and its new one,
//! in the commit that renames, and leave the fixtures as they are. The test
//! then applies the renames to the recorded dumps, by whole name, re-sorts
//! them and compares: passing proves that only names changed. Then
//! regenerate the dumps, empty the map again, and commit both. A rename
//! applies to mode names in headers, property rows, the right side of a
//! context and, in the programs of bindings, to `mode-enter` arguments and
//! mode conditions. It never applies to contexts, which name roles and buffer
//! types, to descriptions, to other names in programs, which may be actions
//! named like a mode, or to the role names `normal`, `select`, `insert` and
//! `replace`, since a program that writes one of them enters the role. A new mode that only duplicates an
//! existing one adds its name to the headers that name the original.
//!
//! Regenerate every dump by running these tests with
//! `RUNYTE_WRITE_REFERENCE_DUMPS` set to the directory to write them to:
//!
//! ```sh
//! RUNYTE_WRITE_REFERENCE_DUMPS=tests/fixtures/keymap/reference \
//!     cargo test --lib reference_dump
//! ```
//!
//! The path is relative to the package root, where `cargo test` runs the
//! test. While the variable is set, each test writes its dump and then fails,
//! so that a run with it set never passes as a comparison; unset it and run
//! again.
use super::super::{
    Binding, BindingAvailability, BindingScope, KeySequence, Keymap, actions, mode_graph::ModeId,
    named, pointer_actions, ui,
};
use super::{DOCUMENT, Platform, compile_for_platform};
// The editing modes are imported by name: the editing-role inventory test
// counts qualified uses in production code, and this file is test code.
use crate::command::Mode::{self, Insert, List, Normal, Replace, Select};
use crate::input::{KeyCode, KeyStroke, Modifiers};
use serde_yaml::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// Old mode names and their new ones, applied to the recorded dumps before
/// they are compared. Empty except in a commit that renames modes.
const MODE_RENAMES: &[(&str, &str)] = &[];
const DIRECTORY: &str = "tests/fixtures/keymap/reference";
const VARIABLE: &str = "RUNYTE_WRITE_REFERENCE_DUMPS";
const PLATFORMS: [(Platform, &str); 4] = [
    (Platform::Macos, "macos"),
    (Platform::Windows, "windows"),
    (Platform::Linux, "linux"),
    (Platform::Other, "other"),
];
const EDITING: [Mode; 5] = [Normal, Select, Insert, Replace, List];
/// Names a program reads as roles, which keep their names.
const ROLES: [&str; 4] = ["normal", "select", "insert", "replace"];

/// The sections without owners, in the order they are written.
const PLAIN: [&str; 3] = ["contexts", "modes", "context-actions"];
/// The sections whose rows name their owners, with what an owner is.
const OWNED: [(&str, &str); 2] = [("bindings", "mode"), ("prefixes", "context")];

/// What one dump records, independent of its layout.
#[derive(Debug, Default, PartialEq)]
struct Dump {
    /// The first line, which names the preset and the fast-pane setting.
    title: String,
    /// Rows of the sections without owners.
    plain: BTreeMap<String, BTreeSet<String>>,
    /// For each section with owners: every owner there is, and each row with
    /// the owners that have it.
    owned: BTreeMap<String, Owned>,
}

/// Every owner a section has, and each of its rows with the owners that
/// have it.
type Owned = (BTreeSet<String>, BTreeMap<String, BTreeSet<String>>);

/// A modifier set, spelled the same on every host.
fn modifiers(modifiers: Modifiers) -> String {
    [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, "Alt"),
        (Modifiers::SUPER, "Super"),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::HYPER, "Hyper"),
        (Modifiers::META, "Meta"),
    ]
    .into_iter()
    .filter(|(flag, _)| modifiers.contains(*flag))
    .map(|(_, name)| name)
    .collect::<Vec<_>>()
    .join("-")
}

fn stroke(key: KeyStroke) -> String {
    let code = key.code.label();
    match modifiers(key.modifiers) {
        prefix if prefix.is_empty() => code,
        prefix => format!("{prefix}-{code}"),
    }
}

fn sequence(sequence: &KeySequence) -> String {
    sequence
        .as_slice()
        .iter()
        .map(|key| stroke(*key))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One line of YAML flow syntax, keeping the mapping order the value has.
fn flow(value: &Value) -> String {
    let text = match value {
        Value::Sequence(items) => format!(
            "[{}]",
            items.iter().map(flow).collect::<Vec<_>>().join(", ")
        ),
        Value::Mapping(entries) => format!(
            "{{{}}}",
            entries
                .iter()
                .map(|(key, value)| format!("{}: {}", flow(key), flow(value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Tagged(tagged) => format!("{} {}", tagged.tag, flow(&tagged.value)),
        scalar => serde_yaml::to_string(scalar)
            .expect("a scalar serializes")
            .trim_end()
            .to_owned(),
    };
    // Spellings inside programs, such as macro keys, use the host's name for
    // the command modifier.
    if cfg!(target_os = "macos") {
        text.replace("Cmd-", "Super-")
    } else {
        text
    }
}

/// What a binding runs, in the canonical program syntax.
fn runs(binding: &Binding) -> String {
    let mut text = match &binding.macro_binding {
        Some(mac) => flow(&mac.yaml()),
        None => flow(&super::super::program_yaml(&binding.program).expect("program renders")),
    };
    text.push_str(&format!(" # {}", binding.description));
    if let Some(when) = binding.when {
        text.push_str(&format!(" (when {})", when.name()));
    }
    match &binding.availability {
        BindingAvailability::Implemented => {}
        other => text.push_str(&format!(" ({other:?})")),
    }
    text
}

fn context(scope: BindingScope, mode: Mode) -> String {
    format!("{} {}", scope.name(), actions::mode_name(mode))
}

fn properties(map: &Keymap, id: ModeId) -> String {
    let graph = map.mode_graph().expect("named graph");
    let mode = graph.get(id).expect("same graph");
    let after_each = graph
        .after_each(id)
        .map(|program| flow(&super::super::program_yaml(program).expect("program renders")))
        .unwrap_or_else(|| "none".into());
    format!(
        "{} | display-name {} | unbound-keys {:?} | motions {:?} | selection-extent {:?} \
         | include-empty-row-break {} | stop-at-final-line-break {} | leave-on-failure {} \
         | insert-exit-previous {} | collapse-on-prompt-cancel {} \
         | escape-runs-after-count {} | after-each {after_each}",
        mode.name(),
        mode.display_name(),
        mode.unbound_keys(),
        graph.motions(id),
        graph.selection_extent(id),
        graph.include_empty_row_break(id),
        graph.stop_at_final_line_break(id),
        graph.leave_on_failure(id),
        graph.insert_exit_previous(id),
        graph.collapse_on_prompt_cancel(id),
        graph.escape_runs_after_count(id),
    )
}

/// The modes the editor can be in: the mode of every context, and what their
/// keys and `after-each` programs enter, followed transitively.
fn reachable(map: &Keymap) -> BTreeSet<ModeId> {
    let tables = map.overrides.1.as_ref().expect("named graph");
    let graph = &tables.graph;
    let mut pending = BindingScope::ALL
        .iter()
        .flat_map(|&scope| EDITING.map(|mode| tables.mode_for(mode, scope)))
        .flatten()
        .collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let mut targets = tables
            .indices(&map.bindings, id)
            .into_iter()
            .flat_map(|index| named::mode_entry_targets(&map.bindings[index]))
            .collect::<Vec<_>>();
        if let Some(program) = graph.after_each(id) {
            targets.extend(named::program_entry_targets(program));
        }
        // A role name enters the role's mode in the buffer type, the mode of
        // a context, which is already here, even where a mode has that name.
        pending.extend(
            targets
                .into_iter()
                .filter(|target| !ROLES.contains(target))
                .filter_map(|target| graph.id(target)),
        );
    }
    seen
}

/// The rows of one mode's bindings. An overlay list reads keys without a
/// grammar, so a key that does the same under several modifier combinations
/// is one row naming them.
fn binding_rows(map: &Keymap, id: ModeId, list: bool) -> BTreeSet<String> {
    let tables = map.overrides.1.as_ref().expect("named graph");
    let mut rows = BTreeSet::new();
    let mut grouped = BTreeMap::<(String, String), (KeyCode, BTreeSet<u8>)>::new();
    for binding in tables
        .indices(&map.bindings, id)
        .into_iter()
        .map(|index| &map.bindings[index])
    {
        match binding.sequence.as_slice() {
            [key] if list => {
                grouped
                    .entry((
                        KeyStroke::new(key.code, Modifiers::NONE).label(),
                        runs(binding),
                    ))
                    .or_insert_with(|| (key.code, BTreeSet::new()))
                    .1
                    .insert(key.modifiers.bits());
            }
            _ => {
                rows.insert(format!(
                    "{} => {}",
                    sequence(&binding.sequence),
                    runs(binding)
                ));
            }
        }
    }
    for ((label, runs), (code, bits)) in grouped {
        let key = match bits.iter().copied().collect::<Vec<_>>()[..] {
            [bits] => stroke(KeyStroke::new(
                code,
                Modifiers::from_bits(bits).expect("six-bit modifiers"),
            )),
            _ => format!("{label} ({})", combinations(&bits, modifiers)),
        };
        rows.insert(format!("{key} => {runs}"));
    }
    rows
}

/// The sections of one compiled preset on one platform, each a set of rows.
pub(in crate::keymap) fn sections(map: &Keymap) -> BTreeMap<String, BTreeSet<String>> {
    let tables = map.overrides.1.as_ref().expect("named graph");
    let graph = &tables.graph;
    let mut result = BTreeMap::<String, BTreeSet<String>>::new();
    let mut lists = BTreeSet::new();
    for &scope in BindingScope::ALL {
        for mode in EDITING {
            let Some(id) = tables.mode_for(mode, scope) else {
                continue;
            };
            if mode == List {
                lists.insert(id);
            }
            let name = graph.get(id).expect("same graph").name();
            result
                .entry("contexts".into())
                .or_default()
                .insert(format!("{} -> {name}", context(scope, mode)));
            let prefixes = map
                .namespaces_for_scope(mode, scope)
                .map(|namespace| {
                    format!(
                        "{} | {} | {}",
                        sequence(&namespace.sequence),
                        namespace.description,
                        namespace
                            .capability
                            .map_or_else(|| "no capability".to_owned(), |c| format!("{c:?}"))
                    )
                })
                .collect::<BTreeSet<_>>();
            result.insert(format!("prefixes {}", context(scope, mode)), prefixes);
        }
    }
    for id in reachable(map) {
        let mode = graph.get(id).expect("same graph");
        if tables.plugin_modes.contains(mode.name()) {
            continue;
        }
        result
            .entry("modes".into())
            .or_default()
            .insert(properties(map, id));
        result.insert(
            format!("bindings {}", mode.name()),
            binding_rows(map, id, lists.contains(&id)),
        );
    }
    result.insert(
        "context-actions".into(),
        map.all_context_actions()
            .iter()
            .map(|action| {
                format!(
                    "{} | {} | {} | {:?}",
                    action.scope.name(),
                    stroke(action.mnemonic),
                    action.target.name(),
                    action.context
                )
            })
            .collect(),
    );
    result
}

/// A set of modifier combinations out of the 64 there are.
fn combinations(all: &BTreeSet<u8>, spell: impl Fn(Modifiers) -> String) -> String {
    let spelled = |bits: &BTreeSet<u8>| {
        bits.iter()
            .map(|&bits| match bits {
                0 => "none".to_owned(),
                bits => spell(Modifiers::from_bits(bits).expect("six-bit modifiers")),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    match all.len() {
        64 => "any modifiers".into(),
        count if count > 32 => {
            let missing = (0..64).filter(|bits| !all.contains(bits)).collect();
            format!("any modifiers except {}", spelled(&missing))
        }
        _ => spelled(all),
    }
}

/// The UI owners' keys and the pointer gestures, which do not depend on the
/// preset.
fn ui_and_pointer(map: &Keymap) -> String {
    let mut lines = Vec::new();
    lines.push("[control-tables]".to_owned());
    lines.extend(ui::table_rows());
    lines.extend(ui_rows(map));
    lines.push("[pointer]".to_owned());
    lines.extend(pointer_rows(map));
    lines.join("\n") + "\n"
}

/// What each control's keys do, `[ui]` and one row per owner, action and
/// key code.
fn ui_rows(map: &Keymap) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push("[ui]".to_owned());
    for owner in ui::Owner::ALL {
        // One row per owner, action and key code, with the modifier
        // combinations that reach the action.
        let mut keys = BTreeMap::<(String, String, bool), BTreeSet<u8>>::new();
        for (key, action) in map.ui().keys(owner) {
            let without = map.ui().lookup_without_variables(owner, key) == Some(action);
            keys.entry((
                action.name().to_owned(),
                KeyStroke::new(key.code, Modifiers::NONE).label(),
                without,
            ))
            .or_default()
            .insert(key.modifiers.bits());
        }
        let mut rows = keys
            .into_iter()
            .map(|((action, code, without), bits)| {
                format!(
                    "{} | {code} | {} | {action}{}",
                    owner.name(),
                    combinations(&bits, modifiers),
                    if without { "" } else { " (leader active only)" }
                )
            })
            .collect::<Vec<_>>();
        // A binding of several keys or steps is one row with its keys as
        // written and its steps in order.
        rows.extend(
            map.ui()
                .compound_bindings(owner)
                .into_iter()
                .map(|(keys, steps)| {
                    format!(
                        "{} | {keys} | sequence | {}",
                        owner.name(),
                        steps
                            .iter()
                            .map(|step| step.name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }),
        );
        rows.sort();
        lines.extend(rows);
    }
    lines
}

/// The pointer rows of [`ui_and_pointer`].
fn pointer_rows(map: &Keymap) -> Vec<String> {
    let mut lines = Vec::new();
    for action in pointer_actions::Action::ALL {
        for trigger in pointer_actions::Trigger::ALL {
            let bits = (0..64u8)
                .filter(|&bits| {
                    map.pointer().matches(
                        action,
                        trigger,
                        Modifiers::from_bits(bits).expect("six-bit modifiers"),
                    )
                })
                .collect::<BTreeSet<_>>();
            if !bits.is_empty() {
                lines.push(format!(
                    "{} | {} | {}",
                    action.name(),
                    trigger.name(),
                    combinations(&bits, modifiers)
                ));
            }
        }
    }
    lines
}

type Compiled = Vec<(&'static str, Arc<Keymap>)>;

/// The Runyte preset as it compiles for `platform`, compiled once for every
/// dump that goes over it.
fn platform_preset(fast: bool, platform: Platform) -> &'static Keymap {
    static CACHE: [OnceLock<Keymap>; 2 * PLATFORMS.len()] =
        [const { OnceLock::new() }; 2 * PLATFORMS.len()];
    let slot = PLATFORMS
        .iter()
        .position(|&(each, _)| each == platform)
        .expect("a platform of the dumps");
    CACHE[2 * slot + usize::from(fast)]
        .get_or_init(|| compile_for_platform(&DOCUMENT, fast, platform).expect("Runyte preset"))
}

/// The keymaps of one preset and fast-pane setting, one per platform,
/// compiled once for every test that reads them.
fn compile(preset: &str, fast: bool) -> &'static Compiled {
    static CACHE: [OnceLock<Compiled>; 4] = [const { OnceLock::new() }; 4];
    let slot = match preset {
        "runyte" => 0,
        "vim" => 2,
        _ => unreachable!("an embedded preset"),
    } + usize::from(fast);
    CACHE[slot].get_or_init(|| {
        PLATFORMS
            .iter()
            .map(|&(platform, name)| {
                let runyte = platform_preset(fast, platform);
                let map = if preset == "vim" {
                    let config: crate::config::Config =
                        serde_yaml::from_str("keys: {preset: vim}").expect("configuration");
                    let compiled = super::super::configured::compile_configuration(&config, runyte);
                    assert!(compiled.errors.is_empty(), "{name}: {:?}", compiled.errors);
                    compiled.keymap
                } else {
                    Arc::new(runyte.clone())
                };
                (name, map)
            })
            .collect()
    })
}

fn title(preset: &str, fast: bool) -> String {
    format!(
        "# Effective {preset} preset, editor.fast_pane_keys {}.",
        if fast { "on" } else { "off" }
    )
}

/// The dump of one preset and fast-pane setting, merged over the platforms.
fn dump(preset: &str, fast: bool) -> Dump {
    dump_of(preset, fast, compile(preset, fast))
}

/// [`dump`] of the keymaps `compiled`, one per platform.
fn dump_of(preset: &str, fast: bool, compiled: &Compiled) -> Dump {
    let mut merged = BTreeMap::<String, BTreeMap<String, Vec<&str>>>::new();
    for (platform, map) in compiled {
        for (section, rows) in sections(map) {
            let section = merged.entry(section).or_default();
            for row in rows {
                section.entry(row).or_default().push(platform);
            }
        }
    }
    let mut result = Dump {
        title: title(preset, fast),
        ..Dump::default()
    };
    for (section, rows) in merged {
        let rows = rows.into_iter().map(|(row, platforms)| {
            if platforms.len() == PLATFORMS.len() {
                row
            } else {
                format!("{row} [{}]", platforms.join(", "))
            }
        });
        match section.split_once(' ') {
            Some((kind, owner)) => {
                let (all, owned) = result.owned.entry(kind.into()).or_default();
                all.insert(owner.into());
                for row in rows {
                    owned.entry(row).or_default().insert(owner.into());
                }
            }
            None => {
                result.plain.insert(section, rows.collect());
            }
        }
    }
    result
}

/// The text of a dump. Within a section with owners, sections that name
/// more owners come first.
fn render(dump: &Dump) -> String {
    let mut text = format!(
        "{}\n# Generated by src/keymap/presets/reference_dump.rs; see there to regenerate.\n",
        dump.title
    );
    for kind in PLAIN {
        text.push_str(&format!("[{kind}]\n"));
        for row in dump.plain.get(kind).into_iter().flatten() {
            text.push_str(&format!("{row}\n"));
        }
    }
    for (kind, owners) in OWNED {
        let Some((all, rows)) = dump.owned.get(kind) else {
            continue;
        };
        let mut groups = BTreeMap::<&BTreeSet<String>, Vec<&str>>::new();
        for (row, names) in rows {
            groups.entry(names).or_default().push(row);
        }
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by(|(left, _), (right, _)| {
            right.len().cmp(&left.len()).then_with(|| left.cmp(right))
        });
        let list = |names: Vec<&String>| {
            names
                .into_iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        };
        for (names, rows) in groups {
            if names.len() == all.len() {
                text.push_str(&format!("[{kind} in every {owners}]\n"));
            } else if names.len() * 2 > all.len() {
                let missing = all.difference(names).collect();
                text.push_str(&format!(
                    "[{kind} in every {owners} but: {}]\n",
                    list(missing)
                ));
            } else {
                text.push_str(&format!("[{kind} in: {}]\n", list(names.iter().collect())));
            }
            for row in rows {
                text.push_str(&format!("{row}\n"));
            }
        }
    }
    text
}

/// Reads back what [`render`] wrote. Every mode has a property row and every
/// context a row of its own, which give the owners a header can leave out.
fn parse(text: &str) -> Dump {
    let mut dump = Dump::default();
    let mut owned = Vec::<(String, String, Vec<String>)>::new();
    let mut plain: Option<String> = None;
    for line in text.lines() {
        if line.starts_with("# Effective ") {
            dump.title = line.into();
            continue;
        }
        // Comments come before the first section; a row can be the `#` key.
        if line.starts_with("# Generated by ") {
            continue;
        }
        if let Some(inner) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let (kind, rest) = inner.split_once(' ').unwrap_or((inner, ""));
            if PLAIN.contains(&kind) {
                dump.plain.entry(kind.into()).or_default();
                plain = Some(kind.into());
            } else {
                plain = None;
                owned.push((kind.into(), rest.into(), Vec::new()));
            }
            continue;
        }
        match (&plain, owned.last_mut()) {
            (Some(kind), _) => {
                dump.plain
                    .entry(kind.clone())
                    .or_default()
                    .insert(line.into());
            }
            (None, Some((_, _, rows))) => rows.push(line.into()),
            (None, None) => {}
        }
    }
    let first = |kind: &str, separator: &str| -> BTreeSet<String> {
        dump.plain
            .get(kind)
            .into_iter()
            .flatten()
            .filter_map(|row| row.split_once(separator).map(|(name, _)| name.to_owned()))
            .collect()
    };
    let modes = first("modes", " | ");
    let contexts = first("contexts", " -> ");
    for (kind, owner) in OWNED {
        let all = if owner == "mode" {
            modes.clone()
        } else {
            contexts.clone()
        };
        dump.owned.insert(kind.into(), (all, BTreeMap::new()));
    }
    for (kind, rest, rows) in owned {
        let (all, owned) = dump.owned.entry(kind).or_default();
        let names = if let Some(names) = rest.strip_prefix("in: ") {
            names.split(", ").map(str::to_owned).collect()
        } else {
            let missing = rest
                .split_once(" but: ")
                .map(|(_, missing)| missing.split(", ").collect::<BTreeSet<_>>())
                .unwrap_or_default();
            all.iter()
                .filter(|name| !missing.contains(name.as_str()))
                .cloned()
                .collect::<BTreeSet<_>>()
        };
        for row in rows {
            owned.entry(row).or_default().extend(names.iter().cloned());
        }
    }
    dump
}

/// `text` with each whole name in `renames` replaced, except those `keep`
/// refuses. A name is a run of letters, digits, `-` and `_`.
fn rename_names(text: &str, renames: &[(&str, &str)], keep: impl Fn(&str) -> bool) -> String {
    let mut result = String::new();
    let mut name = String::new();
    let flush = |name: &mut String, result: &mut String| {
        let renamed = renames
            .iter()
            .find(|(old, _)| *old == name.as_str() && !keep(old))
            .map_or(name.as_str(), |(_, new)| new);
        result.push_str(renamed);
        name.clear();
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            name.push(c);
        } else {
            flush(&mut name, &mut result);
            result.push(c);
        }
    }
    flush(&mut name, &mut result);
    result
}

/// A program, renamed where it names a mode: the argument of `mode-enter`
/// and a mode condition. Elsewhere a mode's old name can be an action's, as
/// `git-branches` is. The role names enter roles and stay.
fn rename_program(text: &str, renames: &[(&str, &str)]) -> String {
    const PLACES: [&str; 2] = ["action: mode-enter, arg: ", "{mode: "];
    let mut result = String::new();
    let mut rest = text;
    while let Some((at, place)) = PLACES
        .iter()
        .filter_map(|place| Some((rest.find(place)?, place)))
        .min()
    {
        let (before, after) = rest.split_at(at + place.len());
        result.push_str(before);
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(after.len());
        result.push_str(&rename_names(&after[..end], renames, |name| {
            ROLES.contains(&name)
        }));
        rest = &after[end..];
    }
    result.push_str(rest);
    result
}

/// A binding row, renamed in its program and not in its description.
fn rename_binding(row: &str, renames: &[(&str, &str)]) -> String {
    match row.split_once(" # ") {
        Some((program, description)) => {
            format!("{} # {description}", rename_program(program, renames))
        }
        None => rename_program(row, renames),
    }
}

/// `dump` with its modes renamed as [`MODE_RENAMES`] describes.
fn rename(dump: Dump, renames: &[(&str, &str)]) -> Dump {
    let name = |name: &str| {
        renames
            .iter()
            .find(|(old, _)| *old == name)
            .map_or(name, |(_, new)| new)
            .to_owned()
    };
    let mut result = Dump {
        title: dump.title,
        ..Dump::default()
    };
    for (kind, rows) in dump.plain {
        let rows = rows
            .into_iter()
            .map(|row| match kind.as_str() {
                "contexts" => match row.split_once(" -> ") {
                    Some((context, mode)) => format!("{context} -> {}", name(mode)),
                    None => row,
                },
                "modes" => {
                    let (mode, rest) = row.split_once(" | ").unwrap_or((&row, ""));
                    let rest = match rest.split_once(" | ") {
                        Some((display, rest)) => {
                            let display = display
                                .strip_prefix("display-name ")
                                .map_or(display.to_owned(), |shown| {
                                    format!("display-name {}", name(shown))
                                });
                            format!("{display} | {}", rename_program(rest, renames))
                        }
                        None => rest.to_owned(),
                    };
                    format!("{} | {rest}", name(mode))
                }
                _ => row,
            })
            .collect();
        result.plain.insert(kind, rows);
    }
    for (kind, (all, rows)) in dump.owned {
        let modes = kind == "bindings";
        let owner = |owner: String| if modes { name(&owner) } else { owner };
        let mut renamed = BTreeMap::<String, BTreeSet<String>>::new();
        for (row, owners) in rows {
            let row = if modes {
                rename_binding(&row, renames)
            } else {
                row
            };
            renamed
                .entry(row)
                .or_default()
                .extend(owners.into_iter().map(owner));
        }
        result
            .owned
            .insert(kind, (all.into_iter().map(owner).collect(), renamed));
    }
    result
}

fn file_name(preset: &str, fast: bool) -> String {
    format!("{preset}{}.txt", if fast { "-fast" } else { "" })
}

/// Writes the dump when regeneration was asked for, and then fails.
fn write(name: &str, actual: &str) {
    let Some(directory) = std::env::var_os(VARIABLE) else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    std::fs::create_dir_all(&directory).expect("dump directory");
    std::fs::write(directory.join(name), actual).expect("dump written");
    panic!(
        "wrote {}; this run compared nothing. Unset {VARIABLE} and run the tests again.",
        directory.join(name).display()
    );
}

/// Fails, with how to regenerate, when `actual` is not what was recorded.
fn compare(name: &str, actual: &str, expected: &str) {
    if actual == expected {
        return;
    }
    let line = actual
        .lines()
        .zip(expected.lines())
        .position(|(actual, expected)| actual != expected)
        .unwrap_or_else(|| actual.lines().count().min(expected.lines().count()));
    panic!(
        "{DIRECTORY}/{name} differs from the effective keymap, first at line {}:\n\
         recorded: {:?}\nactual:   {:?}\n\
         If the change is intended, regenerate the dumps with\n  \
         {VARIABLE}={DIRECTORY} cargo test --lib reference_dump\n\
         and review the diff: every changed row is a key that does something else.",
        line + 1,
        expected.lines().nth(line).unwrap_or("<end of file>"),
        actual.lines().nth(line).unwrap_or("<end of file>"),
    );
}

/// The recorded text, with line endings as a Windows checkout may have them.
fn recorded(name: &str) -> String {
    match name {
        "runyte.txt" => include_str!("../../../tests/fixtures/keymap/reference/runyte.txt"),
        "runyte-fast.txt" => {
            include_str!("../../../tests/fixtures/keymap/reference/runyte-fast.txt")
        }
        "vim.txt" => include_str!("../../../tests/fixtures/keymap/reference/vim.txt"),
        "vim-fast.txt" => include_str!("../../../tests/fixtures/keymap/reference/vim-fast.txt"),
        "ui-pointer.txt" => {
            include_str!("../../../tests/fixtures/keymap/reference/ui-pointer.txt")
        }
        "ui-leader-f12.txt" => {
            include_str!("../../../tests/fixtures/keymap/reference/ui-leader-f12.txt")
        }
        _ => panic!("no recorded dump {DIRECTORY}/{name}"),
    }
    .replace("\r\n", "\n")
}

/// Non-default key settings, each dumped for both presets and both fast-pane
/// settings: the name of its dumps and the `keys` members it writes. The
/// dumps were recorded with `keys.leader` and `keys.window`, before key
/// variables replaced them, and the variables leave them as they were.
const SETTINGS: [(&str, &str); 3] = [
    ("leader-ctrl-space", "variables: {Leader: Ctrl-Space}"),
    ("leader-f12", "variables: {Leader: F12}"),
    ("window-ctrl-q", "variables: {Window: Ctrl-q}"),
];

/// The dump of `preset` and `fast` under the setting `setting` of
/// [`SETTINGS`], merged over the platforms.
fn setting_dump(setting: &str, preset: &str, fast: bool) -> String {
    let members = SETTINGS
        .iter()
        .find(|(name, _)| *name == setting)
        .expect("a setting")
        .1;
    let source = format!("keys: {{preset: {preset}, {members}}}");
    let compiled = PLATFORMS
        .iter()
        .map(|&(platform, name)| {
            let runyte = platform_preset(fast, platform);
            let config: crate::config::Config =
                serde_yaml::from_str(&source).expect("configuration");
            let compiled = super::super::configured::compile_configuration(&config, runyte);
            assert!(compiled.errors.is_empty(), "{name}: {:?}", compiled.errors);
            (name, compiled.keymap)
        })
        .collect::<Compiled>();
    let mut dump = dump_of(preset, fast, &compiled);
    dump.title = format!("{} Setting {setting}.", title(preset, fast));
    render(&dump)
}

/// The recorded dump of a setting, with line endings as a Windows checkout
/// may have them.
fn recorded_setting(name: &str) -> String {
    macro_rules! settings {
        ($($file:literal),* $(,)?) => {
            match name {
                $($file => include_str!(concat!(
                    "../../../tests/fixtures/keymap/reference/settings/",
                    $file
                )),)*
                _ => panic!("no recorded dump {DIRECTORY}/settings/{name}"),
            }
        };
    }
    settings!(
        "runyte-leader-ctrl-space.txt",
        "runyte-fast-leader-ctrl-space.txt",
        "vim-leader-ctrl-space.txt",
        "vim-fast-leader-ctrl-space.txt",
        "runyte-leader-f12.txt",
        "runyte-fast-leader-f12.txt",
        "vim-leader-f12.txt",
        "vim-fast-leader-f12.txt",
        "runyte-window-ctrl-q.txt",
        "runyte-fast-window-ctrl-q.txt",
        "vim-window-ctrl-q.txt",
        "vim-fast-window-ctrl-q.txt",
    )
    .replace("\r\n", "\n")
}

fn check_setting(setting: &str) {
    for preset in ["runyte", "vim"] {
        for fast in [false, true] {
            let name = format!("{preset}{}-{setting}.txt", if fast { "-fast" } else { "" });
            let actual = setting_dump(setting, preset, fast);
            if let Some(directory) = std::env::var_os(VARIABLE) {
                let directory = std::path::PathBuf::from(directory).join("settings");
                std::fs::create_dir_all(&directory).expect("dump directory");
                std::fs::write(directory.join(&name), &actual).expect("dump written");
                continue;
            }
            compare(
                &format!("settings/{name}"),
                &actual,
                &recorded_setting(&name),
            );
        }
    }
    assert!(
        std::env::var_os(VARIABLE).is_none(),
        "wrote the dumps of {setting}; this run compared nothing. Unset {VARIABLE} and run the tests again."
    );
}

#[test]
fn a_leader_on_ctrl_space_matches_its_reference_dumps() {
    check_setting("leader-ctrl-space");
}

#[test]
fn a_leader_on_f12_matches_its_reference_dumps() {
    check_setting("leader-f12");
}

#[test]
fn a_window_key_on_ctrl_q_matches_its_reference_dumps() {
    check_setting("window-ctrl-q");
}

fn check_preset(preset: &str, fast: bool) {
    let name = file_name(preset, fast);
    let actual = render(&dump(preset, fast));
    write(&name, &actual);
    compare(&name, &actual, &expected(&name));
}

/// The recorded dump `name`, with the renames of this commit applied.
fn expected(name: &str) -> String {
    match MODE_RENAMES {
        [] => recorded(name),
        renames => render(&rename(parse(&recorded(name)), renames)),
    }
}

#[test]
fn the_runyte_preset_matches_its_reference_dump() {
    check_preset("runyte", false);
}

#[test]
fn the_runyte_preset_with_fast_pane_keys_matches_its_reference_dump() {
    check_preset("runyte", true);
}

#[test]
fn the_vim_preset_matches_its_reference_dump() {
    check_preset("vim", false);
}

#[test]
fn the_vim_preset_with_fast_pane_keys_matches_its_reference_dump() {
    check_preset("vim", true);
}

#[test]
fn the_ui_and_pointer_defaults_match_their_reference_dump() {
    let runyte = super::super::keymap_for(false);
    let text = ui_and_pointer(&runyte);
    for fast in [false, true] {
        for (platform, map) in compile("vim", fast) {
            assert_eq!(
                ui_and_pointer(map),
                text,
                "the Vim preset changes the UI or pointer defaults on {platform}, fast={fast}"
            );
        }
        assert_eq!(ui_and_pointer(&super::super::keymap_for(fast)), text);
    }
    // The recorded defaults are those of every platform but macOS.
    if cfg!(target_os = "macos") {
        return;
    }
    write("ui-pointer.txt", &text);
    compare("ui-pointer.txt", &text, &recorded("ui-pointer.txt"));
}

/// What the controls' keys do with the leader moved: the leader's entries
/// follow it, and nothing else changes.
#[test]
fn the_controls_with_a_moved_leader_match_their_reference_dump() {
    let config: crate::config::Config =
        serde_yaml::from_str("keys: {variables: {Leader: F12}}").expect("configuration");
    let compiled =
        super::super::configured::compile_configuration(&config, &super::super::keymap_for(false));
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let text = ui_rows(&compiled.keymap).join("\n") + "\n";
    if cfg!(target_os = "macos") {
        return;
    }
    write("ui-leader-f12.txt", &text);
    compare("ui-leader-f12.txt", &text, &recorded("ui-leader-f12.txt"));
}

#[test]
fn a_recorded_dump_reads_back_as_it_was_written() {
    for preset in ["runyte", "vim"] {
        for fast in [false, true] {
            let name = file_name(preset, fast);
            let text = recorded(&name);
            compare(&name, &render(&parse(&text)), &text);
        }
    }
}

#[test]
fn a_rename_changes_mode_names_and_nothing_else() {
    let text = "# Effective runyte preset, editor.fast_pane_keys off.\n\
                [contexts]\n\
                directory normal -> directory\n\
                global normal -> normal\n\
                [modes]\n\
                directory | display-name NOR | after-each none\n\
                modal | display-name modal | after-each [{action: mode-enter, arg: modal}]\n\
                normal | display-name NOR | after-each none\n\
                [context-actions]\n\
                directory | d | delete | Row\n\
                [bindings in: directory, normal]\n\
                v => {action: mode-enter, arg: select} # Enter select mode for a directory\n\
                [bindings in: modal]\n\
                F6 => {if: {mode: directory}, then: [undo]} # Undo in a directory listing\n\
                F7 => [directory, {action: mode-enter, arg: directory}] # An action named like a mode\n\
                [prefixes in every context]\n\
                g | Goto | no capability\n";
    let renames = [
        ("directory", "directory-normal"),
        ("modal", "shared"),
        ("select", "text-select"),
    ];
    let renamed = render(&rename(parse(text), &renames));
    for expected in [
        "directory normal -> directory-normal\n",
        "directory-normal | display-name NOR | after-each none\n",
        "shared | display-name shared | after-each [{action: mode-enter, arg: shared}]\n",
        "directory | d | delete | Row\n",
        "[bindings in every mode but: shared]\n",
        "v => {action: mode-enter, arg: select} # Enter select mode for a directory\n",
        "[bindings in: shared]\n",
        "F6 => {if: {mode: directory-normal}, then: [undo]} # Undo in a directory listing\n",
        "F7 => [directory, {action: mode-enter, arg: directory-normal}] # An action named like a mode\n",
    ] {
        assert!(renamed.contains(expected), "{expected:?} in\n{renamed}");
    }
    // A mode that only duplicates another adds its property row, and its
    // name to the headers that name the original.
    let duplicate = text
        .replace(
            "normal | display-name NOR | after-each none\n",
            "normal | display-name NOR | after-each none\ntext-normal | display-name NOR | after-each none\n",
        )
        .replace("[bindings in: directory, normal]", "[bindings in: directory, normal, text-normal]");
    let before = render(&parse(text));
    let after = render(&parse(&duplicate));
    let before = before.lines().collect::<BTreeSet<_>>();
    let added = after.lines().filter(|line| !before.contains(line)).count();
    assert_eq!(added, 1, "{after}");
}

#[test]
fn a_dump_spells_keys_the_same_on_every_host() {
    let key = KeyStroke::new(KeyCode::Char('c'), Modifiers::SUPER | Modifiers::SHIFT);
    assert_eq!(stroke(key), "Super-Shift-c");
    assert_eq!(
        sequence(&KeySequence(vec![KeyStroke::char(' '), key])),
        "Space Super-Shift-c"
    );
    let all = (0..64).collect::<BTreeSet<u8>>();
    assert_eq!(combinations(&all, modifiers), "any modifiers");
    let shifted = Modifiers::SHIFT.bits();
    let unshifted = (0..64).filter(|&bits| bits != shifted).collect();
    assert_eq!(
        combinations(&unshifted, modifiers),
        "any modifiers except Shift"
    );
    let plain = [0, Modifiers::CONTROL.bits()].into_iter().collect();
    assert_eq!(combinations(&plain, modifiers), "none, Ctrl");
}

/// The table every role of every buffer type resolves to, `-` where it has
/// none, for both presets and both fast-pane settings: what
/// `buffer-type-roles.txt` records. Platforms that agree share one block.
fn buffer_type_roles() -> String {
    use super::super::mode_graph::EditingRole;
    let kinds = super::super::named::required_buffer_types()
        .into_iter()
        .collect::<BTreeSet<_>>();
    let mut text = String::new();
    for preset in ["runyte", "vim"] {
        for fast in [false, true] {
            let mut blocks = BTreeMap::<String, Vec<&str>>::new();
            for (platform, map) in compile(preset, fast) {
                let graph = map.mode_graph().expect("named graph");
                let mut block = String::new();
                for kind in &kinds {
                    let roles = EditingRole::ALL
                        .into_iter()
                        .map(|role| {
                            let mode = graph
                                .role_mode(kind, role)
                                .map_or("-", |id| graph.get(id).expect("same graph").name());
                            format!("{}={mode}", role.name())
                        })
                        .collect::<Vec<_>>();
                    block.push_str(&format!("{kind}: {}\n", roles.join(" ")));
                }
                blocks.entry(block).or_default().push(platform);
            }
            for (block, platforms) in blocks {
                text.push_str(&format!(
                    "[{preset}, fast_pane_keys {fast}, {}]\n{block}",
                    platforms.join(" ")
                ));
            }
        }
    }
    text
}

/// What each buffer type's roles resolve to stays as recorded, whatever
/// form the presets write their buffer types in.
#[test]
fn the_buffer_type_roles_match_their_record() {
    let actual = buffer_type_roles();
    let expected = include_str!("../../../tests/fixtures/keymap/reference/buffer-type-roles.txt");
    assert!(
        actual == expected,
        "buffer-type-roles.txt differs; now:\n{actual}"
    );
}
