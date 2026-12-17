// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::test_support::TestRuntimeRoot;

#[test]
fn native_media_opens_through_commands_and_explorer_without_a_save_target() {
    let root = TestRuntimeRoot::new("media-open").unwrap();
    let path = root.join("photo.png");
    let original = b"\x89PNG\0binary fixture";
    fs::write(&path, original).unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.execute(parse_colon_command(&format!("open {}", path.display())).unwrap())
        .unwrap();
    assert_eq!(
        app.active_buffer().media_path.as_deref(),
        Some(path.as_path())
    );
    assert!(app.active_buffer().path.is_none());
    assert!(app.active_buffer().is_read_only());
    let id = app.active().buffer;
    let text = app.active_buffer().text().to_string();
    press(&mut app, 'd');
    assert_eq!(app.active_buffer().text().to_string(), text);
    app.execute(parse_colon_command("write").unwrap()).unwrap();
    assert!(!app.active_buffer().dirty);
    assert_eq!(fs::read(&path).unwrap(), original);

    app.open_file(root.to_path_buf()).unwrap();
    let row = (0..app.active_buffer().text().len_lines())
        .find(|row| {
            app.active_buffer()
                .text()
                .line_string(*row)
                .contains("photo.png")
        })
        .unwrap();
    let offset = app.active_buffer().text().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.active().buffer, id, "explorer reuses the media buffer");
    assert!(app.external_target.is_none());
}

#[test]
fn native_launch_keeps_text_positions_and_binary_fallback() {
    let root = TestRuntimeRoot::new("media-launch").unwrap();
    let path = root.join("notes.txt");
    fs::write(&path, "first\nsecond\nthird").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_native_target(LaunchTarget::at(
        &path,
        LaunchPosition {
            line: std::num::NonZeroUsize::new(2).unwrap(),
            column: None,
        },
    ))
    .unwrap();
    assert_eq!(app.active().cursor(app.active_buffer()).row, 1);
    assert!(!app.active_buffer().is_read_only());
    let binary = root.join("unknown.bin");
    fs::write(&binary, b"\0binary").unwrap();
    app.open_file(binary).unwrap();
    assert!(app.external_target.is_some());
}

#[test]
fn terminal_frontend_keeps_external_media_opening() {
    let root = TestRuntimeRoot::new("media-tui").unwrap();
    let path = root.join("photo.png");
    fs::write(&path, b"\0PNG").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.open_file(path).unwrap();
    assert!(app.external_target.is_some());
    assert!(app.buffers.iter().all(|buffer| buffer.media_path.is_none()));
}

#[test]
fn missing_media_does_not_replace_the_current_pane() {
    let root = TestRuntimeRoot::new("media-missing").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    let id = app.active().buffer;
    assert!(app.open_file(root.join("missing.PDF")).is_err());
    assert_eq!(app.active().buffer, id);
}

#[test]
fn native_startup_preserves_first_target_and_first_explicit_position() {
    let root = TestRuntimeRoot::new("media-targets").unwrap();
    let first = root.join("first.txt");
    let second = root.join("second.txt");
    fs::write(&first, "one\ntwo\nthree").unwrap();
    fs::write(&second, "other").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    let at = |line| {
        LaunchTarget::at(
            &first,
            LaunchPosition {
                line: std::num::NonZeroUsize::new(line).unwrap(),
                column: None,
            },
        )
    };
    app.open_native_targets(vec![
        LaunchTarget::new(&first),
        at(2),
        LaunchTarget::new(second),
        at(3),
    ])
    .unwrap();
    assert_eq!(app.active_buffer().path.as_ref(), Some(&first));
    assert_eq!(app.active().cursor(app.active_buffer()).row, 1);
}

#[test]
fn native_startup_restores_first_directory_after_retargeting() {
    let root = TestRuntimeRoot::new("media-launch-directories").unwrap();
    let first = root.join("first");
    let second = root.join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    for name in ["a", "b", "c"] {
        fs::write(first.join(name), "").unwrap();
    }
    let text = root.join("notes.txt");
    fs::write(&text, "notes").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_native_targets(vec![
        LaunchTarget::at(
            &first,
            LaunchPosition {
                line: std::num::NonZeroUsize::new(2).unwrap(),
                column: None,
            },
        ),
        LaunchTarget::new(&second),
        LaunchTarget::new(&text),
    ])
    .unwrap();
    assert_eq!(app.active_buffer().path.as_ref(), Some(&first));
    assert_eq!(app.cursor_position().row, 1);
    assert!(
        app.buffers
            .iter()
            .any(|buffer| buffer.path.as_ref() == Some(&text))
    );
}

