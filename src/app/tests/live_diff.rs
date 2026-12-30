// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    diff::Side,
    git::{
        ChangeSet, ChangeSize, ChangedEntry, ChangedFile, FileState, GitOperation, LineStats,
        MemoryGitProvider, NewSide, Repository, ReviewBase, ReviewBaseSource,
    },
    review_file::ReviewContent,
    terminal::{TerminalId, TerminalOutput},
};

const OLD: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
pub(super) const NEW: &str = "one\ntwo\nthree\nfour\nfive\nSIX\nseven\neight\nnine\nten\n";

pub(super) fn changed(path: &str) -> ChangedFile {
    ChangedFile {
        path: path.into(),
        original_path: None,
        state: FileState::Modified,
        entry: ChangedEntry::File,
        old_object: Some(format!("{path} at 1a2b3c4")),
        new_object: None,
        mode_changed: false,
        size: ChangeSize::Lines(LineStats::new(1, 1)),
    }
}

pub(super) fn set(base: &str, files: Vec<ChangedFile>) -> ChangeSet {
    ChangeSet {
        base: Some(base.into()),
        snapshot: None,
        new_side: NewSide::WorkingTree,
        files,
        omitted: 0,
    }
}

pub(super) fn draw(app: &mut App, width: u16, height: u16) -> Vec<usize> {
    let area = ratatui::layout::Rect::new(0, 0, width, height);
    let view = app.prepare_view(crate::ui::frame_geometry(area));
    view.panes.iter().map(|pane| pane.pane_id).collect()
}

/// A review of `a.txt` and `b.txt`, whose old text is [`OLD`].
pub(super) fn review(width: u16) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    let repository = Repository::new(app.project_root.clone());
    let git = MemoryGitProvider::new(repository.clone())
        .with_head("a.txt", OLD)
        .with_head("b.txt", OLD);
    app.ports.replace_git(Box::new(git));
    app.git.attach(Some(repository));
    draw(&mut app, width, 40);
    app.toggle_agent_review();
    draw(&mut app, width, 40);
    app.apply_change_set(Ok(set(
        "1a2b3c4d5e6f",
        vec![changed("a.txt"), changed("b.txt")],
    )));
    app
}

/// Opens a file as `Enter` does. The test says what the disk has.
pub(super) fn open(app: &mut App, path: &str, content: ReviewContent) {
    app.enter_directory_tree();
    app.review.changes.tree.reveal(Path::new(path));
    key(app, KeyCode::Enter, Modifiers::NONE);
    app.review.diff.stop_watching();
    app.review.diff.receive_content(content);
    app.settle_review_diff();
}

fn disk(app: &mut App, text: &str) {
    app.review.diff.receive_content(content(text));
    app.settle_review_diff();
}

pub(super) fn content(text: &str) -> ReviewContent {
    ReviewContent::Text(text.into())
}

pub(super) fn names(app: &App) -> Vec<String> {
    let mut panes = app.arranged_pane_ids();
    panes.sort_by_key(|pane| app.areas.get(pane).map(|area| (area.y, area.x)));
    panes
        .iter()
        .map(|pane| app.buffers[app.panes[pane].buffer].display_name())
        .collect()
}

fn line(app: &App) -> String {
    let row = app.cursor_position().row;
    app.active_buffer().text().line_string(row)
}

pub(super) fn go_to(app: &mut App, row: usize) {
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
}

pub(super) fn run(app: &mut App, second: char) {
    press(app, ' ');
    press(app, 'a');
    press(app, second);
}

#[test]
fn a_change_opens_side_by_side_at_its_first_change() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[on disk a.txt]"]);
    assert_ne!(app.key_binding_scope(), BindingScope::ChangesTree);
    assert_eq!((text(&app), line(&app)), (NEW.into(), "SIX".into()));
    assert!(app.active_buffer().is_read_only());
    assert!(!app.directory_tree.focused);
    assert_eq!(draw(&mut app, 140, 40).len(), 2);
    let session = app.diff_session(app.active_pane).expect("linked sides");
    assert!(session.change(Side::Right, 5).is_some());
    assert!(session.change(Side::Right, 4).is_none());

    // The same file again only takes the focus back to it.
    app.enter_directory_tree();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(line(&app), "SIX");
}

