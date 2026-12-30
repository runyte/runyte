// SPDX-License-Identifier: MPL-2.0

use super::*;

#[cfg(unix)]
fn open_session_manager_for_refresh(app: &mut App) {
    let mut picker = ListPicker::new("Sessions · loading…", Vec::new());
    picker.primary_action = Some("attach".to_owned());
    app.list = Some(picker);
}

#[test]
#[cfg(not(windows))]
fn attach_alias_captures_the_editor_working_directory_for_relative_selectors() {
    let root = temporary("session-attach-working-directory");
    let editor_directory = root.join("nested");
    fs::create_dir_all(&editor_directory).unwrap();
    let editor_directory = editor_directory.canonicalize().unwrap();
    assert_ne!(std::env::current_dir().unwrap(), editor_directory);
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.execute(crate::command::parse_named_command("cd", Some("nested")).unwrap())
        .unwrap();
    assert_eq!(app.working_directory, editor_directory);
    app.enable_persistent_session();

    app.execute(crate::command::parse_named_command("attach", Some("../project")).unwrap())
        .unwrap();

    assert_eq!(
        app.take_workspace_switch(),
        Some(WorkspaceSwitchRequest {
            arrive_in_working_directory: false,
            target: WorkspaceSwitchTarget::UserSelector(PathBuf::from("../project")),
            working_directory: editor_directory,
            running_only: false,
            visit: None,
        })
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn worktree_removal_refuses_unsaved_or_uninspectable_persistent_sessions() {
    let root = temporary("worktree-session-delete-guard");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    let plan = WorktreeRemovalPlan {
        path: target.clone(),
        head: Some("0123456789abcdef".to_owned()),
        branch: Some("feature".to_owned()),
        upstream: None,
        detached_retained: false,
        required_authorization: DeletionAuthorization::Enter,
    };
    let row = |unsaved_buffers| WorkspaceRow {
        publication_key: None,
        unread_terminals: None,
        terminal_bell: None,
        id: "linked".to_owned(),
        name: None,
        number: None,
        last_active_unix_seconds: None,
        project_root: target.clone(),
        running: true,
        incompatible_protocol: None,
        unsaved_buffers,
        pending_wait_requests: Some(0),
        plugin_jobs: Some(0),
        activity_leases: Some(0),
        activities: Vec::new(),
        live_terminals: Some(0),
        terminal_sessions: Some(0),
        terminal_line_activity_unix_seconds: None,
        interactive_attached: Some(false),
        open_buffers: None,
        git: None,
        attachment: None,
        missing_directory: false,
    };

    app.worktree_removal_generation = 1;
    app.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
        branch: None,
        plan: plan.clone(),
        authorization: None,
        origin: None,
    });
    app.finish_worktree_session_check(1, target.clone(), Ok(Some(row(Some(2)))));
    assert!(app.status_error);
    assert!(
        app.status.contains("2 unsaved file buffers"),
        "{}",
        app.status
    );
    assert!(app.git_worktree_removal.is_none());

    app.worktree_removal_generation = 2;
    app.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
        branch: None,
        plan: plan.clone(),
        authorization: None,
        origin: None,
    });
    app.finish_worktree_session_check(2, target.clone(), Ok(Some(row(None))));
    assert!(app.status_error);
    assert!(
        app.status.contains("unsaved state is unavailable"),
        "{}",
        app.status
    );

    app.worktree_removal_generation = 3;
    app.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
        branch: None,
        plan,
        authorization: None,
        origin: None,
    });
    app.finish_worktree_session_check(3, target.clone(), Ok(Some(row(Some(0)))));
    assert!(app.git_worktree_removal.is_some());

    fs::remove_dir_all(root).unwrap();
}

/// A clean session on the worktree does not refuse the removal — it goes with
/// it. The compound action is named in the confirmation and raises the bar to
/// typed text, whatever the worktree's own Git state would have settled for.
#[cfg(unix)]
#[test]
fn worktree_removal_names_its_session_and_takes_it_down_before_the_directory() {
    let root = temporary("worktree-session-cascade");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    let plan = WorktreeRemovalPlan {
        path: target.clone(),
        head: Some("0123456789abcdef".to_owned()),
        branch: Some("feature".to_owned()),
        upstream: None,
        // A clean worktree on a retained branch: Enter alone would have done.
        required_authorization: DeletionAuthorization::Enter,
        detached_retained: false,
    };
    app.worktree_removal_generation = 1;
    app.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
        branch: None,
        plan,
        authorization: None,
        origin: None,
    });
    app.finish_worktree_session_check(
        1,
        target.clone(),
        Ok(Some(WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "linked".to_owned(),
            name: Some("runyte-feature".to_owned()),
            number: Some(5),
            last_active_unix_seconds: None,
            project_root: target.clone(),
            running: true,
            incompatible_protocol: None,
            unsaved_buffers: Some(0),
            pending_wait_requests: Some(0),
            plugin_jobs: Some(0),
            activity_leases: Some(0),
            activities: Vec::new(),
            live_terminals: Some(0),
            terminal_sessions: Some(0),
            terminal_line_activity_unix_seconds: None,
            interactive_attached: Some(false),
            open_buffers: Some(3),
            git: None,
            attachment: None,
            missing_directory: false,
        })),
    );

    let confirmation = app
        .git_worktree_removal
        .as_ref()
        .expect("a clean session should be offered rather than refused");
    let message = confirmation.message("Enter", "Escape");
    assert!(
        message.contains("This also stops and forgets session 5 (runyte-feature)."),
        "{message}"
    );
    // The session is what raises this from an Enter confirmation to a typed
    // one; stopping somebody's running editor is not a one-keystroke decision.
    assert!(
        message.contains("Type feature exactly to continue."),
        "{message}"
    );

    fs::remove_dir_all(root).unwrap();
}

/// The order is the whole point: the host owns the worktree directory, so Git
/// is asked to remove it only after the stop has reported.
#[cfg(unix)]
#[test]
fn a_confirmed_worktree_removal_waits_for_its_session_to_stop_before_removing_it() {
    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("worktree-session-order");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    let provider = Rc::new(
        MemoryGitProvider::new(Repository::new(&root)).with_worktrees(vec![test_worktree(
            target.clone(),
            "feature",
            &root,
        )]),
    );
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    app.enable_persistent_session();
    app.execute_command("git-worktrees").unwrap();
    // The guarded removal re-prepares and compares its plan, so the teardown
    // has to be holding the one Git would answer with now.
    let plan = crate::git::GitProvider::prepare_worktree_removal(
        provider.as_ref(),
        &Repository::new(&root),
        &target,
    )
    .unwrap();

    // The confirmation has been accepted and the stop asked for; this is the
    // state the cascade waits in.
    app.worktree_teardown = Some(WorktreeTeardown {
        plan,
        authorization: DeletionAuthorization::Typed,
        session: Some(AttachedSession {
            name: "runyte-feature".to_owned(),
            number: Some(5),
            root: target.clone(),
        }),
        root: target.clone(),
        branch: None,
        workspace_request_generation: Some(app.workspace_generation),
        git_request: None,
        stage: WorktreeTeardownStage::Stopping,
    });
    assert!(
        provider.removed_worktrees().is_empty(),
        "the directory went before its host did"
    );

    let generation = app.workspace_generation;
    // An unrelated session-list refresh may be requested while the host is
    // stopping. Its newer generation must not orphan this teardown reply.
    app.workspace_generation = app.workspace_generation.wrapping_add(1);
    app.apply_workspace_event(WorkspaceEvent::Stopped {
        generation,
        selector: target.clone(),
        selection: None,
        result: Ok(()),
    });

    assert_eq!(
        provider.removed_worktrees(),
        vec![target.clone()],
        "status: {}",
        app.status
    );
    assert!(
        app.status
            .contains("and stopped session 5 (runyte-feature)"),
        "{}",
        app.status
    );

    fs::remove_dir_all(root).unwrap();
}

/// A stop that fails leaves everything standing. The directory is still the
/// host's, so removing it anyway would be the one outcome worse than refusing.
#[cfg(unix)]
#[test]
fn a_session_that_will_not_stop_leaves_its_worktree_alone() {
    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("worktree-session-stop-failure");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    let provider = Rc::new(
        MemoryGitProvider::new(Repository::new(&root)).with_worktrees(vec![test_worktree(
            target.clone(),
            "feature",
            &root,
        )]),
    );
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    app.enable_persistent_session();
    app.execute_command("git-worktrees").unwrap();
    app.worktree_teardown = Some(WorktreeTeardown {
        plan: crate::git::GitProvider::prepare_worktree_removal(
            provider.as_ref(),
            &Repository::new(&root),
            &target,
        )
        .unwrap(),
        authorization: DeletionAuthorization::Typed,
        session: Some(AttachedSession {
            name: "runyte-feature".to_owned(),
            number: None,
            root: target.clone(),
        }),
        root: target.clone(),
        branch: None,
        workspace_request_generation: Some(app.workspace_generation),
        git_request: None,
        stage: WorktreeTeardownStage::Stopping,
    });

    let generation = app.workspace_generation;
    app.apply_workspace_event(WorkspaceEvent::Stopped {
        generation,
        selector: target.clone(),
        selection: None,
        result: Err("a live terminal child is running".to_owned()),
    });

    assert!(app.status_error);
    assert!(
        app.status.contains("could not be stopped"),
        "{}",
        app.status
    );
    assert!(provider.removed_worktrees().is_empty());

    fs::remove_dir_all(root).unwrap();
}

/// With the Git service attached, `apply_guarded_worktree_removal` only queues
/// the mutation: its guarded re-check runs later and can still refuse. Nothing
/// below the worktree may happen until Git has said the directory is gone.
#[cfg(unix)]
#[test]
fn an_asynchronous_removal_takes_nothing_further_down_until_git_reports_success() {
    use crate::git::{
        GitMutation, GitServiceHandle, GitServiceState, MemoryGitProvider, Repository,
    };

    let run = |succeeds: bool| {
        let root = temporary(if succeeds {
            "async-removal-ok"
        } else {
            "async-removal-refused"
        });
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let target = root.join("linked");
        fs::create_dir_all(&target).unwrap();
        let target = target.canonicalize().unwrap();
        let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        )))));
        let provider = Rc::new(
            MemoryGitProvider::new(Repository::new(&root))
                .with_branches(&["feature", "main"], "main")
                .with_worktrees(vec![test_worktree(target.clone(), "feature", &root)]),
        );
        ports.replace_git(Box::new(Rc::clone(&provider)));
        let mut app = App::new_in_isolated_project(&root, ports).unwrap();
        app.enable_persistent_session();
        app.execute_command("git-worktrees").unwrap();
        let (service, operations) = GitServiceHandle::recording_for_test();
        app.attach_git_service(service);

        let plan = crate::git::GitProvider::prepare_worktree_removal(
            provider.as_ref(),
            &Repository::new(&root),
            &target,
        )
        .unwrap();
        let branch = crate::git::GitProvider::prepare_branch_deletion(
            provider.as_ref(),
            &Repository::new(&root),
            "feature",
        )
        .unwrap();
        app.worktree_teardown = Some(WorktreeTeardown {
            plan: plan.clone(),
            authorization: DeletionAuthorization::Typed,
            session: None,
            root: target.clone(),
            branch: Some(branch),
            workspace_request_generation: Some(app.workspace_generation),
            git_request: None,
            stage: WorktreeTeardownStage::Stopping,
        });

        let generation = app.workspace_generation;
        app.apply_workspace_event(WorkspaceEvent::Stopped {
            generation,
            selector: target.clone(),
            selection: None,
            result: Ok(()),
        });

        // The removal was handed to the service, not performed, and the
        // cascade is waiting on it rather than treating the hand-off as done.
        // Attaching the service also queues discovery and refresh work, so the
        // mutation is looked for among everything sent rather than assumed to
        // be first.
        let drain = |operations: &std::sync::mpsc::Receiver<crate::git::GitOperation>| {
            let mut sent = Vec::new();
            while let Ok(operation) = operations.recv_timeout(std::time::Duration::from_millis(250))
            {
                sent.push(operation);
            }
            sent
        };
        assert!(
            drain(&operations).iter().any(|operation| matches!(
                operation,
                crate::git::GitOperation::Mutate {
                    mutation: GitMutation::RemoveWorktree { .. },
                    ..
                }
            )),
            "the removal should have been queued"
        );
        assert_eq!(
            app.worktree_teardown
                .as_ref()
                .map(|teardown| teardown.stage),
            Some(WorktreeTeardownStage::Removing)
        );
        assert!(
            provider.deletions().is_empty(),
            "the branch went before the worktree was known to be gone"
        );

        let mutation = GitMutation::RemoveWorktree {
            plan: Box::new(plan),
            authorization: DeletionAuthorization::Typed,
        };
        let request = app
            .worktree_teardown
            .as_ref()
            .and_then(|teardown| teardown.git_request);
        app.apply_git_mutation_result_for_request(
            mutation,
            Vec::new(),
            None,
            (!succeeds).then(|| crate::git::GitError::Failed {
                command: "git worktree remove".to_owned(),
                code: Some(1),
                signal: None,
                stderr: "the worktree changed after it was reviewed".to_owned(),
            }),
            (request, GitServiceState::Completed),
            None,
        );

        // The branch deletion, if it happened at all, went to the service too.
        let deleted_branch = drain(&operations).iter().any(|operation| {
            matches!(
                operation,
                crate::git::GitOperation::Mutate {
                    mutation: GitMutation::DeleteBranch { .. },
                    ..
                }
            )
        });
        let status = app.status.clone();
        let teardown = app.worktree_teardown.is_some();
        fs::remove_dir_all(root).unwrap();
        (deleted_branch, status, teardown)
    };

    // A refused removal stops the cascade there: the directory is still
    // present, so the branch checked out in it must not be deleted.
    let (deleted_branch, status, teardown) = run(false);
    assert!(
        !deleted_branch,
        "the branch went down with a failed removal"
    );
    assert!(
        !teardown,
        "the abandoned cascade should not still be pending"
    );
    assert!(status.contains("changed after it was reviewed"), "{status}");

    // A successful one carries on into the branch above it.
    let (deleted_branch, _status, teardown) = run(true);
    assert!(deleted_branch, "a successful removal must reach its branch");
    assert!(
        teardown,
        "the cascade must keep owning the queued branch deletion"
    );
}

/// A worktree with no running session skips the stop stage, but it still has
/// to wait in the removal stage while the production Git service performs the
/// guarded mutation. Marking it as already forgetting would make the matching
/// completion invisible and strand both the history record and branch.
#[cfg(unix)]
#[test]
fn an_asynchronous_removal_without_a_session_waits_in_the_removal_stage() {
    use crate::git::{GitMutation, GitServiceHandle, MemoryGitProvider, Repository};

    let root = temporary("async-removal-no-session");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    let provider = Rc::new(
        MemoryGitProvider::new(Repository::new(&root))
            .with_branches(&["feature", "main"], "main")
            .with_worktrees(vec![test_worktree(target.clone(), "feature", &root)]),
    );
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    app.execute_command("git-worktrees").unwrap();
    let (service, operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);

    let plan = crate::git::GitProvider::prepare_worktree_removal(
        provider.as_ref(),
        &Repository::new(&root),
        &target,
    )
    .unwrap();
    let branch = crate::git::GitProvider::prepare_branch_deletion(
        provider.as_ref(),
        &Repository::new(&root),
        "feature",
    )
    .unwrap();
    app.begin_worktree_teardown(plan, DeletionAuthorization::Typed, None, Some(branch));

    assert_eq!(
        app.worktree_teardown
            .as_ref()
            .map(|teardown| teardown.stage),
        Some(WorktreeTeardownStage::Removing)
    );
    let mut removal_queued = false;
    while let Ok(operation) = operations.recv_timeout(std::time::Duration::from_millis(250)) {
        if matches!(
            operation,
            crate::git::GitOperation::Mutate {
                mutation: GitMutation::RemoveWorktree { .. },
                ..
            }
        ) {
            removal_queued = true;
        }
    }
    assert!(
        removal_queued,
        "the guarded removal should have been queued"
    );

    fs::remove_dir_all(root).unwrap();
}

/// The catalog forget is part of the teardown even when a manager refresh is
/// requested after it. Its own generation must remain sufficient to finish
/// the cascade instead of being discarded as an obsolete list request.
#[cfg(unix)]
#[test]
fn a_teardown_forget_reply_survives_a_newer_workspace_refresh() {
    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("teardown-forget-generation");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let provider = MemoryGitProvider::new(Repository::new(&root))
        .with_worktrees(vec![test_worktree(target.clone(), "feature", &root)]);
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    let request_generation = 7;
    app.workspace_generation = request_generation + 1;
    app.worktree_teardown = Some(WorktreeTeardown {
        plan: crate::git::GitProvider::prepare_worktree_removal(
            &provider,
            &Repository::new(&root),
            &target,
        )
        .unwrap(),
        authorization: DeletionAuthorization::Typed,
        session: None,
        root: target.clone(),
        branch: None,
        workspace_request_generation: Some(request_generation),
        git_request: None,
        stage: WorktreeTeardownStage::Forgetting,
    });

    app.apply_workspace_event(WorkspaceEvent::Forgotten {
        generation: request_generation,
        path: target,
        result: Ok(false),
    });

    assert!(
        app.worktree_teardown.is_none(),
        "the newer refresh must not orphan the completed teardown"
    );
    assert!(app.status.contains("removed worktree"), "{}", app.status);
    fs::remove_dir_all(root).unwrap();
}

/// Forgetting the catalog record is a real cascade level. Once it fails the
/// removed directory can only be reported as partial success; the branch
/// above it must remain intact.
#[cfg(unix)]
#[test]
fn a_failed_teardown_forget_leaves_the_branch_intact() {
    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("teardown-forget-failure");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let provider = Rc::new(
        MemoryGitProvider::new(Repository::new(&root))
            .with_branches(&["feature", "main"], "main")
            .with_worktrees(vec![test_worktree(target.clone(), "feature", &root)]),
    );
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    let request_generation = 9;
    app.workspace_generation = request_generation;
    app.worktree_teardown = Some(WorktreeTeardown {
        plan: crate::git::GitProvider::prepare_worktree_removal(
            provider.as_ref(),
            &Repository::new(&root),
            &target,
        )
        .unwrap(),
        authorization: DeletionAuthorization::Typed,
        session: None,
        root: target.clone(),
        branch: Some(
            crate::git::GitProvider::prepare_branch_deletion(
                provider.as_ref(),
                &Repository::new(&root),
                "feature",
            )
            .unwrap(),
        ),
        workspace_request_generation: Some(request_generation),
        git_request: None,
        stage: WorktreeTeardownStage::Forgetting,
    });

    app.apply_workspace_event(WorkspaceEvent::Forgotten {
        generation: request_generation,
        path: target,
        result: Err("catalog is read-only".to_owned()),
    });

    assert!(app.worktree_teardown.is_none());
    assert!(provider.deletions().is_empty());
    assert!(
        app.status.contains("catalog is read-only"),
        "{}",
        app.status
    );
    assert!(
        app.status.contains("branch feature was not deleted"),
        "{}",
        app.status
    );
    assert_eq!(
        app.notifications.entries()[0].severity,
        NotificationSeverity::Error
    );
    fs::remove_dir_all(root).unwrap();
}

