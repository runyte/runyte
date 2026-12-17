// SPDX-License-Identifier: MPL-2.0
use super::*;

fn configured(source: &str) -> (Bindings, Vec<String>) {
    let mut errors = Vec::new();
    let value = serde_yaml::from_str(source).unwrap();
    (compile(Some(&value), &mut errors), errors)
}

#[test]
fn default_pointer_owners_preserve_all_modifier_combinations() {
    let bindings = Bindings::default();
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        for button in [
            PointerButton::Left,
            PointerButton::Middle,
            PointerButton::Right,
        ] {
            let event = PointerEvent {
                kind: PointerEventKind::Down(button),
                column: 0,
                row: 0,
                modifiers,
            };
            let left = button == PointerButton::Left;
            assert_eq!(
                bindings.press(Action::Select, event),
                left && !modifiers.contains(Modifiers::SHIFT)
            );
            assert_eq!(
                bindings.press(Action::Extend, event),
                left && modifiers.contains(Modifiers::SHIFT)
            );
            for action in [
                Action::Resize,
                Action::TreeResize,
                Action::TreeSelect,
                Action::SessionActivate,
            ] {
                assert_eq!(bindings.press(action, event), left);
            }
            assert_eq!(
                bindings.press(Action::Copy, event),
                button == PointerButton::Right
            );
            assert_eq!(
                bindings.matches(Action::TreeOpen, Trigger::double_click(button), modifiers),
                left
            );
            assert_eq!(
                bindings.press(Action::OpenLink, event),
                left && modifiers
                    == if cfg!(target_os = "macos") {
                        Modifiers::SUPER
                    } else {
                        Modifiers::CONTROL
                    }
            );
        }
        for (kind, action) in [
            (PointerEventKind::ScrollUp, Action::ScrollUp),
            (PointerEventKind::ScrollDown, Action::ScrollDown),
            (PointerEventKind::ScrollLeft, Action::ScrollLeft),
            (PointerEventKind::ScrollRight, Action::ScrollRight),
        ] {
            let event = PointerEvent {
                kind,
                column: 0,
                row: 0,
                modifiers,
            };
            assert_eq!(bindings.wheel(event), Some(action));
            for action in Action::ALL {
                assert!(!bindings.press(action, event));
            }
        }
    }
    assert_eq!(Bindings::from_masks(*bindings.masks()), Some(bindings));
}

#[test]
fn a_bad_entry_is_left_out_without_losing_the_others() {
    let (bindings, errors) = configured(
        "{text: {Ctrl-LeftDrag: fly, Any-RightClick: null, Alt-MiddleClick: copy}, pane: {Alt-Shift-LeftDrag: null, Ctrl-RightDrag: pane-extend}}",
    );
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("unknown action \"fly\""), "{errors:?}");
    assert!(bindings.is_default(Action::Select));
    assert!(bindings.is_default(Action::Extend));
    assert_eq!(bindings.label(Action::Copy), "Alt-MiddleClick");
    assert_eq!(
        bindings
            .pane_gestures()
            .labels(super::super::pointer::PaneAction::Extend),
        "Ctrl-RightDrag"
    );
    let (bindings, errors) = configured(
        "{text: {Any-LeftDrag: null, Any-Shift-LeftDrag: null, LeftDrag: select, Ctrl-LeftDrag: extend, Any-WheelUp: null, Any-WheelDown: null, WheelDown: scroll-up, WheelUp: scroll-down, Ctrl-LeftClick: null, Super-LeftClick: null}}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(bindings.label(Action::Extend), "Ctrl-LeftDrag");
    assert_eq!(bindings.label(Action::OpenLink), "unbound");
    assert!(bindings.matches(Action::ScrollUp, Trigger::WheelDown, Modifiers::NONE));
    assert!(!bindings.matches(Action::ScrollUp, Trigger::WheelDown, Modifiers::SHIFT));
}

#[test]
fn malformed_bindings_and_wire_masks_are_rejected_atomically() {
    for source in [
        "{text: {LeftClick: select}}",
        "{tree: {LeftDrag: tree-open}}",
        "{text: {WheelUp: copy}}",
        "{text: {RightClick: scroll-up}}",
        "{text: {Cmd-RightDrag: select, Super-RightDrag: select}}",
    ] {
        let (bindings, errors) = configured(source);
        assert_eq!(bindings, Bindings::default(), "{source}");
        assert_eq!(errors.len(), 1);
    }
    let mut masks = *Bindings::default().masks();
    masks[Action::Select as usize][Trigger::RightClick as usize] = 1;
    assert!(Bindings::from_masks(masks).is_none());
    let mut masks = *Bindings::default().masks();
    masks[Action::Extend as usize][Trigger::LeftDrag as usize] |= 1;
    assert!(Bindings::from_masks(masks).is_none());
}

#[test]
fn native_pointer_defaults_preserve_modifier_precedence() {
    let bindings = Bindings::default();
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        let shift = modifiers.contains(Modifiers::SHIFT);
        let alt = modifiers.contains(Modifiers::ALT);
        let zoom = modifiers.contains(Modifiers::CONTROL) || modifiers.contains(Modifiers::SUPER);
        for button in [
            PointerButton::Left,
            PointerButton::Middle,
            PointerButton::Right,
        ] {
            let event = PointerEvent {
                kind: PointerEventKind::Down(button),
                column: 0,
                row: 0,
                modifiers,
            };
            let left = button == PointerButton::Left;
            assert_eq!(bindings.press(Action::MediaPan, event), !left || alt);
            assert_eq!(
                bindings.press(Action::MediaRegion, event),
                left && shift && !alt
            );
            assert_eq!(
                bindings.press(Action::MediaAutoSelect, event),
                left && !shift && !alt
            );
            assert_eq!(
                bindings.press(Action::MediaToggleZoom, event),
                left && !shift && !alt
            );
            assert_eq!(bindings.press(Action::PreviewSelect, event), left);
        }
        for (action, expected) in [
            (Action::MediaZoom, zoom),
            (Action::MediaHorizontal, shift && !zoom),
            (Action::MediaScroll, !shift && !zoom),
            (Action::PreviewZoom, zoom),
            (Action::PreviewHorizontal, shift && !zoom),
            (Action::PreviewScroll, !shift && !zoom),
        ] {
            assert_eq!(
                bindings.matches(action, Trigger::Wheel, modifiers),
                expected
            );
        }
    }
}

