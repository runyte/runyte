// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::app::input::NOT_A_REPOSITORY_REASON;
use crate::git::GitError;
use std::sync::mpsc::Receiver;

fn discovery_app() -> (App, Receiver<GitOperation>) {
    let mut app = App::new(Config::default(), None).unwrap();
    let (service, operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    (app, operations)
}

fn next_discovery(operations: &Receiver<GitOperation>) -> GitOperation {
    let operation = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(operation, GitOperation::Discover { .. }));
    operation
}

fn answer(
    app: &mut App,
    id: u64,
    operation: GitOperation,
    result: crate::git::Result<GitResponse>,
) {
    let state = if result.is_ok() {
        GitServiceState::Completed
    } else {
        GitServiceState::Failed
    };
    app.apply_git_service_event(GitServiceEvent::Completed {
        id: GitRequestId::from_raw(id),
        operation,
        result: Box::new(result),
        state,
        coalesced: false,
    });
}

fn git_health(app: &App) -> ServiceHealthEntry {
    app.service_health_snapshot()
        .entries
        .into_iter()
        .find(|entry| entry.service == "git")
        .unwrap()
}

/// Whether the palette offers `git-refresh`, which it does exactly when the
/// shared availability lets it run.
fn refresh_available(app: &App) -> bool {
    let offered = app
        .matching_commands()
        .iter()
        .any(|row| row.name == "git-refresh");
    let spec = crate::command::resolve_command("git-refresh").unwrap();
    assert_eq!(
        offered,
        app.command_capabilities()
            .command_availability(spec)
            .is_available()
    );
    offered
}

fn launch_failure() -> GitError {
    GitError::Unavailable {
        detail: "cannot start controlled Git child".to_owned(),
    }
}

#[test]
fn discovery_failures_require_one_explicit_retry_and_keep_diagnostics_until_answered() {
    // The controlled boundary distinguishes a provider that could not launch
    // from a child returning a Git exit code and an indeterminate signal exit.
    // Permission/configuration failures follow the same explicit-only policy.
    for failure in [
        launch_failure(),
        GitError::Failed {
            command: "git rev-parse".to_owned(),
            code: Some(128),
            signal: None,
            stderr: "invalid repository configuration".to_owned(),
        },
        GitError::Failed {
            command: "git rev-parse".to_owned(),
            code: None,
            signal: Some(6),
            stderr: String::new(),
        },
        GitError::Io {
            action: "inspect",
            path: PathBuf::from("/project/.git"),
            detail: "permission denied".to_owned(),
        },
        GitError::Cancelled {
            command: "git rev-parse".to_owned(),
        },
    ] {
        let (mut app, operations) = discovery_app();
        let initial = next_discovery(&operations);
        assert!(!refresh_available(&app));
        assert_eq!(git_health(&app).state, ServiceState::Idle);
        answer(&mut app, 1, initial, Err(failure.clone()));
        assert_eq!(app.git_state.discovery_error(), Some(&failure));
        assert!(refresh_available(&app));
        assert!(!app.command_capabilities().git_project.is_available());
        assert_eq!(git_health(&app).state, ServiceState::Degraded);
        assert!(git_health(&app).detail.contains(&failure.to_string()));
        assert!(app.git_summary().unwrap().contains(":git-refresh"));
        let notification = app.notifications.entries()[0].clone();
        assert!(notification.body.contains(&failure.to_string()));
        assert!(notification.body.contains(":git-refresh"));

        // Neither ordinary input nor the host's maintenance entry points
        // submit discovery. No backoff deadline exists to expire later.
        press(&mut app, 'i');
        press(&mut app, 'x');
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        app.refresh_git_status();
        assert!(
            app.request_automatic_git_refresh(RefreshSpec::default())
                .is_none()
        );
        assert!(!app.retry_pending_git_reconciliation(Instant::now() + Duration::from_secs(3600)));
        assert!(operations.try_recv().is_err());

        if matches!(failure, GitError::Unavailable { .. }) {
            for character in [' ', 'g', 'r'] {
                press(&mut app, character);
            }
        } else {
            app.execute_command("git-refresh").unwrap();
        }
        let retry = next_discovery(&operations);
        assert!(!refresh_available(&app));
        assert!(git_health(&app).detail.contains("retry is in progress"));
        assert!(git_health(&app).detail.contains(&failure.to_string()));
        assert_eq!(app.git_state.discovery_error(), Some(&failure));
        assert_eq!(
            app.git_summary().as_deref(),
            Some("git · retrying discovery")
        );
        app.execute_command("git-refresh").unwrap();
        app.refresh_git(); // The workflow also guards callers below the registry.
        assert!(operations.try_recv().is_err());
        press(&mut app, 'i');
        press(&mut app, 'y');
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        assert!(app.active_buffer().to_string().contains('y'));

        let repository = Repository::new(&app.project_root);
        answer(
            &mut app,
            2,
            retry,
            Ok(GitResponse::Discovered(Some(repository.clone()))),
        );
        assert_eq!(app.git.repository(), Some(&repository));
        assert!(app.git_state.discovery_error().is_none());
        assert!(refresh_available(&app));
        assert!(app.command_capabilities().git_project.is_available());
        assert_eq!(git_health(&app).state, ServiceState::Ready);
        assert!(app.notifications.entries().contains(&notification));
        assert!(
            matches!(operations.recv_timeout(Duration::from_secs(2)).unwrap(),
            GitOperation::Refresh { repository: found, .. } if found == repository)
        );
    }
}