/// Only one destructive teardown may own the service replies at a time. A
/// second confirmation is refused instead of replacing the first cascade's
/// path and request identities.
#[cfg(unix)]
#[test]
fn a_second_worktree_teardown_cannot_replace_the_first() {
    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("serialized-worktree-teardown");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let first = root.join("first");
    let second = root.join("second");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    let first = first.canonicalize().unwrap();
    let second = second.canonicalize().unwrap();
    let provider = Rc::new(
        MemoryGitProvider::new(Repository::new(&root)).with_worktrees(vec![
            test_worktree(first.clone(), "first", &root),
            test_worktree(second.clone(), "second", &root),
        ]),
    );
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    let first_plan = crate::git::GitProvider::prepare_worktree_removal(
        provider.as_ref(),
        &Repository::new(&root),
        &first,
    )
    .unwrap();
    let second_plan = crate::git::GitProvider::prepare_worktree_removal(
        provider.as_ref(),
        &Repository::new(&root),
        &second,
    )
    .unwrap();
    app.worktree_teardown = Some(WorktreeTeardown {
        plan: first_plan,
        authorization: DeletionAuthorization::Typed,
        session: None,
        root: first.clone(),
        branch: None,
        workspace_request_generation: None,
        git_request: None,
        stage: WorktreeTeardownStage::Removing,
    });

    app.begin_worktree_teardown(second_plan, DeletionAuthorization::Typed, None, None);

    assert!(app.status_error);
    assert!(app.status.contains("still in progress"), "{}", app.status);
    assert_eq!(
        app.worktree_teardown
            .as_ref()
            .map(|teardown| teardown.plan.path.as_path()),
        Some(first.as_path())
    );
    assert!(provider.removed_worktrees().is_empty());
    fs::remove_dir_all(root).unwrap();
}

/// A confirmed deletion owns its second session inspection. A new preflight
/// cannot replace that pending check and make the accepted action disappear.
#[cfg(unix)]
#[test]
fn a_second_session_check_cannot_replace_a_confirmed_worktree_removal() {
    let root = temporary("serialized-worktree-session-check");
    fs::create_dir_all(&root).unwrap();
    let first = root.join("first");
    let second = root.join("second");
    let plan = |path: PathBuf| WorktreeRemovalPlan {
        path,
        head: Some("0123456789abcdef".to_owned()),
        branch: Some("feature".to_owned()),
        upstream: None,
        detached_retained: false,
        required_authorization: DeletionAuthorization::Typed,
    };
    let first_plan = plan(first.clone());
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.worktree_removal_generation = 11;
    app.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
        plan: first_plan,
        authorization: Some(DeletionAuthorization::Typed),
        origin: None,
        branch: None,
    });

    assert!(app.request_worktree_session_check(
        plan(second),
        Some(DeletionAuthorization::Typed),
        None,
    ));

    assert_eq!(app.worktree_removal_generation, 11);
    assert_eq!(
        app.pending_worktree_removal
            .as_ref()
            .map(|pending| pending.plan.path.as_path()),
        Some(first.as_path())
    );
    assert!(app.status_error);
    assert!(app.status.contains("still in progress"), "{}", app.status);
    fs::remove_dir_all(root).unwrap();
}