#[test]
fn native_pdf_launch_positions_wait_for_metadata_and_apply_once() {
    for (line, pages, expected) in [(2, 4, 1), (20, 4, 3), (2, 1, 0)] {
        let root = TestRuntimeRoot::new("media-launch-pages").unwrap();
        let path = root.join("pages.PDF");
        fs::write(&path, b"%PDF fixture").unwrap();
        let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
        app.native_media = true;
        app.open_native_targets(vec![LaunchTarget::at(
            &path,
            LaunchPosition {
                line: std::num::NonZeroUsize::new(line).unwrap(),
                column: None,
            },
        )])
        .unwrap();
        let id = app.active().buffer;
        assert!(app.launch_positions.contains_key(&id));
        app.update_native_media_pages(&path, 0);
        assert!(app.launch_positions.contains_key(&id));
        app.update_native_media_pages(&path, pages);
        assert_eq!(app.cursor_position().row, expected);
        assert!(!app.launch_positions.contains_key(&id));
        app.active_mut().replace_selection(Selection::point(0));
        app.update_native_media_pages(&path, pages + 1);
        assert_eq!(app.cursor_position().row, 0);
    }
}

#[test]
fn native_background_pdf_launch_position_survives_switches_before_metadata() {
    for reopen in [false, true] {
        let root = TestRuntimeRoot::new("media-background-launch-pages").unwrap();
        let text = root.join("notes.txt");
        let path = root.join("pages.pdf");
        fs::write(&text, "notes").unwrap();
        fs::write(&path, b"%PDF fixture").unwrap();
        let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
        app.native_media = true;
        app.open_native_targets(vec![
            LaunchTarget::new(&text),
            LaunchTarget::at(
                &path,
                LaunchPosition {
                    line: std::num::NonZeroUsize::new(3).unwrap(),
                    column: None,
                },
            ),
        ])
        .unwrap();
        let text_id = app.active().buffer;
        let pdf = app
            .buffers
            .iter()
            .position(|buffer| buffer.media_path.as_ref() == Some(&path))
            .unwrap();
        app.switch_buffer(pdf);
        assert!(app.launch_positions.contains_key(&pdf));
        app.open_file(text.clone()).unwrap();
        app.update_native_media_pages(&path, 4);
        assert_eq!(app.active().buffer, text_id);
        assert_eq!(app.cursor_position().row, 0);
        if reopen {
            app.open_file(path.clone()).unwrap();
        } else {
            app.switch_buffer(pdf);
        }
        assert_eq!(app.cursor_position().row, 2);
        assert!(!app.launch_positions.contains_key(&pdf));
    }
}

#[cfg(unix)]
#[test]
fn native_media_refuses_fifo_without_reading_it() {
    let root = TestRuntimeRoot::new("media-fifo").unwrap();
    let path = root.join("pipe.png");
    let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: the temporary path is NUL terminated and lives for the call.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    assert!(
        app.open_file(path)
            .unwrap_err()
            .to_string()
            .contains("regular file")
    );
}

#[test]
fn native_media_bindings_use_the_registry_and_preserve_pdf_page_motions() {
    use crate::{keymap::BindingScope, media::ViewAction};
    let root = TestRuntimeRoot::new("media-keys").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    assert_eq!(app.key_binding_scope(), BindingScope::Media);
    let id = app.active().buffer;
    app.buffers[id].replace_virtual_text("Page 1\nPage 2\nPage 3");
    press(&mut app, 'j');
    assert!(app.media_requests.is_empty(), "a fitted page turns here");
    assert_eq!(
        app.active_buffer()
            .position_of(app.active().selection.primary().head)
            .row,
        1
    );
    key(&mut app, KeyCode::Char('f'), Modifiers::CONTROL);
    assert_eq!(
        app.active_buffer()
            .position_of(app.active().selection.primary().head)
            .row,
        2
    );
    press(&mut app, '+');
    press(&mut app, 'z');
    press(&mut app, 'f');
    press(&mut app, 'z');
    press(&mut app, 'j');
    press(&mut app, 'y');
    assert_eq!(
        app.media_requests
            .iter()
            .map(|request| request.action)
            .collect::<Vec<_>>(),
        vec![
            ViewAction::ZoomIn,
            ViewAction::Fit,
            ViewAction::PanDown,
            ViewAction::CopySelection
        ]
    );
    assert!(app.media_requests.iter().all(|request| request.path == path
        && request.pane == app.active_pane
        && request.page == 3));
    assert_eq!(fs::read(path).unwrap(), b"%PDF fixture");
}

