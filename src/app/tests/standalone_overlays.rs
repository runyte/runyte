// SPDX-License-Identifier: MPL-2.0

//! A standalone terminal frame draws some overlays with helpers of its own, so
//! these tests check that whatever takes input is on screen there too.

use super::git_merges::MergeFixture;
use super::*;
use crate::{
    app::git_merges::{ReviewIntent, ReviewPlan},
    git::{GitProvider, ResolutionChoice},
    key_hints::KeyHintState,
    layout::Rect,
    snapshot::{OverlayKind, OverlaySnapshot},
    test_support::TestRuntimeRoot,
    workspace::WorkspaceHost,
};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer as Screen};
use std::sync::mpsc::Receiver;

struct Drawn {
    screen: Screen,
    cursor: (u16, u16),
    cursor_shown: bool,
    overlays: Vec<OverlaySnapshot>,
    areas: Vec<Rect>,
}

impl Drawn {
    fn text(&self) -> String {
        self.screen
            .content
            .chunks(usize::from(self.screen.area.width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn assert_shows(&self, expected: &str) {
        let text = self.text();
        assert!(text.contains(expected), "{expected:?} is missing:\n{text}");
    }

    fn assert_hides(&self, unexpected: &str) {
        let text = self.text();
        assert!(!text.contains(unexpected), "{unexpected:?} shows:\n{text}");
    }
}

fn draw(host: &mut WorkspaceHost, hints: &KeyHintState, size: (u16, u16), attached: bool) -> Drawn {
    let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).unwrap();
    let mut overlays = Vec::new();
    let mut areas = Vec::new();
    terminal
        .draw(|frame| {
            let geometry = crate::ui::frame_geometry(frame.area());
            let snapshot = host.prepare_frame_with_hints(geometry, Some(hints));
            if attached {
                crate::ui::render_host_frame_exact_colors_for_test(frame, &snapshot);
            } else {
                crate::ui::render_exact_colors_for_test(frame, host.app(), &snapshot.editor, hints);
            }
            areas = crate::ui::overlay_rectangles(&snapshot.editor, &snapshot.overlays);
            overlays = snapshot.overlays;
        })
        .unwrap();
    let position = terminal.get_cursor_position().unwrap();
    Drawn {
        screen: terminal.backend().buffer().clone(),
        cursor: (position.x, position.y),
        cursor_shown: terminal.backend().cursor_visible(),
        overlays,
        areas,
    }
}

fn assert_same_overlay(standalone: &Drawn, attached: &Drawn) {
    let area = standalone.areas[0];
    for y in area.y..area.y + area.height {
        for x in area.x..area.x + area.width {
            assert_eq!(
                standalone.screen[(x, y)],
                attached.screen[(x, y)],
                "cell {x},{y}:\n{}",
                standalone.text()
            );
        }
    }
}

/// Draws the open review in both kinds of terminal frame, and checks that they
/// show the same one with nothing over it.
fn draw_review(host: &mut WorkspaceHost, hints: &KeyHintState, size: (u16, u16)) -> Drawn {
    let attached = draw(host, hints, size, true);
    let standalone = draw(host, hints, size, false);
    assert_eq!(
        standalone
            .overlays
            .iter()
            .map(|overlay| overlay.kind)
            .collect::<Vec<_>>(),
        [OverlayKind::GitMergeReview]
    );
    assert_same_overlay(&standalone, &attached);
    assert_eq!(standalone.cursor, attached.cursor, "cursor at {size:?}");
    standalone
}

fn completed(app: &mut App, id: GitRequestId, operation: GitOperation, response: GitResponse) {
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        operation,
        result: Box::new(Ok(response)),
        state: GitServiceState::Completed,
        coalesced: false,
    });
}

fn review_completion(
    fixture: &MergeFixture,
    app: &mut App,
    operations: &Receiver<GitOperation>,
    intent: ReviewIntent,
) {
    app.request_merge_completion(intent);
    let GitOperation::PrepareMergeCompletion { repository, guard } =
        operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!("expected a merge completion")
    };
    let plan = fixture
        .provider()
        .prepare_merge_completion(&repository, guard)
        .unwrap();
    let id = app.merge_ui.pending.as_ref().unwrap().id;
    app.receive_merge_plan(Some(id), ReviewPlan::Completion(Box::new(plan), intent));
}

