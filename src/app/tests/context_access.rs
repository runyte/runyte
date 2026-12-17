// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    command::Mode,
    config::Config,
    input::{KeyCode, KeyStroke, Modifiers},
    keymap::Binding,
};

/// A grant review for `agent` with `details` below its toggles.
fn grant(details: Vec<Detail>) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    app.context_ui.surface = Some(Surface::new(
        Grant {
            identity: "agent".into(),
            permissions: BTreeSet::new(),
            remember: false,
        },
        "MCP permissions".into(),
        details,
        app.plugins.attachment_generation,
    ));
    app
}

/// A grant review whose body is `lines` full rows long.
fn long_grant(lines: usize) -> App {
    grant(vec![Detail::note("x".repeat(64 * lines))])
}

/// A short review, shown, with Apply selected.
fn ready() -> App {
    let mut app = grant(vec![]);
    present(&mut app, 1);
    app.context_ui.surface.as_mut().unwrap().accept_selected = true;
    app
}

fn present(app: &mut App, frame: u64) {
    app.note_context_frame(80, 22, frame);
    app.note_context_presented(frame);
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_input(InputEvent::Key(KeyStroke::plain(code)))
        .unwrap();
}

fn permissions(app: &App) -> BTreeSet<Permission> {
    app.context_ui
        .surface
        .as_ref()
        .unwrap()
        .grant
        .permissions
        .clone()
}

#[test]
fn native_command_prompt_requests_named_and_default_context_identity() {
    for (command, identity) in [
        ("context-access codex", "codex"),
        ("context-access", ""),
        ("mcp codex", "codex"),
        ("mcp", ""),
    ] {
        let mut app = App::new(Config::default(), None).unwrap();
        for character in format!(":{command}").chars() {
            app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Char(character))))
                .unwrap();
        }
        app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
            .unwrap();
        assert_eq!(app.context_ui.requested_identity.as_deref(), Some(identity));
        assert_ne!(app.mode, crate::command::Mode::Command);
        assert!(app.context_ui.decision.is_none());
    }
}

#[test]
fn macro_replay_paste_and_modified_keys_cannot_approve() {
    let mut app = ready();
    app.handle_replayed_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(app.context_ui.decision.is_none());
    assert!(app.context_overlay_active());
    app.handle_input(InputEvent::Text("\r\n".into())).unwrap();
    app.handle_input(InputEvent::Key(KeyStroke::ctrl('m')))
        .unwrap();
    assert!(app.context_ui.decision.is_none());
    assert!(app.context_overlay_active());
    app.recording_macro = Some('a');
    app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(app.context_ui.decision.is_none());
    app.request_context_access(None);
    assert!(app.context_ui.requested_identity.is_none());
}

#[test]
fn repeated_enter_cannot_approve_but_repeat_navigation_remains_live() {
    let mut app = grant(vec![]);
    present(&mut app, 1);
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Down)))
        .unwrap();
    assert!(app.context_ui.surface.as_ref().unwrap().accept_selected);
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Up)))
        .unwrap();
    assert!(!app.context_ui.surface.as_ref().unwrap().accept_selected);
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Down)))
        .unwrap();
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(app.context_ui.decision.is_none());
    assert!(app.context_overlay_active());
    app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(matches!(
        app.context_ui.decision,
        Some(Decision::Grant { .. })
    ));

    let mut long = long_grant(41);
    present(&mut long, 1);
    long.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('d')))
        .unwrap();
    assert_eq!(long.context_ui.surface.as_ref().unwrap().top, 5);
    long.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('u')))
        .unwrap();
    assert_eq!(long.context_ui.surface.as_ref().unwrap().top, 0);
}

#[test]
fn small_or_stale_frontend_cannot_approve_and_literal_spelling_is_unambiguous() {
    let mut app = ready();
    app.note_context_frame(40, 12, 2);
    app.note_context_presented(2);
    app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(app.context_ui.decision.is_none());
    assert!(app.context_overlay_active());
    assert_eq!(
        app.context_overlay().unwrap().message.as_deref(),
        Some("Enlarge terminal to at least 80 × 24 to approve")
    );
    app.plugins.attachment_generation += 1;
    app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(app.context_ui.decision.is_none());
    assert!(!app.context_overlay_active());
    assert_eq!(visible(" \\n界\u{202e}"), "·\\\\n\\u{754c}\\u{202e}");
    assert_ne!(visible("\\u{202e}"), visible("\u{202e}"));
}