#[test]
fn media_q_and_escape_go_back_one_step_at_a_time_in_normal_and_select_modes() {
    use crate::media::ViewAction;
    let root = TestRuntimeRoot::new("media-back-alias").unwrap();
    for name in ["pages.pdf", "photo.png"] {
        let path = root.join(name);
        fs::write(&path, b"media fixture").unwrap();
        for select in [false, true] {
            for zoomed in [false, true] {
                for back in [KeyCode::Char('q'), KeyCode::Escape] {
                    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
                    app.native_media = true;
                    app.open_file(path.clone()).unwrap();
                    let pane = app.active_pane;
                    if select {
                        press(&mut app, 'v');
                    }
                    if zoomed {
                        press(&mut app, '+');
                    }
                    app.media_requests.clear();
                    let steps = zoomed
                        .then_some(ViewAction::Fit)
                        .into_iter()
                        .chain(select.then_some(ViewAction::ClearSelection));
                    for step in steps {
                        key(&mut app, back, Modifiers::NONE);
                        assert_eq!(app.mode, Mode::Normal);
                        assert_eq!(app.media_requests.len(), 1);
                        let request = app.media_requests.pop_front().unwrap();
                        assert_eq!(request.action, step);
                        assert_eq!(request.path, path);
                        assert_eq!(request.pane, pane);
                        assert_eq!(app.key_binding_scope(), BindingScope::Media);
                    }
                    key(&mut app, back, Modifiers::NONE);
                    assert_eq!(app.mode, Mode::Normal);
                    assert!(app.media_requests.is_empty());
                    assert_eq!(app.active().shows_pdf_pages(), name == "pages.pdf");
                    assert_eq!(app.active_buffer().is_directory(), name == "photo.png");
                }
            }
        }
    }
}

#[test]
fn pdf_page_shortcuts_and_counted_vertical_requests_use_media_scope() {
    use crate::media::ViewAction;
    let root = TestRuntimeRoot::new("pdf-navigation-keys").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    app.update_native_media_pages(&path, 4);
    assert!(app.config.editor.soft_wrap);
    assert!(!app.pane_soft_wrap(app.active_pane));
    for (next, previous) in [('f', 'b'), ('d', 'u'), ('n', 'p')] {
        key(&mut app, KeyCode::Char(next), Modifiers::CONTROL);
        assert_eq!(app.active().cursor(app.active_buffer()).row, 1);
        key(&mut app, KeyCode::Char(previous), Modifiers::CONTROL);
        assert_eq!(app.active().cursor(app.active_buffer()).row, 0);
    }
    key(&mut app, KeyCode::PageDown, Modifiers::NONE);
    assert_eq!(app.active().cursor(app.active_buffer()).row, 1);
    key(&mut app, KeyCode::PageUp, Modifiers::NONE);
    assert_eq!(app.active().cursor(app.active_buffer()).row, 0);
    let row = |app: &App| app.active().cursor(app.active_buffer()).row;
    for (motion, expected) in [("3j", 3), ("j", 3), ("2k", 1), ("9k", 0), ("2j", 2)] {
        for ch in motion.chars() {
            press(&mut app, ch);
        }
        assert_eq!(row(&app), expected, "{motion}");
    }
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    assert_eq!(row(&app), 3);
    key(&mut app, KeyCode::Up, Modifiers::NONE);
    assert_eq!(row(&app), 2);
    assert!(app.media_requests.is_empty());
    // Above fit size the same keys pan, and leave the page alone.
    press(&mut app, '+');
    for ch in ['3', 'j', 'k'] {
        press(&mut app, ch);
    }
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Up, Modifiers::NONE);
    assert_eq!(row(&app), 2);
    assert_eq!(
        app.media_requests
            .iter()
            .map(|request| request.action)
            .collect::<Vec<_>>(),
        vec![
            ViewAction::ZoomIn,
            ViewAction::PanDown,
            ViewAction::PanDown,
            ViewAction::PanDown,
            ViewAction::PanUp,
            ViewAction::PanDown,
            ViewAction::PanUp
        ]
    );
    app.media_requests.clear();
    press(&mut app, 'g');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(
        app.media_requests.is_empty(),
        "pending keys dismiss before media back"
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(
        app.media_requests.pop_front().unwrap().action,
        ViewAction::Fit
    );
    // A terminal attachment to retained media has no native viewport to ask.
    app.set_native_media(false);
    press(&mut app, 'g');
    press(&mut app, 'g');
    press(&mut app, 'j');
    assert_eq!(app.active().cursor(app.active_buffer()).row, 1);
    press(&mut app, 'k');
    assert_eq!(app.active().cursor(app.active_buffer()).row, 0);
}

