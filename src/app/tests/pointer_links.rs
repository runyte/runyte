// SPDX-License-Identifier: MPL-2.0

use super::*;

type OpenedLinks = Arc<Mutex<Vec<String>>>;

fn fixture() -> (crate::test_support::TestRuntimeRoot, App, OpenedLinks) {
    let root = crate::test_support::TestRuntimeRoot::new("pointer-links").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    let opened = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&opened);
    app.ports.browser = Box::new(move |url| {
        recorded.lock().unwrap().push(url.to_owned());
        Ok(external_open::Dispatch::Accepted)
    });
    (root, app, opened)
}

fn geometry(width: u16) -> FrameGeometry {
    FrameGeometry {
        screen: Rect {
            width,
            height: 12,
            ..Rect::default()
        },
        editor: Rect {
            width,
            height: 10,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    }
}

fn link_modifier() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::SUPER
    } else {
        Modifiers::CONTROL
    }
}

fn click(app: &mut App, view: &PreparedView, column: u16, row: u16) {
    for kind in [
        PointerEventKind::Down(PointerButton::Left),
        PointerEventKind::Drag(PointerButton::Left),
        PointerEventKind::Up(PointerButton::Left),
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column,
                row,
                modifiers: link_modifier(),
            },
            view,
        )
        .unwrap();
    }
    assert!(app.pointer_link_pressed.is_none());
    assert!(app.pointer_drag.is_none());
}

fn text_cell(app: &App, view: &PreparedView, pane: usize, offset: usize) -> (u16, u16) {
    let body = view.pane(pane).unwrap().body;
    for row in body.y..body.y + body.height {
        for column in body.x..body.x + body.width {
            if app.pointer_text_offset(view, pane, column, row) == Some(offset) {
                return (column, row);
            }
        }
    }
    panic!("offset {offset} is not visible");
}

#[test]
fn native_link_click_uses_clicked_pane_and_markdown_label_not_selection() {
    let (root, mut app, opened) = fixture();
    let source = root.join("links.md");
    fs::write(
        &source,
        "[docs](https://example.com/clicked)\nhttps://wrong.example.com\n",
    )
    .unwrap();
    app.open_file(source).unwrap();
    let pane = app.active_pane;
    app.active_mut()
        .replace_selection(Selection::single(Range::new(36, 50)));
    app.split(Axis::Horizontal, None).unwrap();
    let other = app.active_pane;
    assert_ne!(pane, other);
    let view = app.prepare_view(geometry(100));
    let (column, row) = text_cell(&app, &view, pane, 2);
    click(&mut app, &view, column, row);
    assert_eq!(app.active_pane, pane);
    assert_eq!(*opened.lock().unwrap(), ["https://example.com/clicked"]);
}

/// A border resizes whatever modifier is held, the one of a link included.
#[test]
fn a_link_press_on_a_pane_border_resizes_and_a_link_still_opens() {
    for style in [
        crate::config::PaneStyle::Framed,
        crate::config::PaneStyle::Compact,
    ] {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let case = format!("{style:?} {axis:?}");
            let (_root, mut app, opened) = fixture();
            app.config.editor.pane_style = style;
            seed(&mut app, "https://example.com/beside\n");
            app.split(axis, None).unwrap();
            let view = app.prepare_view(geometry(100));
            let (column, row) = (0..10)
                .flat_map(|row| (0..100).map(move |column| (column, row)))
                .find(|(column, row)| pointer_resize_pair(&view, *column, *row).is_some())
                .unwrap();
            let (first, _, _) = pointer_resize_pair(&view, column, row).unwrap();
            let event = |kind, column, row| PointerEvent {
                kind,
                column,
                row,
                modifiers: link_modifier(),
            };
            let down = PointerEventKind::Down(PointerButton::Left);
            app.handle_pointer(event(down, column, row), &view).unwrap();
            assert!(
                matches!(app.pointer_drag, Some(PointerDrag::Resize { .. })),
                "{case}"
            );
            assert!(app.pointer_link_pressed.is_none(), "{case}");
            let (column, row) = match axis {
                Axis::Horizontal => (column - 10, row),
                Axis::Vertical => (column, row - 1),
            };
            let drag = PointerEventKind::Drag(PointerButton::Left);
            app.handle_pointer(event(drag, column, row), &view).unwrap();
            let up = PointerEventKind::Up(PointerButton::Left);
            app.handle_pointer(event(up, column, row), &view).unwrap();
            assert!(app.pointer_drag.is_none(), "{case}");
            let resized = app.prepare_view(geometry(100));
            assert_ne!(
                resized.pane(first).unwrap().area,
                view.pane(first).unwrap().area,
                "{case}"
            );
            assert!(opened.lock().unwrap().is_empty(), "{case}");

            let (column, row) = text_cell(&app, &resized, first, 3);
            click(&mut app, &resized, column, row);
            assert_eq!(
                *opened.lock().unwrap(),
                ["https://example.com/beside"],
                "{case}"
            );
        }
    }
}