#[test]
fn an_applied_grant_carries_the_chosen_permissions_and_remember() {
    let mut app = grant(vec![]);
    present(&mut app, 1);
    let rows = app.context_overlay().unwrap().rows.len();
    assert_eq!(
        app.context_overlay().unwrap().selected,
        Some(rows - 2),
        "Reject starts selected"
    );
    press(&mut app, KeyCode::Char('2'));
    press(&mut app, KeyCode::Char('r'));
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    let Some(Decision::Grant {
        identity,
        permissions,
        remember,
    }) = &app.context_ui.decision
    else {
        panic!("no grant decided");
    };
    assert_eq!(identity, "agent");
    assert_eq!(
        *permissions,
        BTreeSet::from([Permission::Read, Permission::Write])
    );
    assert!(*remember);
    assert!(!app.context_overlay_active());

    // Reject decides nothing, and neither does Escape; x revokes.
    let mut app = grant(vec![]);
    present(&mut app, 1);
    press(&mut app, KeyCode::Enter);
    assert!(app.context_ui.decision.is_none());
    assert!(!app.context_overlay_active());
    let mut app = grant(vec![]);
    press(&mut app, KeyCode::Escape);
    assert!(app.context_ui.decision.is_none());
    assert!(!app.context_overlay_active());
    let mut app = grant(vec![]);
    press(&mut app, KeyCode::Char('x'));
    assert!(matches!(
        &app.context_ui.decision,
        Some(Decision::Revoke(identity)) if identity == "agent"
    ));
}

#[test]
fn refused_apply_names_the_unread_line_until_every_line_is_shown() {
    // One line more than the smallest approving area shows.
    let mut app = long_grant(12);
    present(&mut app, 1);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    assert!(app.context_ui.decision.is_none());
    let overlay = app.context_overlay().unwrap();
    assert_eq!(
        overlay.message.as_deref(),
        Some("Read the rest first: line 12 of 12 has not been shown.")
    );
    assert!(overlay.rows.iter().any(|row| {
        row.label
            .starts_with("Lines 1–11 of 12 · Ctrl-u/Ctrl-d scroll")
    }));
    assert_eq!(overlay.actions[0].key_hint, "↑/↓/Tab");

    press(&mut app, KeyCode::PageDown);
    present(&mut app, 2);
    let overlay = app.context_overlay().unwrap();
    assert!(overlay.message.is_none());
    press(&mut app, KeyCode::Enter);
    assert!(matches!(
        app.context_ui.decision,
        Some(Decision::Grant { .. })
    ));
}

#[test]
fn buffer_motions_scroll_and_a_jump_does_not_count_as_reading() {
    let mut app = long_grant(41);
    let top = |app: &App| app.context_ui.surface.as_ref().unwrap().top;
    present(&mut app, 1);
    // 41 lines in an 11-line view: the last view starts at line 31.
    for (keys, expected) in [
        (&[KeyCode::PageDown][..], 11),
        (&[KeyCode::PageDown], 22),
        (&[KeyCode::PageUp], 11),
        (&[KeyCode::Char('g'), KeyCode::Char('g')], 0),
        (&[KeyCode::Char('g'), KeyCode::Char('e')], 30),
        (&[KeyCode::Home], 0),
        (&[KeyCode::End], 30),
        (&[KeyCode::Up], 30),
        (&[KeyCode::Down, KeyCode::Down], 30),
    ] {
        for &code in keys {
            press(&mut app, code);
        }
        assert_eq!(top(&app), expected, "{keys:?}");
    }
    press(&mut app, KeyCode::Up);

    // Lines 1-11 and 31-41 have been shown; the middle has not.
    present(&mut app, 2);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Enter);
    assert!(app.context_ui.decision.is_none());
    assert_eq!(
        app.context_overlay().unwrap().message.as_deref(),
        Some("Read the rest first: line 12 of 41 has not been shown.")
    );
    press(&mut app, KeyCode::PageUp);
    present(&mut app, 3);
    press(&mut app, KeyCode::PageUp);
    present(&mut app, 4);
    assert!(app.context_ui.surface.as_ref().unwrap().fully_reviewed());
    press(&mut app, KeyCode::Enter);
    assert!(matches!(
        app.context_ui.decision,
        Some(Decision::Grant { .. })
    ));
}

#[test]
fn labels_stay_readable_but_nothing_in_them_can_hide() {
    assert_eq!(label("◐ build · 界"), "◐ build · 界");
    assert_eq!(
        label("a\u{202e}b\u{200b}c\u{a0}d\te\\"),
        "a\\u{202e}b\\u{200b}c\\u{a0}d\\u{9}e\\\\"
    );
    assert_eq!(
        Detail::excerpt("Output", &"y".repeat(70)).value,
        format!("{}…", "y".repeat(63))
    );
}