#[test]
fn native_media_mouse_targeting_does_not_treat_image_pixels_as_pdf_rows() {
    let root = TestRuntimeRoot::new("media-pointer").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    let id = app.active().buffer;
    let pane = app.active_pane;
    app.buffers[id].replace_virtual_text("Page 1\nPage 2\nPage 3");
    app.navigate_native_media(pane, &path, 0);
    assert_eq!(app.active().selection.primary().head, 0);
    app.navigate_native_media(pane, &path, 2);
    assert_eq!(
        app.active_buffer()
            .position_of(app.active().selection.primary().head)
            .row,
        2
    );
    app.navigate_native_media(pane, &root.join("different.pdf"), -2);
    assert_eq!(
        app.active_buffer()
            .position_of(app.active().selection.primary().head)
            .row,
        2
    );
}

#[test]
fn media_select_mode_extends_native_selection_without_changing_pdf_pages() {
    use crate::media::ViewAction;
    let root = TestRuntimeRoot::new("media-select").unwrap();
    let path = root.join("page.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path).unwrap();
    press(&mut app, 'v');
    press(&mut app, 'l');
    press(&mut app, 'j');
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(app.active().selection.primary().head, 0);
    assert_eq!(
        app.media_requests
            .iter()
            .map(|request| request.action)
            .collect::<Vec<_>>(),
        vec![
            ViewAction::BeginSelection,
            ViewAction::ExtendRight,
            ViewAction::ExtendDown
        ]
    );
    #[cfg(target_os = "macos")]
    {
        key(&mut app, KeyCode::Char('c'), Modifiers::SUPER);
        assert_eq!(
            app.media_requests.back().unwrap().action,
            ViewAction::CopySelection
        );
    }
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.media_requests.back().unwrap().action,
        ViewAction::ClearSelection
    );
}

#[test]
fn pdf_back_opens_page_buffer_with_ordinary_motions_and_enter_previews() {
    for back in [KeyCode::Escape, KeyCode::Char('q')] {
        let root = TestRuntimeRoot::new("media-page-buffer").unwrap();
        let path = root.join("pages.pdf");
        fs::write(&path, b"%PDF fixture").unwrap();
        let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
        app.native_media = true;
        app.open_file(path.clone()).unwrap();
        let buffer = app.active().buffer;
        app.buffers[buffer]
            .replace_virtual_text("Page 1 of 4\nPage 2 of 4\nPage 3 of 4\nPage 4 of 4");
        assert!(app.active_buffer().display_name().starts_with("[pdf]"));
        key(&mut app, KeyCode::Char('n'), Modifiers::CONTROL);
        key(&mut app, back, Modifiers::NONE);
        // Nothing is zoomed or selected, so the first press leaves the page.
        assert!(app.active().shows_pdf_pages());
        assert!(app.list.is_none());
        assert_eq!(app.key_binding_scope(), BindingScope::PdfPages);
        for ch in ['3', 'g', 'g', 'v', 'k'] {
            press(&mut app, ch);
        }
        assert_eq!(app.mode, Mode::Select);
        assert!(
            app.media_requests.is_empty(),
            "page rows use text selection"
        );
        key(&mut app, back, Modifiers::NONE);
        assert!(
            app.active().shows_pdf_pages(),
            "Select mode cancels before leaving rows"
        );
        assert_eq!(app.mode, Mode::Normal);
        press(&mut app, 'G');
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert!(!app.active().shows_pdf_pages());
        assert_eq!(app.active().cursor(app.active_buffer()).row, 3);
        key(&mut app, back, Modifiers::NONE);
        key(&mut app, back, Modifiers::NONE);
        assert!(app.active_buffer().is_directory());
        assert!(!app.closed_buffers.contains(&buffer));
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert_eq!(app.active().buffer, buffer);
        assert_eq!(app.active().cursor(app.active_buffer()).row, 3);
        assert!(!app.active().shows_pdf_pages());
        assert_eq!(fs::read(path).unwrap(), b"%PDF fixture");
    }
}

#[test]
fn leaving_an_image_selects_it_in_its_directory() {
    let root = TestRuntimeRoot::new("media-back-image").unwrap();
    let image = root.join("image.png");
    fs::write(&image, b"PNG fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(image.clone()).unwrap();
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.active_buffer().is_directory());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        app.active_buffer().media_path.as_deref(),
        Some(image.as_path())
    );
}

/// A window showing a four-page PDF, and the report it would make of it.
fn media_view_fixture(name: &str) -> (TestRuntimeRoot, App, crate::media::ViewReport) {
    let root = TestRuntimeRoot::new(name).unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    app.update_native_media_pages(&path, 4);
    let report = crate::media::ViewReport {
        pane: app.active_pane,
        path,
        page: 1,
        revision: 0,
        state: Default::default(),
    };
    (root, app, report)
}

fn zoomed(report: &crate::media::ViewReport, zoom: f32) -> crate::media::ViewReport {
    let mut report = report.clone();
    report.state.zoom = zoom;
    report
}

fn taken_media_actions(app: &mut App) -> Vec<crate::media::ViewAction> {
    app.media_requests
        .drain(..)
        .map(|request| request.action)
        .collect()
}