fn review_resolution(fixture: &MergeFixture, app: &mut App, operations: &Receiver<GitOperation>) {
    fixture.enter_conflicted_merge(app);
    fs::write(fixture.0.join("file"), "resolved\n").unwrap();
    review_first_conflict(fixture, app, operations);
}

fn review_first_conflict(
    fixture: &MergeFixture,
    app: &mut App,
    operations: &Receiver<GitOperation>,
) {
    let row = app.active_buffer().line_to_offset(2);
    app.active_mut().replace_selection(Selection::point(row));
    MergeFixture::drain_background(operations);
    app.request_conflict_resolution(ResolutionChoice::SavedFile {
        allow_literal_markers: false,
    });
    let GitOperation::PrepareResolution {
        repository,
        path,
        choice,
        guard,
    } = operations.recv_timeout(Duration::from_secs(1)).unwrap()
    else {
        panic!("expected a conflict resolution")
    };
    let plan = fixture
        .provider()
        .prepare_resolution(&repository, &path, choice, guard)
        .unwrap();
    let id = app.merge_ui.pending.as_ref().unwrap().id;
    app.receive_merge_plan(Some(id), ReviewPlan::Resolution(Box::new(plan)));
}

#[test]
fn every_merge_review_is_drawn_in_a_standalone_frame() {
    for (case, title, message) in [
        ("merge", "Merge feature into main", "Clean merge"),
        ("continue", "Review merge commit", "everything in the index"),
        ("abort", "Abort active merge", "Approval aborts this merge"),
        (
            "resolution",
            "Review conflict resolution",
            "Stage the entire saved file",
        ),
    ] {
        let fixture = MergeFixture::new(true, case == "resolution");
        if matches!(case, "continue" | "abort") {
            fixture.git(&["merge", "--no-ff", "--no-commit", "feature"]);
        }
        let (mut app, operations) = fixture.app();
        match case {
            "merge" => fixture.review(&mut app, &operations),
            "continue" => {
                review_completion(&fixture, &mut app, &operations, ReviewIntent::Continue)
            }
            "abort" => review_completion(&fixture, &mut app, &operations, ReviewIntent::Abort),
            _ => review_resolution(&fixture, &mut app, &operations),
        }
        assert!(app.merge_ui.review.is_some(), "{case}");
        let mut host = WorkspaceHost::new(app);
        // The last two leave an editor area of 28x8, the smallest a review can
        // be approved in, and one that clips it.
        for size in [(110, 30), (80, 22), (40, 14), (28, 10), (28, 8)] {
            let drawn = draw_review(&mut host, &KeyHintState::default(), size);
            drawn.assert_shows("[A]pprove merge");
            drawn.assert_shows("[C]ancel merge");
            drawn.assert_shows(&title[..title.len().min(24)]);
            if size.0 >= 80 {
                drawn.assert_shows(message);
            }
        }
        press(host.app_mut(), 'c');
        draw(&mut host, &KeyHintState::default(), (80, 22), false).assert_hides("[A]pprove merge");
    }
}

