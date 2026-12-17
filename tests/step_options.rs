// SPDX-License-Identifier: MPL-2.0
use runyte::{
    command::{Mode, discovery},
    config::Config,
    keymap::{BindingScope, KeySequence, Lookup, configured, default_keymap},
};

#[test]
fn invalid_step_options_roll_back_only_the_bad_binding() {
    for step in [
        "{action: move-right, count: 0}",
        "{action: move-right, count: -1}",
        "{action: move-right, count: 1000000}",
        "{action: move-right, count: '2'}",
        "{action: move-right, count: true}",
        "{action: move-right, count: null}",
        "{action: yank, count: 2}",
        "{action: move-right, register: a}",
        "{action: yank, register: 1}",
        "{action: yank, register: ''}",
        "{action: yank, register: ab}",
        "{action: yank, register: null}",
        "{action: yank, extend: true}",
        "{action: yank, exclusive: true}",
        "{action: move-right, exclusive: backward}",
        "{action: repeat-find, exclusive: sideways}",
        "{action: move-right, exclusive: null}",
        "{action: move-right, exclusive: 'true'}",
        "{if: {mode: normal}, then: [yank], else: [], exclusive: true}",
        "{action: move-right, extend: 'true'}",
        "{action: move-right, extend: null}",
        "{if: {mode: normal}, then: [yank], else: [], count: 1}",
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: {step}, F7: yank}}}}}}"
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{step}: {:?}", compiled.errors);
        assert!(matches!(
            compiled
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F7").unwrap()),
            Lookup::Exact(_)
        ));
        assert!(matches!(
            compiled
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()),
            Lookup::NoMatch
        ));
    }
}