#[test]
fn a_narrow_review_is_unified() {
    let mut app = review(90);
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(names(&app), ["[1a2b3c4 → on disk a.txt]"]);
    assert_eq!(
        text(&app),
        "@@ -3,7 +3,7 @@\n three\n four\n five\n-six\n+SIX\n seven\n eight\n nine\n"
    );
    assert_eq!(app.key_binding_scope(), BindingScope::Diff);
}

#[test]
fn a_resumed_diff_has_the_path_as_git_writes_it() {
    let joined = Path::new("src").join("app").join("live diff.rs");
    let path = crate::app::live_diff::git_spelling(&joined);
    assert_eq!(path.as_os_str(), "src/app/live diff.rs");
}

#[test]
fn a_floating_diff_says_that_it_stays_unified() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    run(&mut app, 'd');
    assert_eq!(names(&app).len(), 1);
    app.float_active_pane();
    app.settle_review_diff();
    run(&mut app, 'd');
    assert!(app.status.contains("stays unified"), "{}", app.status);
}

#[test]
fn the_form_changes_at_the_same_line_and_stays_chosen() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    go_to(&mut app, 7);
    run(&mut app, 'd');
    assert_eq!(names(&app).len(), 1);
    assert_eq!(line(&app), " eight");
    open(&mut app, "b.txt", content(NEW));
    assert_eq!(names(&app), ["[1a2b3c4 → on disk b.txt]"]);
    run(&mut app, 'd');
    assert_eq!(names(&app).len(), 2);
    assert!(app.diff_session(app.active_pane).is_some());
}

#[test]
fn an_update_keeps_the_text_that_is_being_read_in_place() {
    for unified in [false, true] {
        let mut app = review(140);
        open(&mut app, "a.txt", content(NEW));
        if unified {
            run(&mut app, 'd');
        }
        go_to(&mut app, 6);
        draw(&mut app, 140, 40);
        let seven = line(&app);
        assert!(seven.ends_with("seven"), "{seven}");
        app.push_jump();
        disk(&mut app, &format!("zero\nnull\n{NEW}"));
        assert_eq!(line(&app), seven, "unified {unified}");
        go_to(&mut app, 0);
        app.jump(true);
        assert_eq!(line(&app), seven, "a jump follows too: unified {unified}");
    }
}

#[test]
fn an_update_waits_while_lines_are_selected() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    draw(&mut app, 140, 40);
    let three = Selection::single(Range::new(0, 6));
    app.active_mut().replace_selection(three.clone());
    disk(&mut app, "changed\n");
    assert_eq!(text(&app), NEW);
    assert!(names(&app)[1].ends_with("[changed]"), "{:?}", names(&app));
    disk(&mut app, "changed again\n");
    assert_eq!((text(&app), &app.active().selection), (NEW.into(), &three));
    go_to(&mut app, 0);
    draw(&mut app, 140, 40);
    assert_eq!(text(&app), "changed again\n");
    assert_eq!(names(&app)[1], "[on disk a.txt]");
}

#[test]
fn a_large_file_is_compared_in_the_background() {
    let large = "a line of text\n".repeat(5_000);
    let mut app = review(140);
    open(&mut app, "a.txt", content(&large));
    assert!(app.diff_work_pending());
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while app.diff_work_pending() {
        assert!(std::time::Instant::now() < limit, "no comparison");
        std::thread::sleep(std::time::Duration::from_millis(5));
        draw(&mut app, 140, 40);
    }
    draw(&mut app, 140, 40);
    assert_eq!(text(&app), large);
}

#[test]
fn the_next_file_takes_the_same_buffers_and_forgets_the_places_in_them() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    let buffers = app.buffers.len();
    app.push_jump();
    go_to(&mut app, 8);
    let left = app.arranged_pane_ids()[0];
    let left = app.panes[&left].buffer;
    open(&mut app, "b.txt", content("other\n"));
    assert_eq!(app.buffers.len(), buffers);
    assert_eq!(names(&app)[1], "[on disk b.txt]");
    assert_eq!(app.buffers[left].to_string(), OLD);
    app.jump(true);
    assert_eq!(app.status, "no earlier position");

    // Coming back to a file is coming back to the place in it.
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(line(&app), "nine");
}

