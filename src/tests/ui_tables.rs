// SPDX-License-Identifier: MPL-2.0
//! The control tables against the 0.5 defaults they replaced, and the model's
//! own rules.
use super::defaults::{Decl, TableId};
use super::legacy::{self, GRID};
use super::table::{Origin, Resolver, Table, Tables, control_key, fold_tab};
use super::*;
use Action::*;

fn key(spelling: &str) -> KeyStroke {
    KeyStroke::parse(spelling).unwrap()
}

fn grid() -> impl Iterator<Item = KeyStroke> {
    (0..64).flat_map(|bits| {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        GRID.into_iter()
            .map(move |code| KeyStroke::new(code, modifiers))
    })
}

/// Leaders compared key by key. A leader spelled `BackTab` or `Shift-Tab` is
/// left out here; `a_shift_tab_leader_is_one_key_too` covers it.
const LEADERS: [&str; 15] = [
    "Space",
    "j",
    "k",
    "r",
    "Enter",
    "Shift-Enter",
    "Esc",
    "Tab",
    "Down",
    "Ctrl-Down",
    "Ctrl-c",
    "Ctrl-n",
    "Alt-j",
    "F8",
    "Backspace",
];

const NAMED: [KeyCode; 12] = [
    KeyCode::Escape,
    KeyCode::Enter,
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::BackTab,
    KeyCode::Tab,
];

/// The approved normalisations of the 0.5 defaults: decision D5, rows 1 to 5
/// of section A of `inventory-0a1-control-defaults.md`. `None` means the
/// 0.5 default stands. `old` is the 0.5 default map without a leader.
///
/// Row 6 (`tree-delete` `y Y n N` exact) is not here: those option keys are
/// matched by the executor in `src/app/directory_tree.rs`, not by a table,
/// and become entries with the rest of the option keys.
fn approved(owner: Owner, key: KeyStroke, old: &legacy::Bindings) -> Option<Option<Action>> {
    let key = control_key(key);
    match owner {
        Owner::ContextActions | Owner::PathActions => match key.code {
            // D5, row 1: Down, Up and Enter become Any-.
            KeyCode::Down => Some(Some(Next)),
            KeyCode::Up => Some(Some(Previous)),
            KeyCode::Enter => Some(Some(Accept)),
            // D5, row 2: j and k become exact.
            KeyCode::Char('j') => Some(key.modifiers.is_empty().then_some(Next)),
            KeyCode::Char('k') => Some(key.modifiers.is_empty().then_some(Previous)),
            _ => None,
        },
        _ if owner.is_prompt() => {
            // D5, row 3: the named keys of the four prompts become Any-.
            if NAMED.contains(&key.code) {
                return Some(old.lookup_with_leader(
                    owner,
                    fold_tab(KeyStroke::plain(key.code)),
                    false,
                ));
            }
            // D5, row 4: Alt-b and Alt-f become exact; with Ctrl held the
            // Ctrl entries decide as before.
            let alt_only = key.modifiers.contains(Modifiers::ALT)
                && !key.modifiers.contains(Modifiers::CONTROL);
            match key.code {
                KeyCode::Char('b') if alt_only => {
                    Some((key.modifiers == Modifiers::ALT).then_some(WordLeft))
                }
                KeyCode::Char('f') if alt_only => {
                    Some((key.modifiers == Modifiers::ALT).then_some(WordRight))
                }
                _ => None,
            }
        }
        // D5, row 5: tree-delete's Enter and Esc (cancel) become Any-.
        Owner::TreeDelete => {
            matches!(key.code, KeyCode::Enter | KeyCode::Escape).then_some(Some(Cancel))
        }
        _ => None,
    }
}