#[test]
fn prose_wraps_between_words_and_long_words_anywhere() {
    let app = grant(vec![
        Detail::value("Identity", "agent".into()),
        Detail::note(format!("{} tail", "word ".repeat(15).trim_end())),
        Detail::note("z".repeat(70)),
    ]);
    let lines = &app.context_ui.surface.as_ref().unwrap().lines;
    assert_eq!(lines[0].label, "Identity");
    assert_eq!(lines[0].value, "agent");
    let prose = lines
        .iter()
        .filter(|line| line.value.starts_with("word") || line.value == "tail")
        .map(|line| line.value.as_str())
        .collect::<Vec<_>>();
    assert_eq!(prose, [&"word ".repeat(13)[..64], "word word tail"]);
    let long = lines
        .iter()
        .filter(|line| line.value.starts_with('z'))
        .map(|line| line.value.len())
        .collect::<Vec<_>>();
    assert_eq!(long, [64, 6]);
}

#[test]
fn arrows_always_choose_without_scrolling() {
    let mut app = grant(vec![]);
    present(&mut app, 1);
    let rows = app.context_overlay().unwrap().rows.len();
    press(&mut app, KeyCode::Down);
    assert_eq!(app.context_overlay().unwrap().selected, Some(rows - 1));
    press(&mut app, KeyCode::Up);
    assert_eq!(app.context_overlay().unwrap().selected, Some(rows - 2));

    let mut app = long_grant(41);
    present(&mut app, 1);
    let rows = app.context_overlay().unwrap().rows.len();
    press(&mut app, KeyCode::Down);
    assert_eq!(app.context_ui.surface.as_ref().unwrap().top, 0);
    assert_eq!(app.context_overlay().unwrap().selected, Some(rows - 1));
    press(&mut app, KeyCode::Up);
    assert_eq!(app.context_overlay().unwrap().selected, Some(rows - 2));
    press(&mut app, KeyCode::BackTab);
    assert_eq!(app.context_overlay().unwrap().selected, Some(rows - 1));
}

#[test]
fn mcp_permission_shortcuts_highlight_only_the_action_keys() {
    let mut app = grant(vec![]);
    for checked in [false, true] {
        let overlay = app.context_overlay().unwrap();
        let row = overlay
            .rows
            .iter()
            .find(|row| row.label.contains("Remember for this workspace"))
            .unwrap();
        assert!(
            row.label
                .starts_with(if checked { "r [x]" } else { "r [ ]" })
        );
        let highlighted = row
            .label
            .chars()
            .enumerate()
            .filter_map(|(index, character)| row.emphasis.contains(&index).then_some(character))
            .collect::<String>();
        assert_eq!(highlighted, "rxn");
        press(&mut app, KeyCode::Char('r'));
    }
}

