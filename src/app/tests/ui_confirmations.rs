// SPDX-License-Identifier: MPL-2.0
use super::*;

/// Moves `owner`'s accept to `accept` and its cancel to `F10`, removing the
/// built-in keys of both from its control table.
pub(super) fn configure(app: &mut App, owner: &str, accept: &str) {
    let table = match owner {
        "stash-confirmation" => "confirmation",
        "buffer-actions" | "terminal-actions" | "session-actions" => "list-actions",
        table => table,
    };
    let source = format!(
        "control-tables: {{{table}: {{Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null, {accept}: accept, F10: cancel}}}}"
    );
    let compiled =
        crate::keymap::configured::compile(&serde_yaml::from_str(&source).unwrap(), &app.keymap);
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.keymap = compiled.keymap;
}

#[test]
fn configured_confirmation_reload_keeps_captured_buffer_and_revalidates_disk() {
    for accept in ["F8", "Esc"] {
        let root = temporary("configured-reload-confirmation");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("file.txt");
        fs::write(&path, "before\n").unwrap();
        let mut app = App::new_in_isolated_project(
            &root,
            HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
                String::new(),
            ))))),
        )
        .unwrap();
        app.open_file(path.clone()).unwrap();
        let buffer = app.active().buffer;
        app.insert_text("unsaved ");
        configure(&mut app, "confirmation", accept);
        app.reload_file().unwrap();
        assert!(app.file_reload_confirmation.is_some());
        let accept_key = KeyStroke::parse(accept).unwrap();
        assert!(app.input_requires_presented_approval(&InputEvent::Key(accept_key)));
        assert!(
            !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(
                KeyCode::Enter
            )))
        );
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert!(app.buffers[buffer].dirty);
        // A second disk change cannot consume the captured approval.
        fs::write(&path, "changed again\n").unwrap();
        app.handle_input(InputEvent::Key(accept_key)).unwrap();
        assert!(app.file_reload_confirmation.is_some());
        assert!(app.buffers[buffer].dirty);
        let snapshot = app
            .overlay_snapshots()
            .into_iter()
            .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
            .unwrap();
        assert_eq!(snapshot.actions[0].key_hint, accept);
        assert!(snapshot.message.unwrap().contains("F10 cancels"));
        app.handle_input(InputEvent::Key(accept_key)).unwrap();
        assert!(app.file_reload_confirmation.is_none());
        assert_eq!(app.buffers[buffer].to_string(), "changed again\n");
        assert!(!app.buffers[buffer].dirty);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn configured_confirmation_directory_and_buffer_discard_keep_targets_and_cancel() {
    let root = temporary("configured-directory-confirmation");
    fs::create_dir_all(root.join("child")).unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    configure(&mut app, "confirmation", "F8");
    app.open_document(root.clone()).unwrap();
    let buffer = app.active().buffer;
    app.buffers[buffer].apply(&Transaction::insert(0, "unsaved"));
    app.refresh_directory().unwrap();
    assert!(app.directory_reload_confirmation.is_some());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.buffers[buffer].dirty);
    key(&mut app, KeyCode::Function(10), Modifiers::NONE);
    assert!(app.directory_reload_confirmation.is_none() && app.buffers[buffer].dirty);
    app.refresh_directory().unwrap();
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(!app.buffers[buffer].dirty);
    app.buffers[buffer].apply(&Transaction::insert(0, "unsaved"));
    app.directory_reload_confirmation = Some(DirectoryReloadConfirmation {
        buffer,
        destination: Some(root.join("child")),
        focus_entry: None,
    });
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert_eq!(
        app.active_buffer().path.as_deref(),
        Some(root.join("child").as_path())
    );
    app.open_scratch_buffer();
    let scratch = app.active().buffer;
    app.insert_text("discard me");
    app.open_scratch_buffer();
    app.insert_text("keep me");
    app.buffer_discard_confirmation = Some(scratch);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.buffer_discard_confirmation.is_some());
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.buffers[scratch].to_string().is_empty());
    assert_eq!(app.active_buffer().to_string(), "keep me");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn configured_confirmation_leader_and_covering_owner_agree_with_approval_and_hints() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.insert_text("keep");
    let buffer = app.active().buffer;
    app.open_navigator();
    app.list.as_mut().unwrap().filter = "query".into();
    app.buffer_discard_confirmation = Some(buffer);
    press(&mut app, ' ');
    // D27: the leader cancels whatever is typed beneath it.
    assert!(app.buffer_discard_confirmation.is_none());
    assert_eq!(app.list.as_ref().unwrap().filter, "query");
    app.list.as_mut().unwrap().filter.clear();
    app.buffer_discard_confirmation = Some(buffer);
    press(&mut app, ' ');
    assert!(app.buffer_discard_confirmation.is_none());
    configure(&mut app, "confirmation", "Esc");
    app.buffer_discard_confirmation = Some(buffer);
    assert!(
        app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Escape)))
    );
    app.git_branch_switch = Some(BranchSwitchConfirmation {
        repository: Repository::new("/example"),
        action: BranchSwitch::Checkout {
            branch: "topic".into(),
        },
        input: String::new(),
        cursor: 0,
    });
    assert!(
        !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Escape)))
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.git_branch_switch.is_none());
    assert_eq!(app.buffer_discard_confirmation, Some(buffer));
}

