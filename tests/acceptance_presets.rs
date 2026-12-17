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
    let mut editor = HeadlessEditor::configured_in(root.path(), config).unwrap();
    assert!(
        editor.key_configuration_errors().is_empty(),
        "{:?}",
        editor.key_configuration_errors()
    );
    editor
        .apply_transaction(Transaction::insert(0, text))
        .unwrap();
    editor.set_active_selection(Selection::point(0));
    editor.snapshot(100, 30);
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
        "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal: {bind: {F6: cut-selection}}\n",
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
        assert_eq!(
            e.active_text(),
            expected,
            "{keys}: {} selection {:?}",
            e.status(),
            e.active_selection()
        );
        assert_eq!(e.mode_display_name(), "NORMAL");
    }
}

#[test]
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

#[test]
fn linewise_modes_keep_reversible_endpoints_empty_rows_and_counts() {
    for (source, start, keys, expected) in [
        ("first\nsecond\nthird\n", 6, "V k j d", "first\nthird\n"),
        ("first\n\nthird\n", 0, "V j d", "third\n"),
        ("\nsecond\nthird\n", 0, "V j k d", "second\nthird\n"),
        ("one\ntwo\nthree\nfour\n", 0, "V 2 j d", "four\n"),
        ("one\ntwo\nthree\nfour\nfive\n", 0, "V j d .", "five\n"),
        ("one\ntwo\nthree\n", 0, "V j y", "one\ntwo\nthree\n"),
    ] {
        let (_root, mut e) = editor(VIM, source);
        e.set_active_selection(Selection::point(start));
        press(&mut e, keys);
        assert_eq!(e.active_text(), expected, "{keys}: {}", e.status());
        assert_eq!(e.mode_display_name(), "NORMAL");
    }
}

#[test]
fn visual_word_change_and_insert_are_one_repeat_unit() {
    let (_root, mut e) = editor(VIM, "one two three four\n");
    press(&mut e, "v w c X Esc");
    let before = e.active_text();
    let (_other_root, mut explicit) = editor(VIM, &before);
    explicit.set_active_selection(e.active_selection());
    press(&mut explicit, "v w c X Esc");
    press(&mut e, ".");
    assert_eq!(e.active_text(), explicit.active_text());
    e.undo().unwrap();
    assert_eq!(e.active_text(), before);
}