#[test]
fn closing_a_side_closes_the_diff_and_then_the_review() {
    for left in [false, true] {
        for command in ["q", "close", "diff-off"] {
            let mut app = review(140);
            open(&mut app, "a.txt", content(NEW));
            if left {
                let pane = app.arranged_pane_ids()[0];
                app.activate_pane(pane);
            }
            app.execute_command(command).unwrap();
            draw(&mut app, 140, 40);
            assert!(app.reviewing(), "{command}");
            assert_eq!(names(&app), ["[agent review]"], "{command}, left {left}");
            assert!(app.diffs.is_empty());
        }
    }
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    app.execute_command("q").unwrap();
    app.execute_command("q").unwrap();
    assert!(!app.reviewing());
    assert!(!app.should_quit);
}

#[test]
fn something_else_in_a_side_ends_the_diff_there() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    let pane = app.active_pane;
    app.open_scratch_buffer();
    draw(&mut app, 140, 40);
    assert_eq!(app.arranged_pane_ids(), [pane]);
    assert!(app.diffs.is_empty());

    // The next change takes that pane.
    open(&mut app, "b.txt", content(NEW));
    assert_eq!(names(&app).len(), 2);
    assert!(app.arranged_pane_ids().contains(&pane));
}

#[test]
fn only_one_side_left_reads_unified() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    app.only_window();
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), ["[1a2b3c4 → on disk a.txt]"]);
}

#[test]
fn a_change_without_lines_says_what_it_is() {
    for (content, message) in [
        (ReviewContent::Binary, "This is a binary file."),
        (
            ReviewContent::TooLarge,
            "This file is larger than 4 MiB, which is too large to compare.",
        ),
        (
            ReviewContent::NotAFile,
            "This path is a link or another special file, or leads out of the repository.",
        ),
        (
            ReviewContent::Unreadable("denied".into()),
            "This file can't be read: denied",
        ),
        (
            ReviewContent::Text(OLD.replace('\n', "\r\n").into()),
            "Only the line endings changed.",
        ),
        (
            ReviewContent::Text(OLD.into()),
            "This file no longer differs from 1a2b3c4.",
        ),
    ] {
        let mut app = review(140);
        open(&mut app, "a.txt", content);
        assert_eq!(names(&app), ["[a.txt]"]);
        assert_eq!(text(&app).trim_end(), message);
        // It becomes a diff as soon as there is one.
        disk(&mut app, NEW);
        assert_eq!(names(&app).len(), 2, "{message}");
        assert_eq!(text(&app), NEW);
    }
}

#[test]
fn new_deleted_and_special_paths_have_their_own_view() {
    let mut app = review(140);
    let new = ChangedFile {
        old_object: None,
        ..changed("new.txt")
    };
    let mode = ChangedFile {
        mode_changed: true,
        ..changed("b.txt")
    };
    let link = ChangedFile {
        entry: ChangedEntry::SymbolicLink,
        ..changed("link")
    };
    let files = vec![changed("a.txt"), mode, link, new];
    app.apply_change_set(Ok(set("1a2b3c4d5e6f", files)));

    open(&mut app, "new.txt", content("new\n"));
    assert_eq!(names(&app), ["[not in 1a2b3c4]", "[on disk new.txt]"]);
    open(&mut app, "a.txt", ReviewContent::Absent);
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[deleted a.txt]"]);
    assert_eq!(text(&app), "");
    run(&mut app, 'e');
    assert_eq!(app.status, "this change has no file to open");
    open(&mut app, "b.txt", content(OLD));
    assert_eq!(text(&app), "Only the file mode changed.\n");
    open(&mut app, "link", ReviewContent::NotAFile);
    assert_eq!(text(&app), "This is a symbolic link.\n");
}

#[test]
fn a_commit_replaces_the_old_side_and_the_diff_stays() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    let git = MemoryGitProvider::new(app.git.repository().unwrap().clone()).with_head("a.txt", NEW);
    app.ports.replace_git(Box::new(git));
    app.apply_change_set(Ok(set("9f8e7d6c5b4a", vec![changed("b.txt")])));
    draw(&mut app, 140, 40);
    assert_eq!(
        names(&app),
        ["[9f8e7d6 a.txt]", "[on disk a.txt] [no changes]"]
    );
    assert!(
        app.diff_session(app.active_pane)
            .unwrap()
            .alignment()
            .is_equal()
    );
}