#[test]
fn configured_stash_confirmation_reloads_hints_and_revalidates_captured_repository() {
    use crate::git::{GitOperation, GitServiceHandle};
    let root = temporary("configured-stash-confirmation");
    fs::create_dir_all(&root).unwrap();
    let repository = Repository::new(&root);
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    let (service, operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    let _ = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    app.git.attach(Some(repository.clone()));
    app.git_stash_confirmation = Some(GitStashConfirmation {
        repository: repository.clone(),
        mutation: StashMutation::Drop {
            oid: "a".repeat(40),
        },
        message: "Drop selected stash?".into(),
    });
    let pending = app.git_stash_confirmation.clone();
    key(&mut app, KeyCode::Char('c'), Modifiers::CONTROL);
    // D25: the stash confirmation inherits Ctrl-c from `confirmation`.
    assert!(
        app.git_stash_confirmation.is_none(),
        "default stash Ctrl-c cancels"
    );
    assert!(operations.try_recv().is_err());
    app.git_stash_confirmation = pending;
    configure(&mut app, "stash-confirmation", "F8");
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
        .unwrap();
    assert!(
        snapshot
            .message
            .unwrap()
            .contains("F8 confirms.\nF10 cancels.")
    );
    assert_eq!(snapshot.actions[0].key_hint, "F8");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.git_stash_confirmation.is_some() && operations.try_recv().is_err());
    let confirmation = app.git_stash_confirmation.clone();
    app.git.attach(Some(Repository::new(root.join("other"))));
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(operations.try_recv().is_err());
    assert!(app.status.contains("different repository"));
    app.git.attach(Some(repository.clone()));
    app.git_stash_confirmation = confirmation.clone();
    key(&mut app, KeyCode::Function(10), Modifiers::NONE);
    assert!(app.git_stash_confirmation.is_none() && operations.try_recv().is_err());
    app.git_stash_confirmation = confirmation;
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.git_stash_confirmation.is_none());
    let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(
        matches!(operation, GitOperation::Mutate { repository: target, mutation: GitMutation::Stash(StashMutation::Drop { oid }), .. } if target == repository && oid == "a".repeat(40))
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn removed_confirmation_actions_leave_old_aliases_inert_and_hints_unbound() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.insert_text("retained");
    let buffer = app.active().buffer;
    let source = serde_yaml::from_str("control-tables: {confirmation: {Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null}}").unwrap();
    let compiled = crate::keymap::configured::compile(&source, &app.keymap);
    assert!(compiled.errors.is_empty());
    app.keymap = compiled.keymap;
    app.buffer_discard_confirmation = Some(buffer);
    for key in [
        KeyStroke::plain(KeyCode::Enter),
        KeyStroke::plain(KeyCode::Escape),
        KeyStroke::ctrl('c'),
        KeyStroke::char(' '),
    ] {
        assert!(!app.input_requires_presented_approval(&InputEvent::Key(key)));
        app.handle_input(InputEvent::Key(key)).unwrap();
        assert_eq!(app.buffer_discard_confirmation, Some(buffer));
    }
    assert_eq!(app.active_buffer().to_string(), "retained");
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
        .unwrap();
    assert!(snapshot.actions.iter().all(|a| a.key_hint == "unbound"));
}

