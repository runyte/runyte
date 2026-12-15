// SPDX-License-Identifier: MPL-2.0
//! Reference dumps of the effective embedded keymaps.
//!
//! The key tables plan (#329) rewrites both embedded presets several times:
//! a new section syntax, key variables, menu entries. Each rewrite must leave
//! every key doing what it did. These tests record what the keys do, as
//! sorted text, and compare the live keymap against that record:
//!
//! - `runyte.txt`, `runyte-fast.txt`, `vim.txt` and `vim-fast.txt` hold the
//!   Runyte and Vim presets with `editor.fast_pane_keys` off and on. Each
//!   has the buffer-type contexts and the mode each resolves to, the resolved
//!   properties of every mode, the effective bindings of every mode (the key
//!   sequence and the program, macro, description and availability it runs),
//!   and the titled prefixes each context shows.
//! - `ui-pointer.txt` holds the built-in UI owner keys (`keys.ui`) and the
//!   pointer gestures (`keys.pointer`). They do not depend on the preset;
//!   the test checks that the Vim preset leaves them as the Runyte preset
//!   has them.
//!
//! What is left out on purpose: binding roles, advertised aliases, the
//! preset's own spellings, provenance, the UI owners' help labels and the
//! capability of a menu. Later stages are expected to change those without
//! changing what a key does.
//!
//! Platforms: the presets compile for macOS, Windows, Linux and other
//! targets on every host, so each preset dump covers all four. A row that
//! not every platform has ends in the list of platforms that have it, such as
//! `[macos]`. Key spellings name the command modifier `Super` on every host.
//! The UI and pointer defaults are chosen with `cfg!` and cannot be computed
//! for another platform, so `ui-pointer.txt` records them for every platform
//! but macOS, and is not compared on macOS. There they differ in two places:
//! `Super-v` also pastes in the native window, and `open-link` takes
//! `Super-LeftClick` instead of `Ctrl-LeftClick`.
//!
//! Grouping: each binding row is written once, in a section whose header
//! names every mode that has it, and each prefix row likewise names its
//! contexts. A mode's table is the union of the sections that name it. The
//! record depends only on what each mode does, so it stays the same when
//! tables are merged, split or inherit differently without changing their
//! effect.
//!
//! Renames: a table that is renamed changes its name in the headers and the
//! property rows, and wherever a program names it. Regenerate the dumps in the
//! commit that renames, and check that the diff of the dumps is only the
//! names.
//!
//! Regenerate every dump by running this test with
//! `RUNYTE_WRITE_REFERENCE_DUMPS` set to the directory to write them to:
//!
//! ```sh
//! RUNYTE_WRITE_REFERENCE_DUMPS=tests/fixtures/keymap/reference \
//!     cargo test --lib reference_dump
//! ```
//!
//! The path is relative to the package root, where `cargo test` runs the
//! test. While the variable is set, the test writes and does not compare.
use super::super::{
    Binding, BindingAvailability, BindingScope, KeySequence, Keymap, actions, mode_graph::ModeId,
    pointer_actions, ui,
};
use super::{DOCUMENT, Platform, compile_for_platform};
// The editing modes are imported by name: the editing-role inventory test
// counts qualified uses in production code, and this file is test code.
use crate::command::Mode::{self, Insert, List, Normal, Replace, Select};
use crate::input::{KeyCode, KeyStroke, Modifiers};
use serde_yaml::Value;
use std::collections::{BTreeMap, BTreeSet};

const DIRECTORY: &str = "tests/fixtures/keymap/reference";
const VARIABLE: &str = "RUNYTE_WRITE_REFERENCE_DUMPS";
const PLATFORMS: [(Platform, &str); 4] = [
    (Platform::Macos, "macos"),
    (Platform::Windows, "windows"),
    (Platform::Linux, "linux"),
    (Platform::Other, "other"),
];
const EDITING: [Mode; 5] = [Normal, Select, Insert, Replace, List];