#[test]
fn nothing_moves_while_the_review_is_not_visible() {
    let mut app = review(140);
    let own = app.parked_pane().unwrap();
    open(&mut app, "a.txt", content(NEW));
    let pane = app.active_pane;
    app.toggle_agent_review();
    disk(&mut app, "later\n");
    draw(&mut app, 140, 40);
    assert_eq!(app.arranged_pane_ids(), [own]);
    assert_eq!(app.buffers[app.panes[&pane].buffer].to_string(), NEW);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    assert_eq!(text(&app), "later\n");
}

#[test]
fn another_repository_closes_the_diff() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    app.git.attach(None);
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), ["[agent review]"]);
}

fn repository(name: &str) -> (PathBuf, App) {
    let root = temporary_directory().join(format!("runyte-live-diff-{name}-{}", unique_suffix()));
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    #[cfg(windows)]
    let root = crate::windows_fs::ordinary_working_directory(&root).unwrap();
    let mut app = review(140);
    let repository = Repository::new(root.clone());
    let git = MemoryGitProvider::new(repository.clone())
        .with_head("a.txt", OLD)
        .with_head("b.txt", OLD);
    app.ports.replace_git(Box::new(git));
    app.git.attach(Some(repository));
    draw(&mut app, 140, 40);
    let files = vec![changed("a.txt"), changed("b.txt")];
    app.apply_change_set(Ok(set("1a2b3c4d5e6f", files)));
    (root, app)
}

fn unique_suffix() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{}-{next}", std::process::id())
}

pub(super) fn wait_for_text(app: &mut App, expected: &str) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while text(app) != expected {
        assert!(std::time::Instant::now() < limit, "{:?}", text(app));
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.poll_followed_files();
        draw(app, 140, 40);
    }
}

