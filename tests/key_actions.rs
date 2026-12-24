// SPDX-License-Identifier: MPL-2.0

use runyte::{
    command::{EditorCommand as C, Mode},
    config::Config,
    keymap::{BindingTarget, KeySequence, Lookup, actions, configured, default_keymap, validate},
};

fn compile(source: &str) -> configured::CompiledKeymap {
    let config: Config = serde_yaml::from_str(source).unwrap();
    configured::compile_configuration(&config, default_keymap())
}

#[test]
fn action_bindings_override_after_remapping_and_follow_declared_inheritance() {
    let compiled = compile(
        "keys:\n  variables:\n    Leader: Ctrl-x\n    Git: Leader G\nkey-tables:\n  text-normal:\n    bind:\n      X: select-line-up\n      Git z: [select-all, yank]\n      F7: { action: pipe, arg: sort }\n  text-insert:\n    bind:\n      F8: insert-newline\n  text-replace:\n    bind:\n      F8: insert-other-indent\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    validate::assert_valid(&compiled.keymap);
    for (mode, spelling, target) in [
        (Mode::Normal, "X", C::SelectLineUp),
        (Mode::Select, "X", C::SelectLineUp),
        (Mode::Insert, "F8", C::InsertNewline),
        (Mode::Replace, "F8", C::InsertLiteralTab),
    ] {
        let Lookup::Exact(binding) = compiled
            .keymap
            .lookup(mode, &KeySequence::parse(spelling).unwrap())
        else {
            panic!("missing {spelling}")
        };
        assert_eq!(binding.target, BindingTarget::Editor(target));
    }
    let Lookup::Exact(binding) = compiled
        .keymap
        .lookup(Mode::Normal, &KeySequence::parse("Ctrl-x G z").unwrap())
    else {
        panic!("missing sequence")
    };
    assert_eq!(binding.program.len(), 2);
    assert_eq!(binding.description, "select-all → yank");
}

#[test]
fn action_binding_conflicts_roll_back_without_losing_valid_remaps() {
    let compiled = compile(
        "keys:\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    bind:\n      F1: yank\n      F1 x: select-all\n      F2: [search-workspace, yank]\n      F3: not-an-action\n      F4: insert-newline\n      F5: commit-undo-checkpoint\n      F6: {action: pipe}\n      Leader g: yank\n      F8: yank\n",
    );
    assert!(compiled.errors.len() >= 7, "{:?}", compiled.errors);
    validate::assert_valid(&compiled.keymap);
    assert_eq!(
        compiled
            .keymap
            .variables()
            .get("Leader")
            .unwrap()
            .keys
            .to_string(),
        "Ctrl-x"
    );
    assert!(matches!(
        compiled
            .keymap
            .lookup(Mode::Normal, &KeySequence::parse("F8").unwrap()),
        Lookup::Exact(_)
    ));
    assert!(matches!(
        compiled
            .keymap
            .lookup(Mode::Normal, &KeySequence::parse("F1").unwrap()),
        Lookup::NoMatch
    ));
}

#[test]
fn action_unbinding_and_replacement_remove_stale_aliases() {
    let compiled = compile(
        "key-tables:\n  text-normal:\n    bind:\n      ',': null\n      Space s c: [select-all, yank]\n  text-select:\n    bind:\n      ',': select-all\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    validate::assert_valid(&compiled.keymap);
    assert!(matches!(
        compiled
            .keymap
            .lookup(Mode::Normal, &KeySequence::parse(",").unwrap()),
        Lookup::NoMatch
    ));
    for mode in [Mode::Normal, Mode::Select] {
        let mut hints = runyte::key_hints::KeyHintState::default();
        for key in KeySequence::parse("Space s").unwrap().as_slice() {
            hints.observe(*key, mode, &compiled.keymap);
        }
        let rows = hints.rows(&compiled.keymap, mode);
        let row = rows
            .iter()
            .find(|row| row.sequence == KeySequence::parse("Space s c").unwrap())
            .expect("the configured selection action is discoverable");
        assert!(row.alias.is_none());
    }
}

#[test]
fn action_configuration_rejects_malformed_and_oversized_values_nonfatally() {
    for source in [
        "key-tables: nope",
        "key-tables: {text-normal: {bind: [yank]}}",
        "key-tables: {text-normal: {bind: false}}",
        "key-tables: {text-normal: {bind: {1: yank}}}",
        "key-tables: {text-normal: {bind: {F1: []}}}",
        "key-tables: {text-normal: {bind: {F1: {action: yank, surprise: true}}}}",
        "key-tables: {text-normal: {bind: {'1': yank}}}",
        "key-tables: {text-normal: {bind: {'F1 Esc': yank}}}",
        "key-tables: {text-normal: {bind: {'F1 a b c d e f g h': yank}}}",
        "key-tables: {text-normal: {bind: {F1: {action: pipe, arg: 2}}}}",
    ] {
        let compiled = compile(source);
        assert!(!compiled.errors.is_empty(), "{source}");
        validate::assert_valid(&compiled.keymap);
    }
    let actions = std::iter::repeat_n("yank", 17)
        .collect::<Vec<_>>()
        .join(", ");
    assert!(
        !compile(&format!(
            "key-tables: {{text-normal: {{bind: {{F1: [{actions}]}}}}}}"
        ))
        .errors
        .is_empty()
    );
    let rules = (0..=actions::MAX_BINDINGS)
        .map(|i| format!("      F1 a{i}: yank\n"))
        .collect::<String>();
    assert!(
        compile(&format!("key-tables:\n  text-normal:\n    bind:\n{rules}"))
            .errors
            .iter()
            .any(|error| error.contains(&actions::MAX_BINDINGS.to_string()))
    );
}

#[test]
fn action_configuration_is_order_independent_and_reference_uses_eligibility() {
    let a = compile("key-tables: {text-normal: {bind: {F1: yank, F2: select-all, X: null}}}");
    let b = compile("key-tables: {text-normal: {bind: {X: null, F2: select-all, F1: yank}}}");
    assert_eq!(a.keymap.bindings(), b.keymap.bindings());
    let reference = actions::reference();
    assert!(reference.contains("`extend-line-above`"));
    assert!(reference.contains("`select-line-up`"));
    assert!(reference.contains("`pipe`"));
    assert!(
        !reference
            .split("## Action contracts")
            .next()
            .unwrap()
            .contains("`commit-undo-checkpoint`")
    );
    assert!(actions::editor_modes(C::ListNext).is_empty());
}

#[test]
fn action_binding_hints_keep_sequences_and_teaching_tracks_each_mode() {
    use runyte::key_hints::{KeyHintState, key_hint_description};
    use runyte::keymap::Key;
    let compiled = compile(
        "key-tables:\n  text-normal:\n    bind:\n      F1 a: [select-all, yank]\n      Space e: yank\n      F2: directory-open\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut hints = KeyHintState::default();
    hints.observe(Key::parse("F1").unwrap(), Mode::Normal, &compiled.keymap);
    let rows = hints.rows(&compiled.keymap, Mode::Normal);
    assert_eq!(rows.len(), 1);
    assert!(key_hint_description(&rows[0]).contains("select-all → yank"));
    let prose = runyte::key_spelling::resolve("{binding:Space e}", &compiled.keymap).unwrap();
    assert_eq!(prose.text, "F2");
    let unbound = compile(
        "key-tables:\n  text-normal:\n    bind:\n      Space e: null\n  text-select:\n    bind:\n      Space e: null\n",
    );
    let prose = runyte::key_spelling::resolve("{binding:Space e}", &unbound.keymap).unwrap();
    assert_eq!(prose.text, "[unbound: directory-open]");
}

#[test]
fn action_bindings_preserve_terminal_input_and_its_window_commands() {
    use runyte::keymap::BindingScope;
    let compiled = compile(
        "keys:\n  variables:\n    Window: Ctrl-a\nkey-tables:\n  text-insert:\n    bind:\n      Window h: insert-newline\n      Window F1: insert-newline\n      Window l: null\n      F2: insert-indent\n",
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    validate::assert_valid(&compiled.keymap);
    for (sequence, expected) in [
        ("Ctrl-a h", C::FocusWindowLeft),
        ("Ctrl-a l", C::FocusWindowRight),
    ] {
        let sequence = KeySequence::parse(sequence).unwrap();
        let Lookup::Exact(binding) =
            compiled
                .keymap
                .lookup_in(Mode::Insert, BindingScope::Terminal, &sequence)
        else {
            panic!("missing terminal command")
        };
        assert_eq!(binding.target, BindingTarget::Editor(expected));
        assert!(!binding.configured_actions);
    }
    for sequence in ["Ctrl-a F1", "F2"] {
        let sequence = KeySequence::parse(sequence).unwrap();
        assert!(matches!(
            compiled
                .keymap
                .lookup_in(Mode::Insert, BindingScope::Terminal, &sequence),
            Lookup::NoMatch
        ));
        assert!(matches!(
            compiled.keymap.lookup(Mode::Insert, &sequence),
            Lookup::Exact(_)
        ));
        assert!(
            !compiled
                .keymap
                .bindings_for_scope(Mode::Insert, BindingScope::Terminal)
                .any(|binding| binding.sequence == sequence)
        );
    }
}

#[test]
fn configured_continuation_uses_effects_and_actual_prompt_arguments() {
    for steps in [
        "{action: mode-enter, arg: insert}, move-left",
        "find-next-char, yank",
        "surround-replace, yank",
        "search, yank",
        "pane-focus-right, move-left",
        "show-help, move-file-end",
        "match-bracket, yank",
        "{action: terminal-rename, arg: build}, move-left",
        "{action: path}, move-file-end",
    ] {
        let compiled = compile(&format!(
            "key-tables: {{text-normal: {{bind: {{F8: [{steps}]}}}}}}"
        ));
        assert!(compiled.errors.is_empty(), "{steps}: {:?}", compiled.errors);
    }
    for steps in [
        "search-workspace, yank",
        "goto-word, delete-selection",
        "terminal-rename, move-left",
        "{action: terminal-rename, arg: ''}, move-left",
        "{action: file-picker-path, arg: .}, move-left",
        "{action: pipe, arg: sort}, move-left",
        "macro-replay-default, move-left",
        "macro-replay, move-left",
    ] {
        let compiled = compile(&format!(
            "key-tables: {{text-normal: {{bind: {{F8: [{steps}]}}}}}}"
        ));
        assert!(!compiled.errors.is_empty(), "unexpected admission: {steps}");
    }
}

#[test]
fn typed_steps_reject_legacy_syntax_and_preserve_atomic_rollback() {
    for step in [
        "{command: help, argument: key-actions}",
        "{command: mode-enter, argument: normal}",
        "{command: null}",
        "{action: yank, argument: null}",
        "{pipe: sort}",
    ] {
        let result = compile(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: [select-all, {step}, yank], F7: yank}}}}}}"
        ));
        assert!(
            result
                .errors
                .iter()
                .any(|e| e.contains("{ action: <name>, arg: <argument> }")),
            "{step}: {:?}",
            result.errors
        );
        assert!(matches!(
            result
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()),
            Lookup::NoMatch
        ));
        assert!(matches!(
            result
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F7").unwrap()),
            Lookup::Exact(_)
        ));
    }
}