/// The file name is what tells one resolution from another, so it stays on
/// screen however long the path is and however narrow the window.
#[test]
fn a_resolution_names_its_file_at_every_size() {
    const LONG: &str =
        "crates/workspace/src/some/deeply/nested/module/with/many/parts/inside/editor_state.rs";
    for (path, deleted) in [("file", false), (LONG, false), (LONG, true)] {
        let fixture = MergeFixture::new(true, true);
        if path == LONG {
            for branch in ["feature", "main"] {
                fixture.git(&["checkout", "-q", branch]);
                fs::create_dir_all(fixture.0.join(path).parent().unwrap()).unwrap();
                fs::write(fixture.0.join(path), format!("{branch}\n")).unwrap();
                fixture.commit("long path");
            }
        }
        let (mut app, operations) = fixture.app();
        fixture.enter_conflicted_merge(&mut app);
        if deleted {
            fs::remove_file(fixture.0.join(path)).unwrap();
        } else {
            fs::write(fixture.0.join(path), "resolved\n").unwrap();
        }
        review_first_conflict(&fixture, &mut app, &operations);
        let mut host = WorkspaceHost::new(app);
        let action = if deleted { "Delete " } else { "Stage " };
        for size in [(110, 30), (80, 22), (28, 10)] {
            let drawn = draw_review(&mut host, &KeyHintState::default(), size);
            let text = drawn.text();
            let row = text
                .lines()
                .find(|row| row.contains(action) && !row.contains("entire"))
                .unwrap_or_else(|| panic!("no file row:\n{text}"));
            assert!(
                row.contains(path.rsplit('/').next().unwrap()),
                "{size:?}:\n{text}"
            );
            // Enough of the directories stay to tell two equal names apart.
            if size.0 >= 80 && path == LONG {
                assert!(row.contains("crates/workspace/src/"), "{size:?}:\n{text}");
            }
        }
        // Where the row has to shorten the path, the details have all of it.
        for _ in 0..2 {
            key(host.app_mut(), KeyCode::Up, Modifiers::NONE);
        }
        key(host.app_mut(), KeyCode::Enter, Modifiers::NONE);
        let GitOperation::ConflictSides { repository, entry } =
            operations.recv_timeout(Duration::from_secs(1)).unwrap()
        else {
            panic!("expected the sides of the conflict")
        };
        let sides = fixture
            .provider()
            .conflict_sides(&repository, &entry)
            .unwrap();
        let id = host.app().merge_ui.details_request.unwrap();
        host.app_mut()
            .receive_conflict_sides(Some(id), *entry, sides);
        for size in [(110, 30), (80, 22), (28, 10), (80, 22)] {
            draw_review(&mut host, &KeyHintState::default(), size);
            let mut shown = String::new();
            for line in host
                .app()
                .merge_ui
                .review
                .as_ref()
                .unwrap()
                .detail
                .as_ref()
                .unwrap()
            {
                if line.starts_with("──") {
                    break;
                }
                assert!(line.chars().count() <= usize::from(size.0) - 4);
                shown.push_str(line);
            }
            assert_eq!(shown, path, "{size:?}");
        }
        key(host.app_mut(), KeyCode::Escape, Modifiers::NONE);
        press(host.app_mut(), 'a');
        let GitOperation::Mutate {
            mutation: GitMutation::ResolveConflict(plan),
            ..
        } = operations.recv_timeout(Duration::from_secs(1)).unwrap()
        else {
            panic!("approval must stage the reviewed file")
        };
        assert_eq!(plan.path, fixture.0.join(path));
    }
}

#[test]
fn review_details_are_drawn_in_a_standalone_frame() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    app.merge_ui.review.as_mut().unwrap().focus = 0;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.details_request.unwrap();
    let GitOperation::RevisionFile {
        repository,
        comparison,
        file,
        split,
    } = &operation
    else {
        panic!("expected the reviewed change")
    };
    let view = fixture
        .provider()
        .revision_file(repository, comparison, file, *split)
        .unwrap();
    completed(&mut app, id, operation, GitResponse::RevisionFile(view));
    let mut host = WorkspaceHost::new(app);
    for size in [(110, 30), (80, 22), (40, 14)] {
        let drawn = draw_review(&mut host, &KeyHintState::default(), size);
        drawn.assert_shows("diff --git");
        drawn.assert_shows("] Back");
        drawn.assert_hides("[A]pprove merge");
    }
    key(host.app_mut(), KeyCode::Escape, Modifiers::NONE);
    draw_review(&mut host, &KeyHintState::default(), (80, 22)).assert_shows("[A]pprove merge");

    // The sides of a conflict have a review of their own, with nothing to approve.
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    fixture.enter_conflicted_merge(&mut app);
    let row = app.active_buffer().line_to_offset(2);
    app.active_mut().replace_selection(Selection::point(row));
    MergeFixture::drain_background(&operations);
    app.inspect_conflict_sides();
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let id = app.merge_ui.details_request.unwrap();
    let GitOperation::ConflictSides { repository, entry } = &operation else {
        panic!("expected the conflict sides")
    };
    let sides = fixture
        .provider()
        .conflict_sides(repository, entry)
        .unwrap();
    let entry = *entry.clone();
    completed(
        &mut app,
        id,
        operation,
        GitResponse::ConflictSides { entry, sides },
    );
    let mut host = WorkspaceHost::new(app);
    let drawn = draw_review(&mut host, &KeyHintState::default(), (80, 22));
    drawn.assert_shows("Inspect conflict sides");
    drawn.assert_shows("Base (stage 1)");
}