#[test]
fn native_pointer_entries_and_continuous_wheel_remaps() {
    let (bindings, errors) = configured(
        "media: {Any-MiddleDrag: null, Ctrl-MiddleDrag: media-pan, Any-RightDrag: null, RightDrag: media-region, Any-LeftDrag: null, Any-Shift-LeftDrag: null, Any-Alt-LeftDrag: null, Any-Alt-Shift-LeftDrag: null, LeftDrag: media-auto-select, Any-LeftDoubleClick: null, RightDoubleClick: media-toggle-zoom, Any-Wheel: null, Any-Shift-Wheel: null, Any-Ctrl-Wheel: null, Any-Super-Wheel: null, Any-Ctrl-Shift-Wheel: null, Any-Super-Shift-Wheel: null, Alt-Wheel: media-zoom, Wheel: media-scroll}\npreview: {Any-LeftDrag: null, MiddleDrag: preview-select, Any-Wheel: null, Any-Shift-Wheel: null, Shift-Wheel: preview-scroll}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert!(bindings.matches(Action::MediaZoom, Trigger::Wheel, Modifiers::ALT));
    assert!(!bindings.matches(Action::MediaZoom, Trigger::Wheel, Modifiers::CONTROL));
    assert!(bindings.matches(Action::PreviewSelect, Trigger::MiddleDrag, Modifiers::NONE));
    // A bad entry is left out alone; the others of its region apply.
    let (invalid, errors) = configured(
        "media: {LeftDrag: media-pan, WheelUp: media-region}\npreview: {RightDrag: preview-select}",
    );
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("media-region takes"), "{errors:?}");
    assert!(invalid.matches(Action::MediaPan, Trigger::LeftDrag, Modifiers::NONE));
    assert!(invalid.is_default(Action::MediaRegion));
    assert!(invalid.matches(Action::PreviewSelect, Trigger::RightDrag, Modifiers::NONE));
    assert_eq!(Bindings::from_masks(*bindings.masks()), Some(bindings));
}

/// The command modifier as help spells it: `Cmd` on macOS, `Super` elsewhere.
const COMMAND: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Super"
};

#[test]
fn media_help_explains_view_gestures_from_the_effective_registry() {
    let render = |keymap: &crate::keymap::Keymap| {
        crate::help::render(
            crate::help::HelpTopic::Media,
            crate::command::GrammarKind::Runyte,
            crate::keymap::BindingScope::Media,
            keymap,
            true,
        )
    };
    let help = render(crate::keymap::default_keymap());
    let section = help
        .split_once("Mouse in this buffer type\n")
        .expect("media help has a view mouse section")
        .1;
    let section = &section[..section.find("\n\n").unwrap()];
    for action in crate::help::HelpTopic::Media.pointer_actions() {
        let entry = format!(
            "  {}\n      {}",
            Bindings::default().label(*action),
            action.description()
        );
        assert!(section.contains(&entry), "{entry:?} missing from {section}");
    }
    // As the configuration writes them, with the command modifier named as
    // every key of the platform is.
    assert!(section.starts_with(&format!("  Any-Ctrl-Wheel / Any-{COMMAND}-Wheel\n")));
    // The view's own gestures come before the general rows, which describe
    // a wheel that scrolls and a drag that selects text.
    assert!(help.find("Mouse in this buffer type") < help.find("\nMouse\n"));
    assert!(crate::help::HelpTopic::Text.pointer_actions().is_empty());

    let result = crate::keymap::Keymap::with_pointer_tables(
        "pointer: {media: {Any-Wheel: null, Any-Ctrl-Wheel: null, Any-Super-Wheel: null, Any-Ctrl-Shift-Wheel: null, Any-Super-Shift-Wheel: null, Alt-Wheel: media-zoom, Wheel: media-scroll, Any-LeftDoubleClick: null}}",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let help = render(&result.keymap);
    assert!(help.contains(&format!(
        "  Alt-Wheel\n      {}",
        Action::MediaZoom.description()
    )));
    assert!(!help.contains(Action::MediaToggleZoom.description()));
}

#[test]
fn document_preview_help_lists_its_navigation_and_gestures() {
    let help = crate::keymap::default_keymap().native_preview_help(
        crate::command::Mode::Normal,
        crate::keymap::BindingScope::Global,
    );
    for row in [
        "  j / Down  Scroll down",
        "  Ctrl-f / Ctrl-n / PageDown  Page down",
        "  g g  Document start",
        "  + / =  Zoom in",
        "  -  Zoom out",
        "  z 1 / z f  Reset zoom",
        format!(
            "Mouse in a document preview\n  Any-Ctrl-Wheel / Any-{COMMAND}-Wheel\n      Zoom in or out"
        )
        .as_str(),
        "  Any-Wheel\n      Scroll\n",
    ] {
        assert!(help.contains(row), "{row:?} missing from {help}");
    }
    // View-alignment aliases repeat the motions; only the shortest keys show.
    assert!(!help.contains("z j"));
    assert!(!help.contains("Navigation follows"));
}