/// A floating pane covers the border beneath it.
#[test]
fn a_link_in_a_floating_pane_opens_above_a_border() {
    let (_root, mut app, opened) = fixture();
    seed(&mut app, &"https://example.com/above ".repeat(40));
    app.split(Axis::Horizontal, None).unwrap();
    app.prepare_view(geometry(100));
    app.float_active_pane();
    let pane = app.active_pane;
    assert!(app.is_floating(pane));
    app.focus_placement(0);
    app.split(Axis::Horizontal, None).unwrap();
    app.focus_placement(pane);
    let view = app.prepare_view(geometry(100));
    let body = view.pane(pane).unwrap().body;
    let (column, row) = (body.y..body.y + body.height)
        .flat_map(|row| (body.x..body.x + body.width).map(move |column| (column, row)))
        .find(|(column, row)| {
            pointer_resize_pair(&view, *column, *row).is_some()
                && app
                    .pointer_text_offset(&view, pane, *column, *row)
                    .is_some()
        })
        .unwrap();
    click(&mut app, &view, column, row);
    assert_eq!(opened.lock().unwrap().len(), 1);
}

#[test]
fn native_link_click_rendered_markdown_follows_relative_path_and_heading() {
    let (root, mut app, _) = fixture();
    let notes = root.join("notes");
    fs::create_dir(&notes).unwrap();
    let source = notes.join("source.md");
    let target = notes.join("target.md");
    fs::write(&source, "[Chapter](target.md#second)\n").unwrap();
    fs::write(&target, "# First\n\n# Second\n").unwrap();
    app.open_file(source).unwrap();
    press(&mut app, '?');
    let rendered = app.active().buffer;
    assert!(app.active_buffer().markdown_render_source().is_some());
    let offset = text(&app).find("Chapter").unwrap();
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, offset);
    click(&mut app, &view, column, row);
    assert_ne!(app.active().buffer, rendered);
    assert_eq!(app.active_buffer().path.as_ref(), Some(&target));
    assert_eq!(cursor(&app).row, 2);
}

#[test]
fn native_link_click_uses_wrapped_and_scrolled_text_and_rejects_blank_cells() {
    for wrap in [false, true] {
        let (_root, mut app, opened) = fixture();
        app.config.editor.line_numbers = false;
        app.config.editor.soft_wrap = wrap;
        seed(&mut app, "ab\t界 https://example.com/long/path");
        let head = if wrap { 16 } else { 2 };
        app.active_mut().replace_selection(Selection::point(head));
        app.active_mut().scroll_col = if wrap { 0 } else { 2 };
        app.active_mut().preserve_scroll = true;
        let view = app.prepare_view(geometry(24));
        let (column, row) = text_cell(&app, &view, app.active_pane, 16);
        click(&mut app, &view, column, row);
        assert_eq!(*opened.lock().unwrap(), ["https://example.com/long/path"]);
        let pane = view.pane(app.active_pane).unwrap();
        click(
            &mut app,
            &view,
            pane.body.x,
            pane.body.y + pane.body.height - 1,
        );
        assert_eq!(opened.lock().unwrap().len(), 1);
    }
}

#[test]
fn native_link_click_obeys_overlays_and_rejects_stale_panes() {
    let (root, mut app, opened) = fixture();
    seed(&mut app, "https://example.com");
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, 3);
    press(&mut app, ':');
    click(&mut app, &view, column, row);
    assert_eq!(app.mode, Mode::Command);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    let path = root.join("other.txt");
    fs::write(&path, "https://wrong.example.com").unwrap();
    app.open_file(path).unwrap();
    click(&mut app, &view, column, row);
    assert!(opened.lock().unwrap().is_empty());
}

