// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    changes_tree::FileHunks,
    git::{
        ChangeSet, ChangeSize, ChangedEntry, ChangedFile, ChangesComparison, FileState, GitError,
        LineStats, MemoryGitProvider, NewSide, Repository,
    },
    review_file::ReviewContent,
    snapshot::{DirectoryTreeSnapshot, RowSize},
};

pub(super) fn file(path: &str, state: FileState) -> ChangedFile {
    ChangedFile {
        path: path.into(),
        original_path: None,
        state,
        entry: ChangedEntry::File,
        old_object: None,
        new_object: None,
        mode_changed: false,
        size: ChangeSize::Lines(LineStats::new(3, 1)),
    }
}

pub(super) fn changes(files: Vec<ChangedFile>) -> ChangeSet {
    ChangeSet {
        base: Some("1a2b3c4d5e6f".into()),
        snapshot: None,
        new_side: NewSide::WorkingTree,
        files,
        omitted: 0,
    }
}

pub(super) fn three() -> ChangeSet {
    changes(vec![
        file("a.txt", FileState::Modified),
        file("src/one.rs", FileState::Added),
        file("src/two.rs", FileState::Deleted),
    ])
}

fn failure(detail: &str) -> GitError {
    GitError::Malformed {
        command: "diff".into(),
        detail: detail.into(),
    }
}

fn sized(app: &mut App, width: u16, height: u16) -> Option<DirectoryTreeSnapshot> {
    let geometry = crate::ui::frame_geometry(ratatui::layout::Rect::new(0, 0, width, height));
    let view = app.prepare_view(geometry);
    app.snapshot(&view).directory_tree
}

pub(super) fn tree(app: &mut App) -> DirectoryTreeSnapshot {
    sized(app, 100, 40).expect("a sidebar")
}

pub(super) fn labels(app: &mut App) -> Vec<String> {
    tree(app).rows.into_iter().map(|row| row.label).collect()
}

fn selected(app: &mut App) -> String {
    let tree = tree(app);
    let shown = tree.rows.iter().find(|row| row.selected);
    shown.map_or_else(String::new, |row| row.label.clone())
}

fn plain(app: &mut App, code: KeyCode) {
    key(app, code, Modifiers::NONE);
}

fn review() -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    let repository = Repository::new(app.project_root.clone());
    app.ports
        .replace_git(Box::new(MemoryGitProvider::new(repository.clone())));
    app.git.attach(Some(repository));
    tree_hidden(&mut app);
    app.toggle_agent_review();
    app.review.changes = Default::default();
    app
}

fn tree_hidden(app: &mut App) {
    assert!(sized(app, 100, 40).is_none());
}

#[test]
fn the_review_opens_with_focus_in_the_changes() {
    let mut app = review();
    app.toggle_agent_review();
    let scope = app.key_binding_scope();
    app.toggle_agent_review();
    assert_eq!(app.key_binding_scope(), BindingScope::ChangesTree);
    let shown = tree(&mut app);
    assert!(shown.focused);
    assert_eq!(shown.title, "[changes: uncommitted]");
    assert_eq!(shown.selected, None);
    assert_eq!(labels(&mut app), ["Reading changes…"]);

    app.apply_change_set(Ok(three()));
    assert_eq!(labels(&mut app), ["src", "one.rs", "two.rs", "a.txt"]);
    assert_eq!(selected(&mut app), "src");

    app.toggle_agent_review();
    assert_eq!(app.key_binding_scope(), scope);
    tree_hidden(&mut app);
}

