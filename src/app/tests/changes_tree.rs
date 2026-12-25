// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    git::{
        ChangeSet, ChangeSize, ChangedEntry, ChangedFile, FileState, GitError, LineStats,
        MemoryGitProvider, Repository,
    },
    snapshot::{DirectoryTreeSnapshot, RowSize},
};

fn file(path: &str, state: FileState) -> ChangedFile {
    ChangedFile {
        path: path.into(),
        original_path: None,
        state,
        entry: ChangedEntry::File,
        old_object: None,
        mode_changed: false,
        size: ChangeSize::Lines(LineStats::new(3, 1)),
    }
}

fn changes(files: Vec<ChangedFile>) -> ChangeSet {
    ChangeSet {
        base: Some("1a2b3c4d5e6f".into()),
        files,
        omitted: 0,
    }
}

fn three() -> ChangeSet {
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

fn tree(app: &mut App) -> DirectoryTreeSnapshot {
    sized(app, 100, 40).expect("a sidebar")
}

fn labels(app: &mut App) -> Vec<String> {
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
    assert_eq!(shown.title, "[changes]");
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
    assert!(app.git_refresh_spec(&repository).changes);
    app.toggle_agent_review();
    assert!(!app.git_refresh_spec(&repository).changes);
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