/// The final branch mutation remains part of the serialized cascade until its
/// exact request reports. Its completion restores the full compound summary.
#[cfg(unix)]
#[test]
fn a_cascade_owns_its_final_branch_request_until_completion() {
    use crate::git::{
        GitMutation, GitServiceHandle, GitServiceState, MemoryGitProvider, Repository,
    };

    let root = temporary("serialized-final-branch");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("removed-linked");
    let repository = Repository::new(&root);
    let provider = Rc::new(
        MemoryGitProvider::new(repository.clone()).with_branches(&["feature", "main"], "main"),
    );
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    app.git.attach(Some(repository.clone()));
    let (service, _operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    let branch =
        crate::git::GitProvider::prepare_branch_deletion(provider.as_ref(), &repository, "feature")
            .unwrap();
    app.worktree_teardown = Some(WorktreeTeardown {
        plan: WorktreeRemovalPlan {
            path: target.clone(),
            head: Some("0123456789abcdef".to_owned()),
            branch: Some("feature".to_owned()),
            upstream: None,
            detached_retained: false,
            required_authorization: DeletionAuthorization::Typed,
        },
        authorization: DeletionAuthorization::Typed,
        session: None,
        root: target.clone(),
        branch: Some(branch.clone()),
        workspace_request_generation: None,
        git_request: None,
        stage: WorktreeTeardownStage::Forgetting,
    });

    app.finish_worktree_teardown();

    let request = app
        .worktree_teardown
        .as_ref()
        .and_then(|teardown| teardown.git_request)
        .expect("the final branch request remains correlated");
    assert_eq!(
        app.worktree_teardown
            .as_ref()
            .map(|teardown| teardown.stage),
        Some(WorktreeTeardownStage::BranchDeleting)
    );
    app.apply_git_mutation_result_for_request(
        GitMutation::DeleteBranch {
            plan: Box::new(branch.clone()),
            authorization: DeletionAuthorization::Typed,
        },
        Vec::new(),
        None,
        None,
        (
            Some(crate::git::GitRequestId::from_raw(request.get() + 100)),
            GitServiceState::Completed,
        ),
        None,
    );
    assert!(
        app.worktree_teardown.is_some(),
        "a different branch request must not complete this cascade"
    );
    app.apply_git_mutation_result_for_request(
        GitMutation::DeleteBranch {
            plan: Box::new(branch),
            authorization: DeletionAuthorization::Typed,
        },
        Vec::new(),
        Some("provider summary must not hide the compound result".to_owned()),
        None,
        (Some(request), GitServiceState::Completed),
        None,
    );

    assert!(app.worktree_teardown.is_none());
    assert!(
        app.status
            .contains("deleted branch feature, removed worktree"),
        "{}",
        app.status
    );
    fs::remove_dir_all(root).unwrap();
}

/// Cancelling a branch command after it started cannot establish whether the
/// ref changed. The cascade may report its completed lower levels, but it must
/// leave the branch outcome explicitly uncertain.
#[cfg(unix)]
#[test]
fn a_running_cancelled_branch_cascade_does_not_claim_the_branch_survived() {
    use crate::git::{GitMutation, GitServiceHandle, GitServiceState, Repository};

    let root = temporary("uncertain-final-branch");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("removed-linked");
    let repository = Repository::new(&root);
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.git.attach(Some(repository));
    let (service, _operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    let branch = crate::git::BranchDeletionPlan {
        branch: "feature".to_owned(),
        tip: "0123456789abcdef".to_owned(),
        upstream: None,
        retaining_branches: vec!["main".to_owned()],
        required_authorization: DeletionAuthorization::Typed,
    };
    app.worktree_teardown = Some(WorktreeTeardown {
        plan: WorktreeRemovalPlan {
            path: target.clone(),
            head: Some("0123456789abcdef".to_owned()),
            branch: Some("feature".to_owned()),
            upstream: None,
            detached_retained: false,
            required_authorization: DeletionAuthorization::Typed,
        },
        authorization: DeletionAuthorization::Typed,
        session: None,
        root: target,
        branch: Some(branch.clone()),
        workspace_request_generation: None,
        git_request: None,
        stage: WorktreeTeardownStage::Forgetting,
    });
    app.finish_worktree_teardown();
    let request = app
        .worktree_teardown
        .as_ref()
        .and_then(|teardown| teardown.git_request)
        .unwrap();

    app.apply_git_mutation_result_for_request(
        GitMutation::DeleteBranch {
            plan: Box::new(branch),
            authorization: DeletionAuthorization::Typed,
        },
        Vec::new(),
        None,
        Some(crate::git::GitError::Cancelled {
            command: "git branch -D feature".to_owned(),
        }),
        (Some(request), GitServiceState::CompletedWithUncertainState),
        None,
    );

    assert!(app.worktree_teardown.is_none());
    assert!(app.status_error);
    assert!(app.status.contains("removed worktree"), "{}", app.status);
    assert!(
        app.status.contains("deletion outcome is uncertain"),
        "{}",
        app.status
    );
    assert!(!app.status.contains("was not deleted"), "{}", app.status);
    fs::remove_dir_all(root).unwrap();
}

/// Cancellation and duplicate rejection are outer service errors rather than
/// mutation responses with an inner failure. They still terminate the exact
/// removal that was waiting for that request ID.
#[cfg(unix)]
#[test]
fn an_outer_git_removal_error_abandons_the_matching_teardown() {
    use crate::git::{
        GitServiceEvent, GitServiceHandle, GitServiceState, MemoryGitProvider, Repository,
    };

    let root = temporary("outer-removal-error");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let target = root.join("linked");
    fs::create_dir_all(&target).unwrap();
    let target = target.canonicalize().unwrap();
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    let provider = Rc::new(
        MemoryGitProvider::new(Repository::new(&root)).with_worktrees(vec![test_worktree(
            target.clone(),
            "feature",
            &root,
        )]),
    );
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    let (service, operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    let plan = crate::git::GitProvider::prepare_worktree_removal(
        provider.as_ref(),
        &Repository::new(&root),
        &target,
    )
    .unwrap();
    app.begin_worktree_teardown(plan, DeletionAuthorization::Typed, None, None);
    let request = app
        .worktree_teardown
        .as_ref()
        .and_then(|teardown| teardown.git_request)
        .expect("the teardown records its removal request");
    let mut removal = None;
    while let Ok(operation) = operations.recv_timeout(std::time::Duration::from_millis(250)) {
        if matches!(
            operation,
            crate::git::GitOperation::Mutate {
                mutation: crate::git::GitMutation::RemoveWorktree { .. },
                ..
            }
        ) {
            removal = Some(operation);
            break;
        }
    }
    let operation = removal.expect("the guarded removal was queued");

    app.apply_git_service_event(GitServiceEvent::Completed {
        id: request,
        operation,
        result: Box::new(Err(crate::git::GitError::Failed {
            command: "remove worktree".to_owned(),
            code: None,
            signal: None,
            stderr: "cancelled before the Git operation started".to_owned(),
        })),
        state: GitServiceState::Cancelled,
        coalesced: false,
    });

    assert!(app.worktree_teardown.is_none());
    assert!(app.status_error);
    assert!(app.status.contains("cancelled before"), "{}", app.status);
    fs::remove_dir_all(root).unwrap();
}

/// The session service is attached in either mode, so a standalone editor
/// still finds a persistent session running on a worktree it is removing.
/// Refusing to stop it there would abandon a confirmed removal halfway, for a
/// reason that has nothing to do with the action.
#[cfg(unix)]
#[test]
fn a_standalone_teardown_may_stop_a_session_the_session_commands_would_refuse() {
    let root = temporary("standalone-teardown-stop");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    assert!(!app.persistent_session, "this app is standalone");

    // The typed command still refuses, because it addresses a host this
    // workspace does not have.
    app.execute_command("session-stop").unwrap();
    assert_eq!(app.status, "needs mux mode");

    // The teardown's own stop is not that command, and gets as far as the
    // service. This app has none attached, which is how far it can get here;
    // what matters is that the mode is no longer what turns it back.
    app.status.clear();
    app.status_error = false;
    let _ = app.request_session_stop(root.clone(), false);
    assert_eq!(
        app.status, "session service is unavailable",
        "an internal teardown stop must not be refused for the mode"
    );

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn worktree_typed_confirmation_accepts_pasted_unicode_text() {
    let root = temporary("worktree-pasted-confirmation");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    app_with_confirmation(&root, "feat/λ", |app| {
        app.handle_input(InputEvent::Text("feat/λ".to_owned()))
            .unwrap();
        assert_eq!(
            app.git_worktree_removal
                .as_ref()
                .map(|confirmation| confirmation.input.as_str()),
            Some("feat/λ")
        );
        assert_eq!(
            app.git_worktree_removal
                .as_ref()
                .map(|confirmation| confirmation.cursor),
            Some(6)
        );
    });
    fs::remove_dir_all(root).unwrap();
}

fn app_with_confirmation(root: &Path, branch: &str, inspect: impl FnOnce(&mut App)) {
    let mut app = App::new_in_isolated_project(
        root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.git_worktree_removal = Some(WorktreeRemovalConfirmation {
        session: None,
        #[cfg(windows)]
        reviewed_live: None,
        plan: WorktreeRemovalPlan {
            path: root.join("linked"),
            head: Some("1".repeat(40)),
            branch: Some(branch.to_owned()),
            upstream: None,
            detached_retained: false,
            required_authorization: DeletionAuthorization::Typed,
        },
        input: String::new(),
        cursor: 0,
    });
    inspect(&mut app);
}

#[test]
fn stale_async_worktree_removal_preflights_never_open_a_confirmation() {
    use crate::{
        app::git_workflows::DeletionPreflight,
        git::{MemoryGitProvider, Repository},
    };

    let root = temporary("worktree-stale-preflight");
    let current = root.join("current");
    let linked = root.join("linked");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&linked).unwrap();
    let current = current.canonicalize().unwrap();
    let linked = linked.canonicalize().unwrap();
    let repository = Repository::new(&current);
    let rows = vec![
        test_worktree(current.clone(), "main", &root),
        test_worktree(linked.clone(), "feature", &root),
    ];
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(
        MemoryGitProvider::new(repository.clone()).with_worktrees(rows.clone()),
    ));
    let mut app = App::new_in_isolated_project(&current, ports).unwrap();
    app.open_git_worktrees_result(rows, true);
    let offset = app.active_buffer().line_to_offset(1);
    app.active_mut().replace_selection(Selection::point(offset));
    let source_buffer = app.active().buffer;
    let old_id = GitRequestId::from_raw(51);
    let latest_id = GitRequestId::from_raw(52);
    app.git_state.worktree_removal_request = Some(DeletionPreflight {
        id: latest_id,
        source_buffer,
        interaction_generation: app.next_action_id,
        target: linked.clone(),
    });
    let operation = || GitOperation::PrepareWorktreeRemoval {
        repository: repository.clone(),
        path: linked.clone(),
    };
    let response = || {
        Box::new(Ok(GitResponse::PreparedWorktreeRemoval(
            WorktreeRemovalPlan {
                path: linked.clone(),
                head: Some("1".repeat(40)),
                branch: Some("feature".to_owned()),
                upstream: None,
                detached_retained: false,
                required_authorization: DeletionAuthorization::Enter,
            },
        )))
    };
    app.apply_git_service_event(GitServiceEvent::Completed {
        id: old_id,
        operation: operation(),
        result: response(),
        state: GitServiceState::Completed,
        coalesced: false,
    });
    assert!(app.git_worktree_removal.is_none());
    assert_eq!(
        app.git_state
            .worktree_removal_request
            .as_ref()
            .map(|pending| pending.id),
        Some(latest_id)
    );

    app.open_file(current.join("elsewhere.txt")).unwrap();
    app.apply_git_service_event(GitServiceEvent::Completed {
        id: latest_id,
        operation: operation(),
        result: response(),
        state: GitServiceState::Completed,
        coalesced: false,
    });
    assert!(app.git_worktree_removal.is_none());
    assert!(app.git_state.worktree_removal_request.is_none());
    assert_eq!(
        app.status,
        "the question to remove the worktree did not open because the view changed; ask for the removal again"
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn stale_initial_session_inspection_never_opens_a_worktree_confirmation() {
    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("worktree-stale-session-inspection");
    let current = root.join("current");
    let linked = root.join("linked");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&linked).unwrap();
    let current = current.canonicalize().unwrap();
    let linked = linked.canonicalize().unwrap();
    let rows = vec![
        test_worktree(current.clone(), "main", &root),
        test_worktree(linked.clone(), "feature", &root),
    ];
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(
        MemoryGitProvider::new(Repository::new(&current)).with_worktrees(rows.clone()),
    ));
    let mut app = App::new_in_isolated_project(&current, ports).unwrap();
    app.open_git_worktrees_result(rows, true);
    let offset = app.active_buffer().line_to_offset(1);
    app.active_mut().replace_selection(Selection::point(offset));
    let source_buffer = app.active().buffer;
    let plan = WorktreeRemovalPlan {
        path: linked.clone(),
        head: Some("1".repeat(40)),
        branch: Some("feature".to_owned()),
        upstream: None,
        detached_retained: false,
        required_authorization: DeletionAuthorization::Enter,
    };
    app.worktree_removal_generation = 11;
    app.pending_worktree_removal = Some(PendingWorktreeRemovalCheck {
        branch: None,
        plan,
        authorization: None,
        origin: Some((source_buffer, app.next_action_id)),
    });

    app.open_file(current.join("elsewhere.txt")).unwrap();
    app.finish_worktree_session_check(11, linked, Ok(None));

    assert!(app.git_worktree_removal.is_none());
    assert!(app.pending_worktree_removal.is_none());
    assert_eq!(
        app.status,
        "the question to remove the worktree did not open because the view changed; ask for the removal again"
    );
    fs::remove_dir_all(root).unwrap();
}

fn test_worktree(path: PathBuf, branch: &str, root: &Path) -> Worktree {
    Worktree {
        path,
        head: Some("1".repeat(40)),
        branch: Some(format!("refs/heads/{branch}")),
        detached: false,
        bare: false,
        locked: None,
        prunable: None,
        missing: false,
        common_dir: root.join("common"),
    }
}

#[cfg(unix)]
#[test]
fn standalone_refuses_every_session_command_including_the_manager() {
    let root = temporary("standalone-session-list");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();

    // The manager addresses a host a standalone workspace does not have, so it
    // is inert rather than a list whose every row refuses.
    app.execute_command("sl").unwrap();
    assert_eq!(app.status, "needs mux mode");
    assert!(app.list.is_none(), "standalone opened the session manager");

    app.execute_command(&format!("session-attach {}", root.display()))
        .unwrap();
    assert_eq!(app.status, "needs mux mode");
    assert!(app.take_workspace_switch().is_none());
    app.execute_command("session-stop").unwrap();
    assert_eq!(app.status, "needs mux mode");
    app.execute_command(&format!("session-rename {} other", root.display()))
        .unwrap();
    assert_eq!(app.status, "needs mux mode");

    // The whole namespace reads as unavailable wherever it is discovered,
    // rather than only answering once a key has been pressed.
    let capabilities = app.command_capabilities();
    for name in [
        "session-list",
        "session-attach",
        "session-stop",
        "session-rename",
    ] {
        let spec = crate::command::resolve_command(name).unwrap();
        assert_eq!(
            capabilities.command_availability(spec).reason(),
            Some("needs mux mode"),
            "{name} should be unavailable in standalone mode"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn a_background_session_refresh_does_not_open_the_manager() {
    let root = temporary("background-session-refresh");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 1;

    // Worktree teardown and other session actions refresh the catalog after
    // their own UI has finished. The result updates cached rows, but only an
    // explicit :session-list is allowed to create the manager overlay.
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(Vec::new()),
    });

    assert!(app.list.is_none());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_activity_uses_one_rounded_up_compact_unit() {
    const NOW: u64 = 10 * 24 * 60 * 60;

    assert_eq!(compact_session_elapsed(None, NOW), "-");
    assert_eq!(compact_session_elapsed(Some(NOW), NOW), "0min ago");
    assert_eq!(compact_session_elapsed(Some(NOW - 1), NOW), "1min ago");
    assert_eq!(compact_session_elapsed(Some(NOW - 5 * 60), NOW), "5min ago");
    assert_eq!(
        compact_session_elapsed(Some(NOW - 59 * 60), NOW),
        "59min ago"
    );
    assert_eq!(
        compact_session_elapsed(Some(NOW - (59 * 60 + 1)), NOW),
        "1h ago"
    );
    assert_eq!(
        compact_session_elapsed(Some(NOW - 3 * 60 * 60), NOW),
        "3h ago"
    );
    assert_eq!(
        compact_session_elapsed(Some(NOW - (23 * 60 * 60 + 1)), NOW),
        "1day ago"
    );
    assert_eq!(
        compact_session_elapsed(Some(NOW - 5 * 24 * 60 * 60), NOW),
        "5days ago"
    );
    assert_eq!(compact_session_elapsed(Some(NOW + 60), NOW), "0min ago");
}

#[cfg(unix)]
#[test]
fn session_terminal_output_status_requires_every_live_terminal_to_be_quiet() {
    const NOW: u64 = 10 * 24 * 60 * 60;
    let quiet = crate::workspace::TERMINAL_OUTPUT_QUIET_INTERVAL.as_secs();
    let row = |running,
               incompatible_protocol,
               live_terminals,
               terminal_sessions,
               terminal_line_activity_unix_seconds| WorkspaceRow {
        publication_key: None,
        unread_terminals: None,
        terminal_bell: None,
        id: "aaaaaaaaaaaaaaaa".to_owned(),
        name: Some("session".to_owned()),
        number: None,
        last_active_unix_seconds: Some(NOW),
        project_root: PathBuf::from("/tmp/session"),
        running,
        incompatible_protocol,
        unsaved_buffers: Some(0),
        pending_wait_requests: Some(0),
        plugin_jobs: Some(0),
        activity_leases: Some(0),
        activities: Vec::new(),
        live_terminals,
        terminal_sessions,
        terminal_line_activity_unix_seconds,
        interactive_attached: Some(false),
        open_buffers: Some(1),
        git: None,
        attachment: None,
        missing_directory: false,
    };

    let active = row(true, None, Some(1), Some(1), Some(NOW - quiet + 1));
    assert_eq!(terminal_output_status(&active, NOW), "");

    // The host publishes the newest baseline, so this is also the case where
    // one of several live terminals continues to append completed lines.
    let one_of_many_active = row(true, None, Some(3), Some(3), Some(NOW - 1));
    assert_eq!(terminal_output_status(&one_of_many_active, NOW), "");

    let all_quiet = row(true, None, Some(3), Some(3), Some(NOW - quiet));
    assert_eq!(terminal_output_status(&all_quiet, NOW), "QUIET");
    assert_eq!(terminal_output_status(&all_quiet, NOW - 1), "");

    for silent in [
        row(true, None, Some(0), Some(0), None),
        row(true, None, Some(0), Some(2), None),
        row(false, None, None, None, None),
        row(true, Some(46), None, None, None),
    ] {
        assert_eq!(terminal_output_status(&silent, NOW), "");
    }
}

#[cfg(unix)]
#[test]
fn an_open_session_manager_transitions_into_and_out_of_quiet() {
    let root = temporary("session-output-status-transition");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 1;
    open_session_manager_for_refresh(&mut app);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let row = |line_activity| WorkspaceRow {
        publication_key: None,
        unread_terminals: None,
        terminal_bell: None,
        id: "aaaaaaaaaaaaaaaa".to_owned(),
        name: Some("current".to_owned()),
        number: Some(1),
        last_active_unix_seconds: Some(now),
        project_root: root.clone(),
        running: true,
        incompatible_protocol: None,
        unsaved_buffers: Some(0),
        pending_wait_requests: Some(0),
        plugin_jobs: Some(0),
        activity_leases: Some(0),
        activities: Vec::new(),
        live_terminals: Some(1),
        terminal_sessions: Some(1),
        terminal_line_activity_unix_seconds: Some(line_activity),
        interactive_attached: Some(true),
        open_buffers: Some(1),
        git: None,
        attachment: None,
        missing_directory: false,
    };
    let quiet = crate::workspace::TERMINAL_OUTPUT_QUIET_INTERVAL.as_secs();

    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![row(now - quiet)]),
    });
    assert!(
        app.list.as_ref().unwrap().items[0]
            .trailing_detail
            .contains("QUIET")
    );

    app.apply_workspace_event(WorkspaceEvent::Polled {
        result: Ok(vec![row(now)]),
    });
    assert!(
        !app.list.as_ref().unwrap().items[0]
            .trailing_detail
            .contains("QUIET")
    );

    app.apply_workspace_event(WorkspaceEvent::Polled {
        result: Ok(vec![row(now - quiet)]),
    });
    assert!(
        app.list.as_ref().unwrap().items[0]
            .trailing_detail
            .contains("QUIET")
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_picker_keeps_filter_and_routes_enter_and_tab_by_workspace_identity() {
    let root = temporary("session-picker");
    let current = root.join("current");
    let stopped = root.join("stopped");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&stopped).unwrap();
    let current = current.canonicalize().unwrap();
    let stopped = stopped.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &current,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.home_directory = Some(root.clone());
    app.workspace_generation = 4;
    open_session_manager_for_refresh(&mut app);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let rows = vec![
        WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "aaaaaaaaaaaaaaaa".to_owned(),
            name: Some("current".to_owned()),
            number: None,
            last_active_unix_seconds: None,
            project_root: current.clone(),
            running: true,
            incompatible_protocol: None,
            unsaved_buffers: Some(2),
            pending_wait_requests: Some(0),
            plugin_jobs: Some(0),
            activity_leases: Some(0),
            activities: Vec::new(),
            live_terminals: Some(1),
            terminal_sessions: Some(1),
            terminal_line_activity_unix_seconds: None,
            interactive_attached: Some(true),
            open_buffers: None,
            git: None,
            attachment: None,
            missing_directory: false,
        },
        WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "bbbbbbbbbbbbbbbb".to_owned(),
            name: Some("archive".to_owned()),
            number: None,
            // Thirty seconds inside the five-day ceiling leaves this stable
            // if the test crosses a wall-clock second while rebuilding.
            last_active_unix_seconds: Some(now - 5 * 24 * 60 * 60 + 30),
            project_root: stopped.clone(),
            running: false,
            incompatible_protocol: None,
            unsaved_buffers: Some(0),
            pending_wait_requests: None,
            plugin_jobs: None,
            activity_leases: None,
            activities: Vec::new(),
            live_terminals: None,
            terminal_sessions: None,
            terminal_line_activity_unix_seconds: None,
            interactive_attached: Some(false),
            open_buffers: None,
            git: Some(crate::git::WorkspaceGitFacts {
                branch: Some("main".to_owned()),
                worktree: None,
                remote: None,
            }),
            attachment: None,
            missing_directory: false,
        },
    ];
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 4,
        result: Ok(rows.clone()),
    });
    // Six labelled columns: number, name, branch, directory, activity, status. Both
    // rows pay for the widest value or heading so the columns stay aligned,
    // and a row with nothing to say in the branch column says `-` rather than
    // going blank and letting the directory slide left.
    let picker = app.list.as_ref().unwrap();
    let header = picker.column_header.as_ref().unwrap();
    assert_eq!(header.label, "No. Name   ");
    assert_eq!(header.detail, "Branch  Path     ");
    assert_eq!(header.trailing_detail, "Last active  Status");
    assert_eq!(picker.items[0].label, "  * current");
    assert_eq!(picker.items[1].label, "    archive");
    assert_eq!(picker.items[0].detail, "-       ~/current");
    assert_eq!(picker.items[0].trailing_detail.trim_end(), "0min ago");
    assert_eq!(picker.items[1].detail, "main    ~/stopped");
    assert_eq!(picker.items[1].trailing_detail.trim_end(), "5days ago");
    assert!(
        picker.items[1]
            .preview()
            .unwrap()
            .contains("Active: 5days ago")
    );
    assert_eq!(picker.primary_action.as_deref(), Some("open"));
    let overlay = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.title.starts_with("Sessions"))
        .unwrap();
    let header = overlay.column_header.unwrap();
    assert_eq!(header.label, "No. Name   ");
    assert_eq!(header.detail, "Branch  Path     ");
    assert_eq!(header.trailing_detail, "Last active  Status");
    assert!(!app.refresh_workspace_activity_at(now));
    assert!(app.refresh_workspace_activity_at(now + 31));
    assert_eq!(
        app.list.as_ref().unwrap().items[1]
            .trailing_detail
            .trim_end(),
        "6days ago"
    );
    // Shortening belongs only to presentation: the absolute directory remains
    // a filterable session identity.
    app.list.as_mut().unwrap().filter = crate::git::display_path(&current);
    assert_eq!(app.list.as_ref().unwrap().visible_indices(), vec![0]);
    app.list.as_mut().unwrap().filter = "archive".to_owned();
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 4,
        result: Ok(rows),
    });
    assert_eq!(app.list.as_ref().unwrap().filter, "archive");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        app.take_workspace_switch()
            .map(|request| switch_target_path(&request).to_path_buf()),
        Some(stopped.clone())
    );

    app.workspace_generation = 5;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 5,
        result: Ok(vec![WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "aaaaaaaaaaaaaaaa".to_owned(),
            name: Some("current".to_owned()),
            number: None,
            last_active_unix_seconds: None,
            project_root: current,
            running: true,
            incompatible_protocol: None,
            unsaved_buffers: Some(2),
            pending_wait_requests: Some(0),
            plugin_jobs: Some(0),
            activity_leases: Some(0),
            activities: Vec::new(),
            live_terminals: Some(0),
            terminal_sessions: Some(0),
            terminal_line_activity_unix_seconds: None,
            interactive_attached: Some(true),
            open_buffers: None,
            git: None,
            attachment: None,
            missing_directory: false,
        }]),
    });
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert!(app.session_action_menu.is_some());
    assert!(app.overlay_snapshots().iter().any(|overlay| {
        overlay.kind == crate::snapshot::OverlayKind::BufferActions
            && overlay.rows.iter().any(|row| row.label == "Close")
    }));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_picker_keeps_preview_visibility_through_every_row_rebuild() {
    for show_preview in [true, false] {
        let root = temporary(if show_preview {
            "session-preview-visible"
        } else {
            "session-preview-hidden"
        });
        let current = root.join("current");
        let live = root.join("live");
        let stopped = root.join("stopped");
        for path in [&current, &live, &stopped] {
            fs::create_dir_all(path).unwrap();
        }
        let current = current.canonicalize().unwrap();
        let live = live.canonicalize().unwrap();
        let stopped = stopped.canonicalize().unwrap();
        let mut app = App::new_in_isolated_project(
            &current,
            HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
                String::new(),
            ))))),
        )
        .unwrap();
        app.enable_persistent_session();
        app.workspace_generation = 4;
        open_session_manager_for_refresh(&mut app);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let rows = vec![
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("current".to_owned()),
                number: Some(1),
                last_active_unix_seconds: None,
                project_root: current.clone(),
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: Some(0),
                plugin_jobs: Some(0),
                activity_leases: Some(0),
                activities: Vec::new(),
                live_terminals: Some(0),
                terminal_sessions: Some(0),
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(true),
                open_buffers: Some(1),
                git: None,
                attachment: None,
                missing_directory: false,
            },
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "bbbbbbbbbbbbbbbb".to_owned(),
                name: Some("live".to_owned()),
                number: Some(2),
                last_active_unix_seconds: Some(now - 60),
                project_root: live.clone(),
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: Some(0),
                plugin_jobs: Some(0),
                activity_leases: Some(0),
                activities: Vec::new(),
                live_terminals: Some(0),
                terminal_sessions: Some(0),
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(false),
                open_buffers: Some(1),
                git: None,
                attachment: None,
                missing_directory: false,
            },
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "cccccccccccccccc".to_owned(),
                name: Some("stopped".to_owned()),
                number: None,
                last_active_unix_seconds: Some(now - 59),
                project_root: stopped,
                running: false,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(false),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
        ];
        app.apply_workspace_event(WorkspaceEvent::Refreshed {
            generation: 4,
            result: Ok(rows.clone()),
        });
        app.workspace_previews.clear();
        if !show_preview {
            key(&mut app, KeyCode::Char('t'), Modifiers::CONTROL);
        }
        assert_eq!(app.list.as_ref().unwrap().show_preview, show_preview);

        // Moving to an uncached live row requests its preview. The isolated
        // app has no service, so that request fails synchronously and rebuilds
        // the manager through the same path as a queued request.
        key(&mut app, KeyCode::Down, Modifiers::NONE);
        assert_eq!(app.list.as_ref().unwrap().selected, 1);
        assert_eq!(app.list.as_ref().unwrap().show_preview, show_preview);

        // Model the queued form of the request and its later response. Both
        // the loading and completed preview rebuilds retain the one preference
        // owned by this open manager.
        let selection = crate::workspace::WorkspaceSelection::project_only(live.clone());
        app.workspace_previews.remove(&selection);
        app.workspace_preview_generation = 7;
        app.workspace_preview_target = Some(selection.clone());
        app.rebuild_workspace_picker();
        assert_eq!(app.list.as_ref().unwrap().show_preview, show_preview);
        app.apply_workspace_event(WorkspaceEvent::Previewed {
            generation: 7,
            selection,
            path: live,
            result: Ok(SessionPreview {
                layout_panes: 2,
                panes: Vec::new(),
                omitted_panes: 0,
                other_resources: Vec::new(),
                omitted_resources: 0,
            }),
        });
        assert_eq!(app.list.as_ref().unwrap().show_preview, show_preview);

        key(&mut app, KeyCode::Down, Modifiers::NONE);
        assert_eq!(app.list.as_ref().unwrap().selected, 2);
        assert_eq!(app.list.as_ref().unwrap().show_preview, show_preview);
        key(&mut app, KeyCode::Up, Modifiers::NONE);
        assert_eq!(app.list.as_ref().unwrap().selected, 1);

        app.apply_workspace_event(WorkspaceEvent::Refreshed {
            generation: 4,
            result: Ok(rows),
        });
        assert_eq!(app.list.as_ref().unwrap().show_preview, show_preview);
        assert!(app.refresh_workspace_activity_at(now + 61));
        assert_eq!(app.list.as_ref().unwrap().show_preview, show_preview);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn session_picker_omits_counts_a_running_host_answers_with_zero() {
    let root = temporary("session-picker-zero-counts");
    let quiet = root.join("quiet");
    let exited = root.join("exited");
    fs::create_dir_all(&quiet).unwrap();
    fs::create_dir_all(&exited).unwrap();
    let quiet = quiet.canonicalize().unwrap();
    let exited = exited.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &quiet,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 6;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 6,
        result: Ok(vec![
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("quiet".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: quiet.clone(),
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: Some(0),
                plugin_jobs: Some(0),
                activity_leases: Some(0),
                activities: Vec::new(),
                live_terminals: Some(0),
                terminal_sessions: Some(0),
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(true),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "bbbbbbbbbbbbbbbb".to_owned(),
                name: Some("exited".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: exited.clone(),
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: Some(0),
                plugin_jobs: Some(0),
                activity_leases: Some(0),
                activities: Vec::new(),
                live_terminals: Some(0),
                terminal_sessions: Some(2),
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(true),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
        ]),
    });
    // A confirmed zero is an answer, so the preview states it rather than
    // leaving the field reading `-` as an unanswered host's would.
    let picker = app.list.as_ref().unwrap();
    let quiet_preview = picker.items[0].preview().unwrap();
    assert!(
        quiet_preview.contains("Status      running"),
        "{quiet_preview}"
    );
    assert!(quiet_preview.contains("Terminals   0"), "{quiet_preview}");
    assert!(quiet_preview.contains("Unsaved     0"), "{quiet_preview}");
    assert!(quiet_preview.contains("Attached    yes"), "{quiet_preview}");
    assert!(
        quiet_preview.contains(&format!("Directory   {}", quiet.display())),
        "{quiet_preview}"
    );
    assert!(quiet_preview.contains("Worktree    no"), "{quiet_preview}");
    // Retained screens whose children have exited are still worth naming, and
    // they are named beside the live count rather than instead of it.
    let exited_preview = picker.items[1].preview().unwrap();
    assert!(
        exited_preview.contains("Terminals   0 (2 exited)"),
        "{exited_preview}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_picker_marks_a_running_hosts_unanswered_health_as_unavailable() {
    let root = temporary("session-picker-health-unavailable");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 7;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 7,
        result: Ok(vec![WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "aaaaaaaaaaaaaaaa".to_owned(),
            name: Some("unanswered".to_owned()),
            number: None,
            last_active_unix_seconds: None,
            project_root: root.clone(),
            running: true,
            incompatible_protocol: None,
            unsaved_buffers: None,
            pending_wait_requests: None,
            plugin_jobs: None,
            activity_leases: None,
            activities: Vec::new(),
            live_terminals: None,
            terminal_sessions: None,
            terminal_line_activity_unix_seconds: None,
            interactive_attached: None,
            open_buffers: None,
            git: None,
            attachment: None,
            missing_directory: false,
        }]),
    });

    // A row whose bounded health request went unanswered must not read as a
    // clean session: every host-owned field is unknown, and the status says so
    // rather than the counts quietly reading zero.
    let preview = app.list.as_ref().unwrap().items[0].preview().unwrap();
    assert!(
        preview.contains("Status      running · health unavailable"),
        "{preview}"
    );
    for unknown in [
        "Terminals   -",
        "Buffers     -",
        "Unsaved     -",
        "Attached    -",
    ] {
        assert!(
            preview.contains(unknown),
            "{unknown:?} missing from {preview}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_picker_states_the_session_as_fields_rather_than_pane_contents() {
    let root = temporary("session-picker-preview");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 3;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 3,
        result: Ok(vec![WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "aaaaaaaaaaaaaaaa".to_owned(),
            name: Some("current".to_owned()),
            number: Some(1),
            last_active_unix_seconds: None,
            project_root: root.clone(),
            running: true,
            incompatible_protocol: None,
            unsaved_buffers: Some(0),
            pending_wait_requests: Some(0),
            plugin_jobs: Some(0),
            activity_leases: Some(0),
            activities: Vec::new(),
            live_terminals: Some(2),
            terminal_sessions: Some(3),
            terminal_line_activity_unix_seconds: None,
            interactive_attached: Some(false),
            open_buffers: Some(9),
            git: Some(crate::git::WorkspaceGitFacts {
                branch: Some("enh/render-space".to_owned()),
                worktree: Some(root.clone()),
                remote: Some("git@example.com:me/runyte.git".to_owned()),
            }),
            attachment: None,
            missing_directory: false,
        }]),
    });

    let picker = app.list.as_ref().unwrap();
    assert!(picker.has_preview());
    assert_eq!(picker.preview_title(), Some("Session"));
    let preview = picker.selected_preview().unwrap().to_owned();
    for field in [
        "Active: 0min ago",
        "Status      running",
        "Terminals   2 (1 exited)",
        "Buffers     9",
        "Unsaved     0",
        "Attached    no",
        "Branch      enh/render-space",
        &format!("Directory   {}", root.display()),
        "Worktree    yes",
        "Repo        git@example.com:me/runyte.git",
    ] {
        assert!(preview.contains(field), "{field:?} missing from {preview}");
    }
    // The pane count is the one field the lazy control request answers, so it
    // is unknown until that request returns.
    assert!(preview.contains("Panes       -"), "{preview}");

    // The isolated app has no socket service. Model the same result a
    // selected live host returns and verify that applying it fills the pane
    // count without bringing any pane text back into the preview.
    app.workspace_previews.clear();
    app.workspace_preview_generation = 7;
    let selection = crate::workspace::WorkspaceSelection::project_only(root.clone());
    app.workspace_preview_target = Some(selection.clone());
    app.apply_workspace_event(WorkspaceEvent::Previewed {
        generation: 7,
        selection,
        path: root.clone(),
        result: Ok(SessionPreview {
            layout_panes: 2,
            panes: vec![crate::workspace::SessionPreviewPane {
                active: true,
                title: "[file] src/app.rs".to_owned(),
                kind: crate::workspace::SessionPreviewPaneKind::Buffer {
                    dirty: true,
                    read_only: false,
                },
                start_line: Some(4381),
                lines: vec!["fn rebuild_workspace_picker(&mut self) {".to_owned()],
            }],
            omitted_panes: 0,
            other_resources: vec!["[terminal] cargo test".to_owned()],
            omitted_resources: 0,
        }),
    });

    let preview = app
        .list
        .as_ref()
        .unwrap()
        .selected_preview()
        .unwrap()
        .to_owned();
    assert!(preview.contains("Panes       2"), "{preview}");
    assert!(!preview.contains("src/app.rs"), "{preview}");
    assert!(!preview.contains("rebuild_workspace_picker"), "{preview}");
    assert!(!preview.contains("cargo test"), "{preview}");

    let overlay = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.title.starts_with("Sessions"))
        .unwrap();
    assert_eq!(overlay.layout, crate::snapshot::OverlayLayout::Preview);
    assert!(overlay.show_preview);
    fs::remove_dir_all(root).unwrap();
}