/// What the tables must resolve: the 0.5 result, except for the approved
/// normalisations and for `Shift-Tab`, which is `BackTab` with Shift (plan
/// "Control tables": `Shift-Tab` and `BackTab` are one spelling). The leader
/// keeps its 0.5 precedence over both.
fn expected(
    owner: Owner,
    key: KeyStroke,
    old: &legacy::Bindings,
    defaults: &legacy::Bindings,
    leader_active: bool,
) -> Option<Action> {
    // Shift-Tab: a Tab with Shift and a BackTab are read as BackTab with
    // Shift.
    let key = fold_tab(key);
    let with = old.lookup_with_leader(owner, key, leader_active);
    if with != old.lookup_with_leader(owner, key, false) {
        return with;
    }
    if let Some(normalised) = approved(owner, key, defaults) {
        // A person's list replaces the approved default as it replaced the
        // 0.5 one, and a person's key is theirs.
        let person = with.is_some_and(|action| old.explicitly_configured(owner, action));
        let replaced = normalised.is_some_and(|action| old.explicitly_configured(owner, action));
        return if person {
            with
        } else if replaced {
            None
        } else {
            normalised
        };
    }
    with
}

#[test]
fn built_in_tables_parse_validate_and_cover_every_owner() {
    let tables = Tables::built_in().unwrap();
    assert_eq!(TableId::ALL.len(), defaults::TABLES.len());
    for owner in Owner::ALL {
        let chain = tables.chain(owner);
        assert_eq!(chain[0], defaults::table_of(owner), "{owner:?}");
        assert!(
            !chain.contains(&TableId::Navigation) || chain[0] != TableId::Navigation,
            "navigation is no control's own table"
        );
        assert_eq!(
            tables.leader(owner).is_some(),
            legacy::inherits_leader(owner),
            "{owner:?} takes the leader exactly as in 0.5"
        );
    }
    // Every table is some owner's table or a parent of one.
    for &id in TableId::ALL {
        assert!(
            Owner::ALL
                .into_iter()
                .any(|owner| tables.chain(owner).contains(&id)),
            "{} is unused",
            id.name()
        );
    }
}

#[test]
fn leader_entries_record_the_condition_their_callers_evaluate() {
    use super::table::LeaderCondition::*;
    let tables = Tables::built_in().unwrap();
    for owner in Owner::ALL {
        let expected = match owner {
            Owner::ContextActions
            | Owner::Path
            | Owner::PathActions
            | Owner::ProgramActions
            | Owner::BufferActions
            | Owner::TerminalActions
            | Owner::SessionActions
            | Owner::ListClose
            | Owner::ProviderReload
            | Owner::ProviderOverwrite => Some(Always),
            Owner::Confirmation
            | Owner::StashConfirmation
            | Owner::TextConfirmation
            | Owner::FilesystemConfirmation
            | Owner::TreeDestination
            | Owner::TreeDelete
            | Owner::PluginManagerActions => Some(InputOverlayDismissible),
            Owner::FilePicker | Owner::Finder => Some(QueryEmpty),
            _ => None,
        };
        let entry = tables.leader(owner);
        assert_eq!(entry.map(|entry| entry.condition), expected, "{owner:?}");
        assert!(entry.is_none_or(|entry| entry.action == Cancel));
        assert_eq!(
            entry.and_then(|entry| entry.yields_to),
            (owner == Owner::ProviderOverwrite).then_some(Accept)
        );
    }
}