#[test]
fn configured_confirmation_snapshot_uses_dispatch_owner_when_decisions_overlap() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.insert_text("retained");
    let buffer = app.active().buffer;
    // The stash confirmation shares the table `confirmation`.
    let source = serde_yaml::from_str("control-tables: {confirmation: {Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Leader: null, F10: cancel, F9: accept}}").unwrap();
    let compiled = crate::keymap::configured::compile(&source, &app.keymap);
    assert!(compiled.errors.is_empty());
    app.keymap = compiled.keymap;
    app.buffer_discard_confirmation = Some(buffer);
    app.git_stash_confirmation = Some(GitStashConfirmation {
        repository: Repository::new("/example"),
        mutation: StashMutation::Drop {
            oid: "a".repeat(40),
        },
        message: "Drop captured stash?".into(),
    });
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
        .unwrap();
    assert_eq!(snapshot.title, "Drop stash");
    assert_eq!(snapshot.actions[0].key_hint, "F9");
    assert!(
        snapshot
            .message
            .unwrap()
            .contains("Drop captured stash?\nF9 confirms.")
    );
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.git_stash_confirmation.is_some());
    key(&mut app, KeyCode::Function(10), Modifiers::NONE);
    assert!(app.git_stash_confirmation.is_none());
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
        .unwrap();
    assert_eq!(snapshot.title, "Discard buffer changes");
    assert_eq!(snapshot.actions[0].key_hint, "F9");
    assert_eq!(app.buffers[buffer].to_string(), "retained");
}

#[test]
#[cfg(unix)]
fn configured_confirmation_covers_armed_terminal_in_rendering_and_dispatch() {
    let root = temporary("configured-confirmation-terminal");
    fs::create_dir_all(&root).unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.config.editor.auto_close_terminal = false;
    app.insert_text("keep until confirmed");
    let buffer = app.active().buffer;
    app.open_terminal(Some(terminal_fixture_command()));
    let id = app.active_terminal().unwrap();
    app.open_terminal_list();
    app.terminal_action_menu = Some(TerminalActionMenu {
        id,
        actions: vec![TerminalAction::ForceKill],
        selected: 0,
        close_armed: true,
    });
    configure(&mut app, "confirmation", "F8");
    app.buffer_discard_confirmation = Some(buffer);
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
        .unwrap();
    assert_eq!(snapshot.title, "Discard buffer changes");
    assert_eq!(snapshot.actions[0].key_hint, "F8");
    assert!(snapshot.message.unwrap().contains("F8 confirms"));
    assert!(
        !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
    );
    app.status_confirmation();
    assert!(app.status.contains("Discard changes"));
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.buffers[buffer].to_string().is_empty());
    assert!(app.terminals.get(id).unwrap().live());
    assert!(app.terminal_action_menu.as_ref().unwrap().close_armed);
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
        .unwrap();
    assert_eq!(snapshot.title, "Force kill terminal");
    assert_eq!(snapshot.actions[0].key_hint, "Enter");
    fs::remove_dir_all(root).unwrap();
}

pub(super) fn configure_text(app: &mut App) {
    let source = serde_yaml::from_str("control-tables: {text-confirmation: {Any-Enter: null, F8: accept, Leader: null, Any-Esc: null, Any-Ctrl-c: null, F10: cancel, Any-Home: null, Any-Ctrl-a: null, F1: move-start, Any-End: null, Any-Ctrl-e: null, F2: move-end, Any-Left: null, Any-Ctrl-b: null, F3: move-left, Any-Right: null, Any-Ctrl-f: null, F4: move-right, Any-Delete: null, F6: delete, Any-Backspace: null, F7: backspace}}").unwrap();
    let compiled = crate::keymap::configured::compile(&source, &app.keymap);
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.keymap = compiled.keymap;
}

