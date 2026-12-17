// SPDX-License-Identifier: MPL-2.0
use super::*;

/// The control tables `source` writes as `TABLE: { KEY: STEPS }`, loaded as
/// `key-tables.TABLE.bind` in a configuration, and what was wrong.
fn configured(source: &str) -> (Bindings, Vec<String>) {
    configured_with(source, "")
}

/// [`configured`] with more of the configuration's `keys` section, such as
/// `variables: { Leader: Ctrl-n }`.
fn configured_with(source: &str, keys: &str) -> (Bindings, Vec<String>) {
    let tables: serde_yaml::Value = serde_yaml::from_str(source).unwrap();
    let mut key_tables = serde_yaml::Mapping::new();
    for (name, bind) in tables.as_mapping().expect("tables by name") {
        let mut table = serde_yaml::Mapping::new();
        table.insert("bind".into(), bind.clone());
        key_tables.insert(name.clone(), table.into());
    }
    let mut document = serde_yaml::Mapping::new();
    document.insert("key-tables".into(), key_tables.into());
    if !keys.is_empty() {
        document.insert("keys".into(), serde_yaml::from_str(keys).unwrap());
    }
    let config: crate::config::Config =
        serde_yaml::from_value(serde_yaml::Value::Mapping(document)).unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    (compiled.keymap.ui().clone(), compiled.errors)
}

/// The built-in tables with the leader on `leader`.
fn with_leader(leader: KeyStroke) -> Bindings {
    Bindings::with_leader(leader)
}

/// The control tables `source` writes, compiled alone with the leader on
/// `leader`: for leaders the editing tables would refuse.
fn configured_under(source: &str, leader: &str) -> (Bindings, Vec<String>) {
    let section: serde_yaml::Value = serde_yaml::from_str(source).unwrap();
    let variables = crate::keymap::variables::Variables::fallback()
        .layer(&[("Leader".into(), leader.into())], true)
        .0;
    let compiled = compile(Some(&section), &variables).expect("no variable conflict");
    (compiled.bindings, compiled.errors)
}

#[test]
fn person_entries_swap_keys_and_nulls_remove_the_rest() {
    let (bindings, errors) = configured(
        "completion: {Up: next, Down: previous, Any-Up: null, Any-Down: null, Any-Ctrl-n: null, Any-Ctrl-p: null, Any-Ctrl-c: null}",
    );
    assert!(errors.is_empty());
    assert_eq!(
        bindings.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Up)),
        Some(Action::Next)
    );
    assert_eq!(
        bindings.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Down)),
        Some(Action::Previous)
    );
    assert_eq!(
        bindings.lookup(Owner::Completion, KeyStroke::ctrl('n')),
        None
    );
    assert_eq!(
        bindings.lookup(Owner::Completion, KeyStroke::ctrl('c')),
        None
    );
    assert_eq!(
        bindings.lookup(
            Owner::Completion,
            KeyStroke::new(KeyCode::Up, Modifiers::ALT)
        ),
        None
    );
}

#[test]
fn a_mistake_leaves_out_its_entry_and_a_person_s_key_wins_in_its_table() {
    for source in [
        "completion: {F9: unknown}",
        "completion: {F9: [next, previous]}",
        "completion: {F9 j: next}",
        "completion: {F9: {steps: [next], when: input-empty}}",
        "completion: {F9: {menu: Title}}",
        "completion: {F9: {action: next, count: 2}}",
        "completion: {F9: 5}",
        "completion: [F9]",
        "completion: {Any-Leader: next}",
        "completion: {F9 F9 F9 F9 F9: next}",
    ] {
        let (bindings, errors) = configured(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(
            errors[0].starts_with("key-tables.completion.bind"),
            "{errors:?}"
        );
        assert_eq!(
            bindings.lookup(Owner::Completion, KeyStroke::ctrl('n')),
            Some(Action::Next)
        );
        assert_eq!(
            bindings.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Function(9))),
            None
        );
    }
    // A person's key comes before a built-in entry of its table, and an
    // exact key before one that ignores modifiers (D26).
    let (bindings, errors) = configured("completion: {Tab: next, Ctrl-c: previous}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        bindings.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Tab)),
        Some(Action::Next)
    );
    assert_eq!(
        bindings.lookup(
            Owner::Completion,
            KeyStroke::new(KeyCode::Tab, Modifiers::CONTROL)
        ),
        Some(Action::Accept)
    );
    assert_eq!(
        bindings.lookup(Owner::Completion, KeyStroke::ctrl('c')),
        Some(Action::Previous)
    );
    assert_eq!(
        bindings.lookup(
            Owner::Completion,
            KeyStroke::new(KeyCode::Char('c'), Modifiers::CONTROL | Modifiers::ALT)
        ),
        Some(Action::Cancel)
    );
}

#[test]
fn control_tables_remain_independent_of_editor_defaults_and_bad_pointer_rules() {
    let source = serde_yaml::from_str("keys: {preset: null}\npointer: invalid\nkey-tables: {completion: {bind: {F9: accept, Any-Tab: null}}, common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {bind: {':': open-command-palette}}}\n").unwrap();
    let result =
        crate::keymap::configured::compile_configuration(&source, crate::keymap::default_keymap());
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert_eq!(
        result
            .keymap
            .ui()
            .lookup(Owner::Completion, KeyStroke::plain(KeyCode::Function(9))),
        Some(Action::Accept)
    );
    assert_eq!(
        result
            .keymap
            .ui()
            .lookup(Owner::Completion, KeyStroke::plain(KeyCode::Tab)),
        None
    );
}

#[test]
fn menu_defaults_preserve_every_legacy_modifier_combination() {
    use Action::*;
    let bindings = Bindings::default();
    for owner in [Owner::ContextActions, Owner::PathActions, Owner::Path] {
        for bits in 0..64 {
            let modifiers = Modifiers::from_bits(bits).unwrap();
            // D5: Down, Up and Enter take any modifiers; j and k are exact.
            // A Tab with Shift is Shift-Tab.
            let plain = modifiers.without(Modifiers::SHIFT).is_empty();
            let shift_tab = modifiers.contains(Modifiers::SHIFT);
            for (code, without_control, with_control) in [
                (KeyCode::Escape, Some(Cancel), Some(Cancel)),
                (
                    KeyCode::Tab,
                    Some(if shift_tab { Previous } else { Cancel }),
                    Some(if shift_tab { Previous } else { Cancel }),
                ),
                (KeyCode::BackTab, Some(Previous), Some(Previous)),
                (KeyCode::Down, Some(Next), Some(Next)),
                (KeyCode::Up, Some(Previous), Some(Previous)),
                (KeyCode::Char('j'), plain.then_some(Next), None),
                (KeyCode::Char('k'), plain.then_some(Previous), None),
                (KeyCode::Enter, Some(Accept), Some(Accept)),
                (KeyCode::Char('c'), None, Some(Cancel)),
                // D25: menu's Any-Ctrl-n moves here too.
                (KeyCode::Char('n'), None, Some(Next)),
            ] {
                let mut expected = if modifiers.contains(Modifiers::CONTROL) {
                    with_control
                } else {
                    without_control
                };
                if owner == Owner::Path {
                    expected = match code {
                        KeyCode::Tab if !shift_tab => Some(OpenActions),
                        KeyCode::Escape | KeyCode::Char('c') => expected,
                        _ => None,
                    };
                }
                assert_eq!(
                    bindings.lookup(owner, KeyStroke::new(code, modifiers)),
                    expected,
                    "{owner:?} {code:?} {modifiers:?}"
                );
            }
        }
    }
}

