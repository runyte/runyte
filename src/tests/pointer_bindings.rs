// SPDX-License-Identifier: MPL-2.0
use super::*;

fn compiled(source: &str) -> (PaneGestures, Vec<String>) {
    let value = serde_yaml::from_str(source).unwrap();
    let mut errors = Vec::new();
    (compile(Some(&value), &mut errors), errors)
}

#[test]
fn a_bad_entry_is_left_out_and_does_not_affect_keyboard() {
    for source in [
        "{pane: {Shift-Alt-LeftDrag: pane-move, Alt-Shift-LeftDrag: pane-move}}",
        "{pane: {RightClick: pane-extend}}",
        "{pane: {Any-Shift-LeftDrag: pane-move, Any-Ctrl-LeftDrag: pane-extend}}",
        "{pane: {LeftDrag: [pane-move]}}",
        "{pane: {LeftDrag: select}}",
        "{pane: [LeftDrag]}",
        "{pane: {Ctrl-Foo-LeftDrag: pane-move}}",
        "{unknown: {}}",
        "[]",
    ] {
        let (gestures, errors) = compiled(source);
        assert_eq!(gestures, PaneGestures::default(), "{source}");
        assert_eq!(errors.len(), 1, "{source}");
    }
    let section = serde_yaml::from_str(
        "keys:\n  pointer: {pane-extend: [Alt-LeftDrag]}\nkey-tables: {text-normal: {bind: {F9: move-right}}}",
    )
    .unwrap();
    let result =
        crate::keymap::configured::compile_configuration(&section, crate::keymap::default_keymap());
    assert_eq!(result.errors.len(), 1);
    assert!(matches!(
        result.keymap.lookup(
            crate::command::Mode::Normal,
            &crate::keymap::KeySequence::parse("F9").unwrap()
        ),
        crate::keymap::Lookup::Exact(_)
    ));
}

#[test]
fn modifier_combinations_are_exact_and_non_down_events_are_not_new_gestures() {
    let (gestures, errors) = compiled(
        "{pane: {Alt-LeftDrag: null, Alt-Shift-LeftDrag: null, LeftDrag: pane-move, Super-LeftDrag: pane-move, Ctrl-Alt-LeftDrag: pane-extend}}",
    );
    assert!(errors.is_empty());
    for bits in 0..64 {
        let event = PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: 4,
            row: 9,
            modifiers: Modifiers::from_bits(bits).unwrap(),
        };
        assert_eq!(
            gestures.action(event),
            match bits {
                0 | 8 => Some(PaneAction::Move),
                6 => Some(PaneAction::Extend),
                _ => None,
            }
        );
        for kind in [
            PointerEventKind::Up(PointerButton::Left),
            PointerEventKind::Drag(PointerButton::Left),
            PointerEventKind::Down(PointerButton::Right),
            PointerEventKind::ScrollDown,
        ] {
            assert_eq!(gestures.action(PointerEvent { kind, ..event }), None);
        }
    }
    assert_eq!(gestures.labels(PaneAction::Extend), "Ctrl-Alt-LeftDrag");
    assert_eq!(
        compiled("{pane: {Alt-Shift-LeftDrag: null}}")
            .0
            .labels(PaneAction::Extend),
        "unbound"
    );
}

#[test]
fn pointer_diagnostics_and_help_are_bounded_and_use_effective_bindings() {
    for source in [
        format!("? {}\n: {{}}", "x".repeat(10_000)),
        format!(
            "pane:\n  ? {}LeftDrag\n  : pane-move",
            "Ctrl-".repeat(10_000)
        ),
    ] {
        let (gestures, errors) = compiled(&source);
        assert_eq!(gestures, PaneGestures::default());
        assert!(errors[0].len() < 200, "{}", errors[0]);
    }
    let result = crate::keymap::Keymap::with_pointer_tables(
        "pointer: {pane: {Alt-LeftDrag: null, Alt-Shift-LeftDrag: null, Ctrl-Alt-LeftDrag: pane-extend}}",
    );
    let help = crate::help::render(
        crate::help::HelpTopic::Text,
        crate::command::GrammarKind::Runyte,
        crate::keymap::BindingScope::Global,
        &result.keymap,
        false,
    );
    assert!(help.contains("unbound rearranges panes; Ctrl-Alt-LeftDrag extends"));
    assert!(!help.contains("Shift-Alt-LeftDrag"));
}

#[test]
fn every_button_has_independent_exact_modifiers_and_wire_validation() {
    let (gestures, errors) = compiled(
        "{pane: {Alt-LeftDrag: null, Alt-Shift-LeftDrag: null, Alt-RightDrag: pane-move, Ctrl-MiddleDrag: pane-move, Shift-RightDrag: pane-extend}}",
    );
    assert!(errors.is_empty());
    for (button, mask, action) in [
        (PointerButton::Right, Modifiers::ALT, PaneAction::Move),
        (PointerButton::Middle, Modifiers::CONTROL, PaneAction::Move),
        (PointerButton::Right, Modifiers::SHIFT, PaneAction::Extend),
    ] {
        assert_eq!(
            gestures.action(PointerEvent {
                kind: PointerEventKind::Down(button),
                column: 0,
                row: 0,
                modifiers: mask
            }),
            Some(action)
        );
    }
    assert_eq!(
        gestures.labels(PaneAction::Move),
        "Ctrl-MiddleDrag / Alt-RightDrag"
    );
    assert_eq!(PaneGestures::from_masks(gestures.masks()), Some(gestures));
    for button in 0..3 {
        let mut masks = [0; 6];
        masks[2 * button] = 1 << 63;
        masks[2 * button + 1] = 1 << 63;
        assert!(PaneGestures::from_masks(masks).is_none());
    }
    // A tie leaves out the person's entries for its trigger.
    let (rolled_back, errors) =
        compiled("{pane: {Any-Shift-RightDrag: pane-move, Any-Ctrl-RightDrag: pane-extend}}");
    assert_eq!(rolled_back, PaneGestures::default());
    assert_eq!(errors.len(), 1);
}

#[test]
fn pane_gesture_labels_stay_short() {
    let mut errors = Vec::new();
    let section: serde_yaml::Value =
        serde_yaml::from_str("pane: {Alt-LeftDrag: null, Any-Alt-LeftDrag: pane-move}").unwrap();
    let gestures = compile(Some(&section), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    // Every superset of Alt but the pane-extend gesture: 31 sets, listed six
    // at a time.
    let label = gestures.labels(PaneAction::Move);
    assert!(label.starts_with("Alt-LeftDrag / "), "{label}");
    assert!(label.ends_with(" (and 25 more)"), "{label}");
    let section: serde_yaml::Value = serde_yaml::from_str(
        "pane: {Alt-LeftDrag: null, Alt-Shift-LeftDrag: null, Any-Alt-LeftDrag: pane-move}",
    )
    .unwrap();
    let gestures = compile(Some(&section), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(gestures.labels(PaneAction::Move), "Any-Alt-LeftDrag");
    assert_eq!(gestures.labels(PaneAction::Extend), "unbound");
    assert_eq!(
        PaneGestures::default().labels(PaneAction::Extend),
        "Alt-Shift-LeftDrag"
    );
}