#[test]
fn a_typed_acknowledgment_shows_its_text_cursor_and_rejected_paste() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    let (rows, columns) = (22, 80);
    fixture.review(&mut app, &operations);
    let review = app.merge_ui.review.as_mut().unwrap();
    review.requires_ack = true;
    review.focus = review.rows.len();
    let mut host = WorkspaceHost::new(app);
    for character in "mai".chars() {
        press(host.app_mut(), character);
    }
    let drawn = draw_review(&mut host, &KeyHintState::default(), (columns, rows));
    let (column, row) = drawn.cursor;
    let typed = (0..column)
        .map(|x| drawn.screen[(x, row)].symbol())
        .collect::<String>();
    assert!(typed.ends_with("mai"), "{typed:?}:\n{}", drawn.text());
    // Letters are text here, so no key approves.
    drawn.assert_shows("Approve merge");
    drawn.assert_hides("] Approve merge");
    drawn.assert_shows("[Esc] Cancel merge");

    host.app_mut()
        .handle_input(InputEvent::Text("n\nx".into()))
        .unwrap();
    let drawn = draw_review(&mut host, &KeyHintState::default(), (columns, rows));
    drawn.assert_shows("Control characters are not allowed; nothing was inserted");
    drawn.assert_shows("Clean merge");
}

/// Something can still open over a review, or stay on screen when one opens.
/// The review reads the keys, so it is what shows.
#[test]
fn a_review_over_another_surface_is_the_one_drawn() {
    for surface in ["finder", "actions", "hover", "hints"] {
        let fixture = MergeFixture::new(true, false);
        let (mut app, operations) = fixture.app();
        fixture.review(&mut app, &operations);
        let review = app.merge_ui.review.take();
        let mut hints = KeyHintState::default();
        match surface {
            "finder" => {
                press(&mut app, ' ');
                press(&mut app, 'f');
                assert!(app.picker.is_some());
            }
            "actions" => {
                key(&mut app, KeyCode::Tab, Modifiers::NONE);
                assert!(app.context_action_menu.is_some());
            }
            "hover" => {
                app.hover = Some(HoverState {
                    lines: vec!["an answer".into()],
                })
            }
            _ => hints.push(KeyStroke::char(' ')),
        }
        app.merge_ui.review = review;
        let mut host = WorkspaceHost::new(app);
        draw_review(&mut host, &hints, (80, 22)).assert_shows("[A]pprove merge");
        press(host.app_mut(), 'c');
        assert!(host.app().merge_ui.review.is_none(), "{surface}");
        if surface == "finder" {
            draw(&mut host, &hints, (80, 22), false).assert_shows("Finder");
        }
    }
}

/// A review that is ready too late leaves the screen to what is being typed.
#[test]
fn a_review_that_does_not_open_leaves_the_screen_alone() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    MergeFixture::drain_background(&operations);
    app.prepare_branch_merge();
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    let GitOperation::PrepareMerge {
        repository,
        source,
        guard,
    } = &operation
    else {
        panic!("expected a merge")
    };
    let plan = fixture
        .provider()
        .prepare_merge(repository, source, guard.clone())
        .unwrap();
    let id = app.merge_ui.pending.as_ref().unwrap().id;
    press(&mut app, ' ');
    press(&mut app, 'f');
    completed(
        &mut app,
        id,
        operation,
        GitResponse::PreparedMerge(Box::new(plan)),
    );
    let mut host = WorkspaceHost::new(app);
    for attached in [false, true] {
        let drawn = draw(&mut host, &KeyHintState::default(), (80, 22), attached);
        drawn.assert_shows("Finder");
        drawn.assert_hides("[A]pprove merge");
    }
}