#[test]
fn a_key_follows_the_pointer_zoom_reported_just_before_it() {
    use crate::media::ViewAction;
    let (_root, mut app, report) = media_view_fixture("media-view-pointer");
    app.note_media_view(zoomed(&report, 2.));
    press(&mut app, 'j');
    assert_eq!(taken_media_actions(&mut app), [ViewAction::PanDown]);
    assert_eq!(app.media_page(), 1);
    let mut back = zoomed(&report, 1.);
    back.revision = 1;
    app.note_media_view(back);
    press(&mut app, 'j');
    assert!(app.media_requests.is_empty());
    assert_eq!(app.media_page(), 2);
}

#[test]
fn a_report_older_than_the_latest_request_is_refused() {
    use crate::media::ViewAction;
    let (_root, mut app, mut report) = media_view_fixture("media-view-stale");
    press(&mut app, '+');
    press(&mut app, '+');
    let revisions = app
        .media_requests
        .drain(..)
        .map(|request| request.revision)
        .collect::<Vec<_>>();
    assert_eq!(revisions, [1, 2]);
    for revision in [0, 1, 3] {
        report.revision = revision;
        app.note_media_view(report.clone());
        assert_eq!(app.media_view().zoom, 1.5625, "revision {revision}");
    }
    press(&mut app, 'j');
    assert_eq!(taken_media_actions(&mut app), [ViewAction::PanDown]);
    report.revision = 3;
    app.note_media_view(report);
    assert!(app.media_view().at_fit());
}

/// Another pane's request says nothing about this view.
#[test]
fn a_report_may_include_requests_for_other_panes() {
    let (_root, mut app, report) = media_view_fixture("media-view-panes");
    press(&mut app, '+');
    app.execute(parse_colon_command("vsplit").unwrap()).unwrap();
    assert_ne!(app.active_pane, report.pane);
    assert!(app.media_view().at_fit(), "a new pane has its own viewport");
    press(&mut app, '+');
    let mut first = zoomed(&report, 4.);
    first.revision = 2;
    app.note_media_view(first);
    assert_eq!(app.media_view().zoom, 1.25);
    app.active_pane = report.pane;
    assert_eq!(app.media_view().zoom, 4.);
}

#[test]
fn a_page_change_drops_the_selection_and_keeps_the_zoom() {
    let (_root, mut app, mut report) = media_view_fixture("media-view-page");
    report.state.selected = true;
    app.note_media_view(zoomed(&report, 2.));
    assert!(app.media_view().selected);
    key(&mut app, KeyCode::Char('n'), Modifiers::CONTROL);
    let view = app.media_view();
    assert_eq!((view.zoom, view.selected), (2., false));
    // The window has shown the second page by now, dropping the selection.
    report.page = 2;
    report.state.selected = false;
    app.note_media_view(zoomed(&report, 2.));
    key(&mut app, KeyCode::Char('p'), Modifiers::CONTROL);
    assert!(!app.media_view().selected);
}

#[test]
fn an_attachment_starts_from_fitted_unselected_pages() {
    let (_root, mut app, mut report) = media_view_fixture("media-view-attach");
    press(&mut app, '+');
    press(&mut app, '%');
    let view = app.media_view();
    assert!(!view.at_fit() && view.selected);
    app.set_native_media(true);
    assert!(app.media_requests.is_empty());
    assert_eq!(app.media_view(), Default::default());
    // The same window keeps its viewports, and has heard no request since.
    report.state.selected = true;
    app.note_media_view(zoomed(&report, 3.));
    assert_eq!(app.media_view().zoom, 3.);
    // A terminal shows no page to zoom, and cannot report one.
    app.set_native_media(false);
    app.note_media_view(zoomed(&report, 3.));
    assert_eq!(app.media_view(), Default::default());
    app.native_media = true;
    assert_eq!(app.media_view(), Default::default());
}

#[test]
fn reports_for_unknown_panes_files_or_zooms_are_ignored() {
    let (root, mut app, report) = media_view_fixture("media-view-unknown");
    let mut pane = zoomed(&report, 2.);
    pane.pane += 100;
    let mut path = zoomed(&report, 2.);
    path.path = root.join("other.pdf");
    for report in [pane, path, zoomed(&report, f32::NAN), zoomed(&report, 0.)] {
        app.note_media_view(report);
    }
    assert_eq!(app.media_view(), Default::default());
}