#[test]
fn keys_move_through_the_changes_as_in_the_directory_tree() {
    let mut app = review();
    app.apply_change_set(Ok(three()));
    press(&mut app, 'l');
    assert_eq!(selected(&mut app), "one.rs");
    press(&mut app, 'j');
    assert_eq!(selected(&mut app), "two.rs");
    press(&mut app, 'h');
    assert_eq!(selected(&mut app), "src");
    press(&mut app, 'h');
    assert_eq!(labels(&mut app), ["src", "a.txt"]);
    plain(&mut app, KeyCode::Enter);
    assert_eq!(labels(&mut app).len(), 4);
    press(&mut app, 'G');
    assert_eq!(selected(&mut app), "a.txt");
    press(&mut app, 'g');
    press(&mut app, 'g');
    assert_eq!(selected(&mut app), "src");

    press(&mut app, '/');
    for character in "two".chars() {
        press(&mut app, character);
    }
    plain(&mut app, KeyCode::Enter);
    assert_eq!(selected(&mut app), "two.rs");

    press(&mut app, 'g');
    press(&mut app, 'w');
    assert!(tree(&mut app).jump_active);
    assert!(tree(&mut app).rows[0].jump_label[0].is_some());
    plain(&mut app, KeyCode::Escape);
    assert!(!tree(&mut app).jump_active);
    assert!(tree(&mut app).focused);

    plain(&mut app, KeyCode::Escape);
    assert!(!tree(&mut app).focused);
    assert_eq!(app.key_binding_scope(), BindingScope::Global);
}

#[test]
fn filesystem_actions_do_not_reach_the_hidden_directory_tree() {
    let mut app = review();
    app.apply_change_set(Ok(three()));
    for command in [
        EditorCommand::DirectoryTreeNew,
        EditorCommand::DirectoryTreeDelete,
        EditorCommand::DirectoryTreeRename,
        EditorCommand::DirectoryTreeMove,
        EditorCommand::DirectoryTreeVertical,
        EditorCommand::DirectoryTreePane1,
    ] {
        app.status_error = false;
        app.execute_editor_command(command).unwrap();
        assert!(app.status_error, "{command:?}: {}", app.status);
        assert_ne!(app.mode, Mode::Command, "{command:?}");
    }
}

#[test]
fn rows_say_what_changed() {
    let mut app = review();
    let mut renamed = file("src/new.rs", FileState::Renamed);
    renamed.original_path = Some("src/old.rs".into());
    let mut moved = file("top.rs", FileState::Renamed);
    moved.original_path = Some("src/top.rs".into());
    let mut binary = file("logo.png", FileState::Modified);
    binary.size = ChangeSize::Binary;
    let mut mode = file("run.sh", FileState::Modified);
    mode.mode_changed = true;
    mode.size = ChangeSize::Lines(LineStats::new(0, 0));
    let mut set = changes(vec![binary, mode, renamed, moved]);
    set.omitted = 12;
    app.apply_change_set(Ok(set));

    let rows = tree(&mut app).rows;
    let shown = rows
        .iter()
        .map(|row| (row.label.as_str(), row.status, row.size.clone()))
        .collect::<Vec<_>>();
    let lines = RowSize::Lines {
        added: 3,
        removed: 1,
    };
    assert_eq!(
        shown,
        [
            ("src", None, RowSize::None),
            ("new.rs ← old.rs", Some('R'), lines.clone()),
            ("logo.png", Some('M'), RowSize::Label("binary".into())),
            ("run.sh", Some('M'), RowSize::Label("mode".into())),
            ("top.rs ← src/top.rs", Some('R'), lines),
            ("12 more untracked files", None, RowSize::None),
        ]
    );
    assert!(rows.last().unwrap().path.is_none());
}

#[test]
fn a_file_with_unsaved_edits_is_marked() {
    let mut app = review();
    app.apply_change_set(Ok(three()));
    let path = app.git.repository().unwrap().workdir().join("a.txt");
    let mut buffer = Buffer::scratch();
    buffer.path = Some(path);
    buffer.kind = BufferKind::File;
    buffer.dirty = true;
    app.buffers.push(buffer);
    app.syntax.push(None);
    let marked = tree(&mut app)
        .rows
        .into_iter()
        .filter(|row| row.unsaved)
        .map(|row| row.label)
        .collect::<Vec<_>>();
    assert_eq!(marked, ["a.txt"]);
}