/// The directory chooser of a persistent session reads keys before a review.
#[test]
fn a_surface_that_reads_keys_before_a_review_is_drawn_over_it() {
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    let review = app.merge_ui.review.as_mut().unwrap();
    review.requires_ack = true;
    review.focus = review.rows.len();
    app.enable_persistent_session();
    app.open_session_directory_chooser();
    let title = app.list.as_ref().unwrap().title.clone();
    let mut host = WorkspaceHost::new(app);
    let drawn = draw(&mut host, &KeyHintState::default(), (80, 22), true);
    assert_eq!(
        drawn
            .overlays
            .iter()
            .map(|overlay| overlay.kind)
            .collect::<Vec<_>>(),
        [OverlayKind::GitMergeReview, OverlayKind::ResultList]
    );
    drawn.assert_shows(title.split(" · ").next().unwrap());
    host.app_mut()
        .handle_input(InputEvent::Text("pasted".into()))
        .unwrap();
    press(host.app_mut(), 'x');
    assert_eq!(host.app().list.as_ref().unwrap().filter, "pastedx");
    key(host.app_mut(), KeyCode::Escape, Modifiers::NONE);
    let acknowledgment = &host.app().merge_ui.review.as_ref().unwrap().acknowledgment;
    assert_eq!(acknowledgment, "");
    draw_review(&mut host, &KeyHintState::default(), (80, 22))
        .assert_shows("type exact destination branch");
}

/// A grant dialog is drawn alone, and its keys never reach the review under it.
#[test]
fn a_context_grant_over_a_review_takes_the_keys_and_the_screen() {
    use crate::app::context_access::{Detail, Grant, Surface};
    let fixture = MergeFixture::new(true, false);
    let (mut app, operations) = fixture.app();
    fixture.review(&mut app, &operations);
    app.context_ui.surface = Some(Surface::new(
        Grant {
            identity: "agent".into(),
            permissions: Default::default(),
            remember: false,
        },
        "MCP permissions".into(),
        vec![Detail::note("a note")],
        app.plugins.attachment_generation,
    ));
    let mut host = WorkspaceHost::new(app);
    for attached in [false, true] {
        let drawn = draw(&mut host, &KeyHintState::default(), (80, 22), attached);
        drawn.assert_shows("MCP permissions");
        drawn.assert_hides("[A]pprove merge");
    }
    press(host.app_mut(), 'a');
    press(host.app_mut(), 'c');
    assert!(operations.try_recv().is_err());
    assert!(host.app().merge_ui.review.is_some());
    host.app_mut().context_ui.surface = None;
    draw_review(&mut host, &KeyHintState::default(), (80, 22)).assert_shows("[A]pprove merge");
}

#[test]
fn a_review_too_small_to_read_cannot_be_approved() {
    let fixture = MergeFixture::new(true, true);
    let (mut app, operations) = fixture.app();
    review_resolution(&fixture, &mut app, &operations);
    let mut host = WorkspaceHost::new(app);
    // Two rows of each terminal are the status and message lines.
    for size in [(80, 4), (80, 5), (80, 9), (27, 24), (18, 24)] {
        draw(&mut host, &KeyHintState::default(), size, false);
        for approve in [KeyCode::Char('a'), KeyCode::Enter] {
            if approve == KeyCode::Enter {
                key(host.app_mut(), KeyCode::Left, Modifiers::NONE);
            }
            key(host.app_mut(), approve, Modifiers::NONE);
            assert!(operations.try_recv().is_err(), "{size:?}");
            assert!(host.app().merge_ui.review.is_some(), "{size:?}");
            let shown = host.app().displayed_status_message();
            assert!(shown.contains("make the window larger"), "{shown:?}");
        }
    }
    draw(&mut host, &KeyHintState::default(), (28, 10), false);
    press(host.app_mut(), 'a');
    assert!(matches!(
        operations.recv_timeout(Duration::from_secs(1)).unwrap(),
        GitOperation::Mutate {
            mutation: GitMutation::ResolveConflict(_),
            ..
        }
    ));
}

struct Case {
    app: App,
    hints: KeyHintState,
    /// Text that only the overlay under test shows.
    expected: &'static str,
    _files: Box<dyn std::any::Any>,
}