#[test]
fn repeated_discovery_failure_replaces_last_error_and_absence_clears_it() {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Err(launch_failure()),
    );
    app.execute_command("git-refresh").unwrap();
    let refusal = GitError::Failed {
        command: "git rev-parse".to_owned(),
        code: Some(128),
        signal: None,
        stderr: "bad configuration".to_owned(),
    };
    answer(
        &mut app,
        2,
        next_discovery(&operations),
        Err(refusal.clone()),
    );
    assert_eq!(app.git_state.discovery_error(), Some(&refusal));
    assert_eq!(app.notifications.entries().len(), 2);
    assert!(refresh_available(&app));
    assert!(operations.try_recv().is_err());

    app.execute_command("git-refresh").unwrap();
    answer(
        &mut app,
        3,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    assert!(app.git_state.discovery_error().is_none());
    assert_eq!(git_health(&app).state, ServiceState::Idle);
    assert_eq!(git_health(&app).detail, NOT_A_REPOSITORY_REASON);
    assert!(app.git_summary().is_none());
    assert_eq!(app.notifications.entries().len(), 2);
    assert_eq!(app.status, "this project is not in a Git repository");
    assert!(!app.status_error);
    // Absence is an answer, not a dead end: the project may become a
    // repository later, so `:git-refresh` stays offered and asks again.
    assert!(refresh_available(&app));
    app.execute_command("git-refresh").unwrap();
    next_discovery(&operations);
    assert!(operations.try_recv().is_err());
}