#[test]
fn extent_property_inherits_exports_and_keeps_runyte_defaults() {
    let config: Config = serde_yaml::from_str(VIM).unwrap();
    let compiled = runyte::keymap::configured::compile_configuration(
        &config,
        runyte::keymap::default_keymap(),
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let exported = runyte::keymap::export::yaml(&compiled.keymap).unwrap();
    assert!(exported.contains("selection-extent: linewise"));
    assert!(exported.contains("preset: null"));
    let reloaded: Config = serde_yaml::from_str(&exported).unwrap();
    let reloaded = runyte::keymap::configured::compile_configuration(
        &reloaded,
        runyte::keymap::default_keymap(),
    );
    assert!(reloaded.errors.is_empty(), "{:?}", reloaded.errors);
    assert_eq!(
        exported,
        runyte::keymap::export::yaml(&reloaded.keymap).unwrap()
    );
    assert!(
        !runyte::keymap::export::yaml(runyte::keymap::default_keymap())
            .unwrap()
            .contains("defaults:")
    );
    let (_root, mut e) = editor(
        &format!("editor: {{scratch_markdown: false}}\n{exported}"),
        "first\nsecond\nthird\n",
    );
    press(&mut e, "V j d");
    assert_eq!(e.active_text(), "third\n");
    let inherited = VIM.replace("\r\n", "\n").replace("visual-line: {inherits: visual, selection-extent: linewise, display-name: VISUAL-LINE}", "line-base: {inherits: visual, selection-extent: linewise}\n  visual-line: {inherits: line-base, display-name: VISUAL-LINE}");
    let (_root, mut e) = editor(&inherited, "first\nsecond\nthird\n");
    press(&mut e, "V j d");
    assert_eq!(e.active_text(), "third\n");
    let graph = runyte::keymap::default_keymap().mode_graph().unwrap();
    for name in ["text-normal", "text-select", "text-insert", "text-replace"] {
        assert_eq!(
            graph.selection_extent(graph.id(name).unwrap()),
            runyte::keymap::mode_graph::SelectionExtent::Characterwise
        );
    }
}

#[test]
fn visual_line_snapshot_highlights_rows_and_retains_real_caret() {
    use runyte::snapshot::{SnapshotRow, TextRole, TextRunKind};
    let (_root, mut e) = editor(VIM, "first\nsecond\nthird\n");
    e.set_active_selection(Selection::point(2));
    press(&mut e, "V j");
    let selection = e.active_selection();
    assert_eq!(selection.primary().anchor, 2);
    assert_eq!(selection.primary().head, 8);
    let snapshot = e.snapshot(100, 30);
    for row in &snapshot.panes[0].rows {
        let SnapshotRow::Text(row) = row else {
            continue;
        };
        if row.document_row > 2 {
            continue;
        }
        for run in &row.runs {
            if let TextRunKind::Text { role, .. } = run.kind {
                if row.document_row < 2 {
                    assert!(
                        matches!(role, TextRole::PrimarySelected | TextRole::PrimaryCaret),
                        "{} {:?}",
                        row.document_row,
                        run
                    );
                    if role == TextRole::PrimaryCaret {
                        assert_eq!(run.text, "c");
                    }
                } else {
                    assert_eq!(role, TextRole::Plain);
                }
            }
        }
    }
    assert_eq!(e.active_selection(), selection);
}

#[test]
fn visual_line_object_selection_keeps_display_and_operation_consistent() {
    use runyte::snapshot::{SnapshotRow, TextRole, TextRunKind};
    let (_root, mut e) = editor(VIM, "first word\nsecond\n");
    press(&mut e, "V i w");
    assert!(e.active_selection().is_linewise());
    let snapshot = e.snapshot(100, 30);
    let row = snapshot.panes[0]
        .rows
        .iter()
        .find_map(|row| match row {
            SnapshotRow::Text(row) if row.document_row == 0 => Some(row),
            _ => None,
        })
        .unwrap();
    assert!(row.runs.iter().all(|run| !matches!(
        run.kind,
        TextRunKind::Text {
            role: TextRole::Plain,
            ..
        }
    )));
    press(&mut e, "d");
    assert_eq!(e.active_text(), "second\n");
}

#[test]
fn runyte_selecting_motion_delete_and_line_selection_repeat_stay_unchanged() {
    let (_root, mut e) = editor(
        "editor: {scratch_markdown: false}\n",
        "one two three\nnext\n",
    );
    press(&mut e, "w d .");
    assert_eq!(e.active_text(), "wo three\nnext\n");
    let before = e.active_text();
    let (_other_root, mut explicit) = editor("editor: {scratch_markdown: false}\n", &before);
    explicit.set_active_selection(e.active_selection());
    press(&mut explicit, "x d");
    press(&mut e, "x .");
    assert_eq!(e.active_text(), explicit.active_text());
}

#[test]
fn visual_line_replacement_projects_character_register_and_overlapping_ranges() {
    use runyte::selection::Range;
    let yaml = VIM.replace("\r\n", "\n").replace("    display-name: VISUAL\n    bind:\n", "    display-name: VISUAL\n    bind:\n      F6: [replace-with-register, {action: mode-enter, arg: vim-normal}, selection-collapse]\n");
    for ranges in [
        vec![Range::point(9)],
        vec![Range::new(7, 11), Range::new(13, 15)],
    ] {
        let (_root, mut e) = editor(&yaml, "X tail\naaa\nbbb\nccc\n");
        press(&mut e, "y w");
        e.set_active_selection(Selection::new(ranges.clone(), 0));
        press(&mut e, "V F6");
        assert_eq!(
            e.active_text(),
            if ranges.len() == 1 {
                "X tail\nX \nbbb\nccc\n"
            } else {
                "X tail\nX \n"
            }
        );
        e.undo().unwrap();
        assert_eq!(e.active_text(), "X tail\naaa\nbbb\nccc\n");
    }
}

#[test]
fn linewise_mode_character_register_paste_variants_use_row_boundaries() {
    for (action, expected) in [
        ("paste-before", "X tail\nX abc\n"),
        ("paste-after", "X tail\nabcX \n"),
        ("paste-after-or-replace", "X tail\nX \n"),
    ] {
        let yaml = VIM.replace("\r\n", "\n").replace("    display-name: VISUAL\n    bind:\n", &format!("    display-name: VISUAL\n    bind:\n      F6: [{action}, {{action: mode-enter, arg: vim-normal}}, selection-collapse]\n"))
            .replace("visual-line: {inherits: visual,", "visual-line: {inherits: visual, motions: move,");
        let (_root, mut e) = editor(&yaml, "X tail\nabc\n");
        press(&mut e, "y w");
        e.set_active_selection(Selection::point(8));
        press(&mut e, "V F6");
        assert_eq!(e.active_text(), expected, "{action}");
    }
}

#[test]
fn visual_line_change_on_empty_row_retains_separator() {
    for source in ["\nsecond\n", "\r\nsecond\r\n"] {
        let (_root, mut e) = editor(VIM, source);
        press(&mut e, "V c X Esc");
        assert_eq!(e.active_text(), format!("X{source}"));
    }
}
