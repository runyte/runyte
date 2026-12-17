// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::input::Modifiers;

/// The masks the 0.5 code computed for its defaults, by hand, as the oracle
/// the built-in tables must compile to.
fn masks_of_0_5() -> [[u64; 14]; 27] {
    use Action::*;
    use Trigger::*;
    let mut masks = [[0; 14]; 27];
    for bits in 0..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        let shift = modifiers.contains(Modifiers::SHIFT);
        let mut set = |action: Action, trigger: Trigger| {
            masks[action as usize][trigger as usize] |= 1 << bits
        };
        if modifiers == Modifiers::ALT {
            set(PaneMove, LeftDrag);
        }
        if modifiers == (Modifiers::ALT | Modifiers::SHIFT) {
            set(PaneExtend, LeftDrag);
        }
        set(Resize, LeftDrag);
        set(TreeResize, LeftDrag);
        set(if shift { Extend } else { Select }, LeftDrag);
        if modifiers
            == if cfg!(target_os = "macos") {
                Modifiers::SUPER
            } else {
                Modifiers::CONTROL
            }
        {
            set(OpenLink, LeftClick);
        }
        set(Copy, RightClick);
        set(ScrollUp, WheelUp);
        set(ScrollDown, WheelDown);
        set(ScrollLeft, WheelLeft);
        set(ScrollRight, WheelRight);
        set(TreeSelect, LeftClick);
        set(TreeOpen, LeftDoubleClick);
        set(SessionActivate, LeftClick);
        set(InputOverflowDismiss, LeftClick);
        let alt = modifiers.contains(Modifiers::ALT);
        let zoom = modifiers.contains(Modifiers::CONTROL) || modifiers.contains(Modifiers::SUPER);
        set(MediaPan, RightDrag);
        set(MediaPan, MiddleDrag);
        set(
            if alt {
                MediaPan
            } else if shift {
                MediaRegion
            } else {
                MediaAutoSelect
            },
            LeftDrag,
        );
        if !alt && !shift {
            set(MediaToggleZoom, LeftDoubleClick);
        }
        set(
            if zoom {
                MediaZoom
            } else if shift {
                MediaHorizontal
            } else {
                MediaScroll
            },
            Wheel,
        );
        set(PreviewSelect, LeftDrag);
        set(
            if zoom {
                PreviewZoom
            } else if shift {
                PreviewHorizontal
            } else {
                PreviewScroll
            },
            Wheel,
        );
    }
    masks
}

fn configured(source: &str) -> (Tables, Vec<String>) {
    let mut errors = Vec::new();
    let value: Value = serde_yaml::from_str(source).unwrap();
    (Tables::configured(Some(&value), &mut errors), errors)
}

/// Whether `action` decides `trigger` with exactly `modifiers`.
fn decides(tables: &Tables, action: Action, trigger: Trigger, modifiers: Modifiers) -> bool {
    tables.masks()[action as usize][trigger as usize] & (1u64 << modifiers.bits()) != 0
}

#[test]
fn the_built_in_tables_compile_to_the_0_5_defaults_without_a_tie() {
    let tables = Tables::built_in();
    let masks = tables.masks();
    let oracle = masks_of_0_5();
    for action in Action::ALL {
        for trigger in Trigger::ALL {
            assert_eq!(
                masks[action as usize][trigger as usize],
                oracle[action as usize][trigger as usize],
                "{} {}",
                action.name(),
                trigger.name()
            );
        }
    }
    for region in Region::ALL {
        for trigger in Trigger::ALL {
            assert!(
                tables.tie(region, trigger).is_none(),
                "{region:?} {trigger:?}"
            );
        }
        assert!(tables.entries(region).len() <= MAX_REGION_ENTRIES);
        for entry in tables.entries(region) {
            if let Target::Action(action) = entry.target {
                assert_eq!(action.region(), region, "{}", action.name());
            }
        }
    }
    assert_eq!(
        super::super::pointer_actions::Bindings::default().masks(),
        &oracle
    );
    // Every region and every action that has a default has a table entry.
    for action in Action::ALL {
        assert!(
            Region::ALL.iter().any(|region| tables
                .entries(*region)
                .iter()
                .any(|entry| entry.target == Target::Action(action))),
            "{}",
            action.name()
        );
    }
}