#[test]
fn write_brings_read_and_leaves_with_it_and_n_cycles_identity_without_granting() {
    let mut app = grant(vec![]);
    app.context_ui.identities = vec!["agent".into(), "codex".into()];
    let toggles = |app: &App| {
        app.context_overlay().unwrap().rows[..2]
            .iter()
            .map(|row| row.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        toggles(&app),
        [
            "1 [ ] Read: buffers, terminals and history, the agent channel",
            "2 [ ] Write: edit buffers, type in terminals, press Enter",
        ],
        "nothing is preselected"
    );
    press(&mut app, KeyCode::Char('2'));
    assert_eq!(
        permissions(&app),
        BTreeSet::from([Permission::Read, Permission::Write])
    );
    assert!(toggles(&app)[1].starts_with("2 [x]"));
    press(&mut app, KeyCode::Char('2'));
    assert_eq!(permissions(&app), BTreeSet::from([Permission::Read]));
    press(&mut app, KeyCode::Char('2'));
    press(&mut app, KeyCode::Char('1'));
    assert!(permissions(&app).is_empty(), "writing needs reading");
    for key in ['3', '7'] {
        press(&mut app, KeyCode::Char(key));
        assert!(permissions(&app).is_empty(), "{key} is no permission");
    }
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(app.context_ui.requested_identity.as_deref(), Some("codex"));
    assert!(app.context_ui.surface.is_none());
    assert!(app.context_ui.decision.is_none());
}

#[test]
fn a_pending_g_is_spent_on_the_next_input_and_otherwise_cancels() {
    let mut app = long_grant(41);
    let top = |app: &App| app.context_ui.surface.as_ref().unwrap().top;
    present(&mut app, 1);
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(top(&app), 0, "g then j cancels rather than scrolling");
    press(&mut app, KeyCode::Char('g'));
    app.handle_input(InputEvent::Text("pasted".into())).unwrap();
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(top(&app), 0, "a paste spends the pending g");
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(top(&app), 30);
    assert_eq!(
        app.context_ui.surface.as_ref().unwrap().presented_top,
        None,
        "a view not yet presented cannot approve"
    );
}

#[test]
fn a_frame_laid_out_for_an_earlier_area_stops_counting() {
    let mut app = long_grant(41);
    app.note_context_frame(120, 50, 1);
    app.note_context_frame(80, 22, 2);
    // Frame 1 would show more lines, but the window has since shrunk.
    app.note_context_presented(1);
    let surface = app.context_ui.surface.as_ref().unwrap();
    assert!(surface.seen.iter().all(|seen| !seen));
    assert_eq!(surface.presented_top, None);
    app.note_context_presented(2);
    let seen = app.context_ui.surface.as_ref().unwrap().seen.clone();
    assert_eq!(seen.iter().filter(|seen| **seen).count(), 11);
}

#[test]
fn the_session_strip_row_comes_out_of_the_review_not_the_approval_size() {
    let mut app = long_grant(41);
    app.note_context_frame_in(80, 22, 21, 1);
    app.note_context_presented(1);
    let surface = app.context_ui.surface.as_ref().unwrap();
    assert_eq!(surface.seen.iter().filter(|seen| **seen).count(), 10);
    assert!(
        app.context_overlay().unwrap().message.is_none(),
        "80 x 22 still has room to approve"
    );
}

#[test]
fn page_chords_scroll_without_changing_the_choice() {
    let mut app = long_grant(41);
    present(&mut app, 1);
    press(&mut app, KeyCode::Down);
    for (key, expected) in [('d', 5), ('f', 16), ('u', 11), ('b', 0)] {
        app.handle_input(InputEvent::Key(KeyStroke::ctrl(key)))
            .unwrap();
        let surface = app.context_ui.surface.as_ref().unwrap();
        assert_eq!(surface.top, expected);
        assert!(surface.accept_selected);
        assert!(app.context_ui.decision.is_none());
    }
    // Plain letters do not borrow less's motions or edit the buffer.
    for key in ['d', 'u', 'j', 'k'] {
        press(&mut app, KeyCode::Char(key));
    }
    assert_eq!(app.context_ui.surface.as_ref().unwrap().top, 0);
}

#[test]
fn pointer_input_never_scrolls_or_approves() {
    use crate::input::{PointerButton, PointerEvent, PointerEventKind};
    let mut app = long_grant(41);
    present(&mut app, 1);
    press(&mut app, KeyCode::Down);
    for kind in [
        PointerEventKind::ScrollDown,
        PointerEventKind::Down(PointerButton::Left),
    ] {
        app.handle_input(InputEvent::Pointer(PointerEvent {
            column: 10,
            row: 5,
            kind,
            modifiers: Modifiers::NONE,
        }))
        .unwrap();
        let surface = app.context_ui.surface.as_ref().unwrap();
        assert_eq!(surface.top, 0);
        assert!(surface.accept_selected);
        assert!(app.context_ui.decision.is_none());
    }
}

#[test]
fn agent_bind_is_no_longer_a_command() {
    let mut app = App::new(Config::default(), None).unwrap();
    for character in ":agent-bind codex-1 2".chars() {
        app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Char(character))))
            .unwrap();
    }
    app.handle_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(app.context_ui.surface.is_none());
    assert!(app.context_ui.decision.is_none());
    assert!(app.context_ui.requested_identity.is_none());
}

#[test]
fn a_refreshed_agent_channel_page_shows_its_newest_message() {
    let page = |count: usize| {
        let mut page = String::from("Agent channel\n\nMessages\n\n");
        for n in 1..=count {
            page.push_str(&format!("  12:00:00  codex-1: message {n}\n"));
        }
        page
    };
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_agent_channel_page(&page(3));
    let view = |app: &mut App| {
        app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
            0, 0, 80, 12,
        )))
    };
    view(&mut app);
    assert_eq!(app.active().scroll_row, 0);

    app.refresh_agent_channel_page(&page(40));
    let newest = app.active_buffer().last_row() - 1;
    assert_eq!(app.cursor_position().row, newest);
    assert!(
        app.active_buffer()
            .line_string(newest)
            .contains("message 40")
    );
    view(&mut app);
    let scroll = app.active().scroll_row;
    assert!(scroll > 0 && scroll <= newest && newest < scroll + 12);
}

fn configure_review(app: &mut App, source: &str) {
    let compiled =
        crate::keymap::configured::compile(&serde_yaml::from_str(source).unwrap(), &app.keymap);
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.set_keymap(std::sync::Arc::clone(&compiled.keymap));
}