#[test]
fn a_table_drops_the_leader_entry_it_inherits_with_null() {
    for (leader, spelling) in [
        (KeyStroke::char('q'), "q"),
        (KeyStroke::plain(KeyCode::Down), "Down"),
    ] {
        let defaults = with_leader(leader);
        assert_eq!(
            defaults.lookup(Owner::PathActions, leader),
            Some(Action::Cancel)
        );
        let (map, errors) = configured_under("path-actions: {Leader: null}", spelling);
        assert!(errors.is_empty(), "{errors:?}");
        // What the literal entries say is left: the navigation keys' `Any-Down`
        // moves, and nothing has `q`.
        let expected = (leader.code == KeyCode::Down).then_some(Action::Next);
        assert_eq!(map.lookup(Owner::PathActions, leader), expected);
        assert_eq!(
            map.lookup(Owner::ContextActions, leader),
            Some(Action::Cancel),
            "another table keeps it"
        );
        assert_ne!(map.label(Owner::PathActions, Action::Cancel), "unbound");
    }
    // A leader on a key another table the control reads writes for
    // another action is a conflict, nearer or farther: it would hide that
    // entry or be hidden by it.
    for (leader, reason) in [
        (
            "Backspace",
            "Leader in control table confirmation would be Backspace, where Backspace runs backspace there and Leader runs cancel",
        ),
        (
            "P",
            "Leader in control table confirmation would be P, where P runs accept-permanent there and Leader runs cancel",
        ),
    ] {
        let variables = crate::keymap::variables::Variables::fallback()
            .layer(&[("Leader".into(), leader.into())], true)
            .0;
        let Err(conflict) = compile(None, &variables) else {
            panic!("{leader} is no conflict");
        };
        assert_eq!(conflict.reason, reason, "{leader}");
    }
}

#[test]
fn choice_keys_and_missing_actions_leave_out_only_their_entry() {
    for invalid in [
        "context-actions: {r: next}",
        "context-actions: {R: next}",
        "path: {F7: next}",
    ] {
        let (map, errors) = configured(&format!("{invalid}\ncompletion: {{F9: accept}}"));
        assert_eq!(errors.len(), 1, "{invalid}: {errors:?}");
        assert_eq!(
            map.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Function(9))),
            Some(Action::Accept)
        );
        assert_eq!(
            map.lookup(Owner::ContextActions, KeyStroke::plain(KeyCode::Down)),
            Some(Action::Next)
        );
    }
    let (map, errors) = configured(
        "context-actions: {Ctrl-r: next}\npath: {F8: open-actions}\npath-actions: {F9: next}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        map.lookup(Owner::ContextActions, KeyStroke::ctrl('r')),
        Some(Action::Next)
    );
    assert_eq!(
        map.lookup(Owner::Path, KeyStroke::plain(KeyCode::Function(8))),
        Some(Action::OpenActions)
    );
    assert_eq!(
        map.lookup(Owner::PathActions, KeyStroke::plain(KeyCode::Function(9))),
        Some(Action::Next)
    );
}

#[test]
fn leader_masking_a_default_spelling_still_teaches_a_surviving_modifier_alias() {
    let map = with_leader(KeyStroke::plain(KeyCode::Down));
    let label = map.label(Owner::Finder, Action::Next);
    assert_ne!(label, "unbound");
    assert!(!label.split('/').any(|label| label == "Down"), "{label}");
    for label in label.split('/') {
        assert_eq!(
            map.lookup(Owner::Finder, KeyStroke::parse(label).unwrap()),
            Some(Action::Next),
            "{label}"
        );
    }
    assert_eq!(
        map.lookup(Owner::Finder, KeyStroke::plain(KeyCode::Down)),
        Some(Action::Cancel)
    );
}

#[test]
fn shift_tab_is_back_tab_and_its_hint_keeps_the_back_tab_spelling() {
    let map = Bindings::default();
    for owner in [Owner::ContextActions, Owner::PathActions] {
        assert!(
            map.label(owner, Action::Previous)
                .split('/')
                .any(|label| label == "BackTab")
        );
        assert_eq!(
            map.lookup(owner, KeyStroke::plain(KeyCode::BackTab)),
            Some(Action::Previous)
        );
        // Shift-Tab and BackTab are one key in control tables.
        assert_eq!(
            map.lookup(owner, KeyStroke::new(KeyCode::Tab, Modifiers::SHIFT)),
            Some(Action::Previous)
        );
    }
    let map = with_leader(KeyStroke::plain(KeyCode::BackTab));
    assert!(
        !map.label(Owner::PathActions, Action::Previous)
            .split('/')
            .any(|label| label == "BackTab")
    );
    assert_eq!(
        map.lookup(Owner::PathActions, KeyStroke::plain(KeyCode::BackTab)),
        Some(Action::Cancel)
    );
}

#[test]
fn program_menu_defaults_preserve_wildcard_modifiers_and_replacements_remove_aliases() {
    let bindings = Bindings::default();
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        for (code, expected) in [
            (KeyCode::Down, Some(Action::Next)),
            (KeyCode::Up, Some(Action::Previous)),
            (KeyCode::Enter, Some(Action::Accept)),
            // A Tab with Shift is Shift-Tab.
            (
                KeyCode::Tab,
                Some(if modifiers.contains(Modifiers::SHIFT) {
                    Action::Previous
                } else {
                    Action::Cancel
                }),
            ),
            (KeyCode::Escape, Some(Action::Cancel)),
            (KeyCode::BackTab, Some(Action::Previous)),
            (
                KeyCode::Char('n'),
                modifiers
                    .contains(Modifiers::CONTROL)
                    .then_some(Action::Next),
            ),
            (
                KeyCode::Char('p'),
                modifiers
                    .contains(Modifiers::CONTROL)
                    .then_some(Action::Previous),
            ),
            (
                KeyCode::Char('c'),
                modifiers
                    .contains(Modifiers::CONTROL)
                    .then_some(Action::Cancel),
            ),
            // D25: menu's exact j moves here too.
            (
                KeyCode::Char('j'),
                modifiers
                    .without(Modifiers::SHIFT)
                    .is_empty()
                    .then_some(Action::Next),
            ),
        ] {
            assert_eq!(
                bindings.lookup(Owner::ProgramActions, KeyStroke::new(code, modifiers)),
                expected
            );
        }
    }
    let (bindings, errors) = configured(
        "program-actions: {Up: next, Down: previous, Any-Up: null, Any-Down: null, Any-Ctrl-n: null, Any-Ctrl-p: null, Any-BackTab: null, j: null, k: null, Any-Enter: null, Any-Tab: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        bindings.lookup(Owner::ProgramActions, KeyStroke::plain(KeyCode::Up)),
        Some(Action::Next)
    );
    for key in [
        KeyStroke::ctrl('n'),
        KeyStroke::char(' '),
        KeyStroke::plain(KeyCode::Enter),
        KeyStroke::plain(KeyCode::BackTab),
    ] {
        assert_eq!(bindings.lookup(Owner::ProgramActions, key), None);
    }
    assert_eq!(
        bindings.lookup(Owner::Path, KeyStroke::char(' ')),
        Some(Action::Cancel)
    );
}