#[test]
fn built_in_tables_have_no_tie_on_any_key() {
    let tables = Tables::built_in().unwrap();
    for &id in TableId::ALL {
        let table = tables.table(id);
        for key in grid().map(control_key) {
            let mut matching = table
                .entries
                .iter()
                .filter(|entry| entry.matches(key))
                .collect::<Vec<_>>();
            let Some(best) = matching.iter().map(|entry| entry.rank()).min() else {
                continue;
            };
            matching.retain(|entry| entry.rank() == best);
            assert!(
                matching
                    .windows(2)
                    .all(|pair| pair[0].action == pair[1].action),
                "{}: {key:?} ties between {:?}",
                id.name(),
                matching
                    .iter()
                    .map(|entry| entry.spelling)
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn a_tie_between_different_actions_is_refused() {
    let decl = |spelling, action| Decl {
        spelling,
        action,
        advertised: true,
    };
    for entries in [
        vec![
            decl("Any-Ctrl-b", Some(MoveLeft)),
            decl("Any-Alt-b", Some(WordLeft)),
        ],
        vec![decl("Enter", Some(Accept)), decl("Enter", Some(Cancel))],
        vec![decl("Any-Esc", Some(Cancel)), decl("Any-Esc", None)],
    ] {
        let table = Table::declared("tie", &[], &entries).unwrap();
        assert!(table.validate().is_err(), "{entries:?}");
    }
    for entries in [
        vec![
            decl("Any-Ctrl-c", Some(Copy)),
            decl("Any-Super-c", Some(Copy)),
        ],
        vec![decl("Enter", Some(Accept)), decl("Any-Enter", None)],
        vec![
            decl("Any-Ctrl-b", Some(MoveLeft)),
            decl("Alt-b", Some(WordLeft)),
        ],
    ] {
        let table = Table::declared("no tie", &[], &entries).unwrap();
        assert!(table.validate().is_ok(), "{entries:?}");
    }
}

impl std::fmt::Debug for Decl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {:?}", self.spelling, self.action)
    }
}

#[test]
fn resolution_orders_exact_specific_own_and_skips_or_stops() {
    let decl = |spelling, action| Decl {
        spelling,
        action,
        advertised: true,
    };
    let child = Table::declared(
        "child",
        &[],
        &[
            decl("Any-Ctrl-Down", Some(PageDown)),
            decl("Any-Down", Some(Next)),
            decl("Ctrl-Alt-Down", Some(Last)),
            decl("Any-Ctrl-n", None),
            decl("Any-Home", Some(SplitVertical)),
        ],
    )
    .unwrap();
    let parent = Table::declared(
        "parent",
        &[],
        &[
            decl("Up", Some(Previous)),
            decl("Any-Ctrl-n", Some(Next)),
            decl("Any-Home", Some(First)),
            decl("Any-Shift-Down", Some(Accept)),
        ],
    )
    .unwrap();
    // The session inventory has every action used here except
    // split-vertical.
    let resolver = Resolver::over(Owner::SessionInventory, vec![&child, &parent]);
    let resolve = |spelling| {
        resolver
            .resolve(control_key(key(spelling)))
            .and_then(|e| e.action)
    };
    // Exact before Any-.
    assert_eq!(resolve("Ctrl-Alt-Down"), Some(Last));
    // More required modifiers first.
    assert_eq!(resolve("Ctrl-Shift-Down"), Some(PageDown));
    assert_eq!(resolve("Alt-Down"), Some(Next));
    // Own before inherited, even an inherited entry with more modifiers.
    assert_eq!(resolve("Shift-Down"), Some(Next));
    // Inherited when the child has nothing.
    assert_eq!(resolve("Up"), Some(Previous));
    assert_eq!(resolve("Shift-Up"), None);
    // null stops the search.
    assert_eq!(resolve("Ctrl-n"), None);
    // An action the owner lacks is skipped and the search continues.
    assert_eq!(resolve("Home"), Some(First));
}

#[test]
fn built_in_rules_appear_where_the_proposal_needs_them() {
    let map = Bindings::default();
    // Exact over Any-: the finder's plain Tab toggles, a modified Tab is null.
    assert_eq!(map.lookup(Owner::Finder, key("Tab")), Some(ToggleMode));
    assert_eq!(map.lookup(Owner::Finder, key("Ctrl-Tab")), None);
    // Skipping: the file picker has no toggle-mode, so Tab reaches Any-Tab.
    assert_eq!(map.lookup(Owner::FilePicker, key("Tab")), Some(Next));
    assert_eq!(map.lookup(Owner::TextPrompt, key("Up")), None);
    // Own before inherited: the command prompt's Home is first.
    assert_eq!(map.lookup(Owner::CommandPrompt, key("Home")), Some(First));
    assert_eq!(map.lookup(Owner::PathPrompt, key("Home")), Some(MoveStart));
    // Navigation before the prompt in pickers.
    assert_eq!(map.lookup(Owner::FilePicker, key("Ctrl-u")), Some(PageUp));
    assert_eq!(
        map.lookup(Owner::PathPrompt, key("Ctrl-u")),
        Some(DeleteToStart)
    );
    // null: the context menu stops navigation's Ctrl-n.
    assert_eq!(map.lookup(Owner::ContextActions, key("Ctrl-n")), None);
    assert_eq!(map.lookup(Owner::ProgramActions, key("Ctrl-n")), Some(Next));
}

#[test]
fn defaults_equal_the_0_5_defaults_apart_from_the_approved_normalisations() {
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    for spelling in LEADERS {
        let leader = key(spelling);
        let old = legacy::Bindings::with_leader(leader);
        let new = Bindings::with_leader(leader);
        for owner in Owner::ALL {
            for key in grid() {
                for active in [true, false] {
                    assert_eq!(
                        new.lookup_with_leader(owner, key, active),
                        expected(owner, key, &old, &defaults, active),
                        "{owner:?} {key:?} leader {spelling} active {active}"
                    );
                }
            }
        }
    }
}

#[test]
fn labels_equal_the_0_5_labels() {
    for spelling in LEADERS {
        let leader = key(spelling);
        let old = legacy::Bindings::with_leader(leader);
        let new = Bindings::with_leader(leader);
        for owner in Owner::ALL {
            for &action in owner.actions() {
                for active in [true, false] {
                    assert_eq!(
                        new.label_with_leader(owner, action, active),
                        old.label_with_leader(owner, action, active),
                        "{owner:?} {action:?} leader {spelling} active {active}"
                    );
                    assert_eq!(
                        new.compact_label_with_leader(owner, action, 2, active),
                        old.compact_label_with_leader(owner, action, 2, active),
                    );
                }
            }
        }
    }
    // Without a leader overlay the labels are the 0.5 lists themselves.
    let built_in = Bindings::built_in();
    for owner in Owner::ALL {
        for &action in owner.actions() {
            assert_eq!(
                built_in.owners[&owner].labels[&action],
                legacy::labels(owner, action),
                "{owner:?} {action:?}"
            );
        }
    }
}

fn compile_both(
    source: &str,
    leader: KeyStroke,
) -> (Bindings, Vec<String>, legacy::Bindings, Vec<String>) {
    let section: Value = serde_yaml::from_str(source).unwrap();
    let (mut errors, mut old_errors) = (Vec::new(), Vec::new());
    let new = compile(Some(&section), leader, &mut errors);
    let old = legacy::compile(Some(&section), leader, &mut old_errors);
    (new, errors, old, old_errors)
}

fn assert_compiled_alike(source: &str, leader: KeyStroke, extra: Option<KeyStroke>) {
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    let (new, errors, old, old_errors) = compile_both(source, leader);
    assert_eq!(errors, old_errors, "{source}");
    assert_eq!(new.export(), old.export(), "{source}");
    let owners = serde_yaml::from_str::<Value>(source)
        .ok()
        .and_then(|value| value.as_mapping().cloned())
        .into_iter()
        .flat_map(|mapping| mapping.into_iter().map(|(name, _)| name))
        .filter_map(|name| {
            Owner::ALL
                .into_iter()
                .find(|owner| Some(owner.name()) == name.as_str())
        })
        .collect::<Vec<_>>();
    for owner in owners {
        for &action in owner.actions() {
            assert_eq!(
                new.explicitly_configured(owner, action),
                old.explicitly_configured(owner, action),
                "{source} {action:?}"
            );
            for active in [true, false] {
                assert_eq!(
                    new.label_with_leader(owner, action, active),
                    old.label_with_leader(owner, action, active),
                    "{source} {action:?} {active}"
                );
            }
        }
        // The full grid is compared for the defaults; a compiled owner is
        // compared over every key code with a representative set of
        // modifiers, and at the configured key.
        let modifiers = [
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers::CONTROL,
            Modifiers::ALT,
            Modifiers::CONTROL | Modifiers::SHIFT,
            Modifiers::SUPER | Modifiers::ALT,
            Modifiers::HYPER | Modifiers::META,
            Modifiers::ALL,
        ];
        let keys = GRID
            .into_iter()
            .flat_map(|code| modifiers.map(|modifiers| KeyStroke::new(code, modifiers)))
            .chain(extra);
        for key in keys {
            for active in [true, false] {
                assert_eq!(
                    new.lookup_with_leader(owner, key, active),
                    expected(owner, key, &old, &defaults, active),
                    "{source} {key:?} {active}"
                );
            }
        }
    }
}

#[test]
fn configured_lists_compile_as_in_0_5() {
    let spellings = [
        "F8",
        "Ctrl-F8",
        "x",
        "Space",
        "Enter",
        "Esc",
        "Ctrl-c",
        "Ctrl-n",
        "Down",
        "j",
        "Alt-j",
        "Shift-Enter",
        "Tab",
        "Home",
        "Ctrl-u",
        "Backspace",
    ];
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    for owner in Owner::ALL {
        for &action in owner.actions() {
            assert_compiled_alike(
                &format!("{}: {{{}: []}}", owner.name(), action.name()),
                KeyStroke::char(' '),
                None,
            );
            for spelling in spellings {
                // A list that names a key whose default D5 normalised can
                // overlap where 0.5 found the key free, or the reverse.
                if approved(owner, key(spelling), &defaults).is_some() {
                    continue;
                }
                let source = format!("{}: {{{}: [\"{spelling}\"]}}", owner.name(), action.name());
                assert_compiled_alike(&source, KeyStroke::char(' '), Some(key(spelling)));
            }
        }
    }
    for leader in ["j", "Enter", "F8"] {
        for owner in Owner::ALL
            .into_iter()
            .filter(|owner| legacy::inherits_leader(*owner))
        {
            for &action in owner.actions() {
                for spelling in ["F8", "j", "Enter", "Esc"] {
                    if approved(owner, key(spelling), &defaults).is_some() {
                        continue;
                    }
                    let source =
                        format!("{}: {{{}: [\"{spelling}\"]}}", owner.name(), action.name());
                    assert_compiled_alike(&source, key(leader), Some(key(spelling)));
                }
            }
        }
    }
    for source in [
        "completion: {next: [Up], previous: [Down], cancel: []}",
        "provider-overwrite: {accept: [Enter, Space], cancel: [Esc]}",
        "provider-reload: {next: [Ctrl-n], previous: [], cancel: [F9]}",
        "plugin-choice: {toggle-selection: [Ctrl-Space], move-left: [Ctrl-Left]}",
        "key-hints: {next: [F6], previous: []}\ngrammar-prefix: {cancel: [F8]}",
        "native-preview: {back: [F7], copy: [], keep-open-and-continue: [Alt-x]}",
        "native-window: {paste-text: [Ctrl-Alt-v], font-increase: []}",
        "file-picker: {next: [F6]}\nfinder: {toggle-mode: [F7]}",
        "session-directory: {enter-directory: [F5]}\nsession-inventory: {next: [F6]}",
        "pane-move: {back: [Backspace]}\npane-merge: {back: [F2]}",
        "pane-move: {back: [Tab]}",
        "context-review: {toggle-selection: [F3], page-down: [PageDown]}",
        "text-confirmation: {move-start: [Ctrl-a]}",
        "list-close: {next: [F4], accept: [Ctrl-Enter]}",
        "buffer-actions: {back: [F9]}\nterminal-actions: {cancel: []}",
        "unknown: {}",
        "completion: {next: [Ctrl-Alt-c]}",
        "[]",
    ] {
        for leader in ["Space", "Enter", "Ctrl-n"] {
            assert_compiled_alike(source, key(leader), None);
        }
    }
}

#[test]
fn shift_tab_and_back_tab_are_one_key() {
    let back_tab = KeyStroke::new(KeyCode::BackTab, Modifiers::SHIFT);
    for spelling in ["Shift-Tab", "BackTab", "Shift-BackTab"] {
        assert_eq!(control_key(key(spelling)), back_tab, "{spelling}");
    }
    assert_eq!(
        control_key(key("Ctrl-Shift-Tab")),
        control_key(key("Ctrl-BackTab"))
    );
    assert_eq!(control_key(key("Tab")), key("Tab"));
    let map = Bindings::default();
    for owner in Owner::ALL {
        for modifiers in (0..64).map(|bits| Modifiers::from_bits(bits).unwrap()) {
            let shifted = modifiers | Modifiers::SHIFT;
            let real = map.lookup(owner, KeyStroke::new(KeyCode::BackTab, shifted));
            assert_eq!(
                map.lookup(owner, KeyStroke::new(KeyCode::Tab, shifted)),
                real,
                "{owner:?} {modifiers:?}"
            );
            assert_eq!(
                map.lookup(owner, KeyStroke::new(KeyCode::BackTab, modifiers)),
                real,
                "{owner:?} {modifiers:?}"
            );
        }
    }
    // The resize preview's previous is spelled Shift-Tab and matches the key
    // a frontend reports.
    assert_eq!(map.lookup(Owner::PaneResize, back_tab), Some(Previous));
    assert_eq!(map.label(Owner::PaneResize, Previous), "Shift-Tab");
    // A person's Shift-Tab matches a real Shift-Tab and keeps its spelling.
    let (map, errors, ..) = compile_both(
        "program-actions: {previous: [Shift-Tab, BackTab]}",
        KeyStroke::char(' '),
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(map.lookup(Owner::ProgramActions, back_tab), Some(Previous));
    assert_eq!(
        map.lookup(Owner::ProgramActions, key("Shift-Tab")),
        Some(Previous)
    );
    assert_eq!(
        map.label(Owner::ProgramActions, Previous),
        "Shift-Tab/BackTab"
    );
}

#[test]
fn a_shift_tab_leader_is_one_key_too() {
    let back_tab = KeyStroke::new(KeyCode::BackTab, Modifiers::SHIFT);
    for spelling in ["Shift-Tab", "BackTab"] {
        let map = Bindings::with_leader(key(spelling));
        assert_eq!(map.lookup(Owner::ContextActions, back_tab), Some(Cancel));
        assert_eq!(
            map.lookup_with_leader(Owner::FilePicker, back_tab, false),
            Some(Previous)
        );
        assert!(
            map.label(Owner::ContextActions, Cancel)
                .ends_with(&key(spelling).label())
        );
    }
}

#[test]
fn entries_keep_their_origin() {
    let map = Bindings::default();
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Down")),
        Some((Next, Origin::BuiltIn))
    );
    assert_eq!(
        map.lookup_entry(Owner::PathActions, key("Space")),
        Some((Cancel, Origin::BuiltIn)),
        "the leader is built in"
    );
    let (map, errors, ..) = compile_both(
        "key-hints: {next: [Down]}\nprovider-reload: {next: [Ctrl-n]}",
        KeyStroke::char(' '),
    );
    assert!(errors.is_empty());
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Down")),
        Some((Next, Origin::Person))
    );
    assert_eq!(map.lookup_entry(Owner::KeyHints, key("Ctrl-n")), None);
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Ctrl-p")),
        Some((Previous, Origin::BuiltIn))
    );
    // In raw-default owners a built-in Ctrl-n rejects Shift; a person's does
    // not.
    let shifted = KeyStroke::new(KeyCode::Char('n'), Modifiers::CONTROL | Modifiers::SHIFT);
    assert_eq!(map.lookup(Owner::ProviderReload, shifted), Some(Next));
    assert_eq!(
        Bindings::default().lookup(Owner::ProviderReload, shifted),
        None
    );
    assert_eq!(
        Bindings::default().lookup(Owner::ListClose, shifted),
        Some(Next)
    );
}