/// Every key decides from the effect of those before it, with no window to
/// answer in between.
#[test]
fn a_burst_of_media_keys_needs_no_answer_from_the_window() {
    use crate::media::ViewAction;
    let (_root, mut app, _) = media_view_fixture("media-view-burst");
    for ch in ['j', '+', 'j', 'z', 'f', 'j', 'v', 'l', 'q', 'q'] {
        press(&mut app, ch);
    }
    assert_eq!(
        taken_media_actions(&mut app),
        [
            ViewAction::ZoomIn,
            ViewAction::PanDown,
            ViewAction::Fit,
            ViewAction::BeginSelection,
            ViewAction::ExtendRight,
            ViewAction::ClearSelection,
        ]
    );
    assert_eq!(app.media_page(), 3);
    assert!(app.active().shows_pdf_pages());
}

/// A request that is refused is not predicted either.
#[test]
fn a_full_request_queue_leaves_the_predicted_view_alone() {
    let (_root, mut app, _) = media_view_fixture("media-view-full");
    for _ in 0..256 {
        press(&mut app, '=');
    }
    assert_eq!(app.media_requests.len(), 256);
    press(&mut app, 'z');
    press(&mut app, 'f');
    assert_eq!(app.media_requests.len(), 256);
    assert_eq!(app.media_view().zoom, 64.);
}

#[test]
fn views_of_files_no_pane_shows_are_forgotten_together() {
    let (root, mut app, report) = media_view_fixture("media-view-prune");
    app.note_media_view(zoomed(&report, 2.));
    for index in 0..40 {
        let path = root.join(format!("{index}.png"));
        fs::write(&path, b"PNG fixture").unwrap();
        app.open_file(path).unwrap();
        press(&mut app, '+');
        assert_eq!(app.media_view().zoom, 1.25);
        assert_eq!(app.media_requests.pop_front().unwrap().revision, index + 1);
    }
    app.open_file(report.path).unwrap();
    assert!(app.media_view().at_fit(), "forgotten until reported again");
}

#[test]
fn pdf_page_navigation_keeps_counted_file_jumps() {
    let root = TestRuntimeRoot::new("media-page-jumps").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path).unwrap();
    let buffer = app.active().buffer;
    app.buffers[buffer].replace_virtual_text("Page 1\nPage 2\nPage 3\nPage 4");
    for (keys, row) in [("3gg", 2), ("gg", 0), ("ge", 3), ("ggG", 3)] {
        for ch in keys.chars() {
            press(&mut app, ch);
        }
        assert_eq!(app.active().cursor(app.active_buffer()).row, row, "{keys}");
    }
}

#[test]
fn paragraph_commands_remain_available_to_configured_keys() {
    let config: Config = serde_yaml::from_str(
        "key-tables:\n  text-normal:\n    bind:\n      F7: goto-next-paragraph\n      F8: goto-previous-paragraph\n  text-select:\n    bind:\n      F7: goto-next-paragraph\n",
    ).unwrap();
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "first\n\nsecond");
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    assert_eq!(app.active().cursor(app.active_buffer()).row, 2);
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert_eq!(app.active().cursor(app.active_buffer()).row, 0);
    press(&mut app, 'v');
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(app.active().cursor(app.active_buffer()).row, 2);
    assert!(!app.active().selection.primary().is_empty());
}

#[test]
fn media_space_e_opens_source_directory_and_selects_the_media_file() {
    let root = TestRuntimeRoot::new("media-source-directory").unwrap();
    let directory = root.join("documents");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("alpha.txt"), "earlier entry").unwrap();
    for name in ["target.pdf", "target.png"] {
        let file = directory.join(name);
        fs::write(&file, b"binary fixture").unwrap();
        let file = file.canonicalize().unwrap();
        let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
        app.native_media = true;
        app.working_directory = root.to_path_buf();
        app.open_file(file.clone()).unwrap();
        let media = app.active().buffer;
        assert!(app.active_buffer().path.is_none());
        assert_eq!(app.active_directory().as_path(), file.parent().unwrap());
        press(&mut app, ' ');
        press(&mut app, 'e');
        assert!(app.active_buffer().is_directory());
        assert_eq!(app.active_buffer().path.as_deref(), file.parent());
        assert_eq!(
            app.selected_directory_entry().unwrap().as_deref(),
            Some(file.as_path())
        );
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert_eq!(app.active().buffer, media);
        assert_eq!(app.active_buffer().media_path.as_ref(), Some(&file));
        assert_eq!(app.working_directory, root.to_path_buf());
    }
}

#[test]
fn media_source_directory_depends_on_identity_not_supported_extension() {
    let root = TestRuntimeRoot::new("media-future-directory").unwrap();
    let directory = root.join("documents");
    fs::create_dir(&directory).unwrap();
    let file = directory.join("future-format.custom");
    fs::write(&file, b"future format").unwrap();
    let file = file.canonicalize().unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    let buffer = app.active().buffer;
    app.buffers[buffer] = Buffer::virtual_text("future media", "Page 1");
    app.buffers[buffer].media_path = Some(file.clone());
    app.working_directory = root.to_path_buf();
    press(&mut app, ' ');
    press(&mut app, 'e');
    assert_eq!(app.active_buffer().path.as_deref(), file.parent());
    assert_eq!(
        app.selected_directory_entry().unwrap().as_deref(),
        Some(file.as_path())
    );
}