#[test]
fn native_link_click_terminal_links_preserves_live_or_frozen_state_and_owns_release() {
    for (review, zen) in [(false, false), (true, false), (false, true), (true, true)] {
        let (_root, mut app, opened) = fixture();
        let terminal = app.terminals.insert_test_session(20, 8);
        app.active_mut().terminal = Some(terminal);
        app.mode = Mode::Insert;
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"\x1b[?1000h\x1b[?1006hhttps://example.com/long/path".to_vec(),
        });
        if review {
            let session = app.terminals.get_mut(terminal).unwrap();
            session.begin_review();
            session.select_all_review();
            app.apply_terminal_output(TerminalOutput::Bytes {
                id: terminal,
                bytes: b"\x1b[2J\x1b[Hhttps://wrong.example".to_vec(),
            });
        }
        app.mode = if review { Mode::Select } else { Mode::Insert };
        if zen {
            app.config.editor.zen_width = 20;
            app.toggle_maximized(MaximizedView::Zen);
        }
        let view = app.prepare_view(geometry(if zen { 62 } else { 22 }));
        let body = view.pane(app.active_pane).unwrap().body;
        let session = app.terminals.get(terminal).unwrap();
        let revision = session.revision();
        let generation = session.input_generation();
        let anchor = session.review_selection_anchor();
        // The continuation row resolves to the full URL, not just its suffix.
        click(&mut app, &view, body.x + 2, body.y + 1);
        assert_eq!(*opened.lock().unwrap(), ["https://example.com/long/path"]);
        assert_eq!(app.active_terminal(), Some(terminal));
        assert_eq!(app.mode, if review { Mode::Select } else { Mode::Insert });
        let session = app.terminals.get(terminal).unwrap();
        assert_eq!(session.reviewing(), review);
        assert_eq!(session.revision(), revision);
        assert_eq!(session.input_generation(), generation);
        assert_eq!(session.review_selection_anchor(), anchor);
        assert!(session.live());
        // Releasing Control before the mouse must not forward a stray release.
        app.handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Left),
                column: body.x + 2,
                row: body.y + 1,
                modifiers: link_modifier(),
            },
            &view,
        )
        .unwrap();
        app.handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Up(PointerButton::Left),
                column: body.x + 2,
                row: body.y + 1,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
        assert_eq!(
            app.terminals.get(terminal).unwrap().input_generation(),
            generation
        );
    }
}

#[test]
fn tui_ctrl_click_still_belongs_to_terminal_mouse_reporting() {
    let (_root, mut app, opened) = fixture();
    app.native_media = false;
    let terminal = app.terminals.insert_test_session(40, 8);
    app.active_mut().terminal = Some(terminal);
    app.mode = Mode::Insert;
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"\x1b[?1000h\x1b[?1006hhttps://example.com".to_vec(),
    });
    let view = app.prepare_view(geometry(42));
    let body = view.pane(app.active_pane).unwrap().body;
    click(&mut app, &view, body.x + 3, body.y);
    assert!(opened.lock().unwrap().is_empty());
    assert!(app.terminals.get(terminal).unwrap().input_generation() > 0);
}

#[test]
fn native_link_click_resolves_terminal_relative_paths_without_creating_review() {
    let (root, mut app, _) = fixture();
    let directory = root.join("terminal");
    fs::create_dir(&directory).unwrap();
    let target = directory.join("file.txt");
    fs::write(&target, "target").unwrap();
    let terminal = app.terminals.insert_test_session(40, 8);
    app.active_mut().terminal = Some(terminal);
    app.mode = Mode::Insert;
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: format!(
            "\x1b]7;{}\x07界 file.txt",
            crate::lsp::path_to_uri(&directory).unwrap().as_str()
        )
        .into_bytes(),
    });
    // OSC 7 uses a file URI, which drops the Windows verbatim path prefix.
    // Compare filesystem identities rather than the two path spellings.
    assert_eq!(
        app.terminals
            .get(terminal)
            .unwrap()
            .directory()
            .canonicalize()
            .unwrap(),
        directory.canonicalize().unwrap()
    );
    let view = app.prepare_view(geometry(42));
    let body = view.pane(app.active_pane).unwrap().body;
    click(&mut app, &view, body.x + 5, body.y);
    assert_eq!(
        app.active_buffer()
            .path
            .as_ref()
            .unwrap()
            .canonicalize()
            .unwrap(),
        target.canonicalize().unwrap()
    );
    assert!(app.active_terminal().is_none());
    assert_eq!(app.mode, Mode::Normal);
    let session = app.terminals.get(terminal).unwrap();
    assert!(!session.reviewing());
    assert!(session.live());
}