/// Workspace paths are operating-system identities and may contain control
/// characters on Unix. The six-column manager must keep one workspace per
/// visual row just like the branch and worktree buffers do.
#[cfg(unix)]
#[test]
fn session_directory_paths_cannot_manufacture_manager_rows() {
    let root = temporary("session-picker-control-path");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 1;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "aaaaaaaaaaaaaaaa".to_owned(),
            name: Some("linked".to_owned()),
            number: Some(1),
            last_active_unix_seconds: None,
            project_root: PathBuf::from("/tmp/project\nforged\rroot\tcell"),
            running: false,
            incompatible_protocol: None,
            unsaved_buffers: None,
            pending_wait_requests: None,
            plugin_jobs: None,
            activity_leases: None,
            activities: Vec::new(),
            live_terminals: None,
            terminal_sessions: None,
            terminal_line_activity_unix_seconds: None,
            interactive_attached: None,
            open_buffers: None,
            git: Some(crate::git::WorkspaceGitFacts {
                branch: Some("feature".to_owned()),
                worktree: Some(PathBuf::from("/tmp/linked\nforged\trow")),
                remote: None,
            }),
            attachment: None,
            missing_directory: false,
        }]),
    });

    let detail = &app.list.as_ref().unwrap().items[0].detail;
    assert_eq!(detail, "feature  /tmp/project\\nforged\\rroot\\tcell");
    assert_eq!(
        app.list.as_ref().unwrap().items[0]
            .trailing_detail
            .trim_end(),
        "-"
    );
    assert!(!detail.contains('\n'));
    assert!(!detail.contains('\t'));
    let preview = app.list.as_ref().unwrap().items[0].preview().unwrap();
    assert!(preview.contains("Directory   /tmp/project\\nforged\\rroot\\tcell"));
    assert!(preview.contains("Worktree    yes"));
    assert!(!preview.contains('\r'));
    assert!(!preview.contains('\t'));
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn the_session_list_marks_stopped_rows_dormant_without_hiding_or_reordering_them() {
    let root = temporary("session-dimming");
    let current = root.join("current");
    let stopped = root.join("stopped");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&stopped).unwrap();
    let current = current.canonicalize().unwrap();
    let stopped = stopped.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &current,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 2;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 2,
        result: Ok(vec![
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("current".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: current,
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(true),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "bbbbbbbbbbbbbbbb".to_owned(),
                name: Some("archive".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: stopped,
                running: false,
                incompatible_protocol: None,
                unsaved_buffers: None,
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: None,
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
        ]),
    });

    let overlay = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.title.starts_with("Sessions"))
        .expect("the session list should be open");
    // Both rows are present and in the order the catalog gave them:
    // dimming is the only difference the stopped one carries.
    assert_eq!(overlay.rows.len(), 2);
    assert!(overlay.rows[0].label.contains("current"));
    assert!(!overlay.rows[0].dimmed);
    assert!(overlay.rows[1].label.contains("archive"));
    assert!(overlay.rows[1].dimmed);
    // Dormant is not unavailable: Enter still starts a stopped session.
    assert!(overlay.rows[1].available);
    fs::remove_dir_all(root).unwrap();
}

/// Two numbered sessions and one unnumbered, in a persistent workspace.
#[cfg(unix)]
fn numbered_sessions(label: &str) -> (App, PathBuf, Vec<PathBuf>) {
    let root = temporary(label);
    let roots = ["current", "second", "spare"]
        .iter()
        .map(|name| {
            let path = root.join(name);
            fs::create_dir_all(&path).unwrap();
            path.canonicalize().unwrap()
        })
        .collect::<Vec<_>>();
    let mut app = App::new_in_isolated_project(
        &roots[0],
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 3;
    open_session_manager_for_refresh(&mut app);
    let numbers = [Some(1), Some(2), None];
    let names = ["runyte", "runyte-2", "spare"];
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 3,
        result: Ok(roots
            .iter()
            .zip(numbers)
            .zip(names)
            .map(|((project_root, number), name)| WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: format!("{name}00000000000000"),
                name: Some(name.to_owned()),
                number,
                last_active_unix_seconds: None,
                project_root: project_root.clone(),
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(false),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            })
            .collect()),
    });
    (app, root, roots)
}