#[test]
fn prompt_defaults_preserve_modifier_precedence_and_owner_specific_keys() {
    use Action::*;
    let bindings = Bindings::default();
    for owner in [
        Owner::CommandPrompt,
        Owner::TextPrompt,
        Owner::PathPrompt,
        Owner::ProgramPrompt,
    ] {
        for bits in 0..64 {
            let m = Modifiers::from_bits(bits).unwrap();
            for (code, ordinary, control, alt) in [
                (KeyCode::Enter, Some(Accept), None, None),
                (KeyCode::Escape, Some(Cancel), None, None),
                (KeyCode::Char('b'), None, Some(MoveLeft), Some(WordLeft)),
                (KeyCode::Char('f'), None, Some(MoveRight), Some(WordRight)),
                (KeyCode::Char('h'), None, Some(DeleteBackward), None),
                (KeyCode::Char('d'), None, Some(DeleteForward), None),
                (KeyCode::Char('n'), None, None, None),
                (KeyCode::Char('p'), None, None, None),
                (KeyCode::Char('s'), None, Some(Save), None),
                (KeyCode::Char('c'), None, Some(Cancel), None),
                (KeyCode::Backspace, Some(Backspace), None, None),
                (
                    KeyCode::Delete,
                    (owner != Owner::CommandPrompt).then_some(Delete),
                    None,
                    None,
                ),
                (
                    KeyCode::Home,
                    Some(if owner == Owner::CommandPrompt {
                        First
                    } else {
                        MoveStart
                    }),
                    None,
                    None,
                ),
                (
                    KeyCode::End,
                    Some(if owner == Owner::CommandPrompt {
                        Last
                    } else {
                        MoveEnd
                    }),
                    None,
                    None,
                ),
                (
                    KeyCode::Down,
                    (owner != Owner::TextPrompt).then_some(Next),
                    None,
                    None,
                ),
                (
                    KeyCode::Up,
                    (owner != Owner::TextPrompt).then_some(Previous),
                    None,
                    None,
                ),
                (
                    KeyCode::Tab,
                    match owner {
                        Owner::TextPrompt => None,
                        // A Tab with Shift is Shift-Tab.
                        _ if m.contains(Modifiers::SHIFT) => Some(Previous),
                        Owner::ProgramPrompt => Some(OpenActions),
                        _ => Some(Complete),
                    },
                    None,
                    None,
                ),
                (KeyCode::Char(' '), None, None, None),
            ] {
                // D5: named keys take any modifiers; Alt-b and Alt-f are
                // exact.
                let expected = if !matches!(code, KeyCode::Char(_)) {
                    ordinary
                } else if m.contains(Modifiers::CONTROL) {
                    control
                } else if m.without(Modifiers::SHIFT) == Modifiers::ALT {
                    alt
                } else if m.contains(Modifiers::ALT) {
                    None
                } else {
                    ordinary
                };
                assert_eq!(
                    bindings.lookup(owner, KeyStroke::new(code, m)),
                    expected,
                    "{owner:?} {code:?} {m:?}"
                );
            }
        }
    }
}