#[test]
fn configured_text_confirmation_preserves_graphemes_revision_and_exact_authorization() {
    for form in 0..3 {
        let mut app = App::new(Config::default(), None).unwrap();
        configure_text(&mut app);
        match form {
            0 => {
                app.git_branch_switch = Some(BranchSwitchConfirmation {
                    repository: Repository::new("/example"),
                    action: BranchSwitch::Checkout {
                        branch: "expected".into(),
                    },
                    input: String::new(),
                    cursor: 0,
                })
            }
            1 => {
                app.git_branch_deletion = Some(BranchDeletionConfirmation {
                    plan: BranchDeletionPlan {
                        branch: "expected".into(),
                        tip: "a".repeat(40),
                        upstream: None,
                        retaining_branches: vec![],
                        required_authorization: DeletionAuthorization::Typed,
                    },
                    cascade: None,
                    input: String::new(),
                    cursor: 0,
                })
            }
            _ => {
                app.git_worktree_removal = Some(WorktreeRemovalConfirmation {
                    plan: WorktreeRemovalPlan {
                        path: PathBuf::from("/example/linked"),
                        head: Some("a".repeat(40)),
                        branch: Some("expected".into()),
                        upstream: None,
                        detached_retained: false,
                        required_authorization: DeletionAuthorization::Typed,
                    },
                    session: None,
                    #[cfg(windows)]
                    reviewed_live: None,
                    input: String::new(),
                    cursor: 0,
                })
            }
        }
        let state = |app: &App| {
            if let Some(c) = &app.git_branch_switch {
                (c.input.clone(), c.cursor)
            } else if let Some(c) = &app.git_branch_deletion {
                (c.input.clone(), c.cursor)
            } else {
                let c = app.git_worktree_removal.as_ref().unwrap();
                (c.input.clone(), c.cursor)
            }
        };
        app.handle_input(InputEvent::Text("a👩‍💻e\u{301}".into()))
            .unwrap();
        let revision = app.confirmation_revision;
        key(&mut app, KeyCode::Backspace, Modifiers::NONE);
        assert_eq!(state(&app).0, "a👩‍💻e\u{301}");
        assert_eq!(
            app.confirmation_revision,
            revision.wrapping_add(1),
            "even unmatched editing intent invalidates an older frame"
        );
        key(&mut app, KeyCode::Function(7), Modifiers::NONE);
        assert_eq!(state(&app), ("a👩‍💻".into(), 4));
        key(&mut app, KeyCode::Function(3), Modifiers::NONE);
        assert_eq!(state(&app).1, 1);
        key(&mut app, KeyCode::Function(6), Modifiers::NONE);
        assert_eq!(state(&app), ("a".into(), 1));
        key(&mut app, KeyCode::Function(1), Modifiers::NONE);
        // A key with Super types nothing (the text rule).
        key(&mut app, KeyCode::Char('λ'), Modifiers::SUPER);
        assert_eq!(state(&app), ("a".into(), 0));
        key(&mut app, KeyCode::Char('λ'), Modifiers::NONE);
        press(&mut app, ' ');
        assert_eq!(
            state(&app),
            ("λ a".into(), 2),
            "literal input and spaces keep their structural meaning"
        );
        let accept = InputEvent::Key(KeyStroke::plain(KeyCode::Function(8)));
        assert!(app.input_requires_presented_approval(&accept));
        assert!(
            !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(
                KeyCode::Enter
            )))
        );
        app.handle_input(accept).unwrap();
        assert!(app.status.contains("exact branch name"));
        assert_eq!(state(&app).0, "λ a");
        let snapshot = app
            .overlay_snapshots()
            .into_iter()
            .find(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
            .unwrap();
        assert_eq!(snapshot.actions[0].key_hint, "F8");
        assert_eq!(snapshot.actions[0].label, "confirm exact text");
        assert!(snapshot.message.unwrap().contains("F10 keeps"));
        key(&mut app, KeyCode::Function(10), Modifiers::NONE);
        assert!(
            app.git_branch_switch.is_none()
                && app.git_branch_deletion.is_none()
                && app.git_worktree_removal.is_none()
        );
    }
}