#[cfg(unix)]
#[test]
fn a_digit_attaches_to_a_numbered_session_from_the_manager() {
    let (mut app, root, roots) = numbered_sessions("session-number-attach");

    press(&mut app, '2');
    assert_eq!(
        app.take_workspace_switch()
            .map(|request| switch_target_path(&request).to_path_buf()),
        Some(roots[1].clone()),
        "the digit reaches the session holding that number, not the second row"
    );
    assert!(app.list.is_none(), "attaching closes the manager");
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn leader_digits_jump_without_opening_the_manager_in_both_modal_modes() {
    let (mut app, root, roots) = numbered_sessions("session-direct-number");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    app.workspace_rows[0].number = None;
    for mode in [Mode::Normal, Mode::Select] {
        for number in 1..=9 {
            app.mode = mode;
            app.workspace_rows[1].number = Some(number);
            // The displayed number is authoritative even when it differs
            // from the row index or the command's numeric count.
            press(&mut app, ' ');
            assert!(app.list.is_none());
            press(&mut app, char::from(b'0' + number));
            let request = app.take_workspace_switch().unwrap();
            assert_eq!(switch_target_path(&request), roots[1]);
            assert!(request.running_only);
            assert!(app.list.is_none());
        }
    }
    app.mode = Mode::Normal;
    app.workspace_rows[0].number = Some(1);
    press(&mut app, ' ');
    press(&mut app, '1');
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        roots[0]
    );
    press(&mut app, ' ');
    press(&mut app, '2');
    assert!(app.take_workspace_switch().is_none());
    assert!(app.status.contains("no session is numbered 2"));
    app.workspace_rows[1].running = false;
    press(&mut app, ' ');
    press(&mut app, '9');
    assert!(
        app.take_workspace_switch().is_none(),
        "stopped rows never start"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn direct_session_bindings_follow_the_leader_and_require_persistent_mode() {
    let config = Config {
        keys: Some(serde_yaml::from_str("variables: {Leader: Ctrl-x}\n").unwrap()),
        ..Config::default()
    };
    let mut app = App::new(config, None).unwrap();
    key(&mut app, KeyCode::Char('x'), Modifiers::CONTROL);
    press(&mut app, '4');
    assert!(app.take_workspace_switch().is_none());
    assert!(app.status.contains("mux mode"), "{}", app.status);
    assert!(app.list.is_none());
    assert!(matches!(
        app.keymap.lookup(Mode::Normal, &crate::keymap::KeySequence::from([
            crate::keymap::Key::ctrl('x'), crate::keymap::Key::char('4'),
        ])),
        crate::keymap::Lookup::Exact(binding)
            if binding.target == crate::keymap::BindingTarget::Editor(EditorCommand::Session4)
    ));
}

#[cfg(unix)]
#[test]
fn space_closes_the_session_manager_instead_of_filtering() {
    let (mut app, root, _roots) = numbered_sessions("session-space-close");

    press(&mut app, ' ');

    assert!(app.list.is_none(), "Space dismisses the manager overlay");
    assert!(app.take_workspace_switch().is_none());
    fs::remove_dir_all(root).unwrap();
}

/// The reason a digit is a shortcut only while nothing has been typed.
/// Runyte's own default names and this repository's own worktree path both
/// contain digits, so filtering for them has to keep working.
#[cfg(unix)]
#[test]
fn a_digit_typed_into_a_filter_is_filter_text_rather_than_a_shortcut() {
    let (mut app, root, _roots) = numbered_sessions("session-number-filter");

    for character in "runyte-".chars() {
        press(&mut app, character);
    }
    press(&mut app, '2');
    assert!(
        app.take_workspace_switch().is_none(),
        "a digit after other text must not attach"
    );
    let list = app.list.as_ref().unwrap();
    assert_eq!(list.filter, "runyte-2");
    assert_eq!(
        list.visible_indices().len(),
        1,
        "the filter still narrows to the digit-bearing name"
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn clearing_the_filter_arms_the_digit_shortcut_again() {
    let (mut app, root, roots) = numbered_sessions("session-number-rearm");

    press(&mut app, 'r');
    press(&mut app, '1');
    assert!(app.take_workspace_switch().is_none());
    assert_eq!(app.list.as_ref().unwrap().filter, "r1");

    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert!(app.list.as_ref().unwrap().filter.is_empty());
    press(&mut app, '1');
    assert_eq!(
        app.take_workspace_switch()
            .map(|request| switch_target_path(&request).to_path_buf()),
        Some(roots[0].clone()),
        "an emptied filter is the state the shortcut is armed in"
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn a_digit_no_session_holds_reports_that_rather_than_attaching() {
    let (mut app, root, _roots) = numbered_sessions("session-number-missing");

    press(&mut app, '7');
    assert!(app.take_workspace_switch().is_none());
    assert!(
        app.status.contains("no session is numbered 7"),
        "unexpected message: {}",
        app.status
    );
    assert!(app.status_error);
    assert!(app.list.is_some(), "a wrong digit leaves the manager open");
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn the_manager_renumber_action_opens_an_empty_prompt() {
    let (mut app, root, roots) = numbered_sessions("session-number-prompt");

    app.list.as_mut().unwrap().selected = 1;
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.session_action_menu.as_mut().unwrap().selected = 2;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.prompt_kind, PromptKind::SessionNumber);
    assert!(
        app.command.is_empty(),
        "renumber starts ready for one digit"
    );
    assert_eq!(
        app.session_number_target
            .as_ref()
            .map(|target| target.project_root()),
        Some(roots[1].as_path())
    );
    assert!(app.list.is_none(), "the scalar prompt owns its input");
    press(&mut app, '3');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.session_number_target.is_none());
    assert_eq!(app.mode, Mode::Normal);
    assert!(
        app.list.is_some(),
        "accepting Renumber returns to the session manager"
    );
    assert_eq!(
        app.list.as_ref().unwrap().selected,
        1,
        "the session being renumbered remains selected"
    );

    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.session_action_menu.as_mut().unwrap().selected = 2;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.session_number_target.is_none());
    assert!(
        app.list.is_some(),
        "cancelling Renumber also returns to the session manager"
    );
    assert_eq!(app.list.as_ref().unwrap().selected, 1);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn the_session_manager_initially_selects_the_current_session() {
    let (mut app, root, roots) = numbered_sessions("session-current-selection");
    app.project_root = roots[1].clone();
    open_session_manager_for_refresh(&mut app);

    app.rebuild_workspace_picker();

    assert_eq!(
        app.list.as_ref().unwrap().selected,
        1,
        "the initial row follows the current workspace instead of the first row"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn a_session_number_answer_accepts_one_to_nine_and_an_empty_clearing() {
    assert_eq!(parse_session_number("3"), Ok(Some(3)));
    assert_eq!(parse_session_number(" 9 "), Ok(Some(9)));
    assert_eq!(
        parse_session_number(""),
        Ok(None),
        "empty clears the number"
    );
    assert_eq!(parse_session_number("   "), Ok(None));
    assert!(parse_session_number("0").is_err());
    assert!(parse_session_number("10").is_err());
    assert!(parse_session_number("one").is_err());
}

#[cfg(unix)]
#[test]
fn workspace_actions_match_the_selected_session_state() {
    let root = temporary("workspace-actions");
    let current = root.join("current");
    let stopped = root.join("stopped");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&stopped).unwrap();
    let current = current.canonicalize().unwrap();
    let stopped = stopped.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &current,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_generation = 9;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 9,
        result: Ok(vec![
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("current".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: current,
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(true),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "bbbbbbbbbbbbbbbb".to_owned(),
                name: Some("archive".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: stopped.clone(),
                running: false,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(false),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
        ]),
    });

    // A running row can be stopped but not forgotten.
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.session_action_menu.as_ref().unwrap().actions,
        vec![
            SessionAction::Open,
            SessionAction::Rename,
            SessionAction::Number,
            SessionAction::Close,
            SessionAction::ForceClose,
            SessionAction::OpenDirectory,
            SessionAction::Destinations,
            SessionAction::Worktrees,
        ]
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);

    // A stopped row can be forgotten but neither closed nor force closed, and
    // holds no digit to renumber.
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.session_action_menu.as_ref().unwrap().actions,
        vec![
            SessionAction::Open,
            SessionAction::Rename,
            SessionAction::Forget,
            SessionAction::OpenDirectory,
            SessionAction::Worktrees,
        ]
    );
    let labels = app
        .overlay_snapshots()
        .iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::BufferActions)
        .map(|overlay| {
            overlay
                .rows
                .iter()
                .map(|row| row.label.clone())
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(
        labels,
        vec![
            "Open",
            "Rename",
            "Forget",
            "Manager",
            "Open directory…",
            "Git worktrees"
        ]
    );

    // Forget asks to forget rather than to stop, and the picker stays open.
    let (service, _requests) = WorkspaceServiceHandle::idle_for_test();
    app.attach_workspace_service(service);
    app.session_action_menu.as_mut().unwrap().selected = 2;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.take_workspace_switch().is_none());
    assert!(app.list.is_some());
    assert_eq!(app.workspace_generation, 10);

    app.apply_workspace_event(WorkspaceEvent::Forgotten {
        generation: 10,
        path: stopped.clone(),
        result: Ok(true),
    });
    assert!(app.session_action_menu.is_none());

    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.session_action_menu.as_mut().unwrap().selected = 1;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.prompt_kind, PromptKind::SessionRename);
    assert_eq!(app.command, "archive");
    assert_eq!(
        app.session_rename_target
            .as_ref()
            .map(|target| target.project_root()),
        Some(stopped.as_path())
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.session_rename_target.is_none());
    fs::remove_dir_all(root).unwrap();
}

/// The menu's action list is fixed when it opens, but a refresh can change
/// the row underneath it, so Enter re-reads the live state before acting.
/// Force close additionally takes two presses.
#[cfg(unix)]
#[test]
fn session_actions_confirm_force_close_and_recheck_state_at_enter() {
    let root = temporary("workspace-action-state");
    let current = root.join("current");
    let stopped = root.join("stopped");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&stopped).unwrap();
    let current = current.canonicalize().unwrap();
    let stopped = stopped.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &current,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();

    // An isolated project has no session service, so a request that gets
    // past the state guards fails with that error rather than being
    // served. That is what separates "the guard refused" from "the guard
    // let it through".
    let rows = |running: bool| {
        vec![
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("current".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: current.clone(),
                running,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(true),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
            WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                id: "bbbbbbbbbbbbbbbb".to_owned(),
                name: Some("archive".to_owned()),
                number: None,
                last_active_unix_seconds: None,
                project_root: stopped.clone(),
                running: !running,
                incompatible_protocol: None,
                unsaved_buffers: Some(0),
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: Some(false),
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            },
        ]
    };
    let refresh = |app: &mut App, running: bool| {
        app.workspace_generation = app.workspace_generation.wrapping_add(1).max(1);
        let generation = app.workspace_generation;
        app.apply_workspace_event(WorkspaceEvent::Refreshed {
            generation,
            result: Ok(rows(running)),
        });
    };

    open_session_manager_for_refresh(&mut app);
    refresh(&mut app, true);
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.session_action_menu.as_ref().unwrap().actions[4],
        SessionAction::ForceClose
    );

    // The first Enter only arms the confirmation and keeps the menu open.
    app.session_action_menu.as_mut().unwrap().selected = 4;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    assert!(!app.status_error);
    assert!(
        app.status.contains("press Enter again to confirm"),
        "{}",
        app.status
    );

    // Moving in either direction disarms it, so the confirmation is never
    // inherited by whatever action the selection lands on.
    key(&mut app, KeyCode::Up, Modifiers::NONE);
    assert!(!app.session_action_menu.as_ref().unwrap().force_armed);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    assert!(!app.session_action_menu.as_ref().unwrap().force_armed);

    // Arming again and confirming reaches the request itself.
    key(&mut app, KeyCode::Up, Modifiers::NONE);
    assert_eq!(
        app.session_action_menu.as_ref().unwrap().selected_action(),
        Some(SessionAction::ForceClose)
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    // Not while the key that armed it is still down.
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    assert!(!app.status_error);
    assert!(app.status.contains("press Enter again to confirm"));
    assert_eq!(
        app.displayed_status_message(),
        "confirming needs a new key press"
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.status_error);
    assert_eq!(app.status, "session service is unavailable");
    app.status_error = false;
    app.status.clear();
    app.session_action_menu.as_mut().unwrap().force_armed = true;
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::plain(KeyCode::Enter))]);
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);
    assert_eq!(app.status, "session service is unavailable");

    // A refresh can stop the row while its menu is open. The menu still
    // lists Close, but Enter reads the row as it is now and refuses.
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.session_action_menu.as_ref().unwrap().actions[3],
        SessionAction::Close
    );
    app.session_action_menu.as_mut().unwrap().selected = 3;
    refresh(&mut app, false);
    assert!(app.session_action_menu.is_some());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.status, "this session is already stopped");

    // Renumber is guarded the same way, so a row cannot regain a number after
    // it stops while its old running-row menu remains open.
    app.session_action_menu.as_mut().unwrap().selected = 2;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.status, "this session is already stopped");
    assert_ne!(app.prompt_kind, PromptKind::SessionNumber);
    assert!(app.session_number_target.is_none());

    // Force close is refused the same way, and never arms for a row that
    // is no longer running.
    app.session_action_menu.as_mut().unwrap().selected = 4;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(!app.session_action_menu.as_ref().unwrap().force_armed);
    assert_eq!(app.status, "this session is already stopped");

    // The mirror image: a stopped row's menu offers Forget, but a refresh
    // starts the session before Enter lands.
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.session_action_menu.as_ref().unwrap().actions[2],
        SessionAction::Forget
    );
    app.session_action_menu.as_mut().unwrap().selected = 2;
    refresh(&mut app, true);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.status, "stop this session before forgetting it");

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn workspace_switch_requests_are_platform_guarded_persistent_and_preserve_dirty_hosts() {
    let root = temporary("workspace-switch-scratch");
    let current = root.join("current");
    let destination = root.join("destination");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&destination).unwrap();
    let current = current.canonicalize().unwrap();
    let destination = destination.canonicalize().unwrap();
    let file = current.join("note.txt");
    fs::write(&file, "saved\n").unwrap();
    let mut app = App::new_in_isolated_project(
        &current,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();

    // Standalone mode never leaves its in-process host, regardless of
    // whether the only edit is in the scratchpad.
    seed(&mut app, "a note to self");
    assert!(app.buffers[0].dirty);
    assert!(!app.request_workspace_switch_for_platform(destination.clone(), false));
    assert!(app.take_workspace_switch().is_none());
    assert_eq!(
        app.status,
        crate::service_health::PERSISTENT_SESSION_UNSUPPORTED_REASON
    );
    assert!(!app.request_workspace_switch_for_platform(destination.clone(), true));
    assert!(app.take_workspace_switch().is_none());
    assert!(app.status.contains("needs mux mode"));

    app.open_file(file).unwrap();
    let buffer = app.active().buffer;
    app.buffers[buffer].apply(&Transaction::insert(0, "unsaved "));
    app.enable_persistent_session();
    assert!(app.request_workspace_switch_for_platform(destination.clone(), true));
    assert_eq!(
        app.take_workspace_switch()
            .map(|request| switch_target_path(&request).to_path_buf()),
        Some(destination)
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn workspace_lifecycle_events_keep_generation_gates_and_distinct_failures() {
    let path = PathBuf::from("/workspace/topic");
    let mut app = App::new(Config::default(), None).unwrap();
    app.workspace_generation = 7;
    let status_before_stale = (app.status.clone(), app.status_error);

    app.apply_workspace_event(WorkspaceEvent::Stopped {
        generation: 6,
        selector: path.clone(),
        selection: None,
        result: Err("stale stop".to_owned()),
    });
    assert_eq!((app.status.clone(), app.status_error), status_before_stale);

    let forgotten = crate::workspace::WorkspaceSelection::project_only(path.clone());
    for (event, expected) in [
        (
            WorkspaceEvent::Stopped {
                generation: 7,
                selector: path.clone(),
                selection: None,
                result: Err("stop refused".to_owned()),
            },
            "stop refused",
        ),
        (
            WorkspaceEvent::Forgotten {
                generation: 7,
                path: path.clone(),
                result: Err("forget refused".to_owned()),
            },
            "forget refused",
        ),
        (
            WorkspaceEvent::Renamed {
                generation: 7,
                path: path.clone(),
                selection: None,
                name: "topic".to_owned(),
                result: Err("rename refused".to_owned()),
            },
            "rename refused",
        ),
        (
            WorkspaceEvent::Numbered {
                generation: 7,
                path: path.clone(),
                selection: None,
                number: Some(2),
                result: Err("number refused".to_owned()),
            },
            "number refused",
        ),
    ] {
        app.workspace_pending_forget = Some((7, forgotten.clone()));
        app.apply_workspace_event(event);
        assert!(app.status_error, "{}", app.status);
        assert_eq!(app.status, expected);
    }

    app.workspace_pending_forget = Some((7, forgotten));
    app.apply_workspace_event(WorkspaceEvent::Forgotten {
        generation: 7,
        path: path.clone(),
        result: Ok(false),
    });
    assert!(!app.status_error);
    assert!(app.status.contains("was not in the recent list"));

    app.workspace_preview_generation = 9;
    let selection = crate::workspace::WorkspaceSelection::project_only(path.clone());
    app.workspace_preview_target = Some(selection.clone());
    let status_before_preview = (app.status.clone(), app.status_error);
    app.apply_workspace_event(WorkspaceEvent::Previewed {
        generation: 8,
        selection: selection.clone(),
        path: path.clone(),
        result: Err("stale preview".to_owned()),
    });
    assert_eq!(app.workspace_preview_target.as_ref(), Some(&selection));
    assert_eq!(
        (app.status.clone(), app.status_error),
        status_before_preview
    );
}

#[test]
#[cfg(not(windows))]
fn worktree_shift_d_confirms_cancels_and_removes_only_the_typed_path() {
    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("general-worktree-remove");
    let current = root.join("current");
    let linked = root.join("linked");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&linked).unwrap();
    let current = current.canonicalize().unwrap();
    let linked = linked.canonicalize().unwrap();
    let worktree = |path: PathBuf, branch: &str| Worktree {
        path,
        head: Some("0123456789abcdef".to_owned()),
        branch: Some(format!("refs/heads/{branch}")),
        detached: false,
        bare: false,
        locked: None,
        prunable: None,
        missing: false,
        common_dir: root.join("common"),
    };
    let rows = vec![
        worktree(current.clone(), "main"),
        worktree(linked.clone(), "feature"),
    ];
    let provider = Rc::new(
        MemoryGitProvider::new(Repository::new(&current))
            .with_branches(&["feature", "main"], "main")
            .with_branch_checkout("main", current.clone())
            .with_branch_checkout("feature", linked.clone())
            .with_worktrees(rows.clone()),
    );
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&current, ports).unwrap();
    app.open_git_worktrees_result(rows, true);
    let offset = app.active_buffer().line_to_offset(1);
    app.active_mut().replace_selection(Selection::point(offset));

    context_action(&mut app, 'D');
    assert_eq!(
        app.git_worktree_removal
            .as_ref()
            .map(|confirmation| confirmation.plan.path.as_path()),
        Some(linked.as_path())
    );
    assert!(app.status.contains(&crate::git::display_path(&linked)));
    assert!(app.status.contains("Branch feature will remain"));
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(provider.removed_worktrees().is_empty());
    assert!(linked.exists());

    context_action(&mut app, 'D');
    app.status("unrelated service feedback");
    let overlay = confirmation_snapshot(&app);
    assert_eq!(overlay.title, "Remove worktree");
    assert_eq!(overlay.actions[0].label, "remove worktree");
    let question = overlay
        .message
        .expect("worktree removal keeps its own confirmation question");
    assert!(question.contains(&crate::git::display_path(&linked)));
    assert!(question.contains("Branch feature will remain"));
    assert!(!question.contains("unrelated service feedback"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(provider.removed_worktrees(), vec![linked.clone()]);
    assert!(
        provider
            .branches(&Repository::new(&current))
            .unwrap()
            .iter()
            .any(|branch| branch.name == "feature")
    );
    assert!(
        !app.active_buffer()
            .to_string()
            .contains(&crate::git::display_path(&linked))
    );
    assert!(app.status.contains("no branch was deleted"));

    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn worktree_control_path_is_one_safe_row_and_confirmation_with_typed_identity() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    use crate::git::{MemoryGitProvider, Repository};

    let root = temporary("general-worktree-remove-control-path");
    let current = root.join("current");
    fs::create_dir_all(&current).unwrap();
    let current = current.canonicalize().unwrap();
    // macOS rejects non-UTF-8 path components with EILSEQ. It still covers
    // every control-character escape here; Linux additionally covers the
    // lossy rendering of an otherwise valid raw filename byte.
    let linked_name = if cfg!(target_os = "macos") {
        b"linked-\n-\t-\\-\x1b".to_vec()
    } else {
        b"linked-\n-\t-\\-\x1b-\xff".to_vec()
    };
    let linked = root.join(OsString::from_vec(linked_name));
    fs::create_dir_all(&linked).unwrap();
    let linked = linked.canonicalize().unwrap();
    let row = |path: PathBuf, branch: &str| Worktree {
        path,
        head: Some("0123456789abcdef".to_owned()),
        branch: Some(format!("refs/heads/{branch}")),
        detached: false,
        bare: false,
        locked: None,
        prunable: None,
        missing: false,
        common_dir: root.join("common"),
    };
    let rows = vec![row(current.clone(), "main"), row(linked.clone(), "feature")];
    let provider =
        Rc::new(MemoryGitProvider::new(Repository::new(&current)).with_worktrees(rows.clone()));
    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(Rc::clone(&provider)));
    let mut app = App::new_in_isolated_project(&current, ports).unwrap();
    app.open_git_worktrees_result(rows, true);
    let text = app.active_buffer().to_string();
    let display = crate::git::display_path(&linked);
    #[cfg(target_os = "macos")]
    let expected_suffix = "linked-\\n-\\t-\\-\\u{1b}";
    #[cfg(not(target_os = "macos"))]
    let expected_suffix = "linked-\\n-\\t-\\-\\u{1b}-�";
    assert!(display.ends_with(expected_suffix), "{display:?}");
    assert_eq!(text.lines().count(), 2, "{text:?}");
    assert!(text.contains("\\n"), "{text:?}");
    assert!(text.contains("\\t"), "{text:?}");
    assert!(text.contains("\\u{1b}"), "{text:?}");
    let offset = app.active_buffer().line_to_offset(1);
    app.active_mut().replace_selection(Selection::point(offset));

    context_action(&mut app, 'D');
    let confirmation = app.git_worktree_removal.as_ref().unwrap();
    assert_eq!(confirmation.plan.path, linked);
    let question = confirmation.message("Enter", "Escape");
    assert!(
        question
            .chars()
            .all(|character| character == '\n' || !character.is_control())
    );
    assert_eq!(question.lines().count(), 4);
    assert!(question.contains("\\n"));
    assert!(question.contains("\\t"));
    assert!(question.contains("\\u{1b}"));
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.status.chars().all(|character| !character.is_control()));
    assert!(app.status.contains("\\n"));
    assert!(provider.removed_worktrees().is_empty());

    context_action(&mut app, 'D');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(provider.removed_worktrees(), vec![linked]);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn worktree_removal_refuses_current_locked_bare_and_unavailable_rows_before_confirmation() {
    let root = temporary("general-worktree-remove-refusals");
    let current = root.join("current");
    let linked = root.join("linked");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&linked).unwrap();
    let current = current.canonicalize().unwrap();
    let linked = linked.canonicalize().unwrap();
    let row = |path: PathBuf| Worktree {
        path,
        head: Some("0123456789abcdef".to_owned()),
        branch: Some("refs/heads/feature".to_owned()),
        detached: false,
        bare: false,
        locked: None,
        prunable: None,
        missing: false,
        common_dir: root.join("common"),
    };
    let mut locked = row(linked.clone());
    locked.locked = Some("maintenance".to_owned());
    let mut bare = row(root.join("bare"));
    bare.bare = true;
    let mut missing = row(root.join("missing"));
    missing.missing = true;
    let mut app = App::new_in_isolated_project(
        &current,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.open_git_worktrees_result(vec![row(current), locked, bare, missing], true);
    for (line, expected) in [
        (0, "workspace is using"),
        (1, "locked"),
        (2, "bare"),
        (3, "unavailable"),
    ] {
        let offset = app.active_buffer().line_to_offset(line);
        app.active_mut().replace_selection(Selection::point(offset));
        app.remove_selected_worktree();
        assert!(
            app.status_error && app.status.contains(expected),
            "{}",
            app.status
        );
        assert!(app.git_worktree_removal.is_none());
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
fn navigation_row(path: PathBuf, running: bool, number: Option<u8>) -> WorkspaceRow {
    WorkspaceRow {
        publication_key: None,
        unread_terminals: None,
        terminal_bell: None,
        id: crate::workspace::workspace_id(&path),
        name: None,
        number,
        last_active_unix_seconds: None,
        project_root: path,
        running,
        incompatible_protocol: None,
        unsaved_buffers: None,
        open_buffers: None,
        pending_wait_requests: None,
        plugin_jobs: None,
        activity_leases: None,
        activities: Vec::new(),
        live_terminals: None,
        terminal_sessions: None,
        terminal_line_activity_unix_seconds: None,
        interactive_attached: Some(false),
        git: None,
        attachment: None,
        missing_directory: false,
    }
}

#[cfg(unix)]
fn distinct_publication_row(path: PathBuf, name: &str, tag: &[u8]) -> WorkspaceRow {
    let mut row = navigation_row(path, true, None);
    row.name = Some(name.to_owned());
    row.publication_key = Some(crate::workspace::PublicationKey::for_test(tag));
    row
}

#[cfg(unix)]
#[test]
fn selected_switch_request_keeps_the_key_for_same_project_rows() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let project = temporary("typed-switch-same-project");
    let first = distinct_publication_row(project.clone(), "first", b"switch-first");
    let second = distinct_publication_row(project, "second", b"switch-second");
    let expected = second.selection();
    app.workspace_rows = vec![first, second];
    assert!(app.request_selected_workspace_switch(expected.clone()));

    let request = app.take_workspace_switch().unwrap();
    assert_eq!(request.target, WorkspaceSwitchTarget::Selected(expected));
}

#[cfg(unix)]
#[test]
fn same_project_rows_keep_distinct_poll_selection_and_preview_completions() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let project = temporary("distinct-session-rows");
    let first = distinct_publication_row(project.clone(), "first", b"first");
    let second = distinct_publication_row(project.clone(), "second", b"second");
    let first_selection = first.selection();
    let second_selection = second.selection();
    open_session_manager_for_refresh(&mut app);
    app.workspace_generation = 1;
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![first.clone(), second.clone()]),
    });
    app.list.as_mut().unwrap().selected = 1;
    app.apply_workspace_event(WorkspaceEvent::Polled {
        result: Ok(vec![second, first]),
    });
    assert_eq!(
        app.selected_workspace_selection(),
        Some(second_selection.clone())
    );
    assert_eq!(app.list.as_ref().unwrap().selected, 0);

    app.workspace_previews.clear();
    app.workspace_preview_generation = 7;
    app.workspace_preview_target = Some(first_selection.clone());
    app.apply_workspace_event(WorkspaceEvent::Previewed {
        generation: 7,
        path: project.clone(),
        selection: second_selection.clone(),
        result: Err("wrong publication".to_owned()),
    });
    assert_eq!(app.workspace_preview_target, Some(first_selection.clone()));
    assert!(!app.workspace_previews.contains_key(&second_selection));
    app.apply_workspace_event(WorkspaceEvent::Previewed {
        generation: 7,
        path: project,
        selection: first_selection.clone(),
        result: Err("first publication".to_owned()),
    });
    assert_eq!(app.workspace_preview_target, None);
    assert_eq!(
        app.workspace_previews.get(&first_selection),
        Some(&Err("first publication".to_owned()))
    );
    assert!(!app.workspace_previews.contains_key(&second_selection));
    let replacement = distinct_publication_row(
        first_selection.project_root().to_path_buf(),
        "replacement",
        b"replacement",
    );
    app.apply_workspace_event(WorkspaceEvent::Polled {
        result: Ok(vec![replacement]),
    });
    assert!(!app.workspace_previews.contains_key(&first_selection));
}

#[cfg(unix)]
#[test]
fn stale_action_menu_and_prompt_refuse_same_project_replacement() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let project = temporary("stale-session-menu");
    let first = distinct_publication_row(project.clone(), "first", b"first-menu");
    let first_selection = first.selection();
    let replacement = distinct_publication_row(project, "replacement", b"replacement-menu");
    open_session_manager_for_refresh(&mut app);
    app.workspace_generation = 1;
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![first.clone()]),
    });
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.session_action_menu.as_mut().unwrap().selected = 4;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    app.apply_workspace_event(WorkspaceEvent::Polled {
        result: Ok(vec![replacement.clone()]),
    });
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.status_error);
    assert!(app.status.contains("selected session changed"));
    assert!(app.session_action_menu.is_none());
    assert!(app.workspace_pending_selection.is_none());
    assert_eq!(app.workspace_generation, 1);

    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![first]),
    });
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.session_action_menu.as_mut().unwrap().selected = 1;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.prompt_kind, PromptKind::SessionRename);
    assert_eq!(app.session_rename_target.as_ref(), Some(&first_selection));
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![replacement]),
    });
    app.command = "renamed".to_owned();
    app.command_cursor = app.command.chars().count();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.status_error);
    assert!(app.status.contains("selected session changed"));
    assert!(app.workspace_pending_selection.is_none());
}

#[cfg(unix)]
#[test]
fn selected_open_and_number_prompt_never_retarget_same_project_replacement() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let project = temporary("stale-session-open-number");
    let first = distinct_publication_row(project.clone(), "first", b"first-open");
    let first_selection = first.selection();
    let replacement = distinct_publication_row(project, "replacement", b"replacement-open");
    open_session_manager_for_refresh(&mut app);
    app.workspace_generation = 1;
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![first.clone()]),
    });
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.apply_workspace_event(WorkspaceEvent::Polled {
        result: Ok(vec![replacement.clone()]),
    });
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.status.contains("selected session changed"));
    assert!(app.take_workspace_switch().is_none());

    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![first]),
    });
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.session_action_menu.as_mut().unwrap().selected = 2;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.prompt_kind, PromptKind::SessionNumber);
    assert_eq!(app.session_number_target.as_ref(), Some(&first_selection));
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 1,
        result: Ok(vec![replacement]),
    });
    app.command = "3".to_owned();
    app.command_cursor = 1;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.status.contains("selected session changed"));
    assert!(app.workspace_pending_selection.is_none());
    assert!(app.workspace_preview_target.is_none());
}