#[test]
fn typed_steps_keep_types_options_and_scoped_internal_syntax_strict() {
    for step in [
        "{action: yank, then: null}",
        "{action: yank, else: null}",
        "{action: yank, if: null}",
        "{action: help, arg: null}",
        "{action: help, arg: 2}",
        "{action: help, arg: true}",
        "{action: help, arg: []}",
        "{action: null}",
        "{action: 2}",
        "{action: ''}",
        "{action: yank, count: null}",
        "{action: yank, register: null}",
        "{action: yank, extend: false}",
        "{action: yank, temporary: false}",
        "{action: yank, surprise: false}",
        "{action: search, arg: ''}",
    ] {
        for mode in ["text-normal", "directory-normal", "terminal-normal"] {
            let result = compile(&format!("key-tables: {{{mode}: {{bind: {{F6: {step}}}}}}}"));
            assert!(!result.errors.is_empty(), "{mode}: {step}");
            assert_eq!(
                result.keymap.bindings(),
                default_keymap().bindings(),
                "{mode}: {step}"
            );
        }
    }
}

#[test]
fn mapped_actions_preserve_bare_action_and_colon_semantics() {
    for action in ["yank", "select-all", "help"] {
        let bare = compile(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: {action}}}}}}}"
        ));
        let mapped = compile(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: {{action: {action}}}}}}}}}"
        ));
        assert!(mapped.errors.is_empty(), "{:?}", mapped.errors);
        let key = KeySequence::parse("F6").unwrap();
        let (Lookup::Exact(a), Lookup::Exact(b)) = (
            bare.keymap.lookup(Mode::Normal, &key),
            mapped.keymap.lookup(Mode::Normal, &key),
        ) else {
            panic!()
        };
        assert_eq!(a.program, b.program);
    }
}