#[test]
fn gestures_parse_in_any_modifier_order_and_spell_one_way() {
    for (spelling, written) in [
        ("LeftDrag", "LeftDrag"),
        ("Any-LeftDrag", "Any-LeftDrag"),
        ("Shift-Alt-LeftDrag", "Alt-Shift-LeftDrag"),
        ("Any-Shift-Ctrl-Wheel", "Any-Ctrl-Shift-Wheel"),
        ("Hyper-Meta-RightDoubleClick", "Hyper-Meta-RightDoubleClick"),
        ("WheelUp", "WheelUp"),
        ("Ctrl-Wheel", "Ctrl-Wheel"),
    ] {
        let gesture = Gesture::parse(spelling).unwrap();
        assert_eq!(gesture.spelling(), written, "{spelling}");
        assert_eq!(Gesture::parse(&gesture.spelling()), Ok(gesture));
    }
    assert_eq!(
        Gesture::parse("Cmd-LeftClick"),
        Gesture::parse("Super-LeftClick")
    );
    for spelling in [
        "",
        "Left",
        "Drag",
        "Any-Any-LeftDrag",
        "Ctrl-Any-LeftDrag",
        "Ctrl-Ctrl-LeftDrag",
        "CtrlLeftDrag",
        "Foo-LeftDrag",
        "leftdrag",
        &format!("{}LeftDrag", "Ctrl-".repeat(20)),
    ] {
        assert!(Gesture::parse(spelling).is_err(), "{spelling:?}");
    }
}

#[test]
fn an_exact_entry_wins_then_the_one_with_more_modifiers() {
    // A person's exact entry takes one set from the built-in `Any-` entry.
    let (tables, errors) = configured("text: {Ctrl-LeftDrag: extend}");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(decides(
        &tables,
        Action::Extend,
        Trigger::LeftDrag,
        Modifiers::CONTROL
    ));
    assert!(decides(
        &tables,
        Action::Select,
        Trigger::LeftDrag,
        Modifiers::ALT
    ));
    assert!(decides(
        &tables,
        Action::Select,
        Trigger::LeftDrag,
        Modifiers::CONTROL | Modifiers::ALT
    ));
    // An `Any-` entry with more required modifiers wins over the others.
    let (tables, errors) = configured("text: {Any-Alt-Shift-LeftDrag: select}");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(decides(
        &tables,
        Action::Select,
        Trigger::LeftDrag,
        Modifiers::ALT | Modifiers::SHIFT | Modifiers::CONTROL
    ));
    assert!(decides(
        &tables,
        Action::Extend,
        Trigger::LeftDrag,
        Modifiers::SHIFT
    ));
}

#[test]
fn open_link_and_copy_cannot_share_a_gesture() {
    // An exact `open-link` takes its set from copy's `Any-RightClick`.
    let (tables, errors) = configured("text: {Ctrl-RightClick: open-link}");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(decides(
        &tables,
        Action::OpenLink,
        Trigger::RightClick,
        Modifiers::CONTROL
    ));
    assert!(!decides(
        &tables,
        Action::Copy,
        Trigger::RightClick,
        Modifiers::CONTROL
    ));
    assert!(decides(
        &tables,
        Action::Copy,
        Trigger::RightClick,
        Modifiers::NONE
    ));
}