fn case(
    expected: &'static str,
    open: impl FnOnce(&mut App, &mut KeyHintState, &TestRuntimeRoot),
) -> Case {
    let root = TestRuntimeRoot::new("overlays").unwrap();
    let project = root.create_private_dir("project").unwrap();
    let file = project.join("note.txt");
    fs::write(&file, "alphabet\n").unwrap();
    let mut app = App::new_in_isolated_project(
        &project,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    // Programs and settings never reach the person's own files.
    app.programs = ProgramCache::load(None);
    app.open_file(file).unwrap();
    let mut hints = KeyHintState::default();
    open(&mut app, &mut hints, &root);
    Case {
        app,
        hints,
        expected,
        _files: Box::new(root),
    }
}

/// Ways to open each kind of overlay. The match has no default arm, so a new
/// kind needs a case here, and the test below then needs a drawing path.
fn cases(kind: OverlayKind) -> Vec<Case> {
    let program = |app: &mut App| {
        app.programs.remember("example-viewer").unwrap();
        app.open_prompt_with_value(PromptKind::ExternalProgram, "example-viewer".into());
    };
    vec![match kind {
        OverlayKind::GitMergeReview => {
            let fixture = MergeFixture::new(true, false);
            let (mut app, operations) = fixture.app();
            fixture.review(&mut app, &operations);
            Case {
                app,
                hints: KeyHintState::default(),
                expected: "[A]pprove merge",
                _files: Box::new(fixture),
            }
        }
        OverlayKind::FilesystemConfirmation => case("create new-file", |app, _, root| {
            let directory = root.path().join("project");
            let plan = FsPlan::build(
                directory.clone(),
                crate::fs_plan::DirectorySnapshot::read(&directory).unwrap(),
                vec![crate::fs_plan::DesiredEntry::create(
                    "new-file",
                    EntryKind::File,
                )],
            )
            .unwrap();
            app.fs_confirmation = Some(FsConfirmation {
                origin: FsConfirmationOrigin::Explorer { buffer: 0 },
                plan,
                selected: 0,
            });
        }),
        OverlayKind::FilePicker => case("Finder ·", |app, _, _| {
            press(app, ' ');
            press(app, 'f');
        }),
        OverlayKind::ResultList => {
            return vec![
                case("a row", |app, _, _| {
                    app.list = Some(ListPicker::new(
                        "Rows",
                        vec![crate::picker::PickerItem::new("a row", "", 0)],
                    ));
                }),
                case("Service health", |app, _, _| {
                    app.execute(CommandInvocation::service_health()).unwrap();
                }),
            ];
        }
        OverlayKind::BufferActions => case("Bring into active pane", |app, _, _| {
            for character in " bb".chars() {
                press(app, character);
            }
            key(app, KeyCode::Tab, Modifiers::NONE);
            assert!(app.buffer_action_menu.is_some());
        }),
        OverlayKind::Confirmation => case("Discard buffer changes", |app, _, _| {
            app.buffer_discard_confirmation = Some(app.active().buffer);
        }),
        OverlayKind::CommandPalette => case(":zen", |app, _, _| {
            for character in ":zen".chars() {
                press(app, character);
            }
        }),
        OverlayKind::ProgramHints => case(" Open with · ", |app, _, _| program(app)),
        OverlayKind::ProgramActions => case(" example-viewer · ", |app, _, _| {
            program(app);
            key(app, KeyCode::Tab, Modifiers::NONE);
        }),
        OverlayKind::Path => case(" Path ", |app, _, _| {
            app.execute_command("path").unwrap();
        }),
        OverlayKind::PathActions => case("register", |app, _, _| {
            app.execute_command("path").unwrap();
            key(app, KeyCode::Tab, Modifiers::NONE);
        }),
        OverlayKind::PathCompletion => case("Choose path for :open", |app, _, _| {
            for character in ":open ".chars() {
                press(app, character);
            }
        }),
        OverlayKind::Prompt => {
            return vec![
                case("editor.tab_width · integer", |app, _, _| {
                    app.open_prompt_with_value(
                        PromptKind::SettingValue(SettingId::EditorTabWidth),
                        "4".into(),
                    );
                }),
                case("File pattern · ", |app, _, _| {
                    app.open_prompt(PromptKind::IndentationPattern(SettingId::EditorTabWidth));
                }),
                case("yaml · integer 1–16", |app, _, _| {
                    app.open_override_value(
                        SettingId::EditorTabWidth,
                        crate::indentation::Scope::Language("yaml".into()),
                    );
                }),
            ];
        }
        OverlayKind::Completion => case(" Complete ", |app, _, _| {
            press(app, 'o');
            for character in "./no".chars() {
                press(app, character);
            }
            assert!(app.completion.is_some());
        }),
        OverlayKind::Signature => case("write(bytes)", |app, _, _| {
            app.signature = Some(SignatureState {
                signatures: vec![crate::lsp::SignatureLine {
                    label: "write(bytes)".into(),
                    documentation: String::new(),
                    active_parameter: None,
                }],
            });
        }),
        OverlayKind::Hover => case("an answer", |app, _, _| {
            app.hover = Some(HoverState {
                lines: vec!["an answer".into()],
            });
        }),
        OverlayKind::KeyHints => case("Keys: ", |_, hints, _| {
            hints.push(KeyStroke::char(' '));
        }),
    }]
}

#[test]
fn every_overlay_kind_is_drawn_in_a_standalone_frame() {
    for &kind in OverlayKind::ALL {
        for case in cases(kind) {
            let mut host = WorkspaceHost::new(case.app);
            let drawn = draw(&mut host, &case.hints, (100, 30), false);
            assert!(
                drawn.overlays.iter().any(|overlay| overlay.kind == kind),
                "{kind:?} is not open"
            );
            // The last two rows echo commands and prompts; they are no overlay.
            let text = drawn.text().lines().take(28).collect::<Vec<_>>().join("\n");
            assert!(
                text.contains(case.expected),
                "{kind:?} has no drawing path in a standalone frame; {:?} is missing:\n{text}",
                case.expected
            );
        }
    }
}

/// With `editor.native_cursor`, a surface that reads keys keeps the screen it
/// has without the setting, down to the pane's painted caret. A popup that
/// only informs leaves the cursor in the pane, unless it covers the cell.
#[test]
fn every_overlay_kind_decides_who_has_the_native_cursor() {
    for &kind in OverlayKind::ALL {
        let passive = matches!(
            kind,
            OverlayKind::Completion
                | OverlayKind::Signature
                | OverlayKind::Hover
                | OverlayKind::KeyHints
        );
        for case in cases(kind) {
            let mut host = WorkspaceHost::new(case.app);
            for attached in [false, true] {
                let mut drawn = |native| {
                    host.app_mut().config.editor.native_cursor = native;
                    draw(&mut host, &case.hints, (100, 30), attached)
                };
                let (painted, native) = (drawn(false), drawn(true));
                let context = format!("{kind:?}, attached: {attached}\n{}", native.text());
                if passive {
                    assert!(!painted.cursor_shown, "{context}");
                    assert!(native.cursor_shown, "{context}");
                    let (x, y) = native.cursor;
                    assert_eq!(
                        painted.screen[(x, y)].symbol(),
                        native.screen[(x, y)].symbol()
                    );
                    assert_ne!(painted.screen[(x, y)].bg, native.screen[(x, y)].bg);
                } else {
                    assert_eq!(painted.cursor_shown, native.cursor_shown, "{context}");
                    if native.cursor_shown {
                        assert_eq!(painted.cursor, native.cursor, "{context}");
                    }
                    assert_eq!(painted.screen, native.screen, "{context}");
                }
            }
        }
    }
}

/// A refused pattern has to say why, and the interaction line still holds the
/// pattern being edited.
#[test]
fn a_refused_file_pattern_is_explained_in_a_standalone_frame() {
    let mut case = case("", |app, _, _| {
        app.open_prompt_with_value(
            PromptKind::IndentationPattern(SettingId::EditorTabWidth),
            "../oops".into(),
        );
    });
    key(&mut case.app, KeyCode::Enter, Modifiers::NONE);
    assert!(case.app.status_error);
    let mut host = WorkspaceHost::new(case.app);
    let standalone = draw(&mut host, &case.hints, (100, 30), false);
    let attached = draw(&mut host, &case.hints, (100, 30), true);
    let word = host.app().status.split_whitespace().next().unwrap();
    standalone.assert_shows(word);
    standalone.assert_shows("file pattern: ../oops");
    assert_eq!(standalone.cursor, attached.cursor);
    assert_same_overlay(&standalone, &attached);
}