#[test]
fn prompt_literal_input_is_reserved_and_a_left_out_entry_grants_no_authority() {
    // A key with Super types nothing (the text rule), so it may be bound.
    assert!(configured("command-prompt: {Super-a: accept}").1.is_empty());
    for key in ["a", "Space", "Shift-a", "Ctrl-\u{1}"] {
        let mut keys = serde_yaml::Mapping::new();
        keys.insert(
            serde_yaml::Value::String(key.into()),
            serde_yaml::Value::String("accept".into()),
        );
        let mut section = serde_yaml::Mapping::new();
        section.insert(
            serde_yaml::Value::String("command-prompt".into()),
            serde_yaml::Value::Mapping(keys),
        );
        let source = serde_yaml::to_string(&serde_yaml::Value::Mapping(section)).unwrap();
        let (bindings, errors) = configured(&source);
        assert_eq!(errors.len(), 1, "{key:?}: {errors:?}");
        assert!(!bindings.explicitly_configured(Owner::CommandPrompt, Action::Accept));
    }
    let (bindings, errors) = configured(
        "command-prompt: {F9: accept, Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert!(bindings.explicitly_configured(Owner::CommandPrompt, Action::Accept));
    assert!(bindings.explicitly_configured(Owner::CommandPrompt, Action::Cancel));
    assert!(!bindings.explicitly_configured(Owner::TextPrompt, Action::Accept));
    for key in ["Enter", "Shift-Enter", "Esc", "Ctrl-c"] {
        assert_eq!(
            bindings.lookup(Owner::CommandPrompt, KeyStroke::parse(key).unwrap()),
            None
        );
    }
}

#[test]
fn picker_default_named_keys_and_control_aliases_preserve_modifier_rules() {
    use Action::*;
    let map = Bindings::default();
    for owner in [Owner::FilePicker, Owner::Finder] {
        for bits in 0..64 {
            let m = Modifiers::from_bits(bits).unwrap();
            for (code, expected) in [
                (KeyCode::Enter, Some(Accept)),
                (KeyCode::Escape, Some(Cancel)),
                (KeyCode::Down, Some(Next)),
                (KeyCode::Up, Some(Previous)),
                (KeyCode::BackTab, Some(Previous)),
                (KeyCode::PageDown, Some(PageDown)),
                (KeyCode::PageUp, Some(PageUp)),
                (KeyCode::Backspace, Some(Backspace)),
                (KeyCode::Delete, Some(Delete)),
                (KeyCode::Left, Some(MoveLeft)),
                (
                    KeyCode::Char('h'),
                    m.contains(Modifiers::CONTROL).then_some(DeleteBackward),
                ),
                (
                    KeyCode::Char('s'),
                    m.contains(Modifiers::CONTROL).then_some(SplitHorizontal),
                ),
                (
                    KeyCode::Char('v'),
                    m.contains(Modifiers::CONTROL).then_some(SplitVertical),
                ),
                (
                    KeyCode::Tab,
                    // A Tab with Shift is Shift-Tab.
                    if m.contains(Modifiers::SHIFT) {
                        Some(Previous)
                    } else if owner == Owner::FilePicker || !m.is_empty() {
                        // D25: a modified Tab is next in the finder too.
                        Some(Next)
                    } else {
                        Some(ToggleMode)
                    },
                ),
            ] {
                assert_eq!(
                    map.lookup(owner, KeyStroke::new(code, m)),
                    expected,
                    "{owner:?} {code:?} {m:?}"
                );
            }
        }
    }
}

#[test]
fn conditional_picker_leader_leaves_the_configured_map_and_its_hints() {
    let (bindings, errors) = configured_under(
        "picker: {F6: next, Any-Tab: null}\nnavigation: {Any-Ctrl-n: null, Any-Down: null}",
        "Ctrl-n",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        bindings.lookup(Owner::FilePicker, KeyStroke::ctrl('n')),
        Some(Action::Cancel)
    );
    assert_eq!(
        bindings.lookup_without_variables(Owner::FilePicker, KeyStroke::ctrl('n')),
        None,
        "removed next must not resurrect"
    );
    assert_eq!(
        bindings.lookup_without_variables(Owner::FilePicker, KeyStroke::parse("F6").unwrap()),
        Some(Action::Next)
    );
    assert_eq!(
        bindings.label_with_variables(Owner::FilePicker, Action::Cancel, false),
        "Esc/Ctrl-c"
    );
    assert_eq!(
        bindings.label_with_variables(Owner::FilePicker, Action::Next, false),
        "F6"
    );
    let bindings = with_leader(KeyStroke::plain(KeyCode::Down));
    assert_eq!(
        bindings.lookup_without_variables(Owner::Finder, KeyStroke::plain(KeyCode::Down)),
        Some(Action::Next)
    );
    assert!(
        bindings
            .label_with_variables(Owner::Finder, Action::Next, false)
            .contains("Down")
    );
    assert!(
        !bindings
            .label_with_variables(Owner::Finder, Action::Next, true)
            .split('/')
            .any(|s| s == "Down")
    );
}

#[test]
fn list_menu_defaults_keep_back_cancel_and_all_modifier_aliases_distinct() {
    use Action::*;
    let defaults = Bindings::default();
    for owner in [
        Owner::BufferActions,
        Owner::TerminalActions,
        Owner::SessionActions,
    ] {
        for bits in 0..64 {
            let m = Modifiers::from_bits(bits).unwrap();
            for (code, action) in [
                // A Tab with Shift is Shift-Tab.
                (
                    KeyCode::Tab,
                    Some(if m.contains(Modifiers::SHIFT) {
                        Previous
                    } else {
                        Back
                    }),
                ),
                (KeyCode::Escape, Some(Cancel)),
                (KeyCode::Enter, Some(Accept)),
                (KeyCode::Down, Some(Next)),
                (KeyCode::Up, Some(Previous)),
                (KeyCode::BackTab, Some(Previous)),
                (
                    KeyCode::Char('n'),
                    m.contains(Modifiers::CONTROL).then_some(Next),
                ),
                (
                    KeyCode::Char('p'),
                    m.contains(Modifiers::CONTROL).then_some(Previous),
                ),
                (
                    KeyCode::Char('c'),
                    m.contains(Modifiers::CONTROL).then_some(Cancel),
                ),
                // D25: menu's exact j moves here too.
                (
                    KeyCode::Char('j'),
                    m.without(Modifiers::SHIFT).is_empty().then_some(Next),
                ),
            ] {
                assert_eq!(
                    defaults.lookup(owner, KeyStroke::new(code, m)),
                    action,
                    "{owner:?} {code:?} {m:?}"
                );
            }
        }
        let (map, errors) = configured(
            "list-actions: {Ctrl-F8: accept, F9: back, Any-Enter: null, Any-Tab: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}",
        );
        assert!(errors.is_empty(), "{errors:?}");
        for key in [
            "Enter",
            "Shift-Enter",
            "Tab",
            "Esc",
            "Ctrl-c",
            "Space",
            "F8",
        ] {
            assert_eq!(
                map.lookup(owner, KeyStroke::parse(key).unwrap()),
                None,
                "{owner:?} {key}"
            );
        }
        assert_eq!(
            map.lookup(owner, KeyStroke::parse("Ctrl-F8").unwrap()),
            Some(Accept)
        );
        assert_eq!(
            map.lookup(owner, KeyStroke::parse("F9").unwrap()),
            Some(Back)
        );
    }
}

#[test]
fn session_menu_rejects_intercepted_control_text_and_dismissal_uses_surviving_actions() {
    let (map, errors) = configured("list-actions: {\"\\u0001\": accept}");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(
        map.lookup(Owner::SessionActions, KeyStroke::plain(KeyCode::Enter)),
        Some(Action::Accept)
    );
    for owner in [
        Owner::BufferActions,
        Owner::TerminalActions,
        Owner::SessionActions,
    ] {
        for (source, expected) in [
            ("Any-Esc: null, Any-Ctrl-c: null, Leader: null", "Tab"),
            (
                "Any-Tab: null, F10: cancel, Any-Esc: null, Any-Ctrl-c: null, Leader: null",
                "F10",
            ),
            (
                "Any-Tab: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null",
                "unbound",
            ),
        ] {
            let (map, errors) = configured(&format!("list-actions: {{{source}}}"));
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(map.dismissal_label(owner), expected);
        }
    }
}

#[test]
fn plugin_manager_return_defaults_and_filter_reservations_match_transparent_ownership() {
    let map = Bindings::default();
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        for (code, action) in [
            (KeyCode::Escape, Some(Action::Cancel)),
            (
                KeyCode::Char('c'),
                modifiers
                    .contains(Modifiers::CONTROL)
                    .then_some(Action::Cancel),
            ),
            (KeyCode::Enter, None),
            (KeyCode::Tab, None),
        ] {
            assert_eq!(
                map.lookup(Owner::PluginManagerActions, KeyStroke::new(code, modifiers)),
                action
            );
        }
    }
    assert_eq!(
        map.lookup(Owner::PluginManagerActions, KeyStroke::char(' ')),
        Some(Action::Cancel)
    );
    assert_eq!(
        map.lookup_without_variables(Owner::PluginManagerActions, KeyStroke::char(' ')),
        None
    );
    for spelling in ["a", "\\u0001"] {
        let (_, errors) = configured(&format!(
            "plugin-manager-actions: {{\"{spelling}\": cancel}}"
        ));
        assert_eq!(errors.len(), 1, "{spelling}: {errors:?}");
    }
    // A key with Meta types nothing (the text rule), so it may be bound,
    // and a key that types may stand alone while the filter is empty.
    assert!(
        configured(
            "plugin-manager-actions: {Meta-a: cancel, a: {steps: [cancel], when: input-empty}}"
        )
        .1
        .is_empty()
    );
}

#[test]
fn session_navigation_defaults_preserve_modifiers_and_take_the_picker_leader() {
    use Action::*;
    let map = Bindings::default();
    for owner in [Owner::SessionDirectory, Owner::SessionInventory] {
        // D25: the picker's leader entry, which cancels while the filter is
        // empty.
        assert_eq!(map.lookup(owner, KeyStroke::char(' ')), Some(Cancel));
        assert_eq!(
            map.lookup_when(owner, KeyStroke::char(' '), Conditions::NONE),
            None
        );
        for bits in 0..64 {
            let m = Modifiers::from_bits(bits).unwrap();
            for (code, action) in [
                (KeyCode::Enter, Some(Accept)),
                (KeyCode::Escape, Some(Cancel)),
                (
                    KeyCode::Tab,
                    // A Tab with Shift is Shift-Tab.
                    if m.contains(Modifiers::SHIFT) {
                        Some(Previous)
                    } else if owner == Owner::SessionDirectory {
                        Some(EnterDirectory)
                    } else {
                        // D25: picker's Any-Tab moves in the inventory.
                        Some(Next)
                    },
                ),
                (KeyCode::Backspace, Some(Backspace)),
                (KeyCode::Down, Some(Next)),
                (KeyCode::Up, Some(Previous)),
                (KeyCode::BackTab, Some(Previous)),
                (KeyCode::PageUp, Some(PageUp)),
                (KeyCode::PageDown, Some(PageDown)),
                (KeyCode::Home, Some(First)),
                (KeyCode::End, Some(Last)),
                (
                    KeyCode::Char('c'),
                    m.contains(Modifiers::CONTROL).then_some(Cancel),
                ),
                (
                    KeyCode::Char('n'),
                    m.contains(Modifiers::CONTROL).then_some(Next),
                ),
                (
                    KeyCode::Char('p'),
                    m.contains(Modifiers::CONTROL).then_some(Previous),
                ),
                (
                    KeyCode::Char('u'),
                    m.contains(Modifiers::CONTROL).then_some(PageUp),
                ),
                (
                    KeyCode::Char('d'),
                    m.contains(Modifiers::CONTROL).then_some(PageDown),
                ),
            ] {
                assert_eq!(
                    map.lookup(owner, KeyStroke::new(code, m)),
                    action,
                    "{owner:?} {code:?} {m:?}"
                );
            }
        }
        for spelling in ["a", "\\u0001"] {
            let (_, errors) = configured(&format!("session-picker: {{\"{spelling}\": accept}}"));
            assert_eq!(errors.len(), 1, "{owner:?} {spelling}");
        }
        // A key with Super or Meta types nothing (the text rule), so it may
        // be bound.
        for spelling in ["Super-a", "Meta-a"] {
            let (_, errors) = configured(&format!("session-picker: {{{spelling}: accept}}"));
            assert!(errors.is_empty(), "{owner:?} {spelling} {errors:?}");
        }
        let (map, errors) = configured(
            "session-picker: {F8: accept, Ctrl-F6: next, Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Any-Down: null, Any-Ctrl-n: null, Leader: null}",
        );
        assert!(errors.is_empty(), "{errors:?}");
        for spelling in [
            "Enter",
            "Alt-Enter",
            "Esc",
            "Ctrl-c",
            "Space",
            "Down",
            "Ctrl-n",
            "F6",
        ] {
            assert_eq!(
                map.lookup(owner, KeyStroke::parse(spelling).unwrap()),
                None,
                "{owner:?} {spelling}"
            );
        }
        assert_eq!(
            map.lookup(owner, KeyStroke::parse("F8").unwrap()),
            Some(Accept)
        );
        assert_eq!(
            map.lookup(owner, KeyStroke::parse("Ctrl-F6").unwrap()),
            Some(Next)
        );
    }
}