#[test]
#[cfg(unix)]
fn configured_text_confirmation_accept_keeps_deletion_authorization_and_captured_plan() {
    use crate::git::{GitOperation, GitServiceHandle};
    for worktree in [false, true] {
        for authorization in [DeletionAuthorization::Enter, DeletionAuthorization::Typed] {
            let root = temporary("configured-typed-authorization");
            fs::create_dir_all(&root).unwrap();
            let repository = Repository::new(&root);
            let mut app = App::new_in_isolated_project(
                &root,
                HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
                    String::new(),
                ))))),
            )
            .unwrap();
            let (service, operations) = GitServiceHandle::recording_for_test();
            app.attach_git_service(service);
            let _ = operations.recv_timeout(Duration::from_secs(1)).unwrap();
            app.git.attach(Some(repository.clone()));
            configure(&mut app, "text-confirmation", "Esc");
            let branch = "captured-branch".to_owned();
            if worktree {
                app.git_worktree_removal = Some(WorktreeRemovalConfirmation {
                    plan: WorktreeRemovalPlan {
                        path: root.join("linked"),
                        head: Some("a".repeat(40)),
                        branch: Some(branch.clone()),
                        upstream: None,
                        detached_retained: false,
                        required_authorization: authorization,
                    },
                    session: None,
                    input: String::new(),
                    cursor: 0,
                });
            } else {
                app.git_branch_deletion = Some(BranchDeletionConfirmation {
                    plan: BranchDeletionPlan {
                        branch: branch.clone(),
                        tip: "a".repeat(40),
                        upstream: None,
                        retaining_branches: vec!["main".into()],
                        required_authorization: authorization,
                    },
                    cascade: None,
                    input: String::new(),
                    cursor: 0,
                });
            }
            if authorization == DeletionAuthorization::Typed {
                key(&mut app, KeyCode::Escape, Modifiers::NONE);
                assert!(
                    operations.try_recv().is_err(),
                    "new acceptance still requires exact text"
                );
                app.handle_input(InputEvent::Text(branch.clone())).unwrap();
            }
            assert!(
                app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(
                    KeyCode::Escape
                )))
            );
            key(&mut app, KeyCode::Enter, Modifiers::NONE);
            assert!(operations.try_recv().is_err());
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
            let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
            match operation {
                GitOperation::Mutate {
                    repository: target,
                    mutation:
                        GitMutation::DeleteBranch {
                            plan,
                            authorization: granted,
                        },
                    ..
                } if !worktree => {
                    assert_eq!(target, repository);
                    assert_eq!(plan.branch, branch);
                    assert_eq!(plan.tip, "a".repeat(40));
                    assert_eq!(granted, authorization);
                }
                GitOperation::Mutate {
                    repository: target,
                    mutation:
                        GitMutation::RemoveWorktree {
                            plan,
                            authorization: granted,
                        },
                    ..
                } if worktree => {
                    assert_eq!(target, repository);
                    assert_eq!(plan.path, root.join("linked"));
                    assert_eq!(plan.branch, Some(branch));
                    assert_eq!(granted, authorization);
                }
                other => panic!("unexpected operation: {other:?}"),
            }
            fs::remove_dir_all(root).unwrap();
        }
    }
}