#[test]
fn discovery_and_copy_preserve_all_step_options() {
    let section: Config = serde_yaml::from_str("key-tables: {text-normal: {bind: {F6: [{action: move-right, count: 3, extend: true}, {action: yank, register: λ}, {action: paste-after, count: none, register: none}, {action: move-left, count: inherit, extend: false}, {action: yank, register: inherit}]}}}").unwrap();
    let compiled = configured::compile_configuration(&section, default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let key = KeySequence::parse("F6").unwrap();
    let Lookup::Exact(binding) = compiled.keymap.lookup(Mode::Normal, &key) else {
        panic!()
    };
    let description = discovery::binding_steps(binding, BindingScope::Global);
    for field in [
        "count: 3",
        "count: none",
        "count: inherit",
        "register: λ",
        "register: none",
        "register: inherit",
        "extend: true",
        "extend: false",
    ] {
        assert!(description.contains(field), "{field}: {description}");
    }
    let yaml =
        discovery::binding_yaml(binding, Mode::Normal, Some(&section), &compiled.keymap).unwrap();
    let value: Config = serde_yaml::from_str(&yaml).unwrap();
    let copied = configured::compile_configuration(&value, default_keymap());
    assert!(copied.errors.is_empty(), "{:?}", copied.errors);
    let Lookup::Exact(copy) = copied.keymap.lookup(Mode::Normal, &key) else {
        panic!()
    };
    assert_eq!(binding.program, copy.program);
}

#[test]
fn mode_flow_uses_fixed_none_and_consumed_count_paths() {
    for (steps, valid) in [
        (
            "[{action: mode-enter, arg: select, temporary: true}, {action: move-file-end, count: 1}, {if: {mode: normal}, then: [insert-newline], else: [yank]}]",
            true,
        ),
        (
            "[{action: mode-enter, arg: select, temporary: true}, {action: move-file-end, count: none}, {if: {mode: normal}, then: [insert-newline], else: [yank]}]",
            false,
        ),
        (
            "[{action: mode-enter, arg: select, temporary: true}, move-right, move-file-end, {if: {mode: normal}, then: [insert-newline], else: [yank]}]",
            false,
        ),
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables:\n  text-normal:\n    bind:\n      F6: {steps}\n"
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert_eq!(
            compiled.errors.is_empty(),
            valid,
            "{steps}: {:?}",
            compiled.errors
        );
    }
}

#[test]
fn inherited_count_presence_stays_correlated_across_mode_conditions() {
    let config: Config = serde_yaml::from_str("key-tables:\n  text-normal:\n    bind:\n      F6:\n        - {action: mode-enter, arg: select, temporary: true}\n        - {action: move-file-end, count: inherit}\n        - if: {mode: normal}\n          then:\n            - {action: mode-enter, arg: select, temporary: true}\n            - {action: move-file-end, count: inherit}\n            - {if: {mode: select}, then: [insert-newline], else: []}\n          else: []\n").unwrap();
    let compiled = configured::compile_configuration(&config, default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
}

#[test]
fn tree_motion_options_are_rejected_in_the_reachable_view() {
    for steps in [
        "{action: goto-window-bottom, extend: true}",
        "{action: view-page-down-half, extend: false}",
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables:\n  directory-tree-normal:\n    bind:\n      F6: {steps}\n"
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert!(
            compiled.errors.iter().any(|error| error.contains("extend")),
            "{:?}",
            compiled.errors
        );
    }
}

#[test]
fn condition_copy_roundtrip_preserves_exact_buffer_type_and_all_predicates() {
    let section: Config = serde_yaml::from_str("key-tables: {text-normal: {bind: {F6: [{if: {buffer-type: text}, then: [{if: selection-has-text, then: [yank], else: []}], else: []}, {if: multiple-selections, then: [yank], else: []}, {if: selection-linewise, then: [yank], else: []}, {if: register-empty, then: [yank], else: []}, {if: read-only, then: [yank], else: []}]}}}").unwrap();
    let compiled = configured::compile_configuration(&section, default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let key = KeySequence::parse("F6").unwrap();
    let Lookup::Exact(binding) = compiled.keymap.lookup(Mode::Normal, &key) else {
        panic!()
    };
    let yaml =
        discovery::binding_yaml(binding, Mode::Normal, Some(&section), &compiled.keymap).unwrap();
    let value: Config = serde_yaml::from_str(&yaml).unwrap();
    let copied = configured::compile_configuration(&value, default_keymap());
    assert!(copied.errors.is_empty(), "{:?}", copied.errors);
    let Lookup::Exact(copy) = copied.keymap.lookup(Mode::Normal, &key) else {
        panic!()
    };
    assert_eq!(binding.program, copy.program);
}

#[test]
fn exclusive_motion_options_round_trip_and_reject_nontext_selections() {
    let source = "key-tables: {custom: {inherits: text-normal, bind: {F6: [{action: move-right, exclusive: true, extend: true}, {action: move-left, exclusive: false, extend: false}, {action: repeat-find, exclusive: backward}]}}}\nbuffer-types: {text: {normal: custom, select: text-select, insert: text-insert, replace: text-replace}}";
    let config: Config = serde_yaml::from_str(source).unwrap();
    let compiled = configured::compile_configuration(&config, default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let key = KeySequence::parse("F6").unwrap();
    let Lookup::Exact(binding) = compiled.keymap.lookup(Mode::Normal, &key) else {
        panic!()
    };
    let description = discovery::binding_steps(binding, BindingScope::Global);
    assert!(description.contains("exclusive: true"));
    assert!(description.contains("exclusive: false"));
    assert!(description.contains("exclusive: backward"));
    let exported = runyte::keymap::export::yaml(&compiled.keymap).unwrap();
    let reloaded: Config = serde_yaml::from_str(&exported).unwrap();
    let roundtrip = configured::compile_configuration(&reloaded, default_keymap());
    assert!(roundtrip.errors.is_empty(), "{:?}", roundtrip.errors);
    let Lookup::Exact(copy) = roundtrip.keymap.lookup(Mode::Normal, &key) else {
        panic!()
    };
    assert_eq!(binding.program, copy.program);
    for scope in ["media-normal", "terminal-normal", "directory-tree-normal"] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{{scope}: {{bind: {{F6: {{action: move-right, exclusive: true}}}}}}}}"
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert!(
            compiled
                .errors
                .iter()
                .any(|error| error.contains("exclusive")),
            "{scope}: {:?}",
            compiled.errors
        );
    }
}

#[test]
fn exclusive_motion_ranges_counts_words_and_step_lifetime() {
    use runyte::{
        headless::HeadlessEditor,
        input::InputEvent,
        selection::{Range, Selection},
        test_support::OwnedTempDir,
        text::Transaction,
    };
    for (steps, text, heads, expected) in [
        (
            "[{action: move-left, count: 3, extend: true, exclusive: true}, cut-selection]",
            "abcdef\n",
            vec![4],
            "aef\n",
        ),
        (
            "[{action: move-word-forward, extend: true, exclusive: true}, cut-selection]",
            "one two\n",
            vec![0],
            "two\n",
        ),
        // Out of words, an exclusive word motion ends past the last
        // character, so the operand takes it and keeps the final line break.
        (
            "[{action: move-word-forward, extend: true, exclusive: true}, cut-selection]",
            "one two\n",
            vec![4],
            "one \n",
        ),
        (
            "[{action: move-long-word-forward, extend: true, exclusive: true}, cut-selection]",
            "one two",
            vec![4],
            "one ",
        ),
        // The Vim preset's word motions that stop on empty rows end the same
        // way, and an operand that ends at a later row's first column ends
        // with the previous row, linewise from indentation.
        (
            "[{action: move-word-or-empty-row-forward, extend: true, exclusive: true}, cut-selection]",
            "one two\n",
            vec![4],
            "one \n",
        ),
        (
            "[{action: move-word-or-empty-row-forward, extend: true, exclusive: true}, cut-selection]",
            "one\n\ntwo\n",
            vec![0],
            "\ntwo\n",
        ),
        (
            "[{action: move-long-word-or-empty-row-forward, extend: true, exclusive: true}, cut-selection]",
            "x one\n\ntwo\n",
            vec![2],
            "x \n\ntwo\n",
        ),
        (
            "[{action: move-long-word-or-empty-row-backward, extend: true, exclusive: true}, cut-selection]",
            "a-b\n\nc\n",
            vec![5],
            "a-b\nc\n",
        ),
        (
            "[{action: move-word-or-empty-row-backward, count: 2, extend: true, exclusive: true}, cut-selection]",
            "x a\n\nb\n",
            vec![5],
            "x \nb\n",
        ),
        // The word end scan stops on the combining mark; the destination is
        // the whole `e\u{301}` a caret `e` lands on, so the operand ends
        // before it rather than splitting it.
        (
            "[{action: move-word-end, extend: true, exclusive: true}, cut-selection]",
            "ae\u{301} b\n",
            vec![0],
            "e\u{301} b\n",
        ),
        // The Vim preset's word end reads words as Vim does, so it stops on
        // a vertical tab and keeps a form feed inside a WORD; out of words, it
        // ends past the last character.
        (
            "[{action: move-word-end-forward, extend: true, exclusive: true}, cut-selection]",
            "ab\u{b}cd\n",
            vec![1],
            "a\u{b}cd\n",
        ),
        (
            "[{action: move-long-word-end-forward, extend: true, exclusive: true}, cut-selection]",
            "x a\u{c}b\n",
            vec![2],
            "x b\n",
        ),
        (
            "[{action: move-word-end-forward, extend: true, exclusive: true}, cut-selection]",
            "one two\n",
            vec![6],
            "one tw\n",
        ),
        (
            "[{action: move-word-end-forward, extend: true, exclusive: true}, cut-selection]",
            "ae\u{301} b\n",
            vec![0],
            "e\u{301} b\n",
        ),
        // The motions that stay on their line end past its last character, and
        // one that cannot move leaves an empty range.
        (
            "[{action: move-right-on-line, extend: true, exclusive: true}, cut-selection]",
            "ab\ncd\n",
            vec![1],
            "a\ncd\n",
        ),
        (
            "[{action: move-left-on-line, extend: true, exclusive: true}, cut-selection]",
            "ab\ncd\n",
            vec![3],
            "ab\ncd\n",
        ),
        (
            "[{action: move-left-on-line, extend: true, exclusive: true}, cut-selection]",
            "ab\ncd\n",
            vec![3, 4],
            "ab\nd\n",
        ),
        (
            "[{action: move-right-on-line, extend: true, exclusive: true}, cut-selection]",
            "\nab\n",
            vec![0],
            "\nab\n",
        ),
        // A later ordinary motion restores inclusive endpoints.
        (
            "[{action: move-left-on-line, extend: true, exclusive: true}, {action: move-right, extend: true}, cut-selection]",
            "ab\ncde\n",
            vec![3],
            "ab\ne\n",
        ),
        (
            "[{action: move-left, extend: true, exclusive: true}, cut-selection]",
            "abcd\n",
            vec![0, 3],
            "abd\n",
        ),
        (
            "[{action: move-right, extend: true, exclusive: false}, cut-selection]",
            "abcd\n",
            vec![0],
            "cd\n",
        ),
        (
            "[{action: move-left, extend: true, exclusive: true}, {action: move-right, extend: true}, cut-selection]",
            "abcd\n",
            vec![2],
            "abd\n",
        ),
        (
            "[{action: move-right, extend: false, exclusive: true}, cut-selection]",
            "abcd\n",
            vec![0],
            "acd\n",
        ),
        (
            "[{action: move-right, extend: true, exclusive: true}, {action: move-right, exclusive: true}, cut-selection]",
            "abcd\n",
            vec![0],
            "abd\n",
        ),
    ] {
        let config: Config = serde_yaml::from_str(&format!("editor: {{scratch_markdown: false}}\nkey-tables:\n  custom:\n    inherits: text-normal\n    bind:\n      F6: {steps}\nbuffer-types: {{text: {{normal: custom, select: text-select, insert: text-insert, replace: text-replace}}}}" )).unwrap();
        let root = OwnedTempDir::new().unwrap();
        let mut editor = HeadlessEditor::configured_in(root.path(), config).unwrap();
        assert!(
            editor.key_configuration_errors().is_empty(),
            "{:?}",
            editor.key_configuration_errors()
        );
        editor
            .apply_transaction(Transaction::insert(0, text))
            .unwrap();
        editor.set_active_selection(Selection::new(
            heads.into_iter().map(Range::point).collect(),
            0,
        ));
        editor
            .handle_input(InputEvent::Key(
                KeySequence::parse("F6").unwrap().as_slice()[0],
            ))
            .unwrap();
        assert_eq!(editor.active_text(), expected, "{steps}");
    }
}