#[cfg(unix)]
#[test]
fn selected_inventory_and_completions_require_full_unique_identity() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let project = temporary("selected-inventory-identity");
    let first = distinct_publication_row(project.clone(), "first", b"inventory-first");
    let second = distinct_publication_row(project.clone(), "second", b"inventory-second");
    let first_selection = first.selection();
    let second_selection = second.selection();
    app.workspace_rows = vec![first.clone(), first.clone()];
    open_session_manager_for_refresh(&mut app);
    app.rebuild_workspace_picker();
    app.open_session_inventory();
    assert!(app.status.contains("duplicate selection identity"));
    assert!(!app.session_inventory_open());
    assert!(app.list.is_some());

    app.workspace_rows = vec![first, second];
    app.rebuild_workspace_picker();
    app.open_session_inventory();
    let (generation, selection) = app.session_inventory_request().unwrap();
    assert_eq!(selection, &first_selection);
    app.apply_workspace_event(WorkspaceEvent::Inventory {
        generation,
        path: project.clone(),
        selection: second_selection.clone(),
        result: Err("wrong publication".to_owned()),
    });
    assert_ne!(
        app.list.as_ref().unwrap().selected_item().unwrap().label,
        "wrong publication"
    );
    app.apply_workspace_event(WorkspaceEvent::Inventory {
        generation,
        path: project.clone(),
        selection: first_selection.clone(),
        result: Err("correct publication".to_owned()),
    });
    assert_eq!(
        app.list.as_ref().unwrap().selected_item().unwrap().label,
        "correct publication"
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(
        app.selected_workspace_selection(),
        Some(first_selection.clone())
    );

    app.workspace_pending_selection = Some((8, first_selection.clone()));
    app.workspace_generation = 9;
    app.apply_workspace_event(WorkspaceEvent::Polled {
        result: Ok(vec![distinct_publication_row(
            project.clone(),
            "second",
            b"inventory-second",
        )]),
    });
    app.apply_workspace_event(WorkspaceEvent::Stopped {
        generation: 8,
        selector: project.clone(),
        selection: Some(second_selection),
        result: Err("wrong completion".to_owned()),
    });
    assert_eq!(
        app.workspace_pending_selection,
        Some((8, first_selection.clone()))
    );
    app.apply_workspace_event(WorkspaceEvent::Stopped {
        generation: 8,
        selector: project,
        selection: Some(first_selection),
        result: Err("original publication refused".to_owned()),
    });
    assert!(app.workspace_pending_selection.is_none());
    assert_eq!(app.status, "original publication refused");
}

#[cfg(unix)]
#[test]
fn session_navigation_cycles_running_catalog_order_and_never_starts_history() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let current = app.project_root.clone();
    let unnumbered = temporary("navigation-unnumbered");
    app.workspace_rows = vec![
        navigation_row(current.clone(), true, Some(1)),
        navigation_row(temporary("navigation-stopped"), false, None),
        navigation_row(unnumbered.clone(), true, None),
    ];
    app.cycle_persistent_session(true);
    let request = app.take_workspace_switch().unwrap();
    assert_eq!(switch_target_path(&request), unnumbered);
    assert!(request.running_only);
    app.cycle_persistent_session(false);
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        unnumbered
    );
    app.workspace_rows.truncate(1);
    app.cycle_persistent_session(true);
    assert!(app.take_workspace_switch().is_none());
    app.previous_persistent_session();
    let request = app.take_workspace_switch().unwrap();
    assert_eq!(request.target, WorkspaceSwitchTarget::Previous);
    assert!(request.running_only);
}

#[cfg(unix)]
#[test]
fn session_strip_visibility_and_unknown_health_preserve_running_identity() {
    use crate::config::SessionStripVisibility;
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    assert!(app.session_strip_snapshot().is_none());
    app.config.workspace.session_strip = SessionStripVisibility::Always;
    assert!(app.session_strip_snapshot().unwrap().entries[0].current);
    app.workspace_rows = vec![
        navigation_row(app.project_root.clone(), true, Some(2)),
        navigation_row(temporary("strip-other"), true, None),
        navigation_row(temporary("strip-stopped"), false, None),
    ];
    app.config.workspace.session_strip = SessionStripVisibility::Auto;
    assert_eq!(app.session_strip_snapshot().unwrap().entries.len(), 2);
    app.apply_workspace_event(WorkspaceEvent::Observed {
        result: Err("timeout".to_owned()),
    });
    let strip = app.session_strip_snapshot().unwrap();
    assert_eq!(strip.entries.len(), 2);
    assert!(strip.entries.iter().all(|entry| entry.health_unknown));
    for view in [
        MaximizedView::Zen,
        MaximizedView::ZenLeft,
        MaximizedView::ZenRight,
    ] {
        app.maximized = Some(MaximizedPane {
            pane: app.active_pane,
            view,
        });
        assert!(app.session_strip_snapshot().is_none(), "{view:?}");
    }
    // Fullscreen keeps the pane's ordinary surroundings, the strip included.
    app.maximized = Some(MaximizedPane {
        pane: app.active_pane,
        view: MaximizedView::Fullscreen,
    });
    assert!(app.session_strip_snapshot().is_some());
    app.maximized = None;
    app.config.workspace.session_strip = SessionStripVisibility::Hidden;
    assert!(app.session_strip_snapshot().is_none());
}

#[cfg(unix)]
#[test]
fn session_directory_chooser_opens_exact_empty_directory_and_cancel_preserves_insert() {
    let root = temporary("session-chooser");
    let child = root.join("empty");
    fs::create_dir_all(&child).unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.mode = Mode::Insert;
    app.open_session_directory_chooser();
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.take_workspace_switch().is_none());
    app.open_session_directory_chooser();
    for character in "empty".chars() {
        press(&mut app, character);
    }
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert!(app.list.as_ref().unwrap().title.contains("empty"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        child
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_directory_chooser_matches_beyond_the_result_limit() {
    let root = temporary("chooser-large-directory");
    let recent = temporary("chooser-recent-root");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&recent).unwrap();
    for index in 0..300 {
        fs::create_dir(root.join(format!("destination-{index:03}"))).unwrap();
    }
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.workspace_rows = vec![navigation_row(recent.clone(), true, Some(1))];
    app.open_session_directory_chooser();
    // Filesystem enumeration order need not follow the directory names.
    let name = app
        .path_listings
        .borrow_mut()
        .read(&root)
        .unwrap()
        .iter()
        .filter(|entry| entry.is_directory)
        .nth(299)
        .unwrap()
        .name
        .clone();
    let picker = app.list.as_ref().unwrap();
    assert_eq!(picker.visible_indices().len(), 259);
    assert!(
        picker
            .items
            .iter()
            .any(|item| item.detail == recent.display().to_string())
    );
    assert!(
        !picker
            .items
            .iter()
            .any(|item| item.label == format!("{name}/"))
    );
    for character in "destination-".chars() {
        press(&mut app, character);
    }
    assert_eq!(app.list.as_ref().unwrap().visible_indices().len(), 256);
    for character in name.strip_prefix("destination-").unwrap().chars() {
        press(&mut app, character);
    }
    assert_eq!(
        app.list.as_ref().unwrap().selected_item().unwrap().label,
        format!("{name}/")
    );
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.list.as_ref().unwrap().selected_item().unwrap().label,
        "Open this directory"
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        root.join(name)
    );
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(recent).unwrap();
}

#[cfg(unix)]
#[test]
fn session_inventory_ignores_late_replies_and_carries_resource_identity() {
    use crate::protocol::{OpenDestination as WireDestination, OpenDestinationEntry};
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let target = temporary("inventory-target");
    app.workspace_rows = vec![navigation_row(target.clone(), true, Some(1))];
    open_session_manager_for_refresh(&mut app);
    app.rebuild_workspace_picker();
    app.open_session_inventory();
    app.apply_workspace_event(WorkspaceEvent::Inventory {
        generation: 1,
        path: target.clone(),
        selection: crate::workspace::WorkspaceSelection::project_only(target.clone()),
        result: Ok(crate::workspace::DestinationInventory {
            incarnation: "a".repeat(64),
            entries: vec![OpenDestinationEntry {
                destination: WireDestination::Buffer(42),
                label: "notes".to_owned(),
                detail: "modified".to_owned(),
            }],
            truncated: false,
        }),
    });
    assert_eq!(
        app.list.as_ref().unwrap().selected_item().unwrap().label,
        "notes"
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let request = app.take_workspace_switch().unwrap();
    assert_eq!(switch_target_path(&request), target);
    assert!(request.running_only);
    assert_eq!(
        request.visit.unwrap().destination,
        OpenDestination::Buffer(41)
    );
    app.apply_workspace_event(WorkspaceEvent::Inventory {
        generation: 1,
        selection: crate::workspace::WorkspaceSelection::project_only(target.clone()),
        path: target,
        result: Err("late reply".to_owned()),
    });
    assert!(app.list.is_none());
}

#[cfg(unix)]
#[test]
fn session_inventory_stopped_is_explicit_and_escape_restores_manager() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    app.workspace_rows = vec![navigation_row(temporary("inventory-stopped"), false, None)];
    open_session_manager_for_refresh(&mut app);
    app.rebuild_workspace_picker();
    app.open_session_inventory();
    assert!(
        app.list.as_ref().unwrap().items[0]
            .label
            .contains("stopped")
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.list.as_ref().unwrap().title.starts_with("Sessions"));
    assert!(app.take_workspace_switch().is_none());
}

#[cfg(unix)]
#[test]
fn session_directory_background_roots_preserve_selected_path() {
    let root = temporary("chooser-preserve-selection");
    let child = root.join("child");
    fs::create_dir_all(&child).unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.open_session_directory_chooser();
    let picker = app.list.as_mut().unwrap();
    picker.selected = picker
        .items
        .iter()
        .position(|item| item.label == "child/")
        .unwrap();
    app.apply_workspace_event(WorkspaceEvent::DirectoryWorktrees {
        generation: 1,
        result: Ok(vec![temporary("other-worktree")]),
    });
    assert_eq!(
        app.list.as_ref().unwrap().selected_item().unwrap().label,
        "child/"
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        child
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_directory_paste_uses_path_completion_state() {
    let root = temporary("chooser-paste");
    let child = root.join("child");
    fs::create_dir_all(&child).unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    app.open_session_directory_chooser();
    app.handle_input(InputEvent::Text(format!("{}/", child.display())))
        .unwrap();
    assert!(
        app.list
            .as_ref()
            .unwrap()
            .title
            .contains(&child.display().to_string())
    );
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        child
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_directory_home_path_preserves_literal_backslash_filename() {
    let root = temporary("chooser-home-backslash");
    // This Unix-only regression deliberately starts a filename with a literal
    // backslash; it is not a Unix separator. Clippy checks both platforms.
    #[allow(clippy::join_absolute_paths)]
    let child = root.join("\\literal");
    fs::create_dir_all(&child).unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.home_directory = Some(root.clone());
    app.enable_persistent_session();
    app.open_session_directory_chooser();
    app.handle_input(InputEvent::Text("~/\\literal/".to_owned()))
        .unwrap();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        child
    );
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_inventory_back_restores_session_identity_after_catalog_reorder() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let first = temporary("inventory-back-first");
    let selected = temporary("inventory-back-selected");
    app.workspace_rows = vec![
        navigation_row(first.clone(), true, Some(1)),
        navigation_row(selected.clone(), true, Some(2)),
    ];
    open_session_manager_for_refresh(&mut app);
    app.rebuild_workspace_picker();
    app.list.as_mut().unwrap().selected = 1;
    app.open_session_inventory();
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: app.workspace_generation,
        result: Ok(vec![
            navigation_row(selected, true, Some(1)),
            navigation_row(first, true, Some(2)),
        ]),
    });
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(matches!(
        app.selected_list_action(),
        Some(ListAction::Workspace(0))
    ));
    assert_eq!(app.list.as_ref().unwrap().selected, 0);
}

#[cfg(unix)]
fn clickable_session_strip() -> (App, FrameGeometry, PointerEvent) {
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    app.workspace_rows = vec![
        navigation_row(app.project_root.clone(), true, Some(1)),
        navigation_row(temporary("strip-stopped"), false, Some(2)),
        navigation_row(temporary("strip-click-target"), true, None),
    ];
    app.workspace_rows[0].name = Some("home".to_owned());
    app.workspace_rows[2].name = Some("界e\u{301}".to_owned());
    let geometry = FrameGeometry {
        screen: Rect {
            x: 3,
            y: 2,
            width: 40,
            height: 10,
        },
        editor: Rect {
            x: 3,
            y: 2,
            width: 40,
            height: 8,
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let click = PointerEvent {
        kind: PointerEventKind::Down(PointerButton::Left),
        column: 15,
        row: 2,
        modifiers: Modifiers::NONE,
    };
    (app, geometry, click)
}

#[cfg(unix)]
#[test]
fn session_strip_click_selects_visible_identity_in_all_editing_modes() {
    let (mut app, geometry, click) = clickable_session_strip();
    let target = app.workspace_rows[2].project_root.clone();
    app.workspace_rows[2].publication_key = Some(crate::workspace::PublicationKey::for_test(
        b"strip-original",
    ));
    let target_selection = app.workspace_rows[2].selection();
    let view = app.prepare_view(geometry);
    let selection = app.active().selection.clone();
    // " 1 home · " takes 10 cells. Every cell of " 界é · ",
    // including both cells of 界, belongs to the unnumbered running host.
    for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
        app.mode = mode;
        for column in 13..20 {
            app.handle_pointer(PointerEvent { column, ..click }, &view)
                .unwrap();
            let request = app.take_workspace_switch().unwrap();
            assert_eq!(switch_target_path(&request), target);
            assert_eq!(
                request.target,
                WorkspaceSwitchTarget::Selected(target_selection.clone())
            );
            assert!(request.running_only);
            assert_eq!(app.mode, mode);
            assert_eq!(app.active().selection, selection);
            assert!(app.pointer_drag.is_none());
        }
    }
    // A catalog refresh after preparation must not retarget the visible label.
    app.workspace_rows[2] =
        distinct_publication_row(target.clone(), "replacement", b"strip-replacement");
    app.handle_pointer(click, &view).unwrap();
    assert_eq!(
        app.take_workspace_switch().unwrap().target,
        WorkspaceSwitchTarget::Selected(target_selection)
    );
    assert_eq!(
        app.snapshot(&view).session_strip.unwrap().entries[1].name,
        "界e\u{301}"
    );
}

#[cfg(unix)]
#[test]
fn session_strip_ignores_current_padding_other_buttons_and_owned_input() {
    let (mut app, geometry, click) = clickable_session_strip();
    let view = app.prepare_view(geometry);
    for column in [2, 3, 12, 20, 42, 43] {
        app.handle_pointer(PointerEvent { column, ..click }, &view)
            .unwrap();
        assert!(app.take_workspace_switch().is_none(), "column {column}");
    }
    for kind in [
        PointerEventKind::Down(PointerButton::Right),
        PointerEventKind::Down(PointerButton::Middle),
        PointerEventKind::Up(PointerButton::Left),
        PointerEventKind::Drag(PointerButton::Left),
        PointerEventKind::ScrollUp,
        PointerEventKind::ScrollDown,
        PointerEventKind::Moved,
    ] {
        app.handle_pointer(PointerEvent { kind, ..click }, &view)
            .unwrap();
        assert!(app.take_workspace_switch().is_none());
    }
    app.mode = Mode::Command;
    app.command = "write".to_owned();
    app.handle_pointer(click, &view).unwrap();
    assert!(app.take_workspace_switch().is_none());
    assert_eq!(app.command, "write");
    app.mode = Mode::Normal;
    open_session_manager_for_refresh(&mut app);
    app.handle_pointer(click, &view).unwrap();
    assert!(app.take_workspace_switch().is_none());
    assert!(app.list.is_some());
}

#[cfg(unix)]
#[test]
fn session_strip_overflow_clicks_only_displayed_entries() {
    let (mut app, mut geometry, click) = clickable_session_strip();
    let mut first = navigation_row(temporary("strip-first"), true, None);
    first.name = Some("first".to_owned());
    app.workspace_rows.insert(0, first);
    geometry.editor.width = 20;
    let view = app.prepare_view(geometry);
    // " 1 home ·  界é ·  …1": the leading catalog entry was omitted.
    app.handle_pointer(click, &view).unwrap();
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        app.workspace_rows[3].project_root
    );
    for column in 20..23 {
        app.handle_pointer(PointerEvent { column, ..click }, &view)
            .unwrap();
        assert!(app.take_workspace_switch().is_none());
    }
    for width in [0, 1, 2, 5] {
        geometry.editor.width = width;
        let view = app.prepare_view(geometry);
        for column in 3..24 {
            app.handle_pointer(PointerEvent { column, ..click }, &view)
                .unwrap();
            assert!(app.take_workspace_switch().is_none());
        }
    }
    app.config.workspace.session_strip = crate::config::SessionStripVisibility::Hidden;
    assert!(app.prepare_view(geometry).session_strip.is_none());
    app.config.workspace.session_strip = crate::config::SessionStripVisibility::Always;
    geometry.editor.height = 0;
    assert!(app.prepare_view(geometry).session_strip.is_none());
}

#[cfg(unix)]
#[test]
fn session_strip_host_rejects_clicks_from_frames_with_replaced_identities() {
    use crate::workspace::{HostCommand, HostInputOutcome, WorkspaceHost};
    let (app, geometry, click) = clickable_session_strip();
    let mut host = WorkspaceHost::new(app);
    let first = host.prepare_frame(geometry);
    let target = host.app().workspace_rows[2].project_root.clone();
    // Even identical labels and geometry must not make distinct hosts compatible.
    host.app_mut().workspace_rows[2].project_root = temporary("strip-replaced-host");
    host.prepare_frame(geometry);
    assert_eq!(
        host.execute(HostCommand::Pointer {
            event: click,
            frame: first.id,
            repetitions: 1
        })
        .unwrap(),
        HostInputOutcome::IgnoredStaleFrame
    );
    assert!(host.app_mut().take_workspace_switch().is_none());
    host.app_mut().workspace_rows[2].project_root = target.clone();
    let current = host.prepare_frame(geometry);
    assert_eq!(
        host.execute(HostCommand::Pointer {
            event: click,
            frame: current.id,
            repetitions: 1
        })
        .unwrap(),
        HostInputOutcome::Applied
    );
    let request = host.app_mut().take_workspace_switch().unwrap();
    assert_eq!(switch_target_path(&request), target);
    assert!(request.running_only);
}

#[cfg(unix)]
pub(super) fn legend_session_row(id: &str, name: &str, root: &Path, running: bool) -> WorkspaceRow {
    WorkspaceRow {
        publication_key: None,
        unread_terminals: None,
        terminal_bell: None,
        id: id.to_owned(),
        name: Some(name.to_owned()),
        number: None,
        last_active_unix_seconds: None,
        project_root: root.to_path_buf(),
        running,
        incompatible_protocol: None,
        unsaved_buffers: None,
        pending_wait_requests: None,
        plugin_jobs: None,
        activity_leases: None,
        activities: Vec::new(),
        live_terminals: None,
        terminal_sessions: None,
        terminal_line_activity_unix_seconds: None,
        interactive_attached: None,
        open_buffers: None,
        git: None,
        attachment: None,
        missing_directory: false,
    }
}