#[test]
fn null_removes_a_built_in_entry_and_says_which_spelling_it_meant() {
    let (tables, errors) = configured("text: {Any-RightClick: null}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(tables.masks()[Action::Copy as usize], [0; 14]);
    let (tables, errors) = configured("text: {RightClick: null}");
    assert_eq!(
        errors,
        [
            "pointer.text.RightClick: removes nothing; the built-in entry is Any-RightClick: write Any-RightClick: null"
        ]
    );
    assert_eq!(tables.masks(), Tables::built_in().masks());
    // A null for an entry this platform does not have is silent, as an
    // export from another platform writes one.
    let (_, errors) = configured("text: {Super-LeftClick: null, Ctrl-LeftClick: null}");
    assert!(errors.is_empty(), "{errors:?}");
    let (_, errors) = configured("text: {Alt-MiddleClick: null}");
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn ignore_decides_and_does_nothing() {
    let (tables, errors) = configured("media: {Ctrl-LeftDrag: ignore}");
    assert!(errors.is_empty(), "{errors:?}");
    for action in [
        Action::MediaPan,
        Action::MediaRegion,
        Action::MediaAutoSelect,
    ] {
        assert!(!decides(
            &tables,
            action,
            Trigger::LeftDrag,
            Modifiers::CONTROL
        ));
    }
    assert!(decides(
        &tables,
        Action::MediaAutoSelect,
        Trigger::LeftDrag,
        Modifiers::NONE
    ));
    // The built-in double-click zoom keeps Alt and Shift out with it.
    let built_in = Tables::built_in();
    for (modifiers, zooms) in [
        (Modifiers::NONE, true),
        (Modifiers::CONTROL, true),
        (Modifiers::ALT, false),
        (Modifiers::SHIFT, false),
        (Modifiers::ALT | Modifiers::SHIFT, false),
    ] {
        assert_eq!(
            decides(
                built_in,
                Action::MediaToggleZoom,
                Trigger::LeftDoubleClick,
                modifiers
            ),
            zooms
        );
    }
}

#[test]
fn a_tie_leaves_out_the_persons_entries_for_that_trigger_and_names_the_way_out() {
    // `Any-Ctrl-LeftDrag: select` and the built-in `Any-Shift-LeftDrag:
    // extend` tie for Ctrl-Shift.
    let (tables, errors) = configured(
        "text: {Any-Ctrl-LeftDrag: select, Ctrl-RightClick: open-link}\nmedia: {Any-Ctrl-Shift-Wheel: null}",
    );
    // The other trigger's entry stays.
    assert!(decides(
        &tables,
        Action::OpenLink,
        Trigger::RightClick,
        Modifiers::CONTROL
    ));
    for trigger in [Trigger::LeftDrag, Trigger::Wheel] {
        for action in Action::ALL {
            assert_eq!(
                tables.masks()[action as usize][trigger as usize],
                Tables::built_in().masks()[action as usize][trigger as usize]
            );
        }
    }
    assert_eq!(errors.len(), 2);
    assert!(errors[0].starts_with("pointer.text: "), "{}", errors[0]);
    assert!(
        errors[0].contains("tie for Ctrl-Shift-LeftDrag"),
        "{}",
        errors[0]
    );
    assert!(
        errors[0].contains("write Any-Ctrl-Shift-LeftDrag"),
        "{}",
        errors[0]
    );
    assert!(
        errors[1].contains("tie for Ctrl-Shift-Wheel"),
        "{}",
        errors[1]
    );
    assert!(
        errors[1].contains("write Any-Ctrl-Shift-Wheel"),
        "{}",
        errors[1]
    );
    // Written with the intersection, the same table loads.
    let (tables, errors) =
        configured("text: {Any-Ctrl-LeftDrag: select, Any-Ctrl-Shift-LeftDrag: select}");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(decides(
        &tables,
        Action::Select,
        Trigger::LeftDrag,
        Modifiers::CONTROL | Modifiers::SHIFT
    ));
}

#[test]
fn every_mistake_leaves_out_only_what_it_names() {
    for (source, error) in [
        (
            "[]",
            "pointer rejected: expected a mapping of region tables; the built-in gestures were kept",
        ),
        (
            "{nowhere: {LeftDrag: select}}",
            "pointer.nowhere: unknown region; the regions are pane, border, text, tree, sessions, media, preview, window",
        ),
        (
            "{text: [LeftDrag]}",
            "pointer.text: expected a mapping of gestures; its entries were left out",
        ),
        (
            "{text: {LeftDrag: pane-move}}",
            "pointer.text.LeftDrag: pane-move belongs to pointer.pane, not pointer.text; the entry was left out",
        ),
        (
            "{text: {LeftClick: select}}",
            "pointer.text.LeftClick: select takes LeftDrag, MiddleDrag, RightDrag; the entry was left out",
        ),
        (
            "{text: {LeftDrag: fly}}",
            "pointer.text.LeftDrag: unknown action \"fly\"; the entry was left out",
        ),
        (
            "{text: {LeftDrag: [select]}}",
            "pointer.text.LeftDrag: expected an action, ignore or null; the entry was left out",
        ),
        (
            "{text: {Wiggle: select}}",
            "pointer.text.Wiggle: unknown gesture; a gesture ends in one of LeftClick, MiddleClick, RightClick, LeftDrag, MiddleDrag, RightDrag, LeftDoubleClick, MiddleDoubleClick, RightDoubleClick, WheelUp, WheelDown, WheelLeft, WheelRight, Wheel; the entry was left out",
        ),
        (
            "{tree: {Cmd-LeftClick: tree-select, Super-LeftClick: tree-select}}",
            "pointer.tree: Cmd-LeftClick and Super-LeftClick are one gesture; the entries were left out",
        ),
    ] {
        let (tables, errors) = configured(source);
        assert_eq!(errors, [error], "{source}");
        assert_eq!(tables.masks(), Tables::built_in().masks(), "{source}");
    }
    // The rest of the file applies.
    let (tables, errors) = configured(
        "{text: {LeftDrag: fly, MiddleClick: copy}, nowhere: {}, pane: {RightDrag: pane-move}}",
    );
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(decides(
        &tables,
        Action::Copy,
        Trigger::MiddleClick,
        Modifiers::NONE
    ));
    assert!(decides(
        &tables,
        Action::PaneMove,
        Trigger::RightDrag,
        Modifiers::NONE
    ));
    // Bounded: a region holds at most so many entries, and a message never
    // grows with a name.
    let many = (0..=MAX_REGION_ENTRIES)
        .map(|n| format!("F{n}-LeftDrag: select"))
        .collect::<Vec<_>>()
        .join(", ");
    let (_, errors) = configured(&format!("text: {{{many}}}"));
    assert_eq!(
        errors,
        [format!(
            "pointer.text: at most {MAX_REGION_ENTRIES} entries; its entries were left out"
        )]
    );
    let long = "x".repeat(1000);
    let (_, errors) = configured(&format!("{{{long}: {{}}}}"));
    assert!(errors[0].len() < 300, "{}", errors[0]);
    let (_, errors) = configured("{a: {}, b: {}, c: {}, d: {}, e: {}, f: {}, g: {}, h: {}, i: {}}");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("pointer rejected: at most 8 region tables"));
    let (tables, errors) = configured("text:");
    assert!(errors.is_empty());
    assert_eq!(tables, *Tables::built_in());
}

#[test]
fn an_export_loads_back_to_the_same_tables() {
    for source in [
        "{}",
        "text: {Any-LeftDrag: null, Any-Shift-LeftDrag: null, LeftDrag: select, Ctrl-LeftDrag: extend}",
        "media: {Any-Wheel: null, Alt-Wheel: media-zoom, Ctrl-LeftDrag: ignore}\npane: {Alt-LeftDrag: null, RightDrag: pane-move}",
        "tree: {Any-LeftDoubleClick: null, MiddleDoubleClick: tree-open}\nwindow: {Any-LeftClick: null}",
    ] {
        let (tables, errors) = configured(source);
        assert!(errors.is_empty(), "{source}: {errors:?}");
        let exported = tables.export();
        let mut errors = Vec::new();
        let loaded = Tables::configured(Some(&exported), &mut errors);
        assert!(errors.is_empty(), "{source}: {errors:?}");
        assert_eq!(loaded.masks(), tables.masks(), "{source}");
        assert_eq!(loaded.export(), exported, "{source}");
    }
    // A removed built-in entry is written as null.
    let (tables, _) = configured("text: {Any-RightClick: null}");
    assert_eq!(tables.export()["text"]["Any-RightClick"], Value::Null);
}

/// The 0.6 example of "Migrating to 0.6" loads without a mistake and does
/// what its 0.5 example did.
#[test]
fn the_migration_example_does_what_its_0_5_lists_did() {
    // A Windows checkout may hold the page with CRLF line endings.
    let page = include_str!("../../docs/user-guide/migrating-to-0.6.md").replace("\r\n", "\n");
    let section = page
        .split_once("### `keys.pointer` is now `pointer`")
        .unwrap()
        .1;
    let block = section
        .split_once("```yaml\n# 0.6\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let document: Value = serde_yaml::from_str(block).unwrap();
    let mut errors = Vec::new();
    let tables = Tables::configured(document.get("pointer"), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    let masks = tables.masks();
    let built_in = Tables::built_in().masks();
    let only = |modifiers: Modifiers| 1u64 << modifiers.bits();
    let mut expected = built_in;
    expected[Action::PaneExtend as usize] = [0; 14];
    expected[Action::PaneExtend as usize][Trigger::LeftDrag as usize] =
        only(Modifiers::CONTROL | Modifiers::ALT);
    expected[Action::Select as usize] = [0; 14];
    expected[Action::Select as usize][Trigger::LeftDrag as usize] = only(Modifiers::NONE);
    expected[Action::Extend as usize] = [0; 14];
    expected[Action::Extend as usize][Trigger::LeftDrag as usize] = only(Modifiers::CONTROL);
    expected[Action::OpenLink as usize] = [0; 14];
    expected[Action::OpenLink as usize][Trigger::MiddleClick as usize] = only(Modifiers::ALT);
    expected[Action::TreeOpen as usize] = [0; 14];
    expected[Action::TreeOpen as usize][Trigger::MiddleDoubleClick as usize] =
        only(Modifiers::NONE);
    expected[Action::Copy as usize] = [0; 14];
    assert_eq!(masks, expected);
}

#[test]
fn what_null_reports_does_not_depend_on_the_order_of_entries() {
    for source in [
        "text: {RightClick: null, Any-RightClick: null}",
        "text: {Any-RightClick: null, RightClick: null}",
        "text: {Ctrl-RightClick: open-link, Any-Ctrl-RightClick: null}",
        "text: {Any-Ctrl-RightClick: null, Ctrl-RightClick: open-link}",
    ] {
        let (_, errors) = configured(source);
        assert!(errors.is_empty(), "{source}: {errors:?}");
    }
    for source in [
        "text: {RightClick: null, MiddleClick: copy}",
        "text: {MiddleClick: copy, RightClick: null}",
    ] {
        let (_, errors) = configured(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(
            errors[0].contains("write Any-RightClick: null"),
            "{errors:?}"
        );
    }
}

#[test]
fn an_ignore_that_no_action_could_decide_is_reported() {
    for (source, says) in [
        (
            "tree: {Any-WheelUp: ignore}",
            "no action of pointer.tree takes WheelUp; the wheel in the tree follows scroll-up and scroll-down in pointer.text",
        ),
        (
            "border: {LeftClick: ignore}",
            "no action of pointer.border takes LeftClick",
        ),
        (
            "window: {Wheel: ignore}",
            "no action of pointer.window takes Wheel",
        ),
    ] {
        let (tables, errors) = configured(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(errors[0].contains(says), "{errors:?}");
        assert_eq!(tables.masks(), Tables::built_in().masks());
    }
    // The session strip's action takes every click, so its right click can
    // be ignored.
    let (_, errors) = configured("sessions: {Any-RightClick: ignore}");
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn every_name_a_message_echoes_is_bounded_and_escaped() {
    let long = "x".repeat(100_000);
    for source in [
        format!("text: {{LeftDrag: {long}}}"),
        format!("? {long}\n: {{}}"),
        format!("text:\n  ? {long}\n  : select"),
    ] {
        let (_, errors) = configured(&source);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].len() < 300, "{}", errors[0].len());
    }
    for (character, escaped) in [
        ('\u{1b}', "\\u{1b}"),
        ('\u{202e}', "\\u{202e}"),
        ('\u{2066}', "\\u{2066}"),
        ('\u{200b}', "\\u{200b}"),
    ] {
        // Written as a YAML escape, which a double-quoted string reads.
        let yaml = format!("\\u{:04X}", u32::from(character));
        for source in [
            format!("\"a{yaml}b\": {{}}"),
            format!("text: {{\"Ctrl-{yaml}LeftDrag\": select}}"),
            format!("text: {{LeftDrag: \"a{yaml}b\"}}"),
        ] {
            let (_, errors) = configured(&source);
            assert_eq!(errors.len(), 1, "{source:?}: {errors:?}");
            assert!(!errors[0].contains(character), "{errors:?}");
            assert!(errors[0].contains(escaped), "{errors:?}");
        }
    }
}

#[test]
fn a_yaml_tag_anywhere_under_pointer_is_not_read() {
    for (source, says) in [
        (
            "!t {text: {MiddleClick: copy}}",
            "pointer rejected: a YAML tag",
        ),
        (
            "{!t text: {MiddleClick: copy}}",
            "pointer: region names are plain strings",
        ),
        (
            "{text: !t {MiddleClick: copy}}",
            "pointer.text: a YAML tag is not read",
        ),
        (
            "{text: {!t MiddleClick: copy}}",
            "pointer.text: gestures are plain strings",
        ),
        (
            "{text: {MiddleClick: !t copy}}",
            "pointer.text.MiddleClick: a YAML tag is not read",
        ),
    ] {
        let (tables, errors) = configured(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(errors[0].starts_with(says), "{source}: {errors:?}");
        assert_eq!(tables.masks(), Tables::built_in().masks(), "{source}");
    }
}

#[test]
fn modifier_mistakes_name_the_gesture_and_one_gesture_lists_are_capped() {
    let (_, errors) = configured("text: {Foo-LeftDrag: select, Ctrl-Ctrl-LeftDrag: select}");
    assert_eq!(
        errors,
        [
            "pointer.text.Foo-LeftDrag: unknown modifier; the modifiers are Ctrl-, Alt-, Shift-, Super- (or Cmd-), Hyper- and Meta-; the entry was left out",
            "pointer.text.Ctrl-Ctrl-LeftDrag: a modifier is written twice; the entry was left out",
        ]
    );
    let (_, errors) = configured(
        "text: {Super-Alt-LeftClick: open-link, Alt-Super-LeftClick: open-link, Cmd-Alt-LeftClick: open-link}",
    );
    assert_eq!(
        errors,
        [
            "pointer.text: Super-Alt-LeftClick, Alt-Super-LeftClick and 1 more are one gesture; the entries were left out"
        ]
    );
}

#[test]
fn a_tie_a_null_makes_says_so() {
    let (_, errors) = configured("media: {Any-Ctrl-Shift-Wheel: null}");
    assert_eq!(errors.len(), 1);
    assert!(
        errors[0].contains("tie for Ctrl-Shift-Wheel once a built-in entry is removed"),
        "{errors:?}"
    );
}

/// The value an exported region table gives `spelling`, found by gesture,
/// since the editor spells `Super-` as `Cmd-` on macOS.
fn exported_entry<'a>(exported: &'a Value, region: &str, spelling: &str) -> Option<&'a Value> {
    let gesture = Gesture::parse(spelling).unwrap();
    exported[region]
        .as_mapping()?
        .iter()
        .find(|(key, _)| key.as_str().and_then(|key| Gesture::parse(key).ok()) == Some(gesture))
        .map(|(_, value)| value)
}

#[test]
fn an_export_leaves_the_platforms_link_click_to_the_built_in_entry() {
    let link = if cfg!(target_os = "macos") {
        "Super-LeftClick"
    } else {
        "Ctrl-LeftClick"
    };
    let exported = Tables::built_in().export();
    for spelling in ["Ctrl-LeftClick", "Super-LeftClick"] {
        assert!(
            exported_entry(&exported, "text", spelling).is_none(),
            "{exported:?}"
        );
    }
    assert_eq!(
        exported_entry(&exported, "text", "Any-LeftDrag"),
        Some(&Value::from("select"))
    );
    // Removed, it is removed on every platform.
    let (tables, errors) = configured(&format!("text: {{{link}: null}}"));
    assert!(errors.is_empty());
    let exported = tables.export();
    for spelling in ["Ctrl-LeftClick", "Super-LeftClick"] {
        assert_eq!(
            exported_entry(&exported, "text", spelling),
            Some(&Value::Null),
            "{spelling}"
        );
    }
    let mut errors = Vec::new();
    let loaded = Tables::configured(Some(&exported), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(loaded.masks()[Action::OpenLink as usize], [0; 14]);
    // Changed, it is written as written.
    let (tables, _) = configured(&format!("text: {{{link}: copy}}"));
    assert_eq!(
        exported_entry(&tables.export(), "text", link),
        Some(&Value::from("copy"))
    );
}

#[test]
fn labels_read_the_entries_on_the_host_and_stay_short_on_a_frontend() {
    use super::super::pointer_actions::Bindings;
    let link = if cfg!(target_os = "macos") {
        "Super-LeftClick"
    } else {
        "Ctrl-LeftClick"
    };
    let mut errors = Vec::new();
    let value: Value = serde_yaml::from_str("text: {Ctrl-RightClick: open-link}").unwrap();
    let bindings = super::super::pointer_actions::compile(Some(&value), &mut errors);
    assert!(errors.is_empty());
    assert_eq!(bindings.label(Action::Copy), "Any-RightClick");
    // As the editor spells it: `Cmd-` on macOS.
    assert_eq!(
        bindings.label(Action::OpenLink),
        format!(
            "{} / Ctrl-RightClick",
            Gesture::parse(link).unwrap().spelling()
        )
    );
    // A frontend has the masks only.
    let masks = Bindings::from_masks(*bindings.masks()).unwrap();
    let label = masks.label(Action::Copy);
    assert!(label.ends_with("(and 57 more)"), "{label}");
    assert!(label.len() < 200, "{label}");
    let value: Value =
        serde_yaml::from_str("text: {Any-Shift-LeftDrag: null, Any-Ctrl-LeftDrag: extend}")
            .unwrap();
    let bindings = super::super::pointer_actions::compile(Some(&value), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    let masks = Bindings::from_masks(*bindings.masks()).unwrap();
    assert_eq!(masks.label(Action::Extend), "Any-Ctrl-LeftDrag");
    assert_eq!(bindings.label(Action::Extend), "Any-Ctrl-LeftDrag");
}

/// The guide's media and preview tables "as they are built in" are the
/// built-in tables.
#[test]
fn the_guides_built_in_media_and_preview_tables_are_the_built_in_ones() {
    // A Windows checkout may hold the page with CRLF line endings.
    let page = include_str!("../../docs/user-guide/key-binding-reference.md").replace("\r\n", "\n");
    let block = page
        .split_once("The `media` and `preview` tables, as they are built in:\n\n```yaml\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let document: Value = serde_yaml::from_str(block).unwrap();
    for region in [Region::Media, Region::Preview] {
        // By gesture, since the editor spells `Super-` as `Cmd-` on macOS.
        let mut written = document["pointer"][region.name()]
            .as_mapping()
            .unwrap()
            .iter()
            .map(|(gesture, action)| {
                (
                    Gesture::parse(gesture.as_str().unwrap()).unwrap(),
                    action.as_str().unwrap().to_owned(),
                )
            })
            .collect::<Vec<_>>();
        let mut built_in = Tables::built_in()
            .entries(region)
            .iter()
            .map(|entry| (entry.gesture, entry.target.name().to_owned()))
            .collect::<Vec<_>>();
        written.sort_by_key(|(gesture, _)| (gesture.trigger, gesture.any, gesture.modifiers));
        built_in.sort_by_key(|(gesture, _)| (gesture.trigger, gesture.any, gesture.modifiers));
        assert_eq!(written, built_in, "{region:?}");
    }
}