#[test]
fn compact_ui_labels_use_effective_authored_aliases_and_preserve_unbound_state() {
    let (map, errors) = configured(
        "program-prompt: {F5: previous, Ctrl-p: previous, Any-Down: null, F8: accept, F9: accept}\nprogram-actions: {F10: cancel, F11: cancel, F12: cancel, Any-Tab: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        map.compact_label(Owner::ProgramPrompt, Action::Previous, 1),
        "F5"
    );
    assert_eq!(
        map.compact_label(Owner::ProgramPrompt, Action::Next, 1),
        "unbound"
    );
    assert_eq!(
        map.compact_label(Owner::ProgramPrompt, Action::Accept, 1),
        "F8"
    );
    assert_eq!(
        map.compact_label(Owner::ProgramActions, Action::Cancel, 2),
        "F10/F11"
    );
    assert_eq!(
        map.label(Owner::ProgramActions, Action::Cancel),
        "F10/F11/F12"
    );
}

#[test]
fn simple_confirmation_defaults_take_every_modifier_and_stash_cancels_on_ctrl_c() {
    let bindings = Bindings::default();
    for owner in [Owner::Confirmation, Owner::StashConfirmation] {
        for bits in 0..64 {
            let modifiers = Modifiers::from_bits(bits).unwrap();
            for (code, expected) in [
                (KeyCode::Enter, Some(Action::Accept)),
                (KeyCode::Escape, Some(Action::Cancel)),
                // D25: the stash confirmation cancels on Ctrl-c too.
                (
                    KeyCode::Char('c'),
                    modifiers
                        .contains(Modifiers::CONTROL)
                        .then_some(Action::Cancel),
                ),
                (KeyCode::Tab, None),
            ] {
                assert_eq!(
                    bindings.lookup(owner, KeyStroke::new(code, modifiers)),
                    expected
                );
            }
        }
        let (bindings, errors) = configured(
            "confirmation: {Esc: accept, F10: cancel, Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}",
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            bindings.lookup(owner, KeyStroke::plain(KeyCode::Enter)),
            None
        );
        assert_eq!(
            bindings.lookup(owner, KeyStroke::plain(KeyCode::Escape)),
            Some(Action::Accept)
        );
        assert_eq!(bindings.lookup(owner, KeyStroke::char(' ')), None);
        assert_eq!(
            bindings.lookup(owner, KeyStroke::new(KeyCode::Escape, Modifiers::ALT)),
            None
        );
        let (bindings, errors) = configured(
            "confirmation: {Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}",
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(
            bindings.lookup(owner, KeyStroke::plain(KeyCode::Escape)),
            None
        );
        assert_eq!(
            bindings.lookup(owner, KeyStroke::plain(KeyCode::Enter)),
            None
        );
        assert_eq!(bindings.lookup(owner, KeyStroke::char(' ')), None);
        assert!(owner.structural(KeyStroke::char('\n')));
    }
}

#[test]
fn text_confirmation_defaults_keep_wildcard_named_keys_and_take_prompt_cursor_keys() {
    let bindings = Bindings::default();
    let owner = Owner::TextConfirmation;
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        for (code, action) in [
            (KeyCode::Enter, Action::Accept),
            (KeyCode::Escape, Action::Cancel),
            (KeyCode::Backspace, Action::Backspace),
            (KeyCode::Delete, Action::Delete),
            (KeyCode::Left, Action::MoveLeft),
            (KeyCode::Right, Action::MoveRight),
            (KeyCode::Home, Action::MoveStart),
            (KeyCode::End, Action::MoveEnd),
        ] {
            assert_eq!(
                bindings.lookup(owner, KeyStroke::new(code, modifiers)),
                Some(action)
            );
        }
    }
    for character in ['h', 'd'] {
        assert_eq!(bindings.lookup(owner, KeyStroke::ctrl(character)), None);
    }
    // D25: the prompt's cursor keys apply here.
    for (character, action) in [
        ('a', Action::MoveStart),
        ('e', Action::MoveEnd),
        ('b', Action::MoveLeft),
        ('f', Action::MoveRight),
    ] {
        assert_eq!(
            bindings.lookup(owner, KeyStroke::ctrl(character)),
            Some(action)
        );
    }
    // A key with Super types nothing (the text rule).
    assert!(!owner.structural(KeyStroke::new(KeyCode::Char('a'), Modifiers::SUPER)));
    assert!(owner.structural(KeyStroke::char('\n')));
    let (bindings, errors) = configured(
        "text-confirmation: {Esc: accept, Any-Esc: null, Any-Enter: null, Any-Ctrl-c: null, Any-Backspace: null, Leader: null}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        bindings.lookup(owner, KeyStroke::plain(KeyCode::Escape)),
        Some(Action::Accept)
    );
    assert_eq!(
        bindings.lookup(owner, KeyStroke::plain(KeyCode::Enter)),
        None
    );
    assert_eq!(
        bindings.lookup(owner, KeyStroke::plain(KeyCode::Backspace)),
        None
    );
    assert_eq!(bindings.lookup(owner, KeyStroke::ctrl('c')), None);
    assert_eq!(bindings.lookup(owner, KeyStroke::char(' ')), None);
}