/// A session manager over one running and one stopped session, in a project
/// that is not a Git repository.
#[cfg(unix)]
pub(super) fn session_manager_with_running_and_stopped_rows(
    name: &str,
    persistent: bool,
) -> (App, PathBuf) {
    let root = temporary(name);
    let current = root.join("current");
    let stopped = root.join("stopped");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&stopped).unwrap();
    let current = current.canonicalize().unwrap();
    let stopped = stopped.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &current,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    if persistent {
        app.enable_persistent_session();
    }
    app.workspace_generation = 4;
    open_session_manager_for_refresh(&mut app);
    app.apply_workspace_event(WorkspaceEvent::Refreshed {
        generation: 4,
        result: Ok(vec![
            legend_session_row("aaaaaaaaaaaaaaaa", "current", &current, true),
            legend_session_row("bbbbbbbbbbbbbbbb", "archive", &stopped, false),
        ]),
    });
    (app, root)
}

#[cfg(unix)]
fn session_manager_overlay(app: &App) -> crate::snapshot::OverlaySnapshot {
    app.overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.title.starts_with("Sessions"))
        .unwrap()
}

#[cfg(unix)]
fn spelled(actions: &[crate::snapshot::OverlayAction]) -> Vec<String> {
    actions
        .iter()
        .map(|action| format!("{} {}", action.key_hint, action.label))
        .collect()
}

#[cfg(unix)]
#[test]
fn session_manager_legend_names_only_the_keys_that_act_now() {
    let (mut app, root) =
        session_manager_with_running_and_stopped_rows("session-manager-legend", true);

    let overlay = session_manager_overlay(&app);
    assert_eq!(overlay.title, "Sessions");
    assert_eq!(
        spelled(&overlay.actions),
        ["Enter open", "Tab actions", "Esc close"]
    );
    // Not a Git repository, so the worktree chord would only refuse.
    assert_eq!(
        spelled(&overlay.legend),
        [
            "1-9 attach",
            "Ctrl-o open directory…",
            "Ctrl-e destinations",
            "Ctrl-n/Ctrl-p move",
            "Ctrl-d/Ctrl-u page",
            "Home/End first/last",
            "Ctrl-t preview",
            "Delete stop session…",
        ]
    );

    // A stopped row has no destinations to browse.
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    let legend = spelled(&session_manager_overlay(&app).legend);
    assert!(!legend.iter().any(|entry| entry.starts_with("Ctrl-e")));

    // Once anything is typed, a digit is filter text. Delete preserves the filter.
    key(&mut app, KeyCode::Char('c'), Modifiers::NONE);
    let legend = spelled(&session_manager_overlay(&app).legend);
    assert!(!legend.contains(&"1-9 attach".to_owned()));
    assert!(!legend.contains(&"Delete clear filter".to_owned()));
    key(&mut app, KeyCode::Delete, Modifiers::NONE);
    assert_eq!(app.list.as_ref().unwrap().filter, "c");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert!(app.list.as_ref().unwrap().filter.is_empty());
    assert!(spelled(&session_manager_overlay(&app).legend).contains(&"1-9 attach".to_owned()));

    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn standalone_session_manager_legend_omits_persistent_only_keys() {
    let (app, root) =
        session_manager_with_running_and_stopped_rows("session-manager-legend-standalone", false);

    let legend = spelled(&session_manager_overlay(&app).legend);
    assert!(!legend.contains(&"1-9 attach".to_owned()));
    assert!(!legend.iter().any(|entry| entry.starts_with("Ctrl-o")));
    assert!(legend.contains(&"Ctrl-t preview".to_owned()));

    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
#[test]
fn session_actions_end_with_the_manager_chords_whichever_row_is_selected() {
    let (mut app, root) =
        session_manager_with_running_and_stopped_rows("session-manager-tab-chords", true);

    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    let menu = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::BufferActions)
        .unwrap();
    let rows = menu
        .rows
        .iter()
        .map(|row| {
            (
                row.heading,
                row.label.as_str(),
                row.trailing_detail.as_str(),
                row.available,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        [
            (false, "Open", "", true),
            (false, "Rename", "", true),
            (false, "Renumber", "", true),
            (false, "Close", "", true),
            (false, "Force close", "", true),
            (true, "Manager", "", true),
            (false, "Open directory…", "Ctrl-o", true),
            (false, "Open destinations", "Ctrl-e", true),
            (false, "Git worktrees", "Ctrl-g", false),
        ]
    );
    // The heading is not an action: the last action is drawn one row down.
    let menu_state = app.session_action_menu.as_mut().unwrap();
    menu_state.selected = menu_state.actions.len() - 1;
    let menu = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::BufferActions)
        .unwrap();
    assert_eq!(menu.selected, Some(8));

    // An entry that cannot act here refuses and leaves the manager open.
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.session_action_menu.is_none());
    assert!(app.list.is_some());
    let reason = app.command_capabilities().git_project;
    assert_eq!(Some(app.status.as_str()), reason.reason());

    // Choosing one that can runs its chord's command, not a row action.
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    app.session_action_menu.as_mut().unwrap().selected = 5;
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.session_action_menu.is_none());
    assert!(app.session_directory_chooser_open());

    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn configured_session_menu_arming_navigation_and_stale_identity_follow_actions() {
    let (mut app, root) =
        session_manager_with_running_and_stopped_rows("configured-session-menu", true);
    let compiled = crate::keymap::configured::compile(&serde_yaml::from_str("control-tables: {list-actions: {Any-Enter: null, F8: accept, j: null, Any-Down: null, Any-Ctrl-n: null, F6: next, k: null, Any-Up: null, Any-Ctrl-p: null, Any-BackTab: null, F5: previous, Any-Tab: null, F7: back, Any-Esc: null, Any-Ctrl-c: null, Leader: null, F10: cancel}}").unwrap(), &app.keymap);
    assert!(compiled.errors.is_empty());
    app.keymap = compiled.keymap;
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    let menu = app.session_action_menu.as_mut().unwrap();
    menu.selected = menu
        .actions
        .iter()
        .position(|a| *a == SessionAction::ForceClose)
        .unwrap();
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    assert!(app.status.contains("press F8 again"));
    assert!(
        app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::parse("F8").unwrap()))
    );
    assert!(
        !app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
    );
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    assert!(!app.session_action_menu.as_ref().unwrap().force_armed);
    key(&mut app, KeyCode::Function(5), Modifiers::NONE);
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.session_action_menu.as_ref().unwrap().force_armed);
    app.workspace_rows.clear();
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert!(app.session_action_menu.is_none());
    assert!(app.status.contains("selected session changed"));
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
fn force_close_question(app: &App) -> Option<crate::snapshot::OverlaySnapshot> {
    app.overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::Confirmation)
}

/// Opens the first session's menu on Force close.
#[cfg(unix)]
fn select_force_close(app: &mut App) {
    key(app, KeyCode::Tab, Modifiers::NONE);
    let menu = app.session_action_menu.as_mut().unwrap();
    menu.selected = menu
        .actions
        .iter()
        .position(|action| *action == SessionAction::ForceClose)
        .unwrap();
    assert!(force_close_question(app).is_none());
}

#[test]
#[cfg(unix)]
fn force_close_draws_its_question_before_a_key_can_answer_it() {
    use crate::workspace::WorkspaceHost;
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    for accept in ["Enter", "F8"] {
        let (mut app, root) =
            session_manager_with_running_and_stopped_rows("force-close-question", true);
        let cancel = if accept == "F8" {
            let source = "control-tables: {list-actions: {Any-Enter: null, F8: accept, Any-Tab: null, F7: back, Any-Esc: null, Any-Ctrl-c: null, Leader: null, F10: cancel}}";
            let compiled = crate::keymap::configured::compile(
                &serde_yaml::from_str(source).unwrap(),
                &app.keymap,
            );
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            app.keymap = compiled.keymap;
            "F7/F10"
        } else {
            "Tab/Esc/Ctrl-c/Space"
        };
        let project = app.workspace_rows[0].project_root.clone();
        select_force_close(&mut app);
        let accept_key = InputEvent::Key(KeyStroke::parse(accept).unwrap());

        let mut host = WorkspaceHost::new(app);
        host.defer_frontend_presentation(true);
        let geometry = crate::ui::frame_geometry(Rect::new(0, 0, 100, 30));
        let menu = host.prepare_frame(geometry).id;
        assert!(host.accepts_frontend_input(&accept_key, Some(menu), false));
        host.execute_frontend_input(accept_key.clone(), false)
            .unwrap();

        // Neither the frame with the menu nor one still to be drawn will do.
        assert!(!host.accepts_frontend_input(&accept_key, Some(menu), true));
        let frame = host.prepare_frame(geometry);
        assert!(!host.accepts_frontend_input(&accept_key, Some(menu), false));
        assert!(host.accepts_frontend_input(&accept_key, Some(frame.id), false));

        let question = force_close_question(host.app()).unwrap();
        assert!(frame.overlays.contains(&question));
        assert_eq!(question.title, "Force close session");
        assert_eq!(
            question.message.as_deref(),
            Some(
                format!(
                    "Force close current ({})?\nThis discards its unsaved buffers, ends its live terminals, and drops commands waiting for an edit.\n{accept} confirms.\n{cancel} cancels.",
                    project.display()
                )
                .as_str()
            )
        );
        assert_eq!(
            spelled(&question.actions),
            [format!("{accept} force close"), format!("{cancel} cancel")]
        );

        // A frame sent to a client and one drawn in this process both show it.
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        for standalone in [false, true] {
            terminal
                .draw(|area| {
                    if standalone {
                        crate::ui::render_exact_colors_for_test(
                            area,
                            host.app(),
                            &frame.editor,
                            &crate::key_hints::KeyHintState::default(),
                        );
                    } else {
                        crate::ui::render_host_frame_exact_colors_for_test(area, &frame);
                    }
                })
                .unwrap();
            let screen = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            for text in [
                "Force close session",
                "Force close current",
                "discards its unsaved buffers",
                &format!("{accept} confirms."),
                &format!("{cancel} cancels."),
            ] {
                assert!(screen.contains(text), "{standalone} {text}: {screen}");
            }
        }

        host.execute_frontend_input(accept_key, false).unwrap();
        assert_eq!(host.app().status, "session service is unavailable");
        drop(host);
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
#[cfg(unix)]
fn force_close_withdraws_its_question() {
    let (mut app, root) =
        session_manager_with_running_and_stopped_rows("force-close-withdrawn", true);
    let armed = |app: &App| {
        app.session_action_menu
            .as_ref()
            .is_some_and(|menu| menu.force_armed)
    };
    select_force_close(&mut app);
    // Moving in either direction, pressed or held.
    for code in [KeyCode::Down, KeyCode::Up] {
        for repeated in [false, true] {
            key(&mut app, KeyCode::Enter, Modifiers::NONE);
            assert!(force_close_question(&app).is_some());
            let input = InputEvent::Key(KeyStroke::plain(code));
            if repeated {
                app.handle_repeated_input(input).unwrap();
            } else {
                app.handle_input(input).unwrap();
            }
            assert!(!armed(&app) && force_close_question(&app).is_none());
            let menu = app.session_action_menu.as_mut().unwrap();
            menu.selected = menu
                .actions
                .iter()
                .position(|action| *action == SessionAction::ForceClose)
                .unwrap();
            // It has to be asked for again.
            assert!(force_close_question(&app).is_none());
        }
    }
    // Every way out of the menu.
    for (code, modifiers) in [
        (KeyCode::Escape, Modifiers::NONE),
        (KeyCode::Tab, Modifiers::NONE),
        (KeyCode::Char('c'), Modifiers::CONTROL),
        (KeyCode::Char(' '), Modifiers::NONE),
    ] {
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert!(force_close_question(&app).is_some());
        key(&mut app, code, modifiers);
        assert!(app.session_action_menu.is_none() && force_close_question(&app).is_none());
        assert!(app.list.is_some());
        select_force_close(&mut app);
        assert!(!armed(&app));
    }

    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    // Another decision covers it.
    app.buffer_discard_confirmation = Some(app.active().buffer);
    assert_eq!(
        force_close_question(&app).unwrap().title,
        "Discard buffer changes"
    );
    app.buffer_discard_confirmation = None;
    assert!(force_close_question(&app).is_some());
    // A host of another version can be closed only this way, so it asks too.
    app.workspace_rows[0].incompatible_protocol = Some(1);
    assert!(force_close_question(&app).is_some());
    // Nothing is left to close, or the session is another one.
    app.workspace_rows[0].running = false;
    assert!(force_close_question(&app).is_none());
    app.workspace_rows[0].running = true;
    app.workspace_rows[0].project_root = root.join("elsewhere");
    assert!(force_close_question(&app).is_none());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.status, "selected session changed; choose it again");
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(unix)]
fn configure_session_navigation(app: &mut App, owner: &str, cancel: &str) {
    // The two session lists share the table `session-picker`.
    let browse = if owner == "session-directory" {
        ", F9: enter-directory"
    } else {
        ""
    };
    let source = format!(
        "key-tables: {{list: {{bind: {{Enter: null, Down: list-close}}}}, session-picker: {{bind: {{Any-Enter: null, Any-Esc: null, Any-Ctrl-c: null, Any-Down: null, Any-Ctrl-n: null, Any-Up: null, Any-Ctrl-p: null, Any-BackTab: null, Any-PageUp: null, Any-Ctrl-u: null, Any-PageDown: null, Any-Ctrl-d: null, Any-Home: null, Any-End: null, Any-Backspace: null, Any-Tab: null, Leader: null, F8: accept, {cancel}: cancel, F6: next, F5: previous, F3: page-up, F4: page-down, F1: first, F2: last, F7: backspace{browse}}}}}}}"
    );
    let compiled = crate::keymap::configured::compile_configuration(
        &serde_yaml::from_str(&source).unwrap(),
        &app.keymap,
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    app.keymap = compiled.keymap;
}

#[test]
#[cfg(unix)]
fn configured_session_directory_actions_preserve_text_browsing_and_switch_target() {
    let root = temporary("configured-session-directory");
    let child = root.join("empty");
    fs::create_dir_all(&child).unwrap();
    let mut app = App::new_in_isolated_project(
        &root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.enable_persistent_session();
    configure_session_navigation(&mut app, "session-directory", "F10");
    app.mode = Mode::Insert;
    app.open_session_directory_chooser();
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    assert!(
        app.session_directory_chooser_open(),
        "scoped list bindings cannot intercept direct input"
    );
    press(&mut app, ' ');
    assert_eq!(app.list.as_ref().unwrap().filter, " ");
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    // A key with Super types nothing (the text rule).
    key(&mut app, KeyCode::Char('x'), Modifiers::SUPER);
    key(&mut app, KeyCode::Char('e'), Modifiers::NONE);
    key(&mut app, KeyCode::Backspace, Modifiers::NONE);
    assert_eq!(app.list.as_ref().unwrap().filter, "e");
    key(&mut app, KeyCode::Function(7), Modifiers::NONE);
    key(&mut app, KeyCode::Function(10), Modifiers::NONE);
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.list.is_none() && app.take_workspace_switch().is_none());
    app.open_session_directory_chooser();
    for character in "empty".chars() {
        press(&mut app, character);
    }
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::ResultList)
        .unwrap();
    assert!(snapshot.actions.iter().any(|a| a.key_hint == "F8"));
    assert!(
        snapshot
            .actions
            .iter()
            .any(|a| a.key_hint == "F9" && a.label == "browse directory")
    );
    assert!(
        !snapshot
            .legend
            .iter()
            .any(|a| a.key_hint.contains("Delete") || a.key_hint.contains("Ctrl-n"))
    );
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    assert_eq!(
        app.list.as_ref().unwrap().title,
        format!("Open directory · {}", root.display())
    );
    key(&mut app, KeyCode::Function(9), Modifiers::NONE);
    assert_eq!(
        app.list.as_ref().unwrap().title,
        format!("Open directory · {}", child.display())
    );
    assert!(app.list.as_ref().unwrap().filter.is_empty());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.take_workspace_switch().is_none());
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    assert_eq!(
        switch_target_path(&app.take_workspace_switch().unwrap()),
        child
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg(unix)]
fn configured_session_inventory_actions_preserve_incarnation_and_dynamic_report_hints() {
    use crate::protocol::{OpenDestination as WireDestination, OpenDestinationEntry};
    let mut app = App::new(Config::default(), None).unwrap();
    app.enable_persistent_session();
    let target = temporary("configured-inventory-target");
    app.workspace_rows = vec![navigation_row(target.clone(), true, Some(1))];
    open_session_manager_for_refresh(&mut app);
    app.rebuild_workspace_picker();
    configure_session_navigation(&mut app, "session-inventory", "F10");
    app.open_session_inventory();
    assert_eq!(app.list.as_ref().unwrap().purpose, ListPurpose::Report);
    app.list
        .as_mut()
        .unwrap()
        .items
        .push(PickerItem::new("Another report row", "", 1));
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    assert_eq!(app.list.as_ref().unwrap().selected, 1);
    assert_eq!(app.list.as_ref().unwrap().report_offset, 0);
    configure_session_navigation(&mut app, "session-inventory", "F11");
    let snapshot = app
        .overlay_snapshots()
        .into_iter()
        .find(|s| s.kind == crate::snapshot::OverlayKind::ResultList)
        .unwrap();
    assert_eq!(
        snapshot.actions,
        vec![crate::snapshot::OverlayAction::new("F11", "back")]
    );
    assert!(snapshot.legend.is_empty());
    assert!(!snapshot.rows.iter().any(|r| r.detail.contains("Escape")));
    key(&mut app, KeyCode::Function(10), Modifiers::NONE);
    assert!(app.session_inventory_open());
    key(&mut app, KeyCode::Function(11), Modifiers::NONE);
    assert!(!app.session_inventory_open());
    assert!(app.list.as_ref().unwrap().title.starts_with("Sessions"));
    app.open_session_inventory();
    let (generation, selection) = app.session_inventory_request().unwrap();
    let selection = selection.clone();
    app.apply_workspace_event(WorkspaceEvent::Inventory {
        generation,
        path: target.clone(),
        selection,
        result: Ok(crate::workspace::DestinationInventory {
            incarnation: "a".repeat(64),
            entries: vec![
                OpenDestinationEntry {
                    destination: WireDestination::Buffer(42),
                    label: "notes".into(),
                    detail: "modified".into(),
                },
                OpenDestinationEntry {
                    destination: WireDestination::Terminal(7),
                    label: "shell".into(),
                    detail: "running".into(),
                },
            ],
            truncated: false,
        }),
    });
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    assert_eq!(app.list.as_ref().unwrap().selected, 0);
    key(&mut app, KeyCode::Function(6), Modifiers::NONE);
    assert_eq!(app.list.as_ref().unwrap().selected, 1);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.take_workspace_switch().is_none());
    key(&mut app, KeyCode::Function(8), Modifiers::NONE);
    let request = app.take_workspace_switch().unwrap();
    assert_eq!(switch_target_path(&request), target);
    assert!(request.running_only);
    let visit = request.visit.unwrap();
    assert_eq!(visit.incarnation, "a".repeat(64));
    assert_eq!(
        visit.destination,
        OpenDestination::Terminal(TerminalId::from_raw(7))
    );
}