#[test]
fn shifted_preview_fallbacks_follow_the_entries_that_ignore_modifiers() {
    let map = Bindings::default();
    for key in grid() {
        let Some(action) = map.lookup(Owner::NativePreview, key) else {
            continue;
        };
        if action == ForwardPane || !matches!(key.code, KeyCode::Char(_)) {
            continue;
        }
        let shifted = KeyStroke::new(key.code, key.modifiers | Modifiers::SHIFT);
        assert_eq!(
            map.ignores_extra_modifiers(Owner::NativePreview, key),
            legacy::native_preview_action(shifted) == Some(action),
            "{key:?}"
        );
    }
}

#[test]
fn control_tables_survive_a_preset_less_keymap() {
    let source =
        serde_yaml::from_str("preset: null\nbind: {normal: {':': open-command-palette}}").unwrap();
    let result = crate::keymap::configured::compile(&source, crate::keymap::default_keymap());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let ui = result.keymap.ui();
    let defaults = Bindings::with_leader(result.keymap.leader());
    for owner in Owner::ALL {
        for key in grid() {
            assert_eq!(
                ui.lookup(owner, key),
                defaults.lookup(owner, key),
                "{owner:?} {key:?}"
            );
        }
        for &action in owner.actions() {
            assert_eq!(ui.label(owner, action), defaults.label(owner, action));
        }
    }
}