#[test]
fn extra_link_click_modifiers_remain_terminal_input() {
    let (_root, mut app, opened) = fixture();
    let terminal = app.terminals.insert_test_session(40, 8);
    app.active_mut().terminal = Some(terminal);
    app.mode = Mode::Insert;
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"\x1b[?1000h\x1b[?1006hhttps://example.com".to_vec(),
    });
    let view = app.prepare_view(geometry(42));
    let body = view.pane(app.active_pane).unwrap().body;
    for modifier in [Modifiers::SHIFT, Modifiers::ALT] {
        let generation = app.terminals.get(terminal).unwrap().input_generation();
        app.handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Left),
                column: body.x + 3,
                row: body.y,
                modifiers: link_modifier() | modifier,
            },
            &view,
        )
        .unwrap();
        assert!(app.terminals.get(terminal).unwrap().input_generation() > generation);
        assert!(opened.lock().unwrap().is_empty());
    }
}

#[test]
fn native_link_click_leaves_tree_focus_for_active_and_inactive_terminals() {
    for inactive in [false, true] {
        let (_root, mut app, opened) = fixture();
        let terminal = app.terminals.insert_test_session(40, 8);
        app.active_mut().terminal = Some(terminal);
        let pane = app.active_pane;
        app.mode = Mode::Insert;
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"https://example.com/tree".to_vec(),
        });
        if inactive {
            app.panes.insert(1, Pane::new(0));
            app.layout = Layout::Split {
                axis: Axis::Horizontal,
                ratio: u16::MAX / 2,
                first: Box::new(Layout::Pane(pane)),
                second: Box::new(Layout::Pane(1)),
            };
            app.active_pane = 1;
            app.mode = Mode::Normal;
        }
        app.enter_directory_tree();
        assert!(app.directory_tree.focused);
        let view = app.prepare_view(geometry(120));
        let body = view.pane(pane).unwrap().body;
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .resize(body.width as usize, body.height as usize);
        click(&mut app, &view, body.x + 8, body.y);
        assert_eq!(*opened.lock().unwrap(), ["https://example.com/tree"]);
        assert!(!app.directory_tree.focused);
        assert_eq!(app.active_pane, pane);
        assert_eq!(app.mode, Mode::Insert);
        assert!(!app.terminals.get(terminal).unwrap().reviewing());
    }
}

#[test]
fn native_link_click_reports_open_failures_and_runs_buffer_lifecycle() {
    let (root, mut app, _) = fixture();
    open_filler_special_buffers(&mut app, SPECIAL_BUFFER_RETENTION_LIMIT);
    let target = root.join("target.txt");
    fs::write(&target, "target").unwrap();
    app.open_virtual_page(
        GeneratedViewIdentity::Named("pointer-links".into()),
        "[links]".into(),
        "target.txt\n",
        ContentAlignment::default(),
    );
    assert!(app.closed_buffers.is_empty());
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, 3);
    click(&mut app, &view, column, row);
    assert_eq!(app.active_buffer().path.as_ref(), Some(&target));
    assert!(
        !app.closed_buffers.is_empty(),
        "navigation retires old special buffers"
    );

    let source = root.join("failure.txt");
    fs::write(&source, "https://example.com/failure").unwrap();
    app.open_file(source).unwrap();
    app.ports.browser = Box::new(|_| bail!("test browser unavailable"));
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, 3);
    // Errors are reported as a changed frame, not lost as pointer failures.
    click(&mut app, &view, column, row);
    assert_eq!(app.unread_notification_counts().errors, 1);
    assert!(app.status.contains("test browser unavailable"));
}

fn link_spelling() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd-left-click"
    } else {
        "Ctrl-left-click"
    }
}