/// A workspace found outside Git can become a repository while a long-lived
/// persistent session keeps running. `:git-refresh` is how it finds out.
#[test]
fn absence_is_rediscovered_by_an_explicit_refresh_and_nothing_else() {
    let (mut app, operations) = discovery_app();
    // A file opened while the project was outside Git, then hidden behind
    // another buffer: no staged base was read for it, and switching back to
    // it would not ask, so rediscovery must.
    let hidden = app.project_root.join("hidden.rs");
    app.buffers[0].path = Some(hidden.clone());
    app.buffers[0].kind = crate::buffer::BufferKind::File;
    app.buffers.push(Buffer::scratch());
    app.syntax.push(None);
    let scratch = app.buffers.len() - 1;
    app.active_mut().retarget(scratch);
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    // The initial answer is applied silently, as it always was.
    assert!(!app.status.contains("Git"), "{}", app.status);
    assert!(app.git.repository().is_none());
    assert!(refresh_available(&app));
    assert_eq!(
        app.command_capabilities().git_project,
        CommandAvailability::Unavailable(NOT_A_REPOSITORY_REASON.to_owned())
    );

    // Neither ordinary input nor the host's maintenance entry points ask
    // again; only the explicit command does.
    press(&mut app, 'i');
    press(&mut app, 'x');
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    app.refresh_git_status();
    assert!(
        app.request_automatic_git_refresh(RefreshSpec::default())
            .is_none()
    );
    assert!(!app.retry_pending_git_reconciliation(Instant::now() + Duration::from_secs(3600)));
    assert!(operations.try_recv().is_err());

    for character in [' ', 'g', 'r'] {
        press(&mut app, character);
    }
    let retry = next_discovery(&operations);
    assert!(
        matches!(&retry, GitOperation::Discover { start } if *start == app.project_root),
        "{retry:?}"
    );
    assert_eq!(app.status, "looking for a Git repository in the background");
    assert!(!app.status_error);
    assert!(!refresh_available(&app));
    assert_eq!(
        app.git_summary().as_deref(),
        Some("git · discovering repository")
    );
    app.execute_command("git-refresh").unwrap();
    assert!(operations.try_recv().is_err(), "one attempt at a time");

    // Still nothing: reported this time, because it was asked for, and
    // reported as an answer rather than a failure.
    answer(&mut app, 2, retry, Ok(GitResponse::Discovered(None)));
    assert_eq!(app.status, "this project is not in a Git repository");
    assert!(!app.status_error);
    assert!(
        !app.notifications
            .entries()
            .iter()
            .any(|entry| entry.body.contains("not in a Git repository")),
        "{:?}",
        app.notifications.entries()
    );
    assert!(operations.try_recv().is_err());

    // After `git init` the next attempt attaches the repository and reads it.
    app.execute_command("git-refresh").unwrap();
    let retry = next_discovery(&operations);
    let repository = Repository::new(&app.project_root);
    answer(
        &mut app,
        3,
        retry,
        Ok(GitResponse::Discovered(Some(repository.clone()))),
    );
    assert_eq!(app.git.repository(), Some(&repository));
    assert_eq!(
        app.status,
        "Git repository discovered; refreshing Git in the background"
    );
    assert!(app.command_capabilities().git_project.is_available());
    assert_eq!(git_health(&app).state, ServiceState::Ready);
    let refresh = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(&refresh, GitOperation::Refresh { repository: found, spec }
            if *found == repository && spec.staged_paths == [hidden.clone()]),
        "{refresh:?}"
    );
}