/// The desktop window opens links with this press, and the strip has none.
#[cfg(unix)]
#[test]
fn a_link_press_on_the_session_strip_activates_the_session() {
    let (mut app, geometry, click) = clickable_session_strip();
    app.native_media = true;
    let target = app.workspace_rows[2].selection();
    let view = app.prepare_view(geometry);
    app.handle_pointer(
        PointerEvent {
            modifiers: if cfg!(target_os = "macos") {
                Modifiers::SUPER
            } else {
                Modifiers::CONTROL
            },
            ..click
        },
        &view,
    )
    .unwrap();
    assert_eq!(
        app.take_workspace_switch().unwrap().target,
        WorkspaceSwitchTarget::Selected(target)
    );
    assert!(app.pointer_link_pressed.is_none());
}

#[cfg(unix)]
#[test]
fn remapped_session_strip_activation_keeps_the_presented_target() {
    let (mut app, geometry, click) = clickable_session_strip();
    let target = app.workspace_rows[2].selection();
    let compiled = crate::keymap::Keymap::with_pointer_tables(
        "pointer: {sessions: {Any-LeftClick: null, Ctrl-MiddleClick: session-activate}}",
    );
    assert!(compiled.errors.is_empty());
    app.set_keymap(compiled.keymap);
    let view = app.prepare_view(geometry);
    app.handle_pointer(click, &view).unwrap();
    assert!(app.take_workspace_switch().is_none());
    app.workspace_rows[2] =
        distinct_publication_row(temporary("strip-new-target"), "replacement", b"replacement");
    app.handle_pointer(
        PointerEvent {
            kind: PointerEventKind::Down(PointerButton::Middle),
            modifiers: Modifiers::CONTROL,
            ..click
        },
        &view,
    )
    .unwrap();
    assert_eq!(
        app.take_workspace_switch().unwrap().target,
        WorkspaceSwitchTarget::Selected(target)
    );
}

fn make_repository(directory: &Path) {
    fs::create_dir_all(directory.join(".git")).unwrap();
    fs::write(directory.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
}

struct WorkspaceChange {
    base: PathBuf,
    current: PathBuf,
    other: PathBuf,
    app: App,
}

impl WorkspaceChange {
    /// An editor in one repository, beside a second repository.
    fn new(name: &str) -> Self {
        let base = temporary(name);
        let current = base.join("current");
        let other = base.join("other");
        for repository in [&current, &other] {
            make_repository(repository);
            fs::create_dir_all(repository.join("src")).unwrap();
        }
        let base = base.canonicalize().unwrap();
        let current = base.join("current");
        let other = base.join("other");
        let app = App::new_in_isolated_project(
            &current,
            HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
                String::new(),
            ))))),
        )
        .unwrap();
        Self {
            base,
            current,
            other,
            app,
        }
    }

    fn run(&mut self, command: &str, argument: Option<&Path>) {
        let argument = argument.map(|path| path.to_string_lossy().into_owned());
        self.app
            .execute(crate::command::parse_named_command(command, argument.as_deref()).unwrap())
            .unwrap();
    }

    fn open_explorer(&mut self, directory: &Path) {
        self.run("open", Some(directory));
    }

    fn expect_relaunch(&mut self, root: &Path, directory: &Path) {
        assert!(self.app.should_quit);
        assert_eq!(
            self.app.take_workspace_relaunch(),
            Some(WorkspaceRelaunchRequest {
                root: root.to_owned(),
                // An ide successor starts in an ordinary spelling on Windows.
                directory: crate::project_root::ordinary_spelling(directory),
            })
        );
    }

    fn expect_stayed(&mut self) {
        assert!(!self.app.should_quit);
        assert_eq!(self.app.take_workspace_relaunch(), None);
    }
}

impl Drop for WorkspaceChange {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[test]
fn cd_inside_the_workspace_moves_only_the_working_directory() {
    let mut test = WorkspaceChange::new("cd-inside-workspace");
    let source = test.current.join("src");

    test.run("cd", Some(&source));

    test.expect_stayed();
    assert_eq!(test.app.working_directory, source);
    assert_eq!(test.app.project_root, test.current);
}

#[test]
fn cd_into_another_repository_replaces_an_ide_editor_there() {
    let mut test = WorkspaceChange::new("cd-other-repository");
    let (root, directory) = (test.other.clone(), test.other.join("src"));

    test.run("cd", Some(&directory));

    test.expect_relaunch(&root, &directory);
    assert_eq!(test.app.project_root, test.current);
    assert_ne!(test.app.working_directory, directory);
}

#[cfg(unix)]
#[test]
fn cd_into_another_repository_attaches_a_persistent_session_and_keeps_the_directory() {
    let mut test = WorkspaceChange::new("cd-other-session");
    test.app.enable_persistent_session();
    test.app.buffers[0].dirty = true;
    let (root, directory) = (test.other.clone(), test.other.join("src"));

    test.run("cd", Some(&directory));

    assert!(test.app.should_quit);
    assert_eq!(test.app.take_workspace_relaunch(), None);
    assert_eq!(
        test.app.take_workspace_switch(),
        Some(WorkspaceSwitchRequest {
            target: WorkspaceSwitchTarget::UserSelector(root),
            working_directory: directory,
            running_only: false,
            visit: None,
            arrive_in_working_directory: true,
        })
    );
}

#[test]
fn unsaved_work_refuses_leaving_an_ide_workspace() {
    let mut test = WorkspaceChange::new("cd-refused-unsaved");
    test.app.buffers[0].dirty = true;
    let start = test.app.working_directory.clone();
    let other = test.other.clone();

    test.run("cd", Some(&other));

    test.expect_stayed();
    assert_eq!(test.app.working_directory, start);
    assert!(
        test.app.status.contains("unsaved changes"),
        "{}",
        test.app.status
    );
}

#[test]
fn unsaved_work_does_not_refuse_moving_inside_the_workspace() {
    let mut test = WorkspaceChange::new("cd-inside-unsaved");
    test.app.buffers[0].dirty = true;
    let source = test.current.join("src");

    test.run("cd", Some(&source));

    test.expect_stayed();
    assert_eq!(test.app.working_directory, source);
}

#[test]
fn cd_to_a_directory_without_a_workspace_moves_and_creates_nothing() {
    let mut test = WorkspaceChange::new("cd-unclaimed");
    let plain = test.base.join("plain");
    fs::create_dir(&plain).unwrap();

    test.run("cd", Some(&plain));

    test.expect_stayed();
    assert_eq!(test.app.working_directory, plain);
    assert!(!plain.join(".runyte").exists());
    assert!(test.app.status.contains(":init"), "{}", test.app.status);
}

#[test]
fn a_workspace_made_inside_a_repository_stays_open_while_moving_around_in_it() {
    let base = temporary("cd-nested-workspace");
    let nested = base.join("repository/package");
    fs::create_dir_all(nested.join("src")).unwrap();
    make_repository(&base.join("repository"));
    fs::create_dir_all(nested.join(".runyte")).unwrap();
    let nested = nested.canonicalize().unwrap();
    let mut app = App::new_in_isolated_project(
        &nested,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();

    app.execute(crate::command::parse_named_command("cd", Some("src")).unwrap())
        .unwrap();

    assert!(!app.should_quit);
    assert_eq!(app.working_directory, nested.join("src"));
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_repository_nested_in_the_workspace_is_a_different_workspace() {
    let mut test = WorkspaceChange::new("cd-nested-repository");
    let vendored = test.current.join("vendor/library");
    make_repository(&vendored);

    test.run("cd", Some(&vendored));

    test.expect_relaunch(&vendored, &vendored);
}

#[test]
fn bare_cd_uses_the_active_explorer() {
    let mut test = WorkspaceChange::new("cd-bare-explorer");
    let other = test.other.clone();
    test.open_explorer(&other);

    test.run("cd", None);

    test.expect_relaunch(&other, &other);
}

#[test]
fn bare_cd_needs_a_view_showing_a_directory() {
    let mut test = WorkspaceChange::new("cd-bare-file");
    let invocation = crate::command::parse_named_command("cd", None).unwrap();

    let error = test.app.execute(invocation);

    let reported = match error {
        Err(error) => format!("{error:#}"),
        Ok(_) => test.app.status.clone(),
    };
    assert!(reported.contains("needs a directory"), "{reported}");
    test.expect_stayed();
}

#[test]
fn editor_mode_cd_only_moves_the_working_directory() {
    let mut test = WorkspaceChange::new("cd-editor-mode");
    test.app.editor_mode = true;
    let other = test.other.clone();

    test.run("cd", Some(&other));

    test.expect_stayed();
    assert_eq!(test.app.working_directory, other);
}

#[test]
fn init_makes_the_exact_directory_a_workspace_and_moves_there() {
    let mut test = WorkspaceChange::new("init-exact");
    let plain = test.base.join("plain");
    fs::create_dir(&plain).unwrap();

    test.run("init", Some(&plain));

    assert!(plain.join(".runyte").is_dir());
    test.expect_relaunch(&plain, &plain);
}

#[test]
fn init_does_not_touch_the_filesystem_when_the_move_would_be_refused() {
    let mut test = WorkspaceChange::new("init-refused");
    test.app.buffers[0].dirty = true;
    let plain = test.base.join("plain");
    fs::create_dir(&plain).unwrap();

    test.run("init", Some(&plain));

    test.expect_stayed();
    assert!(!plain.join(".runyte").exists());
}

#[test]
fn init_on_the_open_workspace_says_so_and_stays() {
    let mut test = WorkspaceChange::new("init-current");
    let current = test.current.clone();

    test.run("init", Some(&current));

    test.expect_stayed();
    assert!(
        test.app.status.contains("already a workspace"),
        "{}",
        test.app.status
    );
}

#[cfg(unix)]
#[test]
fn init_in_a_persistent_session_attaches_to_the_new_workspace() {
    let mut test = WorkspaceChange::new("init-persistent");
    test.app.enable_persistent_session();
    let plain = test.base.join("plain");
    fs::create_dir(&plain).unwrap();

    test.run("init", Some(&plain));

    assert!(plain.join(".runyte").is_dir());
    let switch = test.app.take_workspace_switch().unwrap();
    assert_eq!(switch.target, WorkspaceSwitchTarget::UserSelector(plain));
    assert!(switch.arrive_in_working_directory);
}

#[test]
fn explorer_key_goes_where_cd_would() {
    let mut test = WorkspaceChange::new("tab-c-other");
    let other = test.other.clone();
    test.open_explorer(&other);

    test.run("directory-open-workspace", None);

    test.expect_relaunch(&other, &other);
}

#[test]
fn explorer_key_inside_the_workspace_moves_only_the_working_directory() {
    let mut test = WorkspaceChange::new("tab-c-current");
    let source = test.current.join("src");
    test.open_explorer(&source);

    test.run("directory-open-workspace", None);

    test.expect_stayed();
    assert_eq!(test.app.working_directory, source);
}

#[test]
fn explorer_key_makes_a_workspace_where_discovery_finds_none() {
    let mut test = WorkspaceChange::new("tab-c-adopt");
    let plain = test.base.join("plain");
    fs::create_dir(&plain).unwrap();
    test.open_explorer(&plain);

    test.run("directory-open-workspace", None);

    assert!(plain.join(".runyte").is_dir());
    test.expect_relaunch(&plain, &plain);
}

#[cfg(unix)]
#[test]
fn explorer_key_refuses_a_directory_other_accounts_can_write() {
    use std::os::unix::fs::PermissionsExt;

    let mut test = WorkspaceChange::new("tab-c-shared");
    let shared = test.base.join("shared");
    fs::create_dir(&shared).unwrap();
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o777)).unwrap();
    test.open_explorer(&shared);

    test.run("directory-open-workspace", None);

    test.expect_stayed();
    assert!(!shared.join(".runyte").exists());
    assert!(
        test.app.status.contains("cannot make"),
        "{}",
        test.app.status
    );
}

#[test]
fn explorer_key_is_refused_outside_an_explorer() {
    let mut test = WorkspaceChange::new("tab-c-file");

    test.run("directory-open-workspace", None);

    test.expect_stayed();
}

#[test]
fn arriving_from_another_session_stays_inside_the_workspace() {
    let mut test = WorkspaceChange::new("arrive");
    let source = test.current.join("src");

    test.app.arrive_in_directory(&source).unwrap();
    assert_eq!(test.app.working_directory, source);

    assert!(test.app.arrive_in_directory(&test.other).is_err());
    assert_eq!(test.app.working_directory, source);
}

#[test]
fn the_status_line_names_the_workspace_rather_than_the_working_directory() {
    let mut test = WorkspaceChange::new("status-workspace");
    let source = test.current.join("src");
    test.run("cd", Some(&source));

    let geometry = crate::ui::frame_geometry(ratatui::layout::Rect::new(0, 0, 120, 24));
    let prepared = test.app.prepare_view(geometry);
    let status = test.app.snapshot(&prepared).status;

    assert_eq!(
        status.workspace_directory,
        crate::project_root::ordinary_spelling(&test.current).to_string_lossy()
    );
    assert_eq!(status.working_directory.as_deref(), Some("src"));
}

#[test]
fn a_destination_the_replacement_would_refuse_keeps_the_editor_open() {
    let mut test = WorkspaceChange::new("cd-refused-destination");
    let other = test.other.clone();
    // A workspace whose state directory would land in the configuration root.
    test.app.config_path = Some(other.join("config.yaml"));
    let start = test.app.working_directory.clone();

    test.run("cd", Some(&other));

    test.expect_stayed();
    assert_eq!(test.app.working_directory, start);
    assert!(
        test.app.status.contains("cannot open"),
        "{}",
        test.app.status
    );
}

#[test]
fn enter_on_a_bare_cd_keeps_the_prompt_for_a_path_when_the_view_offers_none() {
    let mut test = WorkspaceChange::new("cd-enter-file");
    for key in [":", "c", "d"] {
        test.app
            .handle_key(crate::input::KeyStroke::char(key.chars().next().unwrap()))
            .unwrap();
    }

    test.app
        .handle_key(crate::input::KeyStroke::plain(crate::input::KeyCode::Enter))
        .unwrap();

    assert_eq!(test.app.command, "cd ");
    test.expect_stayed();
}

#[test]
fn enter_on_a_bare_cd_runs_at_once_in_an_explorer() {
    let mut test = WorkspaceChange::new("cd-enter-explorer");
    let other = test.other.clone();
    test.open_explorer(&other);
    for key in [":", "c", "d"] {
        test.app
            .handle_key(crate::input::KeyStroke::char(key.chars().next().unwrap()))
            .unwrap();
    }

    test.app
        .handle_key(crate::input::KeyStroke::plain(crate::input::KeyCode::Enter))
        .unwrap();

    test.expect_relaunch(&other, &other);
}

fn editor_on_a_plain_directory(root: &Path) -> App {
    App::new_in_isolated_project(
        root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap()
}

#[test]
fn a_subdirectory_of_a_workspace_discovery_cannot_find_is_still_inside_it() {
    let base = temporary("cd-undiscoverable-workspace");
    fs::create_dir_all(base.join("project/sub")).unwrap();
    let project = base.join("project").canonicalize().unwrap();
    let mut app = editor_on_a_plain_directory(&project);
    app.config.workspace.state = base.join("state");

    app.execute(crate::command::parse_named_command("cd", Some("sub")).unwrap())
        .unwrap();

    assert_eq!(app.working_directory, project.join("sub"));
    assert!(!app.status.contains(":init"), "{}", app.status);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_subdirectory_of_the_home_workspace_has_no_workspace_of_its_own() {
    let base = temporary("cd-home-subdirectory");
    fs::create_dir_all(base.join("home/notes")).unwrap();
    let home = base.join("home").canonicalize().unwrap();
    let mut app = editor_on_a_plain_directory(&home);
    app.home_workspace = true;

    app.execute(crate::command::parse_named_command("cd", Some("notes")).unwrap())
        .unwrap();

    assert_eq!(app.working_directory, home.join("notes"));
    assert!(app.status.contains(":init"), "{}", app.status);
    fs::remove_dir_all(base).unwrap();
}

#[cfg(unix)]
#[test]
fn explorer_key_does_not_create_state_when_discovery_fails() {
    use std::os::unix::fs::PermissionsExt;

    let mut test = WorkspaceChange::new("tab-c-discovery-error");
    let broken = test.base.join("broken");
    fs::create_dir(&broken).unwrap();
    // A `.git` that is neither a directory nor a readable file makes discovery
    // an error rather than an answer. Root reads it regardless, so the
    // premise is checked rather than assumed.
    fs::write(broken.join(".git"), "gitdir: elsewhere\n").unwrap();
    fs::set_permissions(broken.join(".git"), fs::Permissions::from_mode(0o000)).unwrap();
    if crate::project_root::discover_with_home(&broken, Path::new(".runyte")).is_ok() {
        return;
    }
    test.open_explorer(&broken);

    test.run("directory-open-workspace", None);

    test.expect_stayed();
    assert!(!broken.join(".runyte").exists());
    assert!(
        test.app.status.contains("cannot tell"),
        "{}",
        test.app.status
    );
}

#[test]
fn a_configuration_file_broken_during_the_session_keeps_the_editor_open() {
    let mut test = WorkspaceChange::new("cd-broken-config");
    let configuration = test.base.join("config.yaml");
    fs::write(&configuration, ": not [valid yaml\n").unwrap();
    test.app.config_path = Some(configuration);
    let other = test.other.clone();

    test.run("cd", Some(&other));

    test.expect_stayed();
    assert!(
        test.app.status.contains("cannot open"),
        "{}",
        test.app.status
    );
}

#[test]
fn init_creates_nothing_when_the_replacement_could_not_start() {
    let mut test = WorkspaceChange::new("init-broken-config");
    let configuration = test.base.join("config.yaml");
    fs::write(&configuration, ": not [valid yaml\n").unwrap();
    test.app.config_path = Some(configuration);
    let plain = test.base.join("plain");
    fs::create_dir(&plain).unwrap();

    test.run("init", Some(&plain));

    test.expect_stayed();
    assert!(!plain.join(".runyte").exists());
}

#[cfg(unix)]
#[test]
fn list_close_session_confirmation_cancels_and_rejects_stale_identity() {
    let (mut app, root) = session_manager_with_running_and_stopped_rows("list-close-session", true);
    key(&mut app, KeyCode::Delete, Modifiers::NONE);
    assert!(app.list_close.is_some());
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.list_close.is_none());
    assert!(app.workspace_pending_selection.is_none());
    key(&mut app, KeyCode::Delete, Modifiers::NONE);
    app.workspace_rows.clear();
    key(&mut app, KeyCode::Down, Modifiers::NONE);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(app.workspace_pending_selection.is_none());
    assert!(app.status.contains("changed"));
    fs::remove_dir_all(root).unwrap();
}