#[test]
fn native_link_click_echoes_gesture_and_outcome_on_the_interaction_line() {
    let (root, mut app, opened) = fixture();
    let target = root.join("target.txt");
    fs::write(&target, "target").unwrap();
    let source = root.join("links.txt");
    fs::write(&source, "https://example.com/echo\ntarget.txt\n").unwrap();
    app.open_file(source.clone()).unwrap();
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, 3);
    click(&mut app, &view, column, row);
    assert_eq!(*opened.lock().unwrap(), ["https://example.com/echo"]);
    assert_eq!(
        app.displayed_status_message(),
        format!(
            "{} (opened https://example.com/echo in the default browser)",
            link_spelling()
        )
    );
    assert!(!app.displayed_status_message_is_error());

    // A click that reaches no pane is not a link action and keeps the echo.
    click(&mut app, &view, 0, 11);
    assert!(app.displayed_status_message().contains("example.com/echo"));

    let (column, row) = text_cell(&app, &view, app.active_pane, 26);
    click(&mut app, &view, column, row);
    assert_eq!(app.active_buffer().path.as_ref(), Some(&target));
    // The echo names the opened path; Windows may spell it canonically.
    let echo = app.displayed_status_message();
    assert!(echo.starts_with(&format!("{} (opened ", link_spelling())));
    assert!(echo.ends_with("target.txt)"));

    app.open_file(source).unwrap();
    app.ports.browser = Box::new(|_| bail!("test browser unavailable"));
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, 3);
    click(&mut app, &view, column, row);
    assert!(app.displayed_status_message().starts_with(link_spelling()));
    assert!(
        app.displayed_status_message()
            .contains("test browser unavailable")
    );
    assert!(app.displayed_status_message_is_error());
}

#[test]
fn native_link_click_echo_follows_a_pending_browser_launch_to_completion() {
    let (root, mut app, _) = fixture();
    let source = root.join("links.txt");
    fs::write(&source, "https://example.com/pending\n").unwrap();
    app.open_file(source).unwrap();
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, 3);
    for outcome in [Ok(()), Err(anyhow::anyhow!("browser refused"))] {
        let now = Instant::now();
        let (sender, ticket) = external_open::LaunchTicket::channel(now + Duration::from_secs(5));
        let ticket = Mutex::new(Some(ticket));
        app.ports.browser = Box::new(move |_| {
            Ok(external_open::Dispatch::Pending(
                ticket.lock().unwrap().take().unwrap(),
            ))
        });
        click(&mut app, &view, column, row);
        assert_eq!(
            app.displayed_status_message(),
            format!("{} (Opening external application…)", link_spelling())
        );
        let failed = outcome.is_err();
        sender.send(outcome).unwrap();
        assert!(app.poll_external_opens(now));
        if failed {
            assert!(app.displayed_status_message().contains("browser refused"));
            assert!(app.displayed_status_message_is_error());
        } else {
            assert_eq!(
                app.displayed_status_message(),
                format!(
                    "{} (opened https://example.com/pending in the default browser)",
                    link_spelling()
                )
            );
        }
    }
}

#[test]
fn remapped_pointer_link_captures_button_and_uses_effective_feedback() {
    let (_root, mut app, opened) = fixture();
    seed(&mut app, "https://example.com/remapped\n");
    let compiled = crate::keymap::Keymap::with_pointer_tables(
        "pointer: {text: {Ctrl-LeftClick: null, Super-LeftClick: null, Ctrl-MiddleClick: open-link}}",
    );
    assert!(compiled.errors.is_empty());
    app.set_keymap(compiled.keymap);
    let view = app.prepare_view(geometry(80));
    let (column, row) = text_cell(&app, &view, app.active_pane, 5);
    let event = PointerEvent {
        kind: PointerEventKind::Down(PointerButton::Middle),
        column,
        row,
        modifiers: Modifiers::CONTROL,
    };
    app.handle_pointer(event, &view).unwrap();
    assert_eq!(&*opened.lock().unwrap(), &["https://example.com/remapped"]);
    assert!(
        app.snapshot(&view)
            .status
            .interaction_line
            .contains("Ctrl-MiddleClick")
    );
    let selection = app.active().selection.clone();
    app.set_keymap(Arc::new(crate::keymap::default_keymap().clone()));
    for kind in [
        PointerEventKind::Up(PointerButton::Right),
        PointerEventKind::Drag(PointerButton::Middle),
        PointerEventKind::Up(PointerButton::Middle),
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column: column + 4,
                modifiers: Modifiers::NONE,
                ..event
            },
            &view,
        )
        .unwrap();
    }
    assert_eq!(app.active().selection, selection);
    assert!(app.pointer_link_pressed.is_none());
}