/// A discovery started by attaching a new service is never announced as
/// though someone had asked for it, even when the last explicit request
/// failed under the previous service.
#[test]
fn a_new_service_discovers_silently_after_a_failed_explicit_request() {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    app.execute_command("git-refresh").unwrap();
    answer(
        &mut app,
        2,
        next_discovery(&operations),
        Err(launch_failure()),
    );
    assert!(app.status_error);
    let (service, operations) = GitServiceHandle::recording_for_test();
    app.attach_git_service(service);
    app.status.clear();
    answer(
        &mut app,
        3,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    assert!(!app.status.contains("Git"), "{}", app.status);
}

/// Through a real `git`: a project outside Git refuses the changed-file
/// list, becomes a repository, and after `:git-refresh` opens it. This uses
/// the synchronous provider; the asynchronous service path is covered by the
/// recording-service tests above.
#[test]
fn a_project_that_becomes_a_repository_opens_its_changed_files_after_refresh() {
    use crate::git::GitCliProvider;

    let root = super::language::temporary("git-rediscovery");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    #[cfg(windows)]
    let root = crate::windows_fs::ordinary_working_directory(&root).unwrap();
    // Running under a Git hook would otherwise retarget these commands at the
    // repository the hook belongs to.
    let isolated = |command: &mut std::process::Command| {
        for variable in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_CONFIG_PARAMETERS",
            "GIT_CONFIG_COUNT",
        ] {
            command.env_remove(variable);
        }
        command.env("GIT_CONFIG_NOSYSTEM", "1").env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        );
    };
    let git = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        isolated(&mut command);
        let output = command
            .args(args)
            .current_dir(&root)
            .env("GIT_CEILING_DIRECTORIES", root.parent().unwrap())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    // The fixture must start outside every repository, the temporary
    // directory's ancestors included, or the test proves nothing.
    let mut probe = std::process::Command::new("git");
    isolated(&mut probe);
    let outside = probe
        .args(["rev-parse", "--git-dir"])
        .current_dir(&root)
        .output()
        .unwrap();
    if outside.status.success() {
        eprintln!("skipped: the temporary directory is inside a Git repository");
        fs::remove_dir_all(&root).unwrap();
        return;
    }

    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(
        GitCliProvider::discover(std::env::var_os("PATH").as_deref())
            .expect("these tests need `git` on PATH"),
    ));
    let mut app = App::new_in_isolated_project(&root, ports).unwrap();
    assert!(app.git.repository().is_none());
    for character in [' ', 'g', 'g'] {
        press(&mut app, character);
    }
    assert!(!app.active_buffer().is_git_status());
    assert!(
        app.status.contains("not in a Git repository"),
        "{}",
        app.status
    );

    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Runyte Test"]);
    git(&["config", "user.email", "runyte@example.invalid"]);
    fs::write(root.join("tracked.txt"), "base\n").unwrap();
    git(&["add", "tracked.txt"]);
    git(&["commit", "-qm", "base"]);
    fs::write(root.join("tracked.txt"), "changed\n").unwrap();

    for character in [' ', 'g', 'r'] {
        press(&mut app, character);
    }
    assert!(!app.status_error, "{}", app.status);
    assert!(app.git.repository().is_some());
    for character in [' ', 'g', 'g'] {
        press(&mut app, character);
    }
    assert!(app.active_buffer().is_git_status(), "{}", app.status);
    assert!(
        app.active_buffer().to_string().contains("tracked.txt"),
        "{}",
        app.active_buffer().to_string()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rejected_discovery_submission_is_retryable_and_keeps_the_original_failure() {
    let mut app = App::new(Config::default(), None).unwrap();
    assert!(!refresh_available(&app));
    assert_eq!(git_health(&app).state, ServiceState::Unavailable);
    let (service, paused) = GitServiceHandle::saturated_for_test();
    app.attach_git_service(service);
    assert!(
        refresh_available(&app),
        "queue rejection must not leave discovery pending"
    );
    let original = app.git_state.discovery_error().unwrap().clone();
    drop(paused); // Later submission fails differently: the service has stopped.
    app.execute_command("git-refresh").unwrap();
    assert!(refresh_available(&app));
    assert_eq!(app.git_state.discovery_error(), Some(&original));
    assert!(app.status.contains("Git service has stopped"));
    assert!(!app.status.contains("not in a Git repository"));
}

#[test]
fn discovery_can_be_submitted_after_queue_capacity_returns() {
    let mut app = App::new(Config::default(), None).unwrap();
    let (service, paused) = GitServiceHandle::saturated_for_test();
    app.attach_git_service(service);
    let original = app.git_state.discovery_error().unwrap().clone();
    paused.next_operation();
    app.execute_command("git-refresh").unwrap();
    assert!(!app.git_state.discovery_complete());
    assert_eq!(app.git_state.discovery_error(), Some(&original));
    assert!(!refresh_available(&app));
    assert!(app.status.contains("retrying Git repository discovery"));
}

#[test]
fn synchronous_test_provider_can_recover_failed_discovery() {
    use crate::git::MemoryGitProvider;

    let mut app = App::new(Config::default(), None).unwrap();
    let repository = Repository::new(&app.project_root);
    app.ports.replace_git(Box::new(
        MemoryGitProvider::new(repository.clone()).failing(),
    ));
    app.attach_repository();
    let original = app.git_state.discovery_error().unwrap().clone();
    app.execute_command("git-refresh").unwrap();
    assert_eq!(app.git_state.discovery_error(), Some(&original));
    assert!(app.status_error);
    app.ports
        .replace_git(Box::new(MemoryGitProvider::new(repository.clone())));
    app.execute_command("git-refresh").unwrap();
    assert!(app.git_state.discovery_error().is_none());
    assert_eq!(app.git.repository(), Some(&repository));
    assert!(refresh_available(&app));
    assert!(!app.status_error);
}

#[test]
#[cfg(unix)]
fn persistent_frontend_reattachment_retains_failed_and_pending_discovery() {
    let (mut app, operations) = discovery_app();
    app.persistent_session = true;
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Err(launch_failure()),
    );
    for retry_pending in [false, true] {
        if retry_pending {
            app.execute_command("git-refresh").unwrap();
            next_discovery(&operations);
        }
        let before = git_health(&app);
        let notifications = app.notifications.entries().to_vec();
        app.execute_command("detach").unwrap();
        assert!(matches!(
            app.take_persistent_exit_request(),
            Some(PersistentExitRequest::Detach)
        ));
        app.note_frontend_attached();
        assert_eq!(git_health(&app), before);
        assert_eq!(app.notifications.entries(), notifications);
        assert_eq!(refresh_available(&app), !retry_pending);
        assert!(operations.try_recv().is_err());
    }
}