/// Section name to its rows, for one platform.
type Sections = BTreeMap<String, BTreeSet<String>>;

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

/// The sections of one compiled preset on one platform.
fn sections(map: &Keymap) -> Sections {
    let tables = map.overrides.1.as_ref().expect("named graph");
    let graph = &tables.graph;
    let mut result = Sections::new();
    for &scope in BindingScope::ALL {
        for mode in EDITING {
            let Some(id) = tables.mode_for(mode, scope) else {
                continue;
            };
            let name = graph.get(id).expect("same graph").name();
            result
                .entry("contexts".into())
                .or_default()
                .insert(format!("{} -> {name}", context(scope, mode)));
            let prefixes = map
                .namespaces_for_scope(mode, scope)
                .map(|namespace| {
                    format!(
                        "{} | {}",
                        sequence(&namespace.sequence),
                        namespace.description
                    )
                })
                .collect::<BTreeSet<_>>();
            if !prefixes.is_empty() {
                result.insert(format!("prefixes {}", context(scope, mode)), prefixes);
            }
        }
    }
    for (id, mode) in graph.modes() {
        if tables.plugin_modes.contains(mode.name()) {
            continue;
        }
        result
            .entry("modes".into())
            .or_default()
            .insert(properties(map, id));
        let rows = tables
            .indices(&map.bindings, id)
            .into_iter()
            .map(|index| &map.bindings[index])
            .map(|binding| format!("{} => {}", sequence(&binding.sequence), runs(binding)))
            .collect::<BTreeSet<_>>();
        result.insert(format!("bindings {}", mode.name()), rows);
    }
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
    lines.push("[ui]".to_owned());
    for owner in ui::Owner::ALL {
        // One row per owner, action and key code, with the modifier
        // combinations that reach the action.
        let mut keys = BTreeMap::<(String, String, bool), BTreeSet<u8>>::new();
        for (key, action) in map.ui().keys(owner) {
            let without = map.ui().lookup_with_leader(owner, key, false) == Some(action);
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
        rows.sort();
        lines.extend(rows);
    }
    lines.push("[pointer]".to_owned());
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
    lines.join("\n") + "\n"
}

/// The keymaps of one preset and fast-pane setting, one per platform.
fn compile(preset: &str, fast: bool) -> Vec<(&'static str, std::sync::Arc<Keymap>)> {
    PLATFORMS
        .iter()
        .map(|&(platform, name)| {
            let runyte = compile_for_platform(&DOCUMENT, fast, platform).expect("Runyte preset");
            let map = match preset {
                "runyte" => std::sync::Arc::new(runyte),
                "vim" => {
                    let config: crate::config::Config =
                        serde_yaml::from_str("keys: {preset: vim}").expect("configuration");
                    let compiled =
                        super::super::configured::compile_configuration(&config, &runyte);
                    assert!(compiled.errors.is_empty(), "{name}: {:?}", compiled.errors);
                    compiled.keymap
                }
                _ => unreachable!("an embedded preset"),
            };
            (name, map)
        })
        .collect()
}

/// The dump of one preset and fast-pane setting, merged over the platforms.
fn dump(preset: &str, fast: bool) -> String {
    let mut merged = BTreeMap::<String, BTreeMap<String, Vec<&str>>>::new();
    for (platform, map) in compile(preset, fast) {
        for (section, rows) in sections(&map) {
            let section = merged.entry(section).or_default();
            for row in rows {
                section.entry(row).or_default().push(platform);
            }
        }
    }
    let tagged = merged
        .into_iter()
        .map(|(section, rows)| {
            let rows = rows
                .into_iter()
                .map(|(row, platforms)| {
                    if platforms.len() == PLATFORMS.len() {
                        row
                    } else {
                        format!("{row} [{}]", platforms.join(", "))
                    }
                })
                .collect::<Vec<_>>();
            (section, rows)
        })
        .collect::<Vec<_>>();
    let mut text = format!(
        "# Effective {preset} preset, editor.fast_pane_keys {}.\n\
         # Generated by src/keymap/presets/reference_dump.rs; see there to regenerate.\n",
        if fast { "on" } else { "off" }
    );
    for kind in ["contexts", "modes"] {
        for (section, rows) in &tagged {
            if section == kind {
                text.push_str(&format!("[{kind}]\n"));
                for row in rows {
                    text.push_str(&format!("{row}\n"));
                }
            }
        }
    }
    // A row is written once, under the modes, or the contexts, that have it.
    for (kind, owners) in [("bindings", "mode"), ("prefixes", "context")] {
        let mut all = BTreeSet::new();
        let mut rows = BTreeMap::<&str, BTreeSet<&str>>::new();
        for (section, entries) in &tagged {
            if let Some(name) = section.strip_prefix(&format!("{kind} ")) {
                all.insert(name);
                for row in entries {
                    rows.entry(row).or_default().insert(name);
                }
            }
        }
        let mut groups = BTreeMap::<&BTreeSet<&str>, Vec<&str>>::new();
        for (row, names) in &rows {
            groups.entry(names).or_default().push(row);
        }
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups.sort_by(|(left, _), (right, _)| {
            right.len().cmp(&left.len()).then_with(|| left.cmp(right))
        });
        for (names, rows) in groups {
            let list = |names: Vec<&str>| names.join(", ");
            let header = if names.len() == all.len() {
                format!("[{kind} in every {owners}]")
            } else if names.len() * 2 > all.len() {
                let missing = all.difference(names).copied().collect();
                format!("[{kind} in every {owners} but: {}]", list(missing))
            } else {
                format!("[{kind} in: {}]", list(names.iter().copied().collect()))
            };
            text.push_str(&header);
            text.push('\n');
            for row in rows {
                text.push_str(row);
                text.push('\n');
            }
        }
    }
    text
}

fn file_name(preset: &str, fast: bool) -> String {
    format!("{preset}{}.txt", if fast { "-fast" } else { "" })
}

/// Writes the dump when regeneration was asked for, otherwise compares it.
fn check(name: &str, actual: &str, expected: Option<&str>) {
    if let Some(directory) = std::env::var_os(VARIABLE) {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).expect("dump directory");
        std::fs::write(directory.join(name), actual).expect("dump written");
        return;
    }
    let expected = expected.unwrap_or_else(|| panic!("no recorded dump {DIRECTORY}/{name}"));
    if actual != expected {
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
}

fn recorded(name: &str) -> Option<&'static str> {
    match name {
        "runyte.txt" => Some(include_str!(
            "../../../tests/fixtures/keymap/reference/runyte.txt"
        )),
        "runyte-fast.txt" => Some(include_str!(
            "../../../tests/fixtures/keymap/reference/runyte-fast.txt"
        )),
        "vim.txt" => Some(include_str!(
            "../../../tests/fixtures/keymap/reference/vim.txt"
        )),
        "vim-fast.txt" => Some(include_str!(
            "../../../tests/fixtures/keymap/reference/vim-fast.txt"
        )),
        "ui-pointer.txt" => Some(include_str!(
            "../../../tests/fixtures/keymap/reference/ui-pointer.txt"
        )),
        _ => None,
    }
}

fn check_preset(preset: &str, fast: bool) {
    let name = file_name(preset, fast);
    check(&name, &dump(preset, fast), recorded(&name));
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
                ui_and_pointer(&map),
                text,
                "the Vim preset changes the UI or pointer defaults on {platform}, fast={fast}"
            );
        }
        assert_eq!(ui_and_pointer(&super::super::keymap_for(fast)), text);
    }
    if cfg!(target_os = "macos") && std::env::var_os(VARIABLE).is_none() {
        return;
    }
    check("ui-pointer.txt", &text, recorded("ui-pointer.txt"));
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