#[test]
fn an_empty_or_failed_read_is_explained() {
    let mut app = review();
    app.apply_change_set(Err(failure("no such commit")));
    assert!(labels(&mut app).join(" ").contains("no such commit"));

    app.apply_change_set(Ok(changes(Vec::new())));
    let said = labels(&mut app).join(" ");
    assert_eq!(said, "No uncommitted changes since 1a2b3c4");

    // Rows that were read before stay, with the reason below them.
    app.apply_change_set(Ok(three()));
    app.apply_change_set(Err(failure("too many changes")));
    let shown = tree(&mut app);
    assert_eq!(shown.rows.len(), 4);
    assert!(shown.legend.join(" ").contains("too many changes"));
}

#[test]
fn the_active_file_is_selected_once_its_change_is_known() {
    let mut app = review();
    app.toggle_agent_review();
    let path = app.git.repository().unwrap().workdir().join("src/two.rs");
    let buffer = app.active().buffer;
    app.buffers[buffer].path = Some(path);
    app.toggle_agent_review();
    app.apply_change_set(Ok(three()));
    assert_eq!(selected(&mut app), "two.rs");

    // Later reads leave the selection to the person.
    press(&mut app, 'k');
    app.apply_change_set(Ok(changes(vec![
        file("src/one.rs", FileState::Added),
        file("src/two.rs", FileState::Modified),
    ])));
    assert_eq!(selected(&mut app), "one.rs");
}

#[test]
fn changes_of_another_repository_are_forgotten() {
    let mut app = review();
    app.apply_change_set(Ok(three()));
    let other = app.project_root.join("other");
    app.git.attach(Some(Repository::new(other)));
    assert_eq!(labels(&mut app), ["Reading changes…"]);
}

#[test]
fn an_open_review_keeps_git_refreshing() {
    let mut app = review();
    let repository = app.git.repository().unwrap().clone();
    app.leave_directory_tree();
    assert!(app.has_visible_git_state());
    let uncommitted = Some(ChangesComparison::Uncommitted);
    assert_eq!(app.git_refresh_spec(&repository).changes, uncommitted);
    app.toggle_agent_review();
    assert_eq!(app.git_refresh_spec(&repository).changes, None);
}

#[test]
fn each_tree_keeps_its_own_width_and_visibility() {
    let mut app = review();
    app.resize_tree(50, 100);
    assert_eq!(tree(&mut app).area.width, 50);
    app.toggle_agent_review();
    tree_hidden(&mut app);
    app.execute_editor_command(EditorCommand::ToggleDirectoryTree)
        .unwrap();
    assert_eq!(tree(&mut app).title, "[dir tree]");
    assert_eq!(tree(&mut app).area.width, 33);
    app.toggle_agent_review();
    assert_eq!(tree(&mut app).area.width, 50);

    // `:q` hides the focused sidebar first, then leaves the review.
    app.enter_directory_tree();
    app.execute_command("q").unwrap();
    tree_hidden(&mut app);
    assert!(app.reviewing());
    app.execute_command("q").unwrap();
    assert_eq!(tree(&mut app).title, "[dir tree]");
}

#[test]
fn a_narrow_screen_has_no_sidebar() {
    let mut app = review();
    assert!(sized(&mut app, 30, 20).is_none());
    assert!(!app.directory_tree.focused);
}

/// A file with an old text in Git.
fn modified(path: &str) -> ChangedFile {
    ChangedFile {
        old_object: Some(format!("{path} at 1a2b3c4")),
        ..file(path, FileState::Modified)
    }
}

pub(super) fn numbered(count: usize) -> Vec<String> {
    (1..=count).map(|line| line.to_string()).collect()
}

