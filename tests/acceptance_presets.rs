// SPDX-License-Identifier: MPL-2.0

use runyte::{
    config::Config, headless::HeadlessEditor, input::InputEvent, keymap::KeySequence,
    selection::Selection, text::Transaction,
};

use runyte::test_support::OwnedTempDir;

const VIM: &str = include_str!("fixtures/keymap/vim-acceptance.yaml");
const NO_SELECT: &str = include_str!("fixtures/keymap/no-select-acceptance.yaml");

fn editor(yaml: &str, text: &str) -> (OwnedTempDir, HeadlessEditor) {
    let root = OwnedTempDir::new().unwrap();
    let config: Config = serde_yaml::from_str(yaml).unwrap();
    let compiled = runyte::keymap::configured::compile_configuration(
        &config,
        runyte::keymap::default_keymap(),
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut editor = HeadlessEditor::configured_in(root.path(), config).unwrap();
    editor
        .apply_transaction(Transaction::insert(0, text))
        .unwrap();
    editor.set_active_selection(Selection::point(0));
    (root, editor)
}

fn press(editor: &mut HeadlessEditor, keys: &str) {
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        editor.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

#[test]
fn vim_preset_loads_with_custom_editing_role_exits() {
    let (_root, mut e) = editor(VIM, "one two three\n");
    press(&mut e, "d w");
    assert_eq!(e.active_text(), "two three\n");
    assert_eq!(e.mode_display_name(), "NORMAL");
}

#[test]
fn headless_configuration_and_input_use_live_bindings_and_repeat() {
    let (_root, mut e) = editor(
        "editor: {scratch_markdown: false}\nkeys:\n  bind:\n    normal: {F6: cut-selection}\n",
        "abc",
    );
    press(&mut e, "F6");
    assert_eq!(e.active_text(), "bc");
    press(&mut e, ".");
    assert_eq!(e.active_text(), "c");
}

#[test]
fn no_select_preset_loads_without_a_select_role() {
    let (_root, mut e) = editor(NO_SELECT, "one two three\n");
    press(&mut e, "L L d");
    assert_eq!(e.active_text(), " two three\n");
    assert_eq!(e.mode_display_name(), "NORMAL");
}

#[test]
fn standalone_preset_without_a_real_exit_is_rejected() {
    let yaml = NO_SELECT.replace("arg: kak-normal", "arg: kak-insert");
    let config: Config = serde_yaml::from_str(&yaml).unwrap();
    let compiled = runyte::keymap::configured::compile_configuration(
        &config,
        runyte::keymap::default_keymap(),
    );
    assert!(
        compiled
            .errors
            .iter()
            .any(|e| e.contains("mode-enter normal in insert")),
        "{:?}",
        compiled.errors
    );
}

#[test]
fn successful_single_character_object_completes_operator() {
    for (source, keys, expected) in [("a b", "d i w", " b"), ("(a) b", "l c i ( X Esc", "(X) b")] {
        let (_root, mut e) = editor(VIM, source);
        press(&mut e, keys);
        assert_eq!(e.active_text(), expected, "{keys}: {}", e.status());
        assert_eq!(e.mode_display_name(), "NORMAL");
    }
}

#[test]
#[ignore = "7d gap 3: Visual-line motions lose extent; mode property decision pending"]
fn visual_line_vertical_motion_retains_whole_lines_and_reverses() {
    for (keys, expected) in [("V j d", "third\n"), ("V j k d", "second\nthird\n")] {
        let (_root, mut e) = editor(VIM, "first\nsecond\nthird\n");
        press(&mut e, keys);
        assert_eq!(e.active_text(), expected, "{keys}: {}", e.status());
    }
}

#[test]
fn failed_objects_and_boundary_motions_do_not_run_operator_hooks() {
    for keys in ["d i (", "d h"] {
        let (_root, mut e) = editor(VIM, "abc");
        press(&mut e, keys);
        assert_eq!(e.active_text(), "abc");
        assert_eq!(e.mode_display_name(), "delete-pending");
        press(&mut e, "Esc");
        assert_eq!(e.mode_display_name(), "NORMAL");
    }
}

#[test]
fn operators_motions_objects_doubled_and_repeat_are_configuration() {
    let cases = [
        ("one two three\n", "d w", "two three\n"),
        ("one two\nnext\n", "d $", "\nnext\n"),
        ("one two\n", "d i w", " two\n"),
        ("one\n\ntwo\n", "d a p", "two\n"),
        ("one\ntwo\nthree\n", "V d", "two\nthree\n"),
        ("one\ntwo\nthree\n", "V c X Esc", "X\ntwo\nthree\n"),
        ("one\ntwo\n", "V >", "  one\ntwo\n"),
        ("    one\ntwo\n", "V <", "  one\ntwo\n"),
        ("(inside) tail\n", "c i ( X Esc", "(X) tail\n"),
        ("one two\nnext\n", "c w X Esc", "Xtwo\nnext\n"),
        ("one\ntwo\nthree\n", "d d", "two\nthree\n"),
        ("one\ntwo\nthree\n", "c c X Esc", "X\ntwo\nthree\n"),
        ("one two\nnext\n", "> w", "  one two\nnext\n"),
        ("one two\nnext\n", "> i w", "  one two\nnext\n"),
        ("one\ntwo\n", "> >", "  one\ntwo\n"),
        ("    one two\nnext\n", "< w", "  one two\nnext\n"),
        ("    one two\nnext\n", "< <", "  one two\nnext\n"),
        ("one two three\n", "v l d", "e two three\n"),
        ("one two three\n", "v l c X Esc", "Xe two three\n"),
        ("one two\nnext\n", "v l >", "  one two\nnext\n"),
        ("    one two\nnext\n", "v l <", "  one two\nnext\n"),
    ];
    for (source, keys, expected) in cases {
        let (_root, mut repeated) = editor(VIM, source);
        let (_other_root, mut explicit) = editor(VIM, source);
        press(&mut repeated, keys);
        press(&mut explicit, keys);
        assert_eq!(
            repeated.active_text(),
            expected,
            "{keys}: {}",
            repeated.status()
        );
        assert_eq!(repeated.mode_display_name(), "NORMAL", "{keys}");
        if keys.starts_with("v ") {
            // Visual execution is expressible, but Visual repeat has a separate
            // decision-64 gap regression below.
            continue;
        }
        // Replay at a current selection where the operator can act again;
        // boundary no-ops have their own cancellation regression above.
        let next = usize::from(matches!(keys, "d $" | "d i w"));
        repeated.set_active_selection(Selection::point(next));
        explicit.set_active_selection(Selection::point(next));
        press(&mut repeated, ".");
        press(&mut explicit, keys);
        assert_eq!(
            repeated.active_text(),
            explicit.active_text(),
            "repeat {keys}: {}",
            repeated.status()
        );
        assert_eq!(
            repeated.active_selection(),
            explicit.active_selection(),
            "repeat {keys}"
        );
        assert_eq!(repeated.mode_display_name(), "NORMAL", "repeat {keys}");
        if repeated.active_text() != expected {
            repeated.undo().unwrap();
            assert_eq!(repeated.active_text(), expected, "one undo for {keys}");
        }
    }
}

#[test]
fn operator_and_motion_counts_multiply_and_dot_replaces_leading_count() {
    for keys in ["2 d 3 w", "3 d 2 w", "d 6 w", "6 d w"] {
        let (_root, mut e) = editor(VIM, "one two three four five six seven eight nine ten\n");
        press(&mut e, keys);
        assert_eq!(e.active_text(), "seven eight nine ten\n", "{keys}");
    }
    let (_root, mut e) = editor(VIM, "one two three four five six seven eight nine ten\n");
    press(&mut e, "2 d 3 w 1 .");
    assert_eq!(e.active_text(), "ten\n");
    for keys in ["2 d d", "d 2 d"] {
        let (_root, mut e) = editor(VIM, "one\ntwo\nthree\n");
        press(&mut e, keys);
        assert_eq!(e.active_text(), "three\n", "{keys}");
    }
}

#[test]
fn yank_objects_lines_and_visual_write_register_without_becoming_dot() {
    for (source, keys, copied) in [
        ("one two\n", "y w", "one "),
        ("one two\n", "y i w", "one"),
        ("one\ntwo\n", "y y", "one\n"),
        ("one\ntwo\n", "V y", "one\n"),
        ("one\n\ntwo\n", "y a p", "one\n\n"),
        ("one two\n", "v l y", "on"),
    ] {
        let (_root, mut e) = editor(VIM, source);
        press(&mut e, keys);
        assert_eq!(e.active_text(), source, "{keys}");
        assert_eq!(e.mode_display_name(), "NORMAL");
        e.set_active_selection(Selection::point(0));
        press(&mut e, "P");
        assert_eq!(e.active_text(), format!("{copied}{source}"), "{keys}");
    }
    for keys in ["y w", "y y", "y a p", "v l y"] {
        let (_root, mut e) = editor(VIM, "one two three four\n");
        press(&mut e, "d w");
        press(&mut e, keys);
        e.set_active_selection(Selection::point(0));
        press(&mut e, ".");
        assert_eq!(
            e.active_text(),
            "three four\n",
            "{keys} must not replace dw"
        );
    }
}

#[test]
fn named_register_is_carried_through_operator_and_repeat() {
    let (_root, mut e) = editor(VIM, "one\ntwo\nthree\nfour\n");
    press(&mut e, "\" a d d . \" a P");
    assert_eq!(e.active_text(), "two\nthree\nfour\n");
}

#[test]
fn no_select_motion_overrides_extend_without_mode_transitions() {
    let config: Config = serde_yaml::from_str(NO_SELECT).unwrap();
    let compiled = runyte::keymap::configured::compile_configuration(
        &config,
        runyte::keymap::default_keymap(),
    );
    assert!(
        compiled
            .keymap
            .mode_graph()
            .unwrap()
            .role_mode("text", runyte::keymap::mode_graph::EditingRole::Select)
            .is_none()
    );
    let (_root, mut e) = editor(NO_SELECT, "one two three\n");
    press(&mut e, "W W");
    assert_eq!(e.mode_display_name(), "NORMAL");
    press(&mut e, "d");
    assert_eq!(e.active_text(), "three\n");
    press(&mut e, "i X Esc");
    assert_eq!(e.active_text(), "Xthree\n");
    assert_eq!(e.mode_display_name(), "NORMAL");
}

#[test]
#[ignore = "7d gap 4: decision 64 records only Visual editing key, not its selection gesture"]
fn visual_change_repeats_its_selection_gesture() {
    let (_root, mut e) = editor(VIM, "one two three\n");
    press(&mut e, "v l d .");
    assert_eq!(e.active_text(), "two three\n");
    assert_eq!(e.mode_display_name(), "NORMAL");
}

#[test]
fn change_indent_and_yank_counts_reach_the_operator_motion() {
    let words = "one two three four five six\n";
    let (_root, mut e) = editor(VIM, words);
    press(&mut e, "2 c 2 w X Esc");
    assert_eq!(e.active_text(), "Xfive six\n");
    let (_root, mut e) = editor(VIM, words);
    press(&mut e, "2 y 2 w");
    e.set_active_selection(Selection::point(0));
    press(&mut e, "P");
    assert_eq!(e.active_text(), format!("one two three four {words}"));
    for (source, keys, expected) in [
        ("one\ntwo\nthree\n", "2 > >", "  one\n  two\nthree\n"),
        ("one\ntwo\nthree\n", "> 2 >", "  one\n  two\nthree\n"),
        ("  one\n  two\nthree\n", "2 < <", "one\ntwo\nthree\n"),
        ("  one\n  two\nthree\n", "< 2 <", "one\ntwo\nthree\n"),
    ] {
        let (_root, mut e) = editor(VIM, source);
        press(&mut e, keys);
        assert_eq!(e.active_text(), expected, "{keys}");
    }
}