#[test]
fn filesystem_and_tree_defaults_preserve_named_modifier_policies_and_structural_keys() {
    let bindings = Bindings::default();
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        let control = modifiers.contains(Modifiers::CONTROL);
        for (code, expected) in [
            (KeyCode::Enter, Some(Action::Accept)),
            (KeyCode::Escape, Some(Action::Cancel)),
            (KeyCode::Down, Some(Action::Next)),
            (KeyCode::Up, Some(Action::Previous)),
            (KeyCode::PageDown, Some(Action::PageDown)),
            (KeyCode::PageUp, Some(Action::PageUp)),
            (KeyCode::Home, Some(Action::First)),
            (KeyCode::End, Some(Action::Last)),
            // D25: navigation's Any-BackTab moves here too.
            (KeyCode::BackTab, Some(Action::Previous)),
            (KeyCode::Char('n'), control.then_some(Action::Next)),
            (KeyCode::Char('p'), control.then_some(Action::Previous)),
            (KeyCode::Char('d'), control.then_some(Action::PageDown)),
            (KeyCode::Char('u'), control.then_some(Action::PageUp)),
            (KeyCode::Char('c'), control.then_some(Action::Cancel)),
        ] {
            assert_eq!(
                bindings.lookup(
                    Owner::FilesystemConfirmation,
                    KeyStroke::new(code, modifiers)
                ),
                expected
            );
        }
        for (code, expected) in [
            (KeyCode::Enter, Some(Action::Accept)),
            (KeyCode::Escape, Some(Action::Cancel)),
            (KeyCode::Backspace, Some(Action::Backspace)),
            // D25: the pane-number question cancels on Ctrl-c too.
            (KeyCode::Char('c'), control.then_some(Action::Cancel)),
        ] {
            assert_eq!(
                bindings.lookup(Owner::TreeDestination, KeyStroke::new(code, modifiers)),
                expected
            );
        }
        // D5: Enter and Esc cancel with any modifiers.
        for code in [KeyCode::Enter, KeyCode::Escape] {
            assert_eq!(
                bindings.lookup(Owner::TreeDelete, KeyStroke::new(code, modifiers)),
                Some(Action::Cancel)
            );
        }
    }
    // The pane digits stay the destination question's own.
    let (_, errors) = configured("tree-destination: {'1': cancel}");
    assert_eq!(errors.len(), 1, "{errors:?}");
    // Option keys are entries: a person's entry takes one over.
    let (bindings, errors) =
        configured("tree-delete: {y: cancel}\nfilesystem-confirmation: {P: cancel}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        bindings.lookup(Owner::TreeDelete, KeyStroke::char('y')),
        Some(Action::Cancel)
    );
    assert_eq!(
        bindings.lookup(Owner::FilesystemConfirmation, KeyStroke::char('P')),
        Some(Action::Cancel)
    );
    let (bindings, errors) =
        configured("tree-delete: {Ctrl-F10: cancel, Any-Enter: null, Any-Esc: null, Leader: null}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        bindings.lookup(Owner::TreeDelete, KeyStroke::plain(KeyCode::Enter)),
        None
    );
    assert_eq!(
        bindings.lookup(Owner::TreeDelete, KeyStroke::parse("Ctrl-F10").unwrap()),
        Some(Action::Cancel)
    );
}

#[test]
fn context_review_option_keys_are_entries_a_person_can_move() {
    use Action::*;
    let map = Bindings::default();
    for (key, action) in [
        ("x", Revoke),
        ("r", ToggleRemember),
        ("n", NextIdentity),
        ("1", ToggleRead),
        ("2", ToggleWrite),
    ] {
        assert_eq!(
            map.lookup(Owner::ContextReview, key_of(key)),
            Some(action),
            "{key}"
        );
    }
    // Exact, as 0.5 read them: with Ctrl or Alt they are no option keys.
    assert_eq!(map.lookup(Owner::ContextReview, key_of("Ctrl-x")), None);
    assert_eq!(map.lookup(Owner::ContextReview, key_of("Alt-1")), None);
    // Moved: `null` on the old key and an entry for the new one.
    let (map, errors) =
        configured("context-review: {x: null, F5: revoke, '1': null, F6: toggle-read}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(map.lookup(Owner::ContextReview, key_of("x")), None);
    assert_eq!(map.lookup(Owner::ContextReview, key_of("F5")), Some(Revoke));
    assert_eq!(map.lookup(Owner::ContextReview, key_of("1")), None);
    assert_eq!(
        map.lookup(Owner::ContextReview, key_of("F6")),
        Some(ToggleRead)
    );
    // An option key answers alone: never in a sequence, and revoking
    // approves, so it is a first step and one key.
    for source in [
        "context-review: {g x: revoke}",
        "context-review: {g 1: toggle-read}",
        "context-review: {F5: [toggle-read, revoke]}",
    ] {
        let (_, errors) = configured(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
    }
}

fn key_of(spelling: &str) -> KeyStroke {
    KeyStroke::parse(spelling).unwrap()
}

#[test]
fn provider_entries_use_normal_canonical_matching_and_the_leader_stays_canonical() {
    let (bindings, errors) = configured("question: {Ctrl-n: next}");
    assert!(errors.is_empty(), "{errors:?}");
    let key = KeyStroke::new(KeyCode::Char('n'), Modifiers::CONTROL | Modifiers::SHIFT);
    assert_eq!(
        bindings.lookup(Owner::ProviderReload, key),
        Some(Action::Next)
    );
    let bindings = with_leader(KeyStroke::ctrl('n'));
    assert_eq!(
        bindings.lookup(Owner::ProviderReload, key),
        Some(Action::Cancel)
    );
    let (bindings, errors) = configured(
        "provider-overwrite: {Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    for key in [
        KeyStroke::plain(KeyCode::Enter),
        KeyStroke::plain(KeyCode::Escape),
        KeyStroke::ctrl('c'),
        KeyStroke::char(' '),
    ] {
        assert_eq!(bindings.lookup(Owner::ProviderOverwrite, key), None);
    }
}

#[test]
fn a_leader_on_keys_another_entry_is_written_for_is_a_conflict() {
    let variables = crate::keymap::variables::Variables::fallback()
        .layer(&[("Leader".into(), "Enter".into())], true)
        .0;
    let Err(conflict) = compile(None, &variables) else {
        panic!("a leader on Enter meets the menus' Enter");
    };
    assert_eq!(&*conflict.name, "Leader");
    assert!(
        conflict
            .reason
            .contains("Enter runs accept there and Leader runs cancel"),
        "{}",
        conflict.reason
    );
    // In a configuration the override is dropped and the preset's leader
    // restored.
    let (bindings, errors) = configured_with("{}", "variables: {Leader: Enter}");
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("keys.variables.Leader rejected")),
        "{errors:?}"
    );
    assert_eq!(
        bindings.lookup(Owner::ProviderOverwrite, KeyStroke::plain(KeyCode::Enter)),
        Some(Action::Accept)
    );
}

#[test]
fn a_person_s_entry_reaches_the_tables_that_inherit_it_unless_one_writes_the_key() {
    let (map, errors) = configured("menu: {F5: cancel, Tab: next}");
    assert!(errors.is_empty(), "{errors:?}");
    for owner in [
        Owner::ContextActions,
        Owner::ProgramActions,
        Owner::BufferActions,
        Owner::ListClose,
    ] {
        assert_eq!(
            map.lookup(owner, KeyStroke::plain(KeyCode::Function(5))),
            Some(Action::Cancel),
            "{owner:?}"
        );
    }
    // A table's own built-in entry comes before what it inherits, a
    // person's included.
    assert_eq!(
        map.lookup(Owner::ContextActions, KeyStroke::plain(KeyCode::Tab)),
        Some(Action::Next)
    );
    assert_eq!(
        map.lookup(Owner::BufferActions, KeyStroke::plain(KeyCode::Tab)),
        Some(Action::Back)
    );
    // An entry for an action a control lacks is skipped there.
    let (map, errors) = configured("confirmation: {F6: backspace}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        map.lookup(
            Owner::TreeDestination,
            KeyStroke::plain(KeyCode::Function(6))
        ),
        Some(Action::Backspace)
    );
    assert_eq!(
        map.lookup(Owner::Confirmation, KeyStroke::plain(KeyCode::Function(6))),
        None
    );
}