#[test]
fn configured_context_review_acceptance_requires_fresh_presented_physical_input() {
    for accept in ["F8", "Esc", "Ctrl-F8"] {
        // `Esc` is written once: for accept, in place of its cancel.
        let esc = if accept == "Esc" { "" } else { "Esc: null, " };
        for accept_selected in [false, true] {
            let mut app = ready();
            configure_review(
                &mut app,
                &format!(
                    "control-tables: {{context-review: {{Enter: null, {esc}Down: null, Up: null, Tab: null, Any-BackTab: null, {accept}: accept, F10: cancel, F6: next, F5: previous, F7: toggle-selection}}}}"
                ),
            );
            app.context_ui.surface.as_mut().unwrap().accept_selected = accept_selected;
            let input = InputEvent::Key(KeyStroke::parse(accept).unwrap());
            assert!(app.input_requires_presented_approval(&input));
            assert!(
                !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(
                    KeyCode::Enter
                )))
            );
            press(&mut app, KeyCode::Enter);
            assert!(app.context_overlay_active());
            app.handle_repeated_input(input.clone()).unwrap();
            assert!(
                app.context_overlay_active(),
                "repeated acceptance cannot even dismiss Reject"
            );
            assert!(app.context_ui.decision.is_none());
            app.handle_replayed_input(input.clone()).unwrap();
            assert!(app.context_overlay_active() && app.context_ui.decision.is_none());
            let overlay = app.context_overlay().unwrap();
            assert_eq!(overlay.actions[0].key_hint, "F5/F6/F7");
            assert_eq!(overlay.actions[1].key_hint, accept);
            assert_eq!(overlay.actions[2].key_hint, "F10");
            app.handle_input(input).unwrap();
            assert!(!app.context_overlay_active());
            assert_eq!(app.context_ui.decision.is_some(), accept_selected);
        }
        let mut app = ready();
        configure_review(
            &mut app,
            &format!(
                "control-tables: {{context-review: {{Enter: null, {esc}{accept}: accept, F10: cancel}}}}"
            ),
        );
        app.note_context_frame(40, 12, 2);
        app.note_context_presented(2);
        app.handle_input(InputEvent::Key(KeyStroke::parse(accept).unwrap()))
            .unwrap();
        assert!(app.context_overlay_active() && app.context_ui.decision.is_none());
        present(&mut app, 3);
        app.plugins.attachment_generation += 1;
        app.handle_input(InputEvent::Key(KeyStroke::parse(accept).unwrap()))
            .unwrap();
        assert!(!app.context_overlay_active() && app.context_ui.decision.is_none());
    }
}

#[test]
fn configured_review_scroll_actions_replace_inherited_motions_without_granting_authority() {
    let mut app = long_grant(41);
    configure_review(
        &mut app,
        "control-tables: {context-review: {PageDown: null, Ctrl-f: null, 'z PageDown': null, 'z Ctrl-f': null, 'Z PageDown': null, 'Z Ctrl-f': null, F2: page-down, PageUp: null, Ctrl-b: null, 'z PageUp': null, 'z Ctrl-b': null, 'Z PageUp': null, 'Z Ctrl-b': null, F3: page-up, Ctrl-d: null, 'z Ctrl-d': null, 'Z Ctrl-d': null, F4: half-page-down, Ctrl-u: null, 'z Ctrl-u': null, 'Z Ctrl-u': null, F5: half-page-up, Home: null, 'g g': null, F6: first, End: null, G: null, 'g e': null, F7: last, Enter: null, F8: accept}}",
    );
    present(&mut app, 1);
    for (key, top) in [(2, 11), (4, 16), (5, 11), (3, 0), (7, 30), (6, 0)] {
        press(&mut app, KeyCode::Function(key));
        assert_eq!(app.context_ui.surface.as_ref().unwrap().top, top);
        assert!(app.context_ui.decision.is_none());
    }
    for key in [
        KeyStroke::ctrl('d'),
        KeyStroke::plain(KeyCode::End),
        KeyStroke::char('g'),
        KeyStroke::char('e'),
    ] {
        app.handle_input(InputEvent::Key(key)).unwrap();
        assert_eq!(app.context_ui.surface.as_ref().unwrap().top, 0);
    }
    app.context_ui.surface.as_mut().unwrap().accept_selected = true;
    press(&mut app, KeyCode::Function(8));
    assert!(
        app.context_ui.decision.is_none(),
        "unreviewed rows still prevent approval"
    );
    assert!(
        app.context_overlay()
            .unwrap()
            .rows
            .iter()
            .any(|row| row.label.contains("F5/F4 scroll · F6/F7 first/last"))
    );
    configure_review(
        &mut app,
        "control-tables: {context-review: {Home: null, 'g g': null, End: null, G: null, 'g e': null, Ctrl-d: null, 'z Ctrl-d': null, 'Z Ctrl-d': null}}",
    );
    press(&mut app, KeyCode::End);
    app.handle_input(InputEvent::Key(KeyStroke::ctrl('d')))
        .unwrap();
    assert_eq!(app.context_ui.surface.as_ref().unwrap().top, 0);
}