#[test]
fn terminal_zen_centres_resizes_and_restores_the_screen() {
    for alternate in [false, true] {
        let (_root, mut app, _) = fixture();
        let terminal = app.terminals.insert_test_session(60, 8);
        app.active_mut().terminal = Some(terminal);
        app.mode = Mode::Insert;
        app.config.editor.zen_width = 20;
        if alternate {
            app.apply_terminal_output(TerminalOutput::Bytes {
                id: terminal,
                bytes: b"\x1b[?1049h".to_vec(),
            });
        }
        app.toggle_maximized(MaximizedView::Zen);
        for (width, x, columns) in [(62, 21, 20), (17, 1, 15), (63, 21, 20)] {
            let view = app.prepare_view(geometry(width));
            let pane = view.pane(app.active_pane).unwrap();
            assert_eq!(pane.area.width, width);
            assert_eq!(
                pane.body,
                Rect {
                    x,
                    y: 1,
                    width: columns,
                    height: 8
                }
            );
            assert_eq!(
                app.terminals.get(terminal).unwrap().columns(),
                usize::from(columns)
            );
            app.apply_terminal_output(TerminalOutput::Bytes {
                id: terminal,
                bytes: b"\x1b[2J\x1b[Hzen".to_vec(),
            });
            let snapshot = app.snapshot(&view);
            let terminal_pane = snapshot.pane(app.active_pane).unwrap();
            assert_eq!(terminal_pane.body, pane.body);
            assert_eq!(
                terminal_pane.terminal.as_ref().unwrap().cursor,
                Some((0, 3))
            );
            let mut display =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 12)).unwrap();
            display
                .draw(|frame| {
                    crate::ui::render_exact_colors_for_test(
                        frame,
                        &app,
                        &snapshot,
                        &crate::key_hints::KeyHintState::default(),
                    )
                })
                .unwrap();
            let cells = display.backend().buffer();
            assert_eq!(cells[(x, 1)].symbol(), "z");
            assert_eq!(cells[(x + 1, 1)].symbol(), "e");
            assert_eq!(cells[(x + 2, 1)].symbol(), "n");
            for column in 1..x {
                assert_eq!(cells[(column, 1)].symbol(), " ");
            }
            for column in x + columns..width - 1 {
                assert_eq!(cells[(column, 1)].symbol(), " ");
            }
            assert_eq!(app.mode, Mode::Insert);
        }
        app.toggle_maximized(MaximizedView::Zen);
        let view = app.prepare_view(geometry(62));
        assert_eq!(
            view.pane(app.active_pane).unwrap().body,
            Rect {
                x: 1,
                y: 1,
                width: 60,
                height: 8
            }
        );
        assert_eq!(app.terminals.get(terminal).unwrap().columns(), 60);
    }
}

#[test]
fn terminal_zen_left_and_right_place_the_screen_against_one_side() {
    // Each case is a pane width, the screen's first column and its width. The
    // 17-cell pane is narrower than the Zen width, so it has no margin on
    // either side.
    for (view, cases) in [
        (
            MaximizedView::ZenLeft,
            [(62, 1, 20), (17, 1, 15), (63, 1, 20)],
        ),
        (
            MaximizedView::ZenRight,
            [(62, 41, 20), (17, 1, 15), (63, 42, 20)],
        ),
    ] {
        let (_root, mut app, _) = fixture();
        let terminal = app.terminals.insert_test_session(60, 8);
        app.active_mut().terminal = Some(terminal);
        app.mode = Mode::Insert;
        app.config.editor.zen_width = 20;
        app.toggle_maximized(view);
        for (width, x, columns) in cases {
            let prepared = app.prepare_view(geometry(width));
            let pane = prepared.pane(app.active_pane).unwrap();
            assert_eq!(pane.area.width, width);
            assert_eq!(
                pane.body,
                Rect {
                    x,
                    y: 1,
                    width: columns,
                    height: 8
                },
                "{view:?} at {width}"
            );
            assert_eq!(
                app.terminals.get(terminal).unwrap().columns(),
                usize::from(columns)
            );
            assert_eq!(
                app.pane_cells(app.active_pane),
                (usize::from(columns), 8),
                "a terminal opened here starts at the Zen width"
            );
            app.apply_terminal_output(TerminalOutput::Bytes {
                id: terminal,
                bytes: b"\x1b[2J\x1b[Hzen".to_vec(),
            });
            let snapshot = app.snapshot(&prepared);
            let terminal_pane = snapshot.pane(app.active_pane).unwrap();
            assert_eq!(terminal_pane.body, pane.body);
            assert_eq!(terminal_pane.title.maximized, Some(view));
            let mut display =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, 12)).unwrap();
            display
                .draw(|frame| {
                    crate::ui::render_exact_colors_for_test(
                        frame,
                        &app,
                        &snapshot,
                        &crate::key_hints::KeyHintState::default(),
                    )
                })
                .unwrap();
            let cells = display.backend().buffer();
            assert_eq!(cells[(x, 1)].symbol(), "z");
            assert_eq!(cells[(x + 1, 1)].symbol(), "e");
            assert_eq!(cells[(x + 2, 1)].symbol(), "n");
            for column in (1..x).chain(x + columns..width - 1) {
                assert_eq!(cells[(column, 1)].symbol(), " ", "{view:?} column {column}");
            }
            assert_eq!(app.mode, Mode::Insert);
        }
        app.toggle_maximized(view);
        let prepared = app.prepare_view(geometry(62));
        assert_eq!(
            prepared.pane(app.active_pane).unwrap().body,
            Rect {
                x: 1,
                y: 1,
                width: 60,
                height: 8
            }
        );
        assert_eq!(app.terminals.get(terminal).unwrap().columns(), 60);
    }
}