#[test]
fn configured_filesystem_confirmation_reviews_and_applies_captured_operations() {
    let root = temporary("configured-fs-review");
    fs::create_dir_all(&root).unwrap();
    let snapshot = crate::fs_plan::DirectorySnapshot::read(&root).unwrap();
    let desired = (0..25)
        .map(|index| {
            crate::fs_plan::DesiredEntry::create(format!("file-{index:02}"), EntryKind::File)
        })
        .collect();
    let plan = FsPlan::build(root.clone(), snapshot, desired).unwrap();
    let mut app = App::new(Config::default(), None).unwrap();
    let source = serde_yaml::from_str("control-tables: {filesystem-confirmation: {Any-Enter: null, F8: accept, Any-Esc: null, Any-Ctrl-c: null, Leader: null, F10: cancel, Any-Down: null, Any-Ctrl-n: null, F6: next, Any-Up: null, Any-Ctrl-p: null, Any-BackTab: null, F5: previous, Any-PageDown: null, Any-Ctrl-d: null, F4: page-down, Any-PageUp: null, Any-Ctrl-u: null, F3: page-up, Any-Home: null, F1: first, Any-End: null, F2: last}}").unwrap();
    let compiled = crate::keymap::configured::compile(&source, &app.keymap);
    assert!(compiled.errors.is_empty());
    app.keymap = compiled.keymap;
    app.fs_confirmation = Some(FsConfirmation {
        origin: super::FsConfirmationOrigin::Explorer {
            buffer: app.active().buffer,
        },
        plan,
        selected: 0,
    });
    for old in [
        KeyCode::Down,
        KeyCode::PageDown,
        KeyCode::End,
        KeyCode::Enter,
        KeyCode::Escape,
    ] {
        key(&mut app, old, Modifiers::NONE);
        assert_eq!(app.fs_confirmation.as_ref().unwrap().selected, 0);
    }
    for (function, expected) in [(6, 1), (4, 11), (2, 24), (6, 24), (5, 23), (3, 13), (1, 0)] {
        key(&mut app, KeyCode::Function(function), Modifiers::NONE);
        assert_eq!(app.fs_confirmation.as_ref().unwrap().selected, expected);
    }
    app.buffer_discard_confirmation = Some(app.active().buffer);
    let overlays = app.overlay_snapshots();
    assert!(
        !overlays
            .iter()
            .any(|s| s.kind == crate::snapshot::OverlayKind::Confirmation)
    );
    let snapshot = overlays
        .iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::FilesystemConfirmation)
        .unwrap();
    assert_eq!(snapshot.actions[0].key_hint, "F8");
    assert!(snapshot.actions.iter().any(|a| a.key_hint == "F5/F6"));
    assert!(
        !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
    );
    assert!(
        app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(
            KeyCode::Function(8)
        )))
    );
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.fs_confirmation.is_none());
    for index in 0..25 {
        assert!(root.join(format!("file-{index:02}")).is_file());
    }
    assert!(app.buffer_discard_confirmation.is_some());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn filesystem_permanent_choice_preserves_raw_modifiers_and_refuses_a_leader_on_it() {
    let root = temporary("configured-fs-permanent");
    fs::create_dir_all(&root).unwrap();
    let path = root.join("delete-me");
    fs::write(&path, "captured").unwrap();
    let make_plan = || {
        FsPlan::build(
            root.clone(),
            crate::fs_plan::DirectorySnapshot::read(&root).unwrap(),
            vec![],
        )
        .unwrap()
    };
    let mut app = App::new(Config::default(), None).unwrap();
    app.fs_confirmation = Some(FsConfirmation {
        origin: super::FsConfirmationOrigin::Explorer {
            buffer: app.active().buffer,
        },
        plan: make_plan(),
        selected: 0,
    });
    for bits in 1..64 {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        // `P` arrives with Shift from terminals and the desktop window, and
        // is the permanent choice (`confirmation_options`).
        if modifiers == Modifiers::SHIFT {
            continue;
        }
        let input = InputEvent::Key(KeyStroke::new(KeyCode::Char('P'), modifiers));
        assert!(!app.input_requires_presented_approval(&input));
        app.handle_input(input).unwrap();
        assert!(path.exists() && app.fs_confirmation.is_some());
    }
    // A leader on P, which a minimal editor map would leave free, meets the
    // review's own P and is refused: P keeps deleting permanently.
    app.keymap = Arc::new(crate::keymap::Keymap::new(vec![]).unwrap());
    let compiled = crate::keymap::configured::compile(
        &serde_yaml::from_str("variables: {Leader: P}").unwrap(),
        &app.keymap,
    );
    assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
    assert!(compiled.errors[0].starts_with("keys.variables.Leader rejected"));
    app.keymap = compiled.keymap;
    assert!(
        app.filesystem_confirmation_actions()
            .iter()
            .any(|a| a.key_hint == "P" && a.label.contains("permanent"))
    );
    assert!(app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::char('P'))));
    press(&mut app, 'P');
    assert!(!path.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn configured_plugin_filesystem_confirmation_retains_owner_and_acceptance_mode() {
    let root = temporary("configured-plugin-fs");
    fs::create_dir_all(&root).unwrap();
    let make_plan = || {
        FsPlan::build(
            root.clone(),
            crate::fs_plan::DirectorySnapshot::read(&root).unwrap(),
            vec![crate::fs_plan::DesiredEntry::create(
                "created",
                EntryKind::File,
            )],
        )
        .unwrap()
    };
    for (accept, expected) in [("F8", DeletionMode::Trash), ("P", DeletionMode::Permanent)] {
        let mut app = App::new(Config::default(), None).unwrap();
        configure(&mut app, "filesystem-confirmation", "F8");
        app.plugins.frontend_attached = true;
        app.present_plugin_filesystem(7, "captured-plan".into(), make_plan());
        let captured = app.plugins.filesystem_confirmation.clone();
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert!(app.plugins.filesystem_accepted.is_none());
        app.plugins.filesystem_applying = true;
        app.handle_input(InputEvent::Key(KeyStroke::parse(accept).unwrap()))
            .unwrap();
        assert!(
            app.plugins.filesystem_accepted.is_none(),
            "in-flight writes retain the readiness refusal"
        );
        app.plugins.filesystem_applying = false;
        app.handle_input(InputEvent::Key(KeyStroke::parse(accept).unwrap()))
            .unwrap();
        assert_eq!(app.plugins.filesystem_accepted, Some(expected));
        assert_eq!(app.plugins.filesystem_confirmation, captured);
        assert!(app.fs_confirmation.is_some());
        assert!(
            !root.join("created").exists(),
            "plugin jobs execute only through host reconciliation"
        );
    }
    fs::remove_dir_all(root).unwrap();
}