pub(super) fn joined(lines: &[String]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// Sixty numbered lines with three changes far enough apart for a hunk each:
/// line 5 is another one, line 30 is two others, and lines 50 and 51 are gone.
pub(super) fn three_hunks() -> String {
    let mut lines = numbered(60);
    lines[4] = "five".into();
    lines[29] = "thirty".into();
    lines.insert(30, "more".into());
    lines.drain(50..52);
    joined(&lines)
}

/// A review of a repository in a directory of its own, where the hunks of a
/// file are read from. Every path in `old` has that text in the commit.
fn on_disk(name: &str, old: &[(&str, &str)], files: Vec<ChangedFile>) -> (PathBuf, App) {
    let root = temporary_directory().join(format!("runyte-hunks-{name}-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    #[cfg(windows)]
    let root = crate::windows_fs::ordinary_working_directory(&root).unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    let repository = Repository::new(root.clone());
    let mut git = MemoryGitProvider::new(repository.clone());
    for (path, text) in old {
        git = git.with_head(path, text);
    }
    app.ports.replace_git(Box::new(git));
    app.git.attach(Some(repository));
    tree_hidden(&mut app);
    app.toggle_agent_review();
    app.review.changes = Default::default();
    app.apply_change_set(Ok(changes(files)));
    (root, app)
}

/// Draws until `done` says so. Hunks and the file on disk come from workers.
fn wait_until(app: &mut App, what: &str, done: impl Fn(&mut App) -> bool) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        app.poll_followed_files();
        sized(app, 180, 40);
        if done(app) {
            return;
        }
        let shown = shown(app);
        assert!(std::time::Instant::now() < limit, "{what}: {shown:?}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Wide enough for a diff side by side.
fn wide(app: &mut App) -> DirectoryTreeSnapshot {
    sized(app, 180, 40).expect("a sidebar")
}

/// What the rows say, drawn as wide as every other frame of a test that
/// opens a diff, whose form follows the width.
fn shown(app: &mut App) -> Vec<String> {
    wide(app).rows.into_iter().map(|row| row.label).collect()
}

fn chosen(app: &mut App) -> String {
    let rows = wide(app).rows;
    let row = rows.into_iter().find(|row| row.selected);
    row.map_or_else(String::new, |row| row.label)
}

pub(super) fn wait_for_rows(app: &mut App, expected: &[&str]) {
    wait_until(app, "rows", |app| shown(app) == expected);
}

fn caret_line(app: &App) -> String {
    let row = app.cursor_position().row;
    app.active_buffer().text().line_string(row)
}

fn lines(added: usize, removed: usize) -> RowSize {
    RowSize::Lines { added, removed }
}

#[test]
fn nothing_is_read_for_a_file_that_is_not_expanded() {
    let files = vec![modified("a.txt"), modified("b.txt")];
    let (root, mut app) = on_disk("closed", &[], files);
    assert_eq!(labels(&mut app), ["a.txt", "b.txt"]);
    press(&mut app, 'j');
    plain(&mut app, KeyCode::Escape);
    assert!(!app.review.changes.lists_hunks());
    assert_eq!(app.review.changes.awaited_hunks(), 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_row_says_that_hunks_are_being_read_until_they_arrive() {
    let mut app = review();
    app.apply_change_set(Ok(three()));
    // The tree alone, so nothing answers.
    assert!(app.review.changes.tree.reveal(Path::new("a.txt")));
    assert!(app.review.changes.tree.expand_selected().is_some());
    let rows = tree(&mut app).rows;
    let reading = &rows[4];
    assert_eq!(
        (reading.label.as_str(), reading.loading),
        ("reading…", true)
    );
    assert_eq!((reading.depth, reading.status), (rows[3].depth + 1, None));
    assert!(rows[3].selected && !reading.selected);

    let tree_of = |app: &mut App| tree(app).rows.swap_remove(4);
    let hunks = &mut app.review.changes.tree;
    hunks.set_hunks(Path::new("a.txt"), FileHunks::None("binary\nfile".into()));
    let row = tree_of(&mut app);
    assert_eq!(row.label, "binary\\nfile");
    assert_eq!(
        (row.error.as_deref(), row.loading),
        (Some("binary\\nfile"), false)
    );
    let hunks = &mut app.review.changes.tree;
    hunks.set_hunks(Path::new("a.txt"), FileHunks::Listed(Vec::new()));
    let row = tree_of(&mut app);
    assert_eq!((row.label.as_str(), row.error), ("no changed lines", None));
}

#[test]
fn l_lists_the_hunks_of_a_file_and_enter_opens_the_diff_at_one() {
    let old = joined(&numbered(60));
    let files = vec![modified("a.txt"), modified("b.txt")];
    let (root, mut app) = on_disk("open", &[("a.txt", old.as_str())], files);
    fs::write(root.join("a.txt"), three_hunks()).unwrap();
    wide(&mut app);

    press(&mut app, 'l');
    assert_eq!(app.review.changes.awaited_hunks(), 1);
    wait_for_rows(&mut app, &["a.txt", "5", "30", "51", "b.txt"]);
    assert_eq!(app.review.changes.awaited_hunks(), 0);
    let rows = wide(&mut app).rows;
    let sizes = rows.iter().map(|row| row.size.clone()).collect::<Vec<_>>();
    assert_eq!(
        sizes,
        [
            lines(3, 1),
            lines(1, 1),
            lines(2, 1),
            lines(0, 2),
            lines(3, 1)
        ]
    );
    assert!(rows[1..4].iter().all(|row| {
        row.depth == 1 && row.status.is_none() && row.path.as_deref() == Some(Path::new("a.txt"))
    }));

    // `l` on the open file goes to its first hunk, and `h` back to the file.
    press(&mut app, 'l');
    assert_eq!(chosen(&mut app), "5");
    press(&mut app, 'l');
    assert_eq!(chosen(&mut app), "5");
    press(&mut app, 'h');
    assert_eq!(chosen(&mut app), "a.txt");

    // A label selects a hunk like any other row.
    press(&mut app, 'g');
    press(&mut app, 'w');
    let label = wide(&mut app).rows[2].jump_label;
    for (character, _) in label.into_iter().flatten() {
        press(&mut app, character);
    }
    assert_eq!(chosen(&mut app), "30");

    plain(&mut app, KeyCode::Enter);
    wait_until(&mut app, "the diff", |app| caret_line(app) == "thirty");
    assert!(!app.directory_tree.focused);
    assert_eq!(app.arranged_pane_ids().len(), 2);
    // The hunks stay as they are, read from the texts of the diff now.
    wait_until(&mut app, "hunks of the diff", |app| {
        app.review.changes.awaited_hunks() == 0
    });
    assert_eq!(chosen(&mut app), "30");

    // Removed lines are on the old side.
    app.enter_directory_tree();
    press(&mut app, 'j');
    plain(&mut app, KeyCode::Enter);
    assert_eq!(caret_line(&app), "50");
    assert!(app.active_buffer().display_name().starts_with("[1a2b3c4"));

    // The file's own row opens the diff where the reader was.
    app.enter_directory_tree();
    press(&mut app, 'h');
    plain(&mut app, KeyCode::Enter);
    assert_eq!(caret_line(&app), "50");
    app.enter_directory_tree();
    press(&mut app, 'l');
    plain(&mut app, KeyCode::Enter);
    assert_eq!(caret_line(&app), "five");

    // `h` on the file puts the hunks away.
    app.enter_directory_tree();
    press(&mut app, 'h');
    press(&mut app, 'h');
    assert_eq!(shown(&mut app), ["a.txt", "b.txt"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_hunk_opens_the_unified_diff_at_its_line_too() {
    let old = joined(&numbered(60));
    let files = vec![modified("a.txt"), modified("b.txt")];
    let (root, mut app) = on_disk("unified", &[("a.txt", old.as_str())], files);
    fs::write(root.join("a.txt"), three_hunks()).unwrap();
    wide(&mut app);
    press(&mut app, 'l');
    wait_for_rows(&mut app, &["a.txt", "5", "30", "51", "b.txt"]);
    press(&mut app, 'l');
    plain(&mut app, KeyCode::Enter);
    wait_until(&mut app, "the diff", |app| caret_line(app) == "five");
    for character in [' ', 'a', 'd'] {
        press(&mut app, character);
    }
    wide(&mut app);
    assert_eq!(app.arranged_pane_ids().len(), 1);

    // The row of the first added line, after the removed ones.
    app.enter_directory_tree();
    press(&mut app, 'j');
    plain(&mut app, KeyCode::Enter);
    assert_eq!(caret_line(&app), "+thirty");
    // The row of the first removed line, with the header of its hunk at the
    // top of the window.
    app.enter_directory_tree();
    press(&mut app, 'j');
    plain(&mut app, KeyCode::Enter);
    assert_eq!(caret_line(&app), "-50");
    let top = app.active().scroll_row;
    let top = app.active_buffer().text().line_string(top);
    assert!(top.starts_with("@@"), "{top}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_row_in_place_of_hunks_opens_the_diff_and_another_repository_forgets_them() {
    let old = joined(&numbered(60));
    let files = vec![modified("a.txt"), modified("b.txt")];
    let (root, mut app) = on_disk("note", &[("a.txt", old.as_str())], files);
    fs::write(root.join("a.txt"), &old).unwrap();
    wide(&mut app);
    press(&mut app, 'l');
    wait_for_rows(&mut app, &["a.txt", "no changed lines", "b.txt"]);
    press(&mut app, 'l');
    assert_eq!(chosen(&mut app), "no changed lines");
    plain(&mut app, KeyCode::Enter);
    assert!(!app.directory_tree.focused);
    wait_until(&mut app, "the diff", |app| {
        text(app).contains("no longer differs")
    });

    // What was asked for one repository is not awaited in another.
    app.enter_directory_tree();
    press(&mut app, 'j');
    press(&mut app, 'l');
    assert_eq!(app.review.changes.awaited_hunks(), 1);
    app.git.attach(Some(Repository::new(root.join("other"))));
    assert_eq!(shown(&mut app), ["Reading changes…"]);
    assert_eq!(app.review.changes.awaited_hunks(), 0);
    app.poll_followed_files();
    assert_eq!(shown(&mut app), ["Reading changes…"]);
    fs::remove_dir_all(root).unwrap();
}

fn disk(app: &mut App, text: &str) {
    app.review
        .diff
        .receive_content(ReviewContent::Text(text.into()));
    app.settle_review_diff();
}

#[test]
fn the_hunks_of_the_open_diff_follow_it_and_the_selection_stays_on_its_hunk() {
    let old = joined(&numbered(60));
    let files = vec![modified("a.txt"), modified("b.txt")];
    let (root, mut app) = on_disk("follow", &[("a.txt", old.as_str())], files);
    wide(&mut app);
    plain(&mut app, KeyCode::Enter);
    app.review.diff.stop_watching();
    let mut text = numbered(60);
    text[4] = "five".into();
    text[29] = "thirty".into();
    disk(&mut app, &joined(&text));

    app.enter_directory_tree();
    press(&mut app, 'l');
    wait_for_rows(&mut app, &["a.txt", "5", "30", "b.txt"]);
    press(&mut app, 'l');
    press(&mut app, 'j');
    assert_eq!(chosen(&mut app), "30");

    // Lines above move the hunk, which is known by its changed lines.
    text.splice(15..15, ["x", "y", "z"].map(String::from));
    disk(&mut app, &joined(&text));
    wait_for_rows(&mut app, &["a.txt", "5", "16", "33", "b.txt"]);
    assert_eq!(chosen(&mut app), "33");
    // It has gone, so the nearest one is selected.
    text[32] = "30".into();
    disk(&mut app, &joined(&text));
    wait_for_rows(&mut app, &["a.txt", "5", "16", "b.txt"]);
    assert_eq!(chosen(&mut app), "16");
    // The file is as in the commit again.
    disk(&mut app, &old);
    wait_for_rows(&mut app, &["a.txt", "no changed lines", "b.txt"]);
    assert_eq!(chosen(&mut app), "no changed lines");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn expanded_files_are_read_again_when_their_entry_changes() {
    let old = joined(&numbered(60));
    let files = vec![modified("a.txt"), modified("b.txt")];
    let (root, mut app) = on_disk("refresh", &[("a.txt", old.as_str())], files.clone());
    let mut text = numbered(60);
    text[4] = "five".into();
    fs::write(root.join("a.txt"), joined(&text)).unwrap();
    press(&mut app, 'l');
    wait_for_rows(&mut app, &["a.txt", "5", "b.txt"]);

    // The file changes, and the tree keeps the pace of the Git refresh.
    text[29] = "thirty".into();
    fs::write(root.join("a.txt"), joined(&text)).unwrap();
    let mut other = changes(files.clone());
    other.base = Some("ffffffffffff".into());
    app.apply_change_set(Ok(other));
    assert_eq!(app.review.changes.awaited_hunks(), 0);
    assert_eq!(shown(&mut app), ["a.txt", "5", "b.txt"]);

    let mut larger = files;
    larger[0].size = ChangeSize::Lines(LineStats::new(2, 2));
    app.apply_change_set(Ok(changes(larger)));
    assert_eq!(app.review.changes.awaited_hunks(), 1);
    wait_for_rows(&mut app, &["a.txt", "5", "30", "b.txt"]);

    // A file that is no change any more takes its hunks with it.
    app.apply_change_set(Ok(changes(vec![modified("b.txt")])));
    assert_eq!(shown(&mut app), ["b.txt"]);
    assert_eq!(app.review.changes.tree.expanded_files().count(), 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn new_deleted_renamed_and_special_files_have_rows_too() {
    let mut renamed = modified("moved.txt");
    renamed.state = FileState::Renamed;
    renamed.original_path = Some("old.txt".into());
    let mut link = modified("link");
    link.entry = ChangedEntry::SymbolicLink;
    let mut gone = modified("gone.txt");
    gone.state = FileState::Deleted;
    let files = vec![
        gone,
        modified("image.bin"),
        link,
        renamed,
        file("new.rs", FileState::Untracked),
    ];
    let old = [
        ("gone.txt", "a\nb\nc\n"),
        ("image.bin", "text\n"),
        ("moved.txt", "one\ntwo\n"),
    ];
    let (root, mut app) = on_disk("kinds", &old, files);
    fs::write(root.join("image.bin"), [0, 159, 146, 150]).unwrap();
    fs::write(root.join("moved.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(root.join("new.rs"), "fn main() {\n    start();\n}\n").unwrap();
    fs::write(root.join("link"), "not read\n").unwrap();

    // From the last file up, so that the rows above each stay where they are.
    press(&mut app, 'G');
    for _ in 0..5 {
        press(&mut app, 'l');
        press(&mut app, 'k');
    }
    wait_for_rows(
        &mut app,
        &[
            "gone.txt",
            "1",
            "image.bin",
            "binary file",
            "link",
            "not a text file",
            "moved.txt ← old.txt",
            "3",
            "new.rs",
            "1 main",
        ],
    );
    let rows = wide(&mut app).rows;
    assert_eq!(rows[1].size, lines(0, 3));
    assert_eq!(rows[7].size, lines(1, 0));
    assert_eq!(rows[9].size, lines(3, 0));
    assert!(rows[3].error.is_some() && rows[5].error.is_some());

    // A hunk of a deleted file opens the old text.
    press(&mut app, 'j');
    assert_eq!(chosen(&mut app), "1");
    plain(&mut app, KeyCode::Enter);
    wait_until(&mut app, "the deleted file", |app| caret_line(app) == "a");
    fs::remove_dir_all(root).unwrap();
}

/// Timing, not a check. The interface applies a change set between frames.
#[test]
#[ignore = "manual timing, run with --nocapture"]
fn many_changes_cost() {
    for count in [10, 5_000] {
        let mut app = review();
        let files = (0..count)
            .map(|index| {
                let path = format!("src/{:02}/file_{index:04}.rs", index % 50);
                file(&path, FileState::Modified)
            })
            .collect::<Vec<_>>();
        let mut applied = Vec::new();
        let mut drawn = Vec::new();
        for _ in 0..21 {
            let set = changes(files.clone());
            let start = std::time::Instant::now();
            app.apply_change_set(Ok(set));
            applied.push(start.elapsed());
            let start = std::time::Instant::now();
            tree(&mut app);
            drawn.push(start.elapsed());
        }
        applied.sort_unstable();
        drawn.sort_unstable();
        eprintln!(
            "{count} changed files: apply {:?}, frame {:?}",
            applied[10], drawn[10]
        );
    }
}
