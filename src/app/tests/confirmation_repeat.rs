// SPDX-License-Identifier: MPL-2.0

//! A held key accepts no confirmation; a pressed or replayed one does.

use super::{ui_confirmations::configure, *};
use crate::{
    git::{GitOperation, GitServiceHandle},
    test_support::TestRuntimeRoot,
};
use std::sync::mpsc::Receiver;

fn stroke(key: &str) -> InputEvent {
    InputEvent::Key(KeyStroke::parse(key).unwrap())
}

fn press_key(app: &mut App, key: &str) {
    app.handle_input(stroke(key)).unwrap();
}

fn hold(app: &mut App, key: &str) {
    for _ in 0..3 {
        app.handle_repeated_input(stroke(key)).unwrap();
    }
}

fn replay(app: &mut App, keys: &[&str]) {
    app.macros
        .insert('a', keys.iter().map(|key| stroke(key)).collect());
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(app);
}

fn project(label: &str) -> (App, TestRuntimeRoot) {
    let root = TestRuntimeRoot::new(label).unwrap();
    let app = App::new_in_isolated_project(
        &*root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    (app, root)
}

const REFUSED: &str = "confirming needs a new key press";

/// The interaction line, and whether it shows a failure.
fn line(app: &mut App) -> (String, bool) {
    let rect = |y, height| Rect {
        x: 0,
        y,
        width: 80,
        height,
    };
    let view = app.prepare_view(FrameGeometry {
        screen: rect(0, 24),
        editor: rect(0, 22),
        status: rect(22, 1),
        message: rect(23, 1),
    });
    let status = app.snapshot(&view).status;
    (status.interaction_line, status.interaction_line_error)
}

/// Accepts the confirmation `open` leaves open with each key. F8 stands for a
/// key `owner` is configured to accept with.
fn check<S>(
    owner: &str,
    keys: &[&str],
    open: impl Fn() -> (App, S),
    pending: impl Fn(&App) -> bool,
    accepted: impl Fn(&App, &S) -> bool,
) {
    for key in keys {
        let start = || {
            let (mut app, state) = open();
            if *key == "F8" {
                configure(&mut app, owner, key);
            }
            assert!(pending(&app), "{owner} {key}");
            (app, state)
        };

        let (mut app, state) = start();
        app.recording_macro = Some('q');
        let before = line(&mut app);
        let status = app.status.clone();
        let overlays = app.overlay_snapshots();
        let notifications = app.unread_notification_counts();
        for _ in 0..3 {
            app.handle_repeated_input(stroke(key)).unwrap();
            // The tree's question is on that line.
            if owner == "tree-delete" {
                assert_eq!(line(&mut app), before);
            } else {
                assert_eq!(line(&mut app), (REFUSED.into(), true), "{owner} {key}");
            }
        }
        assert_eq!(app.status, status);
        assert_eq!(app.overlay_snapshots(), overlays);
        assert_eq!(app.unread_notification_counts(), notifications);
        assert!(pending(&app), "{owner} {key}");
        assert!(!accepted(&app, &state), "{owner} {key}");
        assert!(app.macros.get(&'q').is_none_or(Vec::is_empty));
        app.recording_macro = None;
        press_key(&mut app, key);
        assert!(!pending(&app), "{owner} {key}");
        assert!(accepted(&app, &state), "{owner} {key}: {}", app.status);
        assert_ne!(line(&mut app).0, REFUSED);

        let (mut app, state) = start();
        replay(&mut app, &[key]);
        assert!(!pending(&app), "{owner} {key}");
        assert!(accepted(&app, &state), "{owner} {key}: {}", app.status);

        let (mut app, state) = start();
        hold(&mut app, key);
        hold(&mut app, if *key == "F8" { "F10" } else { "Esc" });
        assert!(!pending(&app), "{owner} {key}");
        assert!(!accepted(&app, &state), "{owner} {key}");
        assert_ne!(line(&mut app).0, REFUSED);
    }
}

#[test]
fn a_held_key_discards_no_buffer() {
    check(
        "confirmation",
        &["Enter", "F8"],
        || {
            let (mut app, root) = project("repeat-buffer");
            app.insert_text("unsaved");
            let buffer = app.active().buffer;
            app.buffer_discard_confirmation = Some(buffer);
            (app, (root, buffer))
        },
        |app| app.buffer_discard_confirmation.is_some(),
        |app, (_, buffer)| app.buffers[*buffer].to_string().is_empty(),
    );
}

#[test]
fn a_held_key_reloads_no_file_or_directory() {
    check(
        "confirmation",
        &["Enter", "F8"],
        || {
            let (mut app, root) = project("repeat-reload");
            fs::write(root.join("file.txt"), "saved\n").unwrap();
            app.open_file(root.join("file.txt")).unwrap();
            app.insert_text("unsaved ");
            app.reload_file().unwrap();
            (app, root)
        },
        |app| app.file_reload_confirmation.is_some(),
        |app, _| !app.active_buffer().dirty,
    );
    check(
        "confirmation",
        &["Enter", "F8"],
        || {
            let (mut app, root) = project("repeat-refresh");
            app.open_document(root.to_path_buf()).unwrap();
            let buffer = app.active().buffer;
            app.buffers[buffer].apply(&Transaction::insert(0, "unsaved"));
            app.refresh_directory().unwrap();
            (app, root)
        },
        |app| app.directory_reload_confirmation.is_some(),
        |app, _| !app.active_buffer().dirty,
    );
}

struct TestTrash(PathBuf);

impl crate::fs_plan::TrashBackend for TestTrash {
    fn delete(&self, path: &Path) -> Result<()> {
        Ok(fs::rename(path, &self.0)?)
    }
}

#[test]
fn a_held_key_applies_no_filesystem_plan() {
    check(
        "filesystem-confirmation",
        &["Enter", "F8", "P"],
        || {
            let (mut app, root) = project("repeat-plan");
            let files = root.join("files");
            fs::create_dir(&files).unwrap();
            fs::write(files.join("file.txt"), "kept").unwrap();
            app.set_trash_backend(Box::new(TestTrash(root.join("trashed.txt"))));
            app.fs_confirmation = Some(FsConfirmation {
                origin: FsConfirmationOrigin::Explorer {
                    buffer: app.active().buffer,
                },
                plan: FsPlan::build(
                    files.clone(),
                    crate::fs_plan::DirectorySnapshot::read(&files).unwrap(),
                    vec![],
                )
                .unwrap(),
                selected: 0,
            });
            (app, root)
        },
        |app| app.fs_confirmation.is_some(),
        |_, root| !root.join("files/file.txt").exists(),
    );
}

#[test]
fn a_held_key_still_moves_through_a_filesystem_plan() {
    let (mut app, root) = project("repeat-plan-motion");
    let files = root.join("files");
    fs::create_dir(&files).unwrap();
    let desired = ["a", "b", "c"]
        .map(|name| crate::fs_plan::DesiredEntry::create(name, EntryKind::File))
        .into();
    app.fs_confirmation = Some(FsConfirmation {
        origin: FsConfirmationOrigin::Explorer {
            buffer: app.active().buffer,
        },
        plan: FsPlan::build(
            files.clone(),
            crate::fs_plan::DirectorySnapshot::read(&files).unwrap(),
            desired,
        )
        .unwrap(),
        selected: 0,
    });
    app.handle_repeated_input(stroke("Down")).unwrap();
    hold(&mut app, "Enter");
    assert_eq!(line(&mut app).0, REFUSED);
    app.handle_repeated_input(stroke("Left")).unwrap();
    assert_ne!(line(&mut app).0, REFUSED);
    assert_eq!(app.fs_confirmation.as_ref().unwrap().selected, 1);
    hold(&mut app, "Down");
    assert_eq!(app.fs_confirmation.as_ref().unwrap().selected, 2);
}

#[test]
fn a_held_key_deletes_nothing_from_the_directory_tree() {
    check(
        "tree-delete",
        &["y", "Y"],
        || {
            let (mut app, root) = project("repeat-tree");
            let file = root.join("file.txt");
            fs::write(&file, "kept").unwrap();
            app.set_trash_backend(Box::new(TestTrash(root.join("trashed.txt"))));
            app.open_file(file).unwrap();
            for key in ["Space", "d", "d", "d"] {
                press_key(&mut app, key);
            }
            (app, root)
        },
        |app| app.directory_tree_delete.is_some(),
        |_, root| !root.join("file.txt").exists(),
    );
}

type Git = (Receiver<GitOperation>, TestRuntimeRoot);

fn git(open: impl Fn(&mut App, Repository)) -> (App, Git) {
    let (mut app, root) = project("repeat-git");
    let (service, operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    let repository = Repository::new(root.to_path_buf());
    app.git.attach(Some(repository.clone()));
    open(&mut app, repository);
    (app, (operations, root))
}

fn mutated((operations, _): &Git) -> bool {
    operations
        .try_iter()
        .any(|operation| matches!(operation, GitOperation::Mutate { .. }))
}

#[test]
fn a_held_key_accepts_no_git_confirmation() {
    check(
        "confirmation",
        &["Enter", "F8"],
        || {
            git(|app, _| {
                app.git_discard_confirmation = Some(GitDiscardConfirmation {
                    paths: vec!["file.txt".into()],
                    skipped_untracked: 0,
                });
            })
        },
        |app| app.git_discard_confirmation.is_some(),
        |_, state| mutated(state),
    );
    check(
        "stash-confirmation",
        &["Enter", "F8"],
        || {
            git(|app, repository| {
                app.git_stash_confirmation = Some(GitStashConfirmation {
                    repository,
                    mutation: StashMutation::Drop {
                        oid: "a".repeat(40),
                    },
                    message: "Drop selected stash?".into(),
                });
            })
        },
        |app| app.git_stash_confirmation.is_some(),
        |_, state| mutated(state),
    );
    check(
        "confirmation",
        &["Enter", "F8"],
        || {
            git(|app, _| {
                app.git_pull_rebase = Some(PullRebaseConfirmation {
                    branch: "main".into(),
                    upstream: "origin/main".into(),
                    ahead: 1,
                    behind: 1,
                });
            })
        },
        |app| app.git_pull_rebase.is_some(),
        |_, state| mutated(state),
    );
}

fn ask_to_switch(app: &mut App, repository: Repository, input: &str) {
    app.git_branch_switch = Some(BranchSwitchConfirmation {
        repository,
        action: BranchSwitch::Checkout {
            branch: "topic".into(),
        },
        input: input.into(),
        cursor: input.len(),
    });
}

#[test]
fn a_held_key_switches_no_branch() {
    check(
        "text-confirmation",
        &["Enter", "F8"],
        || git(|app, repository| ask_to_switch(app, repository, "topic")),
        |app| app.git_branch_switch.is_some(),
        |_, state| mutated(state),
    );
}

#[test]
fn a_held_key_still_types_into_a_confirmation() {
    let (mut app, state) = git(|app, repository| {
        ask_to_switch(app, repository, "top");
        if let Some(BranchSwitch::Checkout { branch }) =
            app.git_branch_switch.as_mut().map(|c| &mut c.action)
        {
            *branch = "toppp".into();
        }
    });
    let input = |app: &App| app.git_branch_switch.as_ref().unwrap().input.clone();
    hold(&mut app, "p");
    assert_eq!(input(&app), "topppp");
    app.handle_repeated_input(stroke("Backspace")).unwrap();
    // Typing the last character accepts nothing.
    assert_eq!(input(&app), "toppp");
    assert!(!mutated(&state));
    hold(&mut app, "Enter");
    assert_eq!(input(&app), "toppp");
    assert!(!mutated(&state));
    press_key(&mut app, "Enter");
    assert!(mutated(&state));
}

#[test]
#[cfg(unix)]
fn a_held_key_deletes_no_branch_or_worktree() {
    for authorization in [DeletionAuthorization::Enter, DeletionAuthorization::Typed] {
        let input = match authorization {
            DeletionAuthorization::Typed => "topic",
            _ => "",
        };
        check(
            "text-confirmation",
            &["Enter", "F8"],
            || {
                git(|app, _| {
                    app.git_branch_deletion = Some(BranchDeletionConfirmation {
                        plan: BranchDeletionPlan {
                            branch: "topic".into(),
                            tip: "a".repeat(40),
                            upstream: None,
                            retaining_branches: vec!["main".into()],
                            required_authorization: authorization,
                        },
                        cascade: None,
                        input: input.into(),
                        cursor: input.len(),
                    });
                })
            },
            |app| app.git_branch_deletion.is_some(),
            |_, state| mutated(state),
        );
        check(
            "text-confirmation",
            &["Enter", "F8"],
            || {
                git(|app, repository| {
                    app.git_worktree_removal = Some(WorktreeRemovalConfirmation {
                        plan: WorktreeRemovalPlan {
                            path: repository.workdir().join("linked"),
                            head: Some("a".repeat(40)),
                            branch: Some("topic".into()),
                            upstream: None,
                            detached_retained: false,
                            required_authorization: authorization,
                        },
                        session: None,
                        input: input.into(),
                        cursor: input.len(),
                    });
                })
            },
            |app| app.git_worktree_removal.is_some(),
            |_, state| mutated(state),
        );
    }
}

fn terminal_menu() -> (App, (TerminalId, TestRuntimeRoot)) {
    let (mut app, root) = project("repeat-terminal");
    app.config.editor.auto_close_terminal = false;
    let id = app.terminals.insert_test_session(80, 24);
    app.open_terminal_list();
    app.terminal_action_menu = Some(TerminalActionMenu {
        id,
        actions: vec![TerminalAction::ForceKill, TerminalAction::Rename],
        selected: 0,
        close_armed: false,
    });
    (app, (id, root))
}

fn armed(app: &App) -> bool {
    app.terminal_action_menu
        .as_ref()
        .is_some_and(|menu| menu.close_armed)
}

#[test]
fn a_held_key_kills_no_terminal() {
    check(
        "terminal-actions",
        &["Enter", "F8"],
        || {
            let (mut app, state) = terminal_menu();
            press_key(&mut app, "Enter");
            (app, state)
        },
        armed,
        |app, (id, _)| app.terminals.get(*id).is_none(),
    );
    // Moving off the action by repeat withdraws it.
    let (mut app, (id, _root)) = terminal_menu();
    press_key(&mut app, "Enter");
    app.handle_repeated_input(stroke("Down")).unwrap();
    assert!(!armed(&app));
    assert!(app.terminals.get(id).is_some());
}

#[test]
fn the_held_key_that_opens_a_confirmation_does_not_accept_it() {
    let (mut app, root) = project("repeat-opening");
    let path = root.join("file.txt");
    fs::write(&path, "saved\n").unwrap();
    app.open_file(path).unwrap();
    app.insert_text("unsaved ");
    press_key(&mut app, ":");
    app.handle_input(InputEvent::Text("reload".into())).unwrap();
    press_key(&mut app, "Enter");
    assert!(app.file_reload_confirmation.is_some(), "{}", app.status);
    hold(&mut app, "Enter");
    assert!(app.file_reload_confirmation.is_some());
    assert!(app.active_buffer().dirty);
    press_key(&mut app, "Enter");
    assert!(!app.active_buffer().dirty);

    // The whole of it in a macro.
    app.insert_text("unsaved ");
    replay(
        &mut app,
        &[":", "r", "e", "l", "o", "a", "d", "Enter", "Enter"],
    );
    assert!(app.file_reload_confirmation.is_none());
    assert!(!app.active_buffer().dirty);
}

#[test]
fn a_held_key_approves_no_merge() {
    // Enter, a program, a condition and the last key of a sequence.
    let yaml = "key-tables: {git-merge-review-normal: {bind: {F7: [git-review-enter, git-review-next], F8: {if: recording-macro, then: [], else: [git-review-enter]}, F6 x: git-review-enter}}}";
    let review = || {
        let fixture = git_merges::MergeFixture::new(false, false);
        let (mut app, operations) = fixture.app();
        let config: Config = serde_yaml::from_str(yaml).unwrap();
        let compiled = crate::keymap::configured::compile_configuration(&config, &app.keymap);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        app.keymap = compiled.keymap;
        fixture.review(&mut app, &operations);
        (fixture, app, operations)
    };
    let focus = |app: &App| app.merge_ui.review.as_ref().unwrap().focus;
    let merged = |operations: &Receiver<GitOperation>| {
        operations.try_iter().any(|operation| {
            matches!(
                operation,
                GitOperation::Mutate {
                    mutation: GitMutation::Merge(_),
                    ..
                }
            )
        })
    };
    for keys in [&["Enter"][..], &["F7"], &["F8"], &["F6", "x"]] {
        let (key, prefix) = keys.split_last().unwrap();
        let (_fixture, mut app, operations) = review();
        // Moving by repeat goes on working.
        app.handle_repeated_input(stroke("Up")).unwrap();
        assert!(app.merge_ui.review.as_ref().unwrap().approval_focused());
        let approve = focus(&app);
        for key in prefix {
            press_key(&mut app, key);
        }
        hold(&mut app, key);
        assert_eq!(focus(&app), approve, "{key}");
        assert_eq!(app.merge_ui.keys.len(), prefix.len(), "{key}");
        assert!(!merged(&operations), "{key}");
        assert_eq!(line(&mut app), (REFUSED.into(), true), "{key}");
        press_key(&mut app, key);
        assert!(app.merge_ui.review.is_none(), "{key}");
        assert!(merged(&operations), "{key}: {}", app.status);

        let (_fixture, mut app, operations) = review();
        press_key(&mut app, "Up");
        replay(&mut app, keys);
        assert!(app.merge_ui.review.is_none(), "{key}");
        assert!(merged(&operations), "{key}: {}", app.status);
    }

    // Cancel has the focus at first, so the same key cancels.
    let (_fixture, mut app, operations) = review();
    app.handle_repeated_input(stroke("Enter")).unwrap();
    assert!(app.merge_ui.review.is_none());
    assert!(!merged(&operations));
}

#[test]
#[cfg(not(windows))]
fn a_held_key_stops_no_plugin() {
    use crate::plugin::manager::{Action, Phase};
    let manager = |yaml: &str| {
        let config: Config = serde_yaml::from_str(yaml).unwrap();
        let mut app = App::new(config, None).unwrap();
        assert!(app.key_configuration_errors().is_empty());
        app.update_plugin_manager(vec![plugin_manager::entry(
            0,
            "alpha",
            Phase::Running,
            Some(1),
        )]);
        app.execute_command("plugins").unwrap();
        app
    };
    let row = |app: &App| app.list.as_ref().unwrap().selected;
    let bound = "key-tables: {list: {bind: {F6: list-accept, F7: [list-next, list-accept], F8: {if: recording-macro, then: [], else: [list-accept]}}}}";
    for (key, action) in [
        ("Enter", Action::Stop),
        ("F6", Action::Stop),
        ("F7", Action::Restart),
        ("F8", Action::Stop),
    ] {
        let mut app = manager(bound);
        // The key that opens the plugin's actions, kept down.
        press_key(&mut app, key);
        assert!(app.plugin_manager_actions_open(), "{key}");
        hold(&mut app, key);
        assert!(app.plugin_manager_actions_open(), "{key}");
        assert_eq!(row(&app), 0, "{key}");
        assert_eq!(line(&mut app), (REFUSED.into(), true), "{key}");
        assert!(app.take_plugin_manager_intents().is_empty(), "{key}");
        press_key(&mut app, key);
        assert_eq!(app.take_plugin_manager_intents()[0].action, action, "{key}");

        let mut app = manager(bound);
        replay(&mut app, &[key, key]);
        assert_eq!(app.take_plugin_manager_intents()[0].action, action, "{key}");
    }

    // Moving and going back by repeat are no choice.
    let mut app = manager(bound);
    press_key(&mut app, "Enter");
    for _ in 0..2 {
        app.handle_repeated_input(stroke("Down")).unwrap();
    }
    assert!(matches!(
        app.selected_list_action(),
        Some(ListAction::PluginManagerBack)
    ));
    app.handle_repeated_input(stroke("Enter")).unwrap();
    assert!(!app.plugin_manager_actions_open() && app.list.is_some());
    press_key(&mut app, "Enter");
    app.handle_repeated_input(stroke("Esc")).unwrap();
    assert!(!app.plugin_manager_actions_open() && app.list.is_some());
    assert!(app.take_plugin_manager_intents().is_empty());

    // The list's completion program, after a motion.
    let mut app = manager("key-tables: {list: {after-each: [list-accept]}}\n");
    press_key(&mut app, "Enter");
    if !app.plugin_manager_actions_open() {
        app.open_plugin_manager_actions(0);
    }
    hold(&mut app, "Down");
    assert!(app.plugin_manager_actions_open());
    assert_eq!(row(&app), 0);
    assert!(app.take_plugin_manager_intents().is_empty());
    press_key(&mut app, "Down");
    assert_eq!(app.take_plugin_manager_intents()[0].action, Action::Restart);
}