#[test]
fn terminal_zen_variants_switch_without_leaving_zen() {
    let (_root, mut app, _) = fixture();
    let terminal = app.terminals.insert_test_session(60, 8);
    app.active_mut().terminal = Some(terminal);
    app.config.editor.zen_width = 20;
    // Every step asks for a view other than the one showing, so each switches.
    for (view, x) in [
        (MaximizedView::ZenLeft, 1),
        (MaximizedView::ZenRight, 41),
        (MaximizedView::Zen, 21),
        (MaximizedView::ZenLeft, 1),
    ] {
        app.toggle_maximized(view);
        assert_eq!(app.maximized_view(app.active_pane), Some(view));
        let prepared = app.prepare_view(geometry(62));
        let body = prepared.pane(app.active_pane).unwrap().body;
        assert_eq!((body.x, body.width), (x, 20), "{view:?}");
        assert_eq!(app.terminals.get(terminal).unwrap().columns(), 20);
    }
    app.toggle_maximized(MaximizedView::ZenLeft);
    assert_eq!(app.maximized_view(app.active_pane), None);
    app.prepare_view(geometry(62));
    assert_eq!(app.terminals.get(terminal).unwrap().columns(), 60);
}

#[test]
fn terminal_zen_right_margin_does_not_forward_mouse_input() {
    let (_root, mut app, _) = fixture();
    let terminal = app.terminals.insert_test_session(20, 8);
    app.active_mut().terminal = Some(terminal);
    app.config.editor.zen_width = 20;
    app.mode = Mode::Insert;
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"\x1b[?1000h\x1b[?1006h".to_vec(),
    });
    app.toggle_maximized(MaximizedView::ZenRight);
    let view = app.prepare_view(geometry(62));
    let generation = app.terminals.get(terminal).unwrap().input_generation();
    // The screen is columns 41 to 60; everything left of it is margin.
    for column in [1, 21, 40] {
        app.handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Left),
                column,
                row: 1,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
    }
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        generation
    );
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: 41,
            row: 1,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        generation + 1
    );
}

#[test]
fn terminal_zen_margins_do_not_forward_mouse_input() {
    let (_root, mut app, _) = fixture();
    let terminal = app.terminals.insert_test_session(20, 8);
    app.active_mut().terminal = Some(terminal);
    app.config.editor.zen_width = 20;
    app.mode = Mode::Insert;
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"\x1b[?1000h\x1b[?1006h".to_vec(),
    });
    app.toggle_maximized(MaximizedView::Zen);
    let view = app.prepare_view(geometry(62));
    let generation = app.terminals.get(terminal).unwrap().input_generation();
    for column in [1, 20, 41, 60] {
        app.handle_pointer(
            PointerEvent {
                kind: PointerEventKind::Down(PointerButton::Left),
                column,
                row: 1,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
    }
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        generation
    );
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Left),
            column: 21,
            row: 1,
            modifiers: Modifiers::NONE,
        },
        &view,
    )
    .unwrap();
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        generation + 1
    );
}