/// The review's scrolling keys with the built-in keys: each sequence from
/// the top or from the end of a 41-line review in an 11-line view.
#[test]
fn the_review_scrolls_with_the_default_keys() {
    let cases: &[(&str, bool, usize)] = &[
        ("PageDown", false, 11),
        ("Ctrl-f", false, 11),
        ("z PageDown", false, 11),
        ("z Ctrl-f", false, 11),
        ("Z PageDown", false, 11),
        ("Z Ctrl-f", false, 11),
        ("Ctrl-d", false, 5),
        ("z Ctrl-d", false, 5),
        ("Z Ctrl-d", false, 5),
        ("G", false, 30),
        ("g e", false, 30),
        ("End", false, 30),
        ("PageUp", true, 19),
        ("Ctrl-b", true, 19),
        ("z PageUp", true, 19),
        ("z Ctrl-b", true, 19),
        ("Z PageUp", true, 19),
        ("Z Ctrl-b", true, 19),
        ("Ctrl-u", true, 25),
        ("z Ctrl-u", true, 25),
        ("Z Ctrl-u", true, 25),
        ("g g", true, 0),
        ("Home", true, 0),
    ];
    for &(keys, from_end, expected) in cases {
        let mut app = long_grant(41);
        present(&mut app, 1);
        if from_end {
            press(&mut app, KeyCode::End);
        }
        for spelling in keys.split(' ') {
            app.handle_input(InputEvent::Key(KeyStroke::parse(spelling).unwrap()))
                .unwrap();
        }
        let surface = app.context_ui.surface.as_ref().unwrap();
        assert_eq!(surface.top, expected, "{keys}");
        assert!(surface.pending_keys.is_empty(), "{keys}");
    }
}

/// The review reads its own table: a Normal motion rebound elsewhere does
/// not reach it, and a key the Normal table gives a motion stays the
/// review's choice key.
#[test]
fn the_review_reads_its_own_table_not_the_normal_one() {
    let mut app = long_grant(41);
    app.set_keymap(std::sync::Arc::new(
        crate::keymap::Keymap::new(vec![
            Binding::implemented(&[Mode::Normal], KeyStroke::ctrl('j'), Command::HalfPageDown),
            Binding::implemented(&[Mode::Normal], KeyStroke::char('x'), Command::HalfPageDown),
        ])
        .unwrap(),
    ));
    present(&mut app, 1);
    let top = |app: &App| app.context_ui.surface.as_ref().unwrap().top;
    app.handle_input(InputEvent::Key(KeyStroke::ctrl('j')))
        .unwrap();
    assert_eq!(top(&app), 0, "a Normal motion does not scroll the review");
    app.handle_input(InputEvent::Key(KeyStroke::ctrl('d')))
        .unwrap();
    assert_eq!(top(&app), 5, "the review's own Ctrl-d");
    assert!(app.context_overlay().unwrap().rows.iter().any(|row| {
        row.label
            .contains("Ctrl-u/Ctrl-d scroll · g g/G first/last")
    }));
    let x = InputEvent::Key(KeyStroke::char('x'));
    assert!(app.input_requires_presented_approval(&x), "x revokes");
}

/// A person's review keys replace the built-in ones, and a key that does
/// not continue a prefix only spends it, an approving one included.
#[test]
fn configured_review_keys_and_a_spent_prefix() {
    let mut app = long_grant(41);
    configure_review(
        &mut app,
        "control-tables: {context-review: {Enter: null, F8: accept, Esc: null, F10: cancel, Ctrl-u: null, 'z Ctrl-u': null, 'Z Ctrl-u': null, F5: half-page-up}}",
    );
    present(&mut app, 1);
    let pending = |app: &App| {
        !app.context_ui
            .surface
            .as_ref()
            .unwrap()
            .pending_keys
            .is_empty()
    };
    press(&mut app, KeyCode::Char('g'));
    assert!(pending(&app));
    app.handle_input(InputEvent::Key(KeyStroke::new(KeyCode::Up, Modifiers::ALT)))
        .unwrap();
    assert!(!pending(&app));
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.context_ui.surface.as_ref().unwrap().top, 0, "e alone");
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Function(8));
    assert!(app.context_overlay_active(), "the prefix only goes");
    assert!(!pending(&app));
    assert!(app.context_ui.decision.is_none());
    assert!(
        app.context_overlay()
            .unwrap()
            .rows
            .iter()
            .any(|row| row.label.contains("F5/Ctrl-d scroll"))
    );
    // A held key starts no prefix.
    app.handle_repeated_input(InputEvent::Key(KeyStroke::char('g')))
        .unwrap();
    assert!(!pending(&app));
}

/// What a key after a prefix may never change at a review: the decision,
/// the overlay, the grant and the prefix itself.
fn assert_undecided(app: &App, case: &str) {
    assert!(app.context_ui.decision.is_none(), "{case}");
    assert!(app.context_overlay_active(), "{case}");
    let surface = app.context_ui.surface.as_ref().unwrap();
    assert!(surface.pending_keys.is_empty(), "{case}");
    assert!(surface.grant.permissions.is_empty(), "{case}");
    assert!(!surface.grant.remember, "{case}");
    assert!(app.context_ui.requested_identity.is_none(), "{case}");
}