#[test]
fn a_person_s_sequences_steps_and_conditions_resolve_where_the_control_takes_them() {
    let (map, errors) = configured(
        "program-actions: {F5 F6: [next, next], F7: {steps: [cancel], when: input-empty}}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    let keys = |source: &str| {
        crate::keymap::KeySequence::parse(source)
            .unwrap()
            .as_slice()
            .to_vec()
    };
    assert!(matches!(
        map.resolve(Owner::ProgramActions, &keys("F5"), Conditions::ALL),
        Resolution::Pending
    ));
    assert!(matches!(
        map.resolve(Owner::ProgramActions, &keys("F5 F6"), Conditions::ALL),
        Resolution::Bound(binding) if binding.steps().eq([Action::Next, Action::Next])
    ));
    assert_eq!(
        map.lookup_when(
            Owner::ProgramActions,
            KeyStroke::plain(KeyCode::Function(7)),
            Conditions::NONE
        ),
        None
    );
    // An approving action only as the first step, and the controls that take
    // one key and one action per entry take nothing more.
    for (source, reason) in [
        (
            "confirmation: {F5: [cancel, accept]}",
            "accept approves this choice and must be the binding's first step",
        ),
        (
            "hover: {F5 F6: accept}",
            "key-tables.hover.bind.F5 F6: this control reads one key and runs one action per entry: it passes the keys it does not bind on to the editor",
        ),
        (
            "prefix: {F5: [cancel, back]}",
            "this control reads one key and runs one action per entry: it acts on the editor's own pending key sequence",
        ),
        (
            "plugin-manager-actions: {F5 F6: cancel}",
            "this control does not take sequences or several steps",
        ),
    ] {
        let (_, errors) = configured(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(errors[0].ends_with(reason), "{source}: {errors:?}");
    }
}

#[test]
fn a_person_titles_a_prefix_on_a_prefix_only() {
    let (map, errors) = configured("program-actions: {F5: {menu: Moves}, F5 F6: next}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        map.title(
            Owner::ProgramActions,
            &[KeyStroke::plain(KeyCode::Function(5))]
        ),
        Some("Moves")
    );
    assert_eq!(
        map.title(
            Owner::ContextActions,
            &[KeyStroke::plain(KeyCode::Function(5))]
        ),
        None
    );
    let (_, errors) = configured("program-actions: {F7: {menu: Moves}}");
    assert_eq!(
        errors,
        ["key-tables.program-actions.bind.F7: no key of program-actions begins with these keys"]
    );
    // A title on keys that run an entry, written once with a variable.
    let (_, errors) = configured_with(
        "program-actions: {F5: next, Tools: {menu: Moves}}",
        "variables: {Tools: F5}",
    );
    assert_eq!(
        errors,
        [
            "key-tables.program-actions.bind.Tools: a title goes on a prefix, and these keys run an entry"
        ]
    );
    let (_, errors) = configured("program-actions: {F5: {menu: ''}, F5 F6: next}");
    assert_eq!(errors.len(), 1, "{errors:?}");
}

#[test]
fn variables_spell_control_entries_and_count_as_used() {
    let (map, errors) = configured_with(
        "program-actions: {Tools F6: next}\nconfirmation: {Tools: cancel}",
        "variables: {Tools: F5}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    let keys = [
        KeyStroke::plain(KeyCode::Function(5)),
        KeyStroke::plain(KeyCode::Function(6)),
    ];
    assert!(matches!(
        map.resolve(Owner::ProgramActions, &keys, Conditions::ALL),
        Resolution::Bound(binding) if binding.action == Some(Action::Next)
    ));
    assert_eq!(
        map.lookup(Owner::Confirmation, keys[0]),
        Some(Action::Cancel)
    );
    let config: crate::config::Config = serde_yaml::from_str(
        "keys: {variables: {Tools: F5}}\nkey-tables: {confirmation: {bind: {Tools: cancel}}}",
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.advice.is_empty(), "{:?}", compiled.advice);
}

#[test]
fn a_null_on_a_key_an_any_entry_covers_is_advised_of_the_spelling_to_use() {
    let config: crate::config::Config =
        serde_yaml::from_str("key-tables: {menu: {bind: {Esc: null}}}").unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(
        compiled.advice,
        [
            "key-tables.menu.bind.Esc: the built-in entry is Any-Esc, which still reaches Esc with other modifiers held; write Any-Esc: null to remove it"
        ]
    );
    let ui = compiled.keymap.ui();
    assert_eq!(
        ui.lookup(Owner::ContextActions, KeyStroke::plain(KeyCode::Escape)),
        None
    );
    assert_eq!(
        ui.lookup(
            Owner::ContextActions,
            KeyStroke::new(KeyCode::Escape, Modifiers::SHIFT)
        ),
        Some(Action::Cancel)
    );
}

#[test]
fn keys_ui_is_reported_once_and_not_read_and_a_control_table_takes_only_bind() {
    let config: crate::config::Config = serde_yaml::from_str(
        "keys: {ui: {completion: {accept: [F9]}}}\nkey-tables: {completion: {inherits: menu, bind: {F8: accept}}}",
    )
    .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert_eq!(
        compiled.errors,
        [
            crate::keymap::table_section::REMOVED_UI.to_owned(),
            "key-tables.completion.inherits: a control table has only bind".to_owned(),
        ]
    );
    let ui = compiled.keymap.ui();
    assert_eq!(
        ui.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Function(9))),
        None
    );
    assert_eq!(
        ui.lookup(Owner::Completion, KeyStroke::plain(KeyCode::Function(8))),
        Some(Action::Accept)
    );
    // The internal member that holds them can't be written.
    let config: crate::config::Config =
        serde_yaml::from_str("keys: {control-tables: {completion: {F9: accept}}}").unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
    assert_eq!(
        compiled
            .keymap
            .ui()
            .lookup(Owner::Completion, KeyStroke::plain(KeyCode::Function(9))),
        None
    );
}

#[test]
fn a_leader_that_breaks_a_control_s_rule_leaves_out_that_table_s_entry_with_advice() {
    let variables = crate::keymap::variables::Variables::fallback()
        .layer(&[("Leader".into(), "F12 F11".into())], true)
        .0;
    let compiled = compile(None, &variables).expect("no conflict");
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(
        compiled.advice,
        [
            "Leader in control table plugin-manager-actions would be F12 F11: this control does not take sequences or several steps; the entry was left out. Write Leader: null in key-tables.plugin-manager-actions.bind to leave it out yourself, or bind another key there",
            "Leader in control table native-preview would be F12 F11: this control reads one key and runs one action per entry: the desktop window reads its keys itself; the entry was left out. Write Leader: null in key-tables.native-preview.bind to leave it out yourself, or bind another key there",
        ]
    );
    let keys = [
        KeyStroke::plain(KeyCode::Function(12)),
        KeyStroke::plain(KeyCode::Function(11)),
    ];
    // Everywhere else the leader of two keys cancels.
    assert!(matches!(
        compiled
            .bindings
            .resolve(Owner::ContextActions, &keys, Conditions::ALL),
        Resolution::Bound(binding) if binding.action == Some(Action::Cancel)
    ));
    // The person's own entry for those keys in that table silences it.
    let section: serde_yaml::Value = serde_yaml::from_str(
        "plugin-manager-actions: {Leader: null}\nnative-preview: {Leader: null}",
    )
    .unwrap();
    let compiled = compile(Some(&section), &variables).expect("no conflict");
    assert!(compiled.advice.is_empty(), "{:?}", compiled.advice);
    // One that was itself refused says nothing: the advice stays.
    let section: serde_yaml::Value =
        serde_yaml::from_str("plugin-manager-actions: {'F12 F11': cancel}").unwrap();
    let compiled = compile(Some(&section), &variables).expect("no conflict");
    assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
    assert!(
        compiled
            .advice
            .iter()
            .any(|line| line.starts_with("Leader in control table plugin-manager-actions")),
        "{:?}",
        compiled.advice
    );
}