#[test]
fn retained_page_counts_initialize_reopened_buffers_and_only_change_when_needed() {
    let root = TestRuntimeRoot::new("media-count-reattach").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    app.update_native_media_pages(&path, 6);
    let revision = app.active_buffer().revision();
    app.update_native_media_pages(&path, 6);
    assert_eq!(app.active_buffer().revision(), revision);
    press(&mut app, 'G');
    app.update_native_media_pages(&path, 2);
    assert_eq!(app.active().cursor(app.active_buffer()).row, 1);
    app.execute(parse_colon_command("bc").unwrap()).unwrap();
    app.open_file(path.clone()).unwrap();
    app.update_native_media_pages(&path, 6);
    assert_eq!(app.active_buffer().text().len_lines(), 6);
    app.update_native_media_pages(&path, 0);
    app.update_native_media_pages(&path, 10_001);
    assert_eq!(app.active_buffer().text().len_lines(), 6);
}

#[test]
fn changed_pdf_page_count_preserves_each_panes_page_and_selection() {
    use crate::buffer::Position;
    let root = TestRuntimeRoot::new("media-page-count-width").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    app.update_native_media_pages(&path, 9);
    for ch in ['8', 'g', 'g'] {
        press(&mut app, ch);
    }
    let first_pane = app.active_pane;
    key(&mut app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(&mut app, 'v');
    let second_pane = app.active_pane;
    assert_ne!(first_pane, second_pane);
    let anchor = Position { row: 3, col: 2 };
    let head = Position { row: 6, col: 4 };
    let selection = Selection::single(crate::selection::Range::new(
        app.active_buffer().offset_of(anchor),
        app.active_buffer().offset_of(head),
    ));
    app.active_mut().replace_selection(selection);
    for pages in [10, 9] {
        app.update_native_media_pages(&path, pages);
        let buffer = app.active_buffer();
        assert_eq!(app.panes[&first_pane].cursor(buffer).row, 7);
        let selected = app.panes[&second_pane].selection.primary();
        assert_eq!(buffer.position_of(selected.anchor), anchor);
        assert_eq!(buffer.position_of(selected.head), head);
    }
    app.update_native_media_pages(&path, 4);
    assert_eq!(app.panes[&first_pane].cursor(app.active_buffer()).row, 3);
    assert_eq!(app.panes[&second_pane].cursor(app.active_buffer()).row, 3);
}

#[test]
fn native_help_lists_the_window_registry_controls_only_for_window_frontends() {
    let root = TestRuntimeRoot::new("native-window-help").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.open_help();
    assert!(
        !app.active_buffer()
            .text()
            .to_string()
            .contains("Native window")
    );
    app.native_media = true;
    app.open_help();
    let text = app.active_buffer().text().to_string();
    for binding in crate::keymap::native_window::BINDINGS {
        assert!(text.contains(binding.description));
        for key in binding.keys {
            assert!(text.contains(&key.label()));
        }
    }
}

/// Every default Normal binding in a media pane either does something there or
/// is refused with a message, exactly as `keymap::admission` says, so help can
/// list by that rule. A refused key leaves the hidden page rows untouched.
#[test]
fn media_dispatch_refuses_exactly_what_help_leaves_out() {
    use crate::keymap::admission::admits;
    let root = TestRuntimeRoot::new("media-admission").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let open = || {
        let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
        app.native_media = true;
        app.open_file(path.clone()).unwrap();
        let buffer = app.active().buffer;
        app.buffers[buffer].replace_virtual_text("Page 1\nPage 2\nPage 3\nPage 4");
        assert_eq!(app.key_binding_scope(), BindingScope::Media);
        app
    };
    let bindings = open()
        .keymap()
        .bindings_for_scope(Mode::Normal, BindingScope::Media)
        .filter(|binding| matches!(binding.target, BindingTarget::Editor(_)))
        .map(|binding| (binding.sequence.clone(), binding.target))
        .collect::<Vec<_>>();
    let (mut refused, mut admitted) = (0, 0);
    let mut mismatches = Vec::new();
    for (sequence, target) in bindings {
        // The context launcher owns its key before command dispatch.
        if open().keymap().ui().lookup(
            crate::keymap::ui::Owner::ContextLauncher,
            sequence.as_slice()[0],
        ) == Some(crate::keymap::ui::Action::OpenActions)
        {
            continue;
        }
        let mut app = open();
        let selection = app.active().selection.clone();
        for &key in sequence.as_slice() {
            app.handle_key(key).unwrap();
        }
        for _ in 0..2 {
            if app.grammar.awaiting_character().is_some() {
                press(&mut app, 'x');
            }
        }
        let refusal = app
            .status
            .contains("does not apply to an image or PDF page");
        // Some commands are refused before dispatch, for want of a syntax
        // tree or an argument; they are refused here all the same.
        let refused_earlier = app.status.contains("does not support text input modes")
            || app.status.contains("is unavailable for this buffer")
            || app.status.contains("is unsupported");
        if admits(BindingScope::Media, target) {
            admitted += 1;
            if refusal {
                mismatches.push(format!("{sequence} ({target:?}) refused: {}", app.status));
            }
        } else {
            refused += 1;
            if !(refusal || refused_earlier)
                || app.active().selection != selection
                || app.active_buffer().text().to_string() != "Page 1\nPage 2\nPage 3\nPage 4"
            {
                mismatches.push(format!(
                    "{sequence} ({target:?}) not refused: {}",
                    app.status
                ));
            }
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:#?}");
    assert!(
        refused > 20 && admitted > 20,
        "{refused} refused, {admitted} admitted"
    );
}

/// `Space c y` copies the media selection, as `y` and Ctrl-c do, rather than
/// the hidden page rows.
#[test]
fn system_clipboard_yank_copies_the_media_selection() {
    let root = TestRuntimeRoot::new("media-clipboard-yank").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    for key in KeySequence::parse("Space c y").unwrap().as_slice() {
        app.handle_key(*key).unwrap();
    }
    assert_eq!(
        app.media_requests
            .iter()
            .map(|request| (request.action, request.path.clone()))
            .collect::<Vec<_>>(),
        vec![(crate::media::ViewAction::CopySelection, path)]
    );
    assert!(!app.status.contains("does not apply"), "{}", app.status);
}

#[test]
fn conditional_v_exits_native_media_select_without_changing_hidden_page_selection() {
    for extension in ["png", "pdf"] {
        let root = TestRuntimeRoot::new("media-conditional-v").unwrap();
        let path = root.join(format!("page.{extension}"));
        fs::write(&path, b"fixture").unwrap();
        let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
        app.native_media = true;
        app.open_file(path).unwrap();
        let selection = app.active().selection.clone();
        press(&mut app, 'v');
        assert_eq!(app.mode, Mode::Select);
        let requests = app.media_requests.len();
        press(&mut app, 'v');
        assert_eq!(app.mode, Mode::Normal);
        assert!(!app.status_error, "{}", app.status);
        assert_eq!(app.active().selection, selection);
        assert_eq!(app.media_requests.len(), requests);
    }
}

#[test]
fn explicit_and_temporary_mode_entry_initialize_native_media_selection() {
    for temporary in [false, true] {
        let root = TestRuntimeRoot::new("media-mode-entry").unwrap();
        let path = root.join("page.pdf");
        fs::write(&path, b"%PDF fixture").unwrap();
        let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
        app.native_media = true;
        app.open_file(path).unwrap();
        let invocation = if temporary {
            CommandInvocation::from_parts(
                crate::command::CommandId::Editor(EditorCommand::ModeEnter),
                crate::command::InvocationParameters::TemporaryMode("select".into()),
                Default::default(),
            )
            .unwrap()
        } else {
            CommandInvocation::mode_entry(Mode::Select)
        };
        app.execute(invocation).unwrap();
        assert_eq!(app.mode, Mode::Select);
        assert_eq!(
            app.media_requests.back().unwrap().action,
            crate::media::ViewAction::BeginSelection
        );
        assert_eq!(app.line_select.is_some(), temporary);
    }
}

#[test]
fn counted_replacement_refuses_media_before_its_operand_can_edit_text() {
    let root = TestRuntimeRoot::new("media-counted-edit").unwrap();
    let path = root.join("pages.pdf");
    fs::write(&path, b"%PDF fixture").unwrap();
    let mut app = App::new_in_project(Config::default(), None, &*root).unwrap();
    app.native_media = true;
    app.open_file(path).unwrap();
    let buffer = app.active().buffer;
    app.buffers[buffer].replace_virtual_text("Page 1\nPage 2");
    let before = app.active().selection.clone();
    let execution = crate::command::CommandExecutionContext::resolved(
        std::num::NonZeroUsize::new(2).unwrap(),
        Some('X'),
    );
    app.execute(CommandInvocation::editor(EditorCommand::ReplaceCharacters, execution).unwrap())
        .unwrap();
    assert_eq!(app.active_buffer().to_string(), "Page 1\nPage 2");
    assert_eq!(app.active().selection, before);
}