/// A key after the default `g` only spends it: neither the accept key nor
/// a choice key decides, toggles or moves on, even fully reviewed, presented
/// and with Apply selected; `Esc` only drops the prefix, and the accept key
/// alone still grants afterwards.
#[test]
fn a_key_after_a_prefix_never_decides_or_chooses() {
    for second in [
        KeyCode::Enter,
        KeyCode::Char('x'),
        KeyCode::Char('1'),
        KeyCode::Char('2'),
        KeyCode::Char('r'),
        KeyCode::Char('n'),
        KeyCode::Escape,
    ] {
        let mut app = ready();
        app.context_ui.identities = vec!["agent".into(), "codex".into()];
        assert!(app.context_ui.surface.as_ref().unwrap().fully_reviewed());
        press(&mut app, KeyCode::Char('g'));
        assert_eq!(
            app.live_pending_display().as_deref(),
            Some("g … (context-review; Esc drops the keys)")
        );
        press(&mut app, second);
        assert_undecided(&app, &format!("g {second:?}"));
        assert_eq!(app.live_pending_display(), None, "g {second:?}");
        press(&mut app, KeyCode::Enter);
        assert!(
            matches!(app.context_ui.decision, Some(Decision::Grant { .. })),
            "Enter after g {second:?}"
        );
    }

    // A fresh `g`, then a held Enter.
    let mut app = ready();
    press(&mut app, KeyCode::Char('g'));
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert_undecided(&app, "g, held Enter");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(
        app.context_ui.decision,
        Some(Decision::Grant { .. })
    ));
}

/// The choice labels follow the table, not a pending prefix: the message
/// line says the prefix is pending.
#[test]
fn a_pending_prefix_leaves_the_choice_labels_alone() {
    let mut app = ready();
    let labels = |app: &App| {
        app.context_overlay()
            .unwrap()
            .rows
            .iter()
            .take(3)
            .map(|row| row.label.clone())
            .collect::<Vec<_>>()
    };
    let before = labels(&app);
    press(&mut app, KeyCode::Char('g'));
    assert_eq!(labels(&app), before);
    assert!(before[2].starts_with("r [ ]"), "{before:?}");
}

/// A sequence that resolves to an approving action, or to `null`, in a
/// table that escaped validation only spends the prefix; its last key, a
/// choice key, chooses nothing.
#[test]
fn an_unchecked_approving_sequence_only_spends_the_prefix() {
    use crate::keymap::ui::{Action::*, Bindings, Decl, TableId};
    const REVIEW: &[Decl] = &[
        Decl::new("Enter", Some(Accept)),
        Decl::new("Esc", Some(Cancel)),
        Decl::new("Tab", Some(ToggleSelection)),
        Decl::new("Ctrl-g x", Some(Accept)),
        Decl::new("Ctrl-g r", Some(Accept)),
        Decl::new("Ctrl-g n", Some(Accept)),
        Decl::new("Ctrl-g 1", Some(Accept)),
        Decl::new("Ctrl-g 2", None),
        Decl::new("Ctrl-g Enter", Some(Accept)),
    ];
    let ui =
        Bindings::with_unchecked_entries(&[(TableId::ContextReview, REVIEW)], KeyStroke::char(' '))
            .unwrap();
    for last in ['x', 'r', 'n', '1', '2'] {
        let mut app = ready();
        app.context_ui.identities = vec!["agent".into(), "codex".into()];
        app.keymap = std::sync::Arc::new((*app.keymap).clone().with_ui(ui.clone()));
        app.handle_input(InputEvent::Key(KeyStroke::ctrl('g')))
            .unwrap();
        assert!(
            !app.context_ui
                .surface
                .as_ref()
                .unwrap()
                .pending_keys
                .is_empty()
        );
        press(&mut app, KeyCode::Char(last));
        assert_undecided(&app, &format!("Ctrl-g {last}"));
        app.handle_input(InputEvent::Key(KeyStroke::ctrl('g')))
            .unwrap();
        press(&mut app, KeyCode::Enter);
        assert_undecided(&app, &format!("Ctrl-g Enter after Ctrl-g {last}"));
        press(&mut app, KeyCode::Enter);
        assert!(matches!(
            app.context_ui.decision,
            Some(Decision::Grant { .. })
        ));
    }
}