/// A choice key stays a choice through a variable of the person's: only a
/// built-in entry spelled with a variable, the leader's, stands on one.
#[test]
fn a_person_s_variable_cannot_put_an_entry_on_a_choice_key() {
    let (map, errors) = configured_with("context-actions: {Pick: accept}", "variables: {Pick: a}");
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("key-tables.context-actions.bind.Pick: "),
        "{errors:?}"
    );
    assert!(errors[0].contains("choice or input"), "{errors:?}");
    assert_ne!(
        map.lookup(Owner::ContextActions, KeyStroke::char('a')),
        Some(Action::Accept)
    );
    // A moved leader is the built-in entry, and still cancels on one.
    let map = with_leader(KeyStroke::char('q'));
    assert_eq!(
        map.lookup(Owner::ContextActions, KeyStroke::char('q')),
        Some(Action::Cancel)
    );
}

/// A table holding only a title keeps it, and an export writes it.
#[test]
fn a_table_with_only_a_title_keeps_it() {
    let (map, errors) = configured("context-review: {g: {menu: Go}}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        map.title(Owner::ContextReview, &[KeyStroke::char('g')]),
        Some("Go")
    );
    let exported = map.export();
    assert_eq!(exported.len(), 1, "{exported:?}");
    assert_eq!(exported[0].0, "context-review");
}

/// A person's entry in a parent table that a built-in entry of a table
/// inheriting it decides otherwise is reported once, naming those tables.
#[test]
fn an_entry_a_child_table_hides_is_advised_once() {
    let config: crate::config::Config =
        serde_yaml::from_str("key-tables: {prompt: {bind: {Tab: accept}}}").unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let hidden = compiled
        .advice
        .iter()
        .filter(|line| line.starts_with("key-tables.prompt.bind.Tab: "))
        .collect::<Vec<_>>();
    assert_eq!(hidden.len(), 1, "{:?}", compiled.advice);
    assert!(hidden[0].contains("picker"), "{hidden:?}");
    // Where the child agrees, nothing is said.
    let config: crate::config::Config =
        serde_yaml::from_str("key-tables: {menu: {bind: {F5: cancel}}}").unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.advice.is_empty(), "{:?}", compiled.advice);
}

/// The document preview keeps the source's leader and window key, wherever
/// they are.
#[test]
fn the_preview_keeps_the_leader_and_the_window_key_open() {
    let map = Bindings::default();
    for key in [
        KeyStroke::char(' '),
        KeyStroke::ctrl('w'),
        KeyStroke::char(':'),
    ] {
        assert_eq!(
            map.lookup(Owner::NativePreview, key),
            Some(Action::KeepOpenAndContinue),
            "{key:?}"
        );
    }
    let map = with_leader(KeyStroke::plain(KeyCode::Function(12)));
    assert_eq!(
        map.lookup(
            Owner::NativePreview,
            KeyStroke::plain(KeyCode::Function(12))
        ),
        Some(Action::KeepOpenAndContinue)
    );
    assert_eq!(map.lookup(Owner::NativePreview, KeyStroke::char(' ')), None);
}

/// An editing table or a buffer type that names a control table is told
/// that the name is one.
#[test]
fn a_mode_naming_a_control_table_is_told_what_it_is() {
    for (source, says) in [
        (
            "key-tables: {mine: {inherits: prompt}}",
            "key-tables.mine.inherits names control table \"prompt\"",
        ),
        (
            "key-tables: {mine: {use-bindings: [menu]}}",
            "key-tables.mine.use-bindings names control table \"menu\"",
        ),
        (
            "buffer-types: {text: {normal: picker}}",
            "buffer-types.text.normal names control table \"picker\"",
        ),
    ] {
        let config: crate::config::Config = serde_yaml::from_str(source).unwrap();
        let compiled = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert!(
            compiled.errors.iter().any(|error| error.contains(says)),
            "{source}: {:?}",
            compiled.errors
        );
    }
}

/// On one of the document preview's own keys the leader's entry there, which
/// only keeps the preview open, is left out with advice, and the leader
/// stays: it decides nothing there for a conflict to be about.
#[test]
fn a_leader_on_a_preview_key_leaves_out_the_preview_entry_and_stays() {
    for (spelling, key, action) in [
        (
            "Ctrl-Down",
            KeyStroke::new(KeyCode::Down, Modifiers::CONTROL),
            Action::ForwardPane,
        ),
        ("Ctrl-h", KeyStroke::ctrl('h'), Action::ForwardPane),
        ("Esc", KeyStroke::plain(KeyCode::Escape), Action::Back),
        ("Ctrl-c", KeyStroke::ctrl('c'), Action::Copy),
    ] {
        let variables = crate::keymap::variables::Variables::fallback()
            .layer(&[("Leader".into(), spelling.into())], true)
            .0;
        let compiled = compile(None, &variables).expect("the leader stays");
        assert!(
            compiled.errors.is_empty(),
            "{spelling}: {:?}",
            compiled.errors
        );
        let line = format!(
            "Leader in control table native-preview would be {spelling}: {spelling} runs {} there and Leader runs keep-open-and-continue; the entry was left out.",
            action.name()
        );
        assert!(
            compiled
                .advice
                .iter()
                .any(|advice| advice.starts_with(&line)),
            "{spelling}: {:?}",
            compiled.advice
        );
        assert_eq!(
            compiled.bindings.lookup(Owner::NativePreview, key),
            Some(action),
            "{spelling}"
        );
        // Everywhere else the leader is the leader.
        assert_eq!(
            compiled.bindings.lookup(Owner::ContextActions, key),
            Some(Action::Cancel),
            "{spelling}"
        );
        // The person's own entry for those keys in that table silences it.
        let section: serde_yaml::Value =
            serde_yaml::from_str("native-preview: {Leader: null}").unwrap();
        let compiled = compile(Some(&section), &variables).expect("the leader stays");
        assert!(
            !compiled
                .advice
                .iter()
                .any(|advice| advice.starts_with("Leader in control table native-preview")),
            "{spelling}: {:?}",
            compiled.advice
        );
    }
}

/// `when: persistent-session` belongs to the typing tables; a control table
/// refuses it, and any other condition but `input-empty`.
#[test]
fn a_control_table_takes_only_input_empty() {
    for when in ["persistent-session", "no-such"] {
        let (_, errors) = configured(&format!(
            "picker: {{F5: {{steps: [cancel], when: {when}}}}}"
        ));
        assert_eq!(errors.len(), 1, "{when}: {errors:?}");
        assert!(
            errors[0].ends_with("in a control table, when takes input-empty"),
            "{errors:?}"
        );
    }
    let (_, errors) = configured("picker: {F5: {steps: [cancel], when: input-empty}}");
    assert!(errors.is_empty(), "{errors:?}");
}