#[test]
fn the_diff_follows_the_file_on_disk() {
    let (root, mut app) = repository("follow");
    fs::write(root.join("a.txt"), NEW).unwrap();
    app.review.changes.tree.reveal(Path::new("a.txt"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    wait_for_text(&mut app, NEW);
    let more = format!("{NEW}eleven\n");
    fs::write(root.join("a.txt"), &more).unwrap();
    wait_for_text(&mut app, &more);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_real_file_opens_at_the_line_and_a_jump_leads_back() {
    let (root, mut app) = repository("real");
    fs::write(root.join("a.txt"), NEW).unwrap();
    open(&mut app, "a.txt", content(NEW));
    go_to(&mut app, 7);
    run(&mut app, 'e');
    assert_eq!(app.arranged_pane_ids().len(), 1);
    assert_eq!(app.active_buffer().path, Some(root.join("a.txt")));
    assert!(!app.active_buffer().is_read_only());
    assert_eq!(line(&app), "eight");

    app.jump(true);
    wait_for_text(&mut app, NEW);
    assert_eq!(names(&app).len(), 2);
    assert_eq!(line(&app), "eight");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn both_sides_are_as_private_as_their_file() {
    let (root, mut app) = repository("private");
    open(&mut app, "a.txt", content(NEW));
    let buffers = app
        .arranged_panes()
        .map(|(_, pane)| pane.buffer)
        .collect::<Vec<_>>();
    let private = |app: &App| {
        let read = buffers
            .iter()
            .map(|buffer| app.context_buffer_is_private(*buffer));
        read.collect::<Vec<_>>()
    };
    assert_eq!(private(&app), [false, false]);
    let mut file = Buffer::scratch();
    file.kind = BufferKind::File;
    file.path = Some(root.join("b.txt"));
    app.buffers.push(file);
    app.syntax.push(None);
    app.mark_context_buffer_private(app.buffers.len() - 1);
    open(&mut app, "b.txt", content(NEW));
    assert_eq!(private(&app), [true, true]);
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(private(&app), [false, false]);
    fs::remove_dir_all(root).unwrap();
}

pub(super) fn with_terminal() -> (App, TerminalId) {
    let mut app = review(140);
    app.toggle_agent_review();
    let id = app.terminals.insert_test_session(80, 24);
    app.show_terminal(id);
    draw(&mut app, 140, 40);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    (app, id)
}

fn shown(app: &App) -> Option<TerminalId> {
    app.arranged_panes().find_map(|(_, pane)| pane.terminal)
}

#[test]
fn the_terminal_stays_below_the_diff_and_can_be_hidden() {
    let (mut app, id) = with_terminal();
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(draw(&mut app, 140, 40).len(), 3);
    assert_eq!(shown(&app), Some(id));
    let height = |app: &App| {
        let pane = app
            .arranged_panes()
            .find(|(_, pane)| pane.terminal == Some(id));
        app.areas[&pane.unwrap().0].height
    };
    let before = height(&app);

    run(&mut app, 'h');
    assert_eq!(draw(&mut app, 140, 40).len(), 2);
    assert!(app.terminals.get(id).unwrap().live());
    assert_eq!(line(&app), "SIX", "the diff keeps the focus");
    run(&mut app, 'h');
    draw(&mut app, 140, 40);
    assert_eq!((shown(&app), height(&app)), (Some(id), before));

    // Hidden stays hidden until the person asks or comes from a terminal.
    app.activate_pane(app.arranged_pane_ids()[0]);
    run(&mut app, 'h');
    app.toggle_agent_review();
    app.leave_terminal();
    app.toggle_agent_review();
    assert_eq!(shown(&app), None);
}

#[test]
fn another_running_terminal_can_be_chosen() {
    let (mut app, first) = with_terminal();
    let second = app.terminals.insert_test_session(80, 24);
    open(&mut app, "a.txt", content(NEW));
    run(&mut app, 't');
    let picker = app.list.as_ref().expect("a list of terminals");
    assert_eq!(picker.items.len(), 2);
    app.list = None;
    app.choose_review_terminal(second);
    draw(&mut app, 140, 40);
    assert_eq!(shown(&app), Some(second));
    assert_eq!(app.arranged_pane_ids().len(), 3);
    assert!(app.terminals.get(first).is_some());

    // Its end closes the area, and no other terminal takes its place.
    let ended = TerminalOutput::Exited {
        id: second,
        code: Some(0),
    };
    app.apply_terminal_output_observed(ended, true);
    draw(&mut app, 140, 40);
    assert_eq!(shown(&app), None);
    assert_eq!(app.arranged_pane_ids().len(), 2);
}

#[test]
fn the_review_keys_say_so_outside_a_review() {
    let mut app = review(140);
    app.toggle_agent_review();
    for (second, reason) in [
        ('d', "open a change in the agent review first"),
        ('e', "open a change in the agent review first"),
        ('t', "open the agent review first"),
        ('h', "open the agent review first"),
    ] {
        run(&mut app, second);
        assert_eq!(app.status, reason);
    }
}

fn side_buffer(app: &App, wanted: Option<Side>) -> usize {
    let found = app.buffers.iter().rposition(|buffer| {
        matches!(
            buffer.generated_view_identity(),
            Some(GeneratedViewIdentity::AgentReviewFile { side, .. }) if *side == wanted
        )
    });
    found.expect("a review buffer")
}

#[test]
fn a_hidden_text_of_the_open_diff_is_kept_or_made_again() {
    let unified = "@@ -3,7 +3,7 @@\n three\n four\n five\n-six\n+SIX\n seven\n eight\n nine\n";
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    let hidden = side_buffer(&app, None);
    for index in 0..12 {
        let name = format!("page {index}");
        app.buffers.push(Buffer::virtual_text(&name, "text"));
        app.syntax.push(None);
    }
    app.retire_detached_ephemeral_buffers();
    assert!(!app.closed_buffers.contains(&hidden));

    // Closing it from the buffer list is up to the person.
    app.close_buffer(hidden);
    assert!(app.closed_buffers.contains(&hidden));
    run(&mut app, 'd');
    assert_eq!(text(&app), unified);
    assert!(app.active_buffer().is_read_only());
    disk(&mut app, "all new\n");
    assert!(text(&app).ends_with("+all new\n"), "{:?}", text(&app));

    let hidden = side_buffer(&app, Some(Side::Right));
    app.close_buffer(hidden);
    app.review.diff.receive_content(ReviewContent::Binary);
    app.settle_review_diff();
    assert_eq!(text(&app), "This is a binary file.\n");
}

#[test]
fn line_endings_that_git_converts_are_no_change() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    let old = GitOperation::ReviewBase {
        repository: app.git.repository().unwrap().clone(),
        path: "a.txt".into(),
        source: ReviewBaseSource::Object("a.txt at 1a2b3c4".into()),
        against_file: true,
        limit: 100,
    };
    app.receive_review_base(&old, ReviewBase::ConvertedText(OLD.into()));
    disk(&mut app, &NEW.replace('\n', "\r\n"));
    assert_eq!(text(&app), NEW);
    assert_eq!(names(&app)[1], "[on disk a.txt]");
    disk(&mut app, &OLD.replace('\n', "\r\n"));
    assert_eq!(names(&app)[1], "[on disk a.txt] [no changes]");

    // Without a conversion they are what changed.
    app.receive_review_base(&old, ReviewBase::Text(OLD.into()));
    app.settle_review_diff();
    assert_eq!(names(&app)[1], "[on disk a.txt] [line endings only]");
}

#[test]
fn a_message_waits_while_lines_are_selected() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    app.active_mut()
        .replace_selection(Selection::single(Range::new(0, 6)));
    app.review.diff.receive_content(ReviewContent::Binary);
    app.settle_review_diff();
    draw(&mut app, 140, 40);
    assert_eq!(text(&app), NEW);
    assert!(names(&app)[1].ends_with("[changed]"), "{:?}", names(&app));
    go_to(&mut app, 0);
    draw(&mut app, 140, 40);
    assert_eq!(text(&app), "This is a binary file.\n");
}

#[test]
fn an_update_waits_for_a_search_prompt() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    press(&mut app, '/');
    disk(&mut app, &format!("zero\n{NEW}"));
    assert_eq!(text(&app), NEW);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    draw(&mut app, 140, 40);
    assert_eq!(text(&app), format!("zero\n{NEW}"));
    assert_eq!(line(&app), "SIX");
}

#[test]
fn the_form_key_right_after_the_diff_was_closed_does_nothing() {
    let (mut app, id) = with_terminal();
    open(&mut app, "a.txt", content(NEW));
    draw(&mut app, 140, 40);
    let below = app
        .arranged_panes()
        .find(|(_, pane)| pane.terminal == Some(id))
        .map(|(pane, _)| pane)
        .unwrap();
    app.activate_pane(below);
    app.only_window();
    app.toggle_review_form();
    assert!(app.status_error, "{}", app.status);
    draw(&mut app, 140, 40);
    assert_eq!(shown(&app), Some(id));
}

#[test]
fn opening_the_same_file_again_asks_git_again_after_a_failure() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    let old = GitOperation::ReviewBase {
        repository: app.git.repository().unwrap().clone(),
        path: "a.txt".into(),
        source: ReviewBaseSource::Object("a.txt at 1a2b3c4".into()),
        against_file: true,
        limit: 100,
    };
    app.receive_review_base(&old, ReviewBase::Unreadable("busy".into()));
    app.settle_review_diff();
    assert!(text(&app).contains("busy"), "{:?}", text(&app));
    app.enter_directory_tree();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(text(&app), NEW);
}

#[test]
fn a_renamed_file_is_as_private_as_the_file_it_came_from() {
    let (root, mut app) = repository("renamed");
    let mut file = Buffer::scratch();
    file.kind = BufferKind::File;
    file.path = Some(root.join("before.txt"));
    app.buffers.push(file);
    app.syntax.push(None);
    app.mark_context_buffer_private(app.buffers.len() - 1);
    let mut renamed = changed("a.txt");
    renamed.original_path = Some("before.txt".into());
    app.apply_change_set(Ok(set("1a2b3c4d5e6f", vec![renamed])));
    open(&mut app, "a.txt", content(NEW));
    for side in [Some(Side::Left), Some(Side::Right), None] {
        assert!(app.context_buffer_is_private(side_buffer(&app, side)));
    }
    fs::remove_dir_all(root).unwrap();
}