/// The review's prefix ends where the router's do: when the window loses
/// focus or no frontend is attached, and when a pane preview above the
/// review reads a key, which also shows its own prefix rather than the
/// review's.
#[test]
fn focus_loss_and_a_pane_preview_above_drop_the_review_prefix() {
    let pending = |app: &App| {
        !app.context_ui
            .surface
            .as_ref()
            .unwrap()
            .pending_keys
            .is_empty()
    };
    let mut app = long_grant(41);
    present(&mut app, 1);
    press(&mut app, KeyCode::Char('g'));
    assert!(pending(&app));
    assert!(app.cancel_frontend_input(), "something was pending");
    assert!(!pending(&app));
    assert_eq!(app.live_pending_display(), None);
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.context_ui.surface.as_ref().unwrap().top, 0, "e alone");

    let mut app = long_grant(41);
    app.split(crate::layout::Axis::Horizontal, None).unwrap();
    app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
        0, 0, 100, 32,
    )));
    present(&mut app, 1);
    press(&mut app, KeyCode::Char('g'));
    app.begin_resize();
    assert!(app.pane_resize.is_some());
    assert_eq!(
        app.live_pending_display(),
        None,
        "the preview reads keys, not the review"
    );
    press(&mut app, KeyCode::Escape);
    assert!(app.pane_resize.is_none(), "the preview took the key");
    assert!(app.context_overlay_active());
    assert!(!pending(&app));
}

/// A title the person gives a prefix of the review shows with its keys.
#[test]
fn the_review_s_pending_line_shows_the_person_s_title() {
    let mut app = ready();
    configure_review(
        &mut app,
        "control-tables: {context-review: {g: {menu: Go}}}",
    );
    press(&mut app, KeyCode::Char('g'));
    assert_eq!(
        app.live_pending_display().as_deref(),
        Some("g … Go (context-review; Esc drops the keys)")
    );
}

/// The review's option keys are entries: moved with `null` and an entry of
/// the person's, they work on the new keys, the old keys do nothing, the
/// labels name the new keys, and the moved revoke key passes exactly the
/// gates `x` passes by default.
#[test]
fn moved_option_keys_work_with_the_gates_of_the_built_in_ones() {
    const MOVED: &str = "control-tables: {context-review: {x: null, F5: revoke, '1': null, F6: toggle-read, r: null, F7: toggle-remember}}";
    // Each way of pressing the key, on a fresh review.
    type Press = fn(&mut App, KeyStroke);
    let ways: [(&str, Press); 5] = [
        ("fresh", |app, key| {
            app.handle_input(InputEvent::Key(key)).unwrap();
        }),
        ("unpresented", |app, key| {
            app.note_context_frame(80, 22, 2);
            app.handle_input(InputEvent::Key(key)).unwrap();
        }),
        ("held", |app, key| {
            app.handle_repeated_input(InputEvent::Key(key)).unwrap();
        }),
        ("replayed", |app, key| {
            app.handle_replayed_input(InputEvent::Key(key)).unwrap();
        }),
        ("recording", |app, key| {
            app.recording_macro = Some('a');
            app.handle_input(InputEvent::Key(key)).unwrap();
        }),
    ];
    let revoked = |app: &App| matches!(&app.context_ui.decision, Some(Decision::Revoke(_)));
    for (way, press_key) in ways {
        let mut built_in = ready();
        press_key(&mut built_in, KeyStroke::char('x'));
        let mut moved = ready();
        configure_review(&mut moved, MOVED);
        press_key(&mut moved, KeyStroke::plain(KeyCode::Function(5)));
        assert_eq!(revoked(&moved), revoked(&built_in), "{way}");
        assert_eq!(
            moved.context_overlay_active(),
            built_in.context_overlay_active(),
            "{way}"
        );
    }
    // The old keys do nothing; the new ones choose and are named.
    let mut app = ready();
    configure_review(&mut app, MOVED);
    for old in ['x', '1', 'r'] {
        press(&mut app, KeyCode::Char(old));
        assert!(app.context_ui.decision.is_none(), "{old}");
        assert!(permissions(&app).is_empty(), "{old}");
    }
    press(&mut app, KeyCode::Function(6));
    assert_eq!(permissions(&app), BTreeSet::from([Permission::Read]));
    press(&mut app, KeyCode::Function(7));
    assert!(app.context_ui.surface.as_ref().unwrap().grant.remember);
    let text = app
        .context_overlay()
        .unwrap()
        .rows
        .iter()
        .map(|row| row.label.clone())
        .collect::<Vec<_>>()
        .join("\n");
    for label in ["F6 [x]", "F7 [x]", "F5"] {
        assert!(text.contains(label), "{label} in {text}");
    }
    // A sequence may not run an option, nor revoke after its first step.
    for refused in [
        "control-tables: {context-review: {g x: revoke}}",
        "control-tables: {context-review: {F5: [toggle-read, revoke]}}",
        "control-tables: {context-review: {g 1: toggle-read}}",
    ] {
        let compiled = crate::keymap::configured::compile(
            &serde_yaml::from_str(refused).unwrap(),
            &app.keymap,
        );
        assert_eq!(compiled.errors.len(), 1, "{refused}: {:?}", compiled.errors);
    }
}
