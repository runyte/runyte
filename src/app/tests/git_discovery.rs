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
    assert_hidden_files_read_after_refresh(&operations, &repository, &hidden);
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

/// The Git monitor's view of a project: nothing before discovery answers, the
/// root once it is found outside Git, and the repository once one attaches.
#[test]
fn monitor_target_follows_discovery_and_stays_put_while_it_reruns() {
    use crate::git_monitor::GitMonitorTarget;

    let (mut app, operations) = discovery_app();
    let initial = next_discovery(&operations);
    // A project that is a repository never watches its root on the way to
    // its own watch.
    assert_eq!(app.git_monitor_target(), None);
    answer(&mut app, 1, initial, Ok(GitResponse::Discovered(None)));
    let root = GitMonitorTarget::UnattachedRoot(app.project_root.clone());
    assert_eq!(app.git_monitor_target(), Some(root.clone()));

    // Re-registering would report an existing `.git` at once, so the target
    // must not flicker while either kind of repeat discovery runs.
    app.execute_command("git-refresh").unwrap();
    let explicit = next_discovery(&operations);
    assert_eq!(app.git_monitor_target(), Some(root.clone()));
    answer(&mut app, 2, explicit, Ok(GitResponse::Discovered(None)));
    assert!(app.request_automatic_git_discovery());
    let automatic = next_discovery(&operations);
    assert_eq!(app.git_monitor_target(), Some(root.clone()));

    let repository = Repository::new(&app.project_root);
    answer(
        &mut app,
        3,
        automatic,
        Ok(GitResponse::Discovered(Some(repository.clone()))),
    );
    assert_eq!(
        app.git_monitor_target(),
        Some(GitMonitorTarget::Repository(repository))
    );

    // Automatic refresh off: nothing is watched, attached or not.
    app.config.git.refresh_interval_seconds = 0;
    assert_eq!(app.git_monitor_target(), None);
}

#[test]
fn a_failed_discovery_is_not_watched_or_retried_automatically() {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Err(launch_failure()),
    );
    assert_eq!(app.git_monitor_target(), None);
    assert!(!app.request_automatic_git_discovery());
    assert!(operations.try_recv().is_err());
}

/// `.git` appearing is noticed by the monitor, not asked for, so its answer
/// is applied silently; but like any repeat discovery it reads every open
/// file, because buffers opened before `git init` have no staged base.
#[test]
fn automatic_discovery_is_silent_and_reads_every_open_file() {
    let (mut app, operations) = discovery_app();
    let hidden = app.project_root.join("hidden.rs");
    app.buffers[0].path = Some(hidden.clone());
    app.buffers[0].kind = crate::buffer::BufferKind::File;
    app.buffers.push(Buffer::scratch());
    app.syntax.push(None);
    let scratch = app.buffers.len() - 1;
    app.active_mut().retarget(scratch);

    // Not before the first answer, and not with automatic refresh off.
    assert!(!app.request_automatic_git_discovery());
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    app.config.git.refresh_interval_seconds = 0;
    assert!(!app.request_automatic_git_discovery());
    app.config.git.refresh_interval_seconds = 60;

    let status = app.status.clone();
    assert!(app.request_automatic_git_discovery());
    let automatic = next_discovery(&operations);
    assert!(!app.request_automatic_git_discovery(), "one at a time");
    assert_eq!(app.status, status, "nothing is announced while it runs");

    let repository = Repository::new(&app.project_root);
    answer(
        &mut app,
        2,
        automatic,
        Ok(GitResponse::Discovered(Some(repository.clone()))),
    );
    assert_eq!(app.git.repository(), Some(&repository));
    assert_eq!(app.status, status, "the status-line branch says enough");
    assert!(!app.request_automatic_git_discovery());
    assert_hidden_files_read_after_refresh(&operations, &repository, &hidden);
}

/// Key bindings reach the Git workflows without the palette's availability
/// check, so the workflows' own refusal must name the way back too.
#[test]
fn a_key_driven_refusal_names_git_refresh() {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    for character in [' ', 'g', 'g'] {
        press(&mut app, character);
    }
    assert_eq!(app.status, NOT_A_REPOSITORY_REASON);
    assert!(!app.active_buffer().is_git_status());
}

/// Answers the initial discovery with "not a repository" and starts one
/// automatic attempt, as the Git monitor would on seeing `.git` appear.
fn automatic_attempt() -> (App, Receiver<GitOperation>, GitOperation) {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    assert!(app.request_automatic_git_discovery());
    let automatic = next_discovery(&operations);
    (app, operations, automatic)
}

/// `git init` or a clone may still be writing `HEAD` when the monitor's
/// debounce ends, and Git refuses the half-made `.git`. Background activity
/// must not turn that into a latched failure that also stops the watch.
#[test]
fn an_automatic_discovery_failure_is_absence_not_a_latched_error() {
    use crate::git_monitor::GitMonitorTarget;

    let (mut app, operations, automatic) = automatic_attempt();
    answer(
        &mut app,
        2,
        automatic,
        Err(GitError::Failed {
            command: "git rev-parse".to_owned(),
            code: Some(128),
            signal: None,
            stderr: "HEAD is unavailable".to_owned(),
        }),
    );
    assert!(app.git_state.discovery_error().is_none());
    assert!(app.git_state.discovery_complete());
    assert!(app.notifications.entries().is_empty());
    assert!(!app.status_error);
    assert!(app.git_summary().is_none());
    assert_eq!(
        app.git_monitor_target(),
        Some(GitMonitorTarget::UnattachedRoot(app.project_root.clone()))
    );
    // The writes still to come ask again.
    assert!(app.request_automatic_git_discovery());
    next_discovery(&operations);
}

#[test]
fn an_automatic_discovery_the_queue_rejects_is_not_latched() {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    let (service, _paused) = GitServiceHandle::saturated_for_test();
    app.ports.git_service = Some(service);
    assert!(!app.request_automatic_git_discovery());
    assert!(app.git_state.discovery_error().is_none());
    assert!(app.git_state.discovery_complete());
    assert!(app.notifications.entries().is_empty());
    assert!(!app.status_error);
}

/// A change seen while a repeat discovery runs may postdate what that
/// discovery looked at, so one more attempt follows a "not a repository".
#[test]
fn a_change_during_a_repeat_discovery_is_asked_about_after_it() {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    app.execute_command("git-refresh").unwrap();
    let explicit = next_discovery(&operations);
    for _ in 0..3 {
        assert!(!app.request_automatic_git_discovery());
    }
    assert!(operations.try_recv().is_err());
    answer(&mut app, 2, explicit, Ok(GitResponse::Discovered(None)));
    // One attempt for however many changes were seen, and only one.
    let follow_up = next_discovery(&operations);
    assert!(operations.try_recv().is_err());
    answer(&mut app, 3, follow_up, Ok(GitResponse::Discovered(None)));
    assert!(operations.try_recv().is_err());

    // A found repository needs no follow-up.
    app.execute_command("git-refresh").unwrap();
    let explicit = next_discovery(&operations);
    assert!(!app.request_automatic_git_discovery());
    let repository = Repository::new(&app.project_root);
    answer(
        &mut app,
        4,
        explicit,
        Ok(GitResponse::Discovered(Some(repository))),
    );
    assert!(matches!(
        operations.recv_timeout(Duration::from_secs(2)).unwrap(),
        GitOperation::Refresh { .. }
    ));
    assert!(operations.try_recv().is_err());
}

/// Before the first answer nothing is watched, so nothing is owed.
#[test]
fn a_request_before_the_first_answer_leaves_nothing_pending() {
    let (mut app, operations) = discovery_app();
    let initial = next_discovery(&operations);
    assert!(!app.request_automatic_git_discovery());
    answer(&mut app, 1, initial, Ok(GitResponse::Discovered(None)));
    assert!(operations.try_recv().is_err());
}

/// `:git-refresh` while the monitor's discovery runs adopts it: the answer is
/// reported to the person who asked, and no second discovery starts.
#[test]
fn git_refresh_adopts_an_automatic_discovery_in_flight() {
    let (mut app, operations, automatic) = automatic_attempt();
    app.execute_command("git-refresh").unwrap();
    assert_eq!(app.status, "looking for a Git repository in the background");
    assert!(!app.status_error);
    assert!(operations.try_recv().is_err());
    answer(&mut app, 2, automatic, Ok(GitResponse::Discovered(None)));
    assert_eq!(app.status, "this project is not in a Git repository");
}

/// Key bindings skip the palette's availability check, so the workflows give
/// its reason themselves, whichever state discovery is in.
#[test]
fn a_key_driven_refusal_gives_the_palettes_reason_in_every_state() {
    let (mut app, operations) = discovery_app();
    let initial = next_discovery(&operations);
    for character in [' ', 'g', 'g'] {
        press(&mut app, character);
    }
    assert_eq!(app.status, "Git repository discovery is still in progress");

    answer(&mut app, 1, initial, Err(launch_failure()));
    for character in [' ', 'g', 'g'] {
        press(&mut app, character);
    }
    let reason = app
        .command_capabilities()
        .git_project
        .reason()
        .unwrap()
        .to_owned();
    assert!(reason.contains("discovery failed"), "{reason}");
    assert_eq!(app.status, reason);
}

/// A `.git` Git never accepts, with something writing in it, must not be
/// probed for as long as the writes go on. After a few misses in a row the
/// monitor stops asking; `:git-refresh` or a found repository resets that.
#[test]
fn automatic_discovery_stops_after_repeated_misses_until_git_refresh() {
    use super::git_workflows::MAX_AUTOMATIC_DISCOVERY_MISSES;

    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    let mut id = 1;
    // Misses of both kinds count: a refusal and a plain "not a repository".
    for miss in 0..MAX_AUTOMATIC_DISCOVERY_MISSES {
        assert!(app.request_automatic_git_discovery(), "miss {miss}");
        id += 1;
        let result = if miss % 2 == 0 {
            Err(launch_failure())
        } else {
            Ok(GitResponse::Discovered(None))
        };
        answer(&mut app, id, next_discovery(&operations), result);
    }
    assert!(!app.request_automatic_git_discovery());
    assert!(operations.try_recv().is_err());
    assert!(app.git_state.discovery_error().is_none());
    assert!(app.notifications.entries().is_empty());

    // `:git-refresh` asks, and gives the monitor a fresh budget.
    app.execute_command("git-refresh").unwrap();
    id += 1;
    answer(
        &mut app,
        id,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    assert!(app.request_automatic_git_discovery());
    next_discovery(&operations);
}

/// The pending follow-up respects the cap too, so a change seen during the
/// last allowed miss does not buy one more attempt.
#[test]
fn a_pending_follow_up_does_not_exceed_the_miss_cap() {
    use super::git_workflows::MAX_AUTOMATIC_DISCOVERY_MISSES;

    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(None)),
    );
    let mut id = 1;
    for _ in 1..MAX_AUTOMATIC_DISCOVERY_MISSES {
        assert!(app.request_automatic_git_discovery());
        id += 1;
        answer(
            &mut app,
            id,
            next_discovery(&operations),
            Ok(GitResponse::Discovered(None)),
        );
    }
    // The last allowed attempt, with a change seen while it runs.
    assert!(app.request_automatic_git_discovery());
    let last = next_discovery(&operations);
    assert!(!app.request_automatic_git_discovery());
    answer(&mut app, id + 1, last, Ok(GitResponse::Discovered(None)));
    assert!(operations.try_recv().is_err(), "no follow-up past the cap");
    assert!(!app.request_automatic_git_discovery());
}

/// The refresh after a repeat discovery reads only what is on screen; hidden
/// files follow in one best-effort read of their own, so one that cannot be
/// read does not fail the repository's first snapshot.
fn assert_hidden_files_read_after_refresh(
    operations: &Receiver<GitOperation>,
    repository: &Repository,
    hidden: &std::path::Path,
) {
    let refresh = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(&refresh, GitOperation::Refresh { repository: found, spec }
            if found == repository && spec.staged_paths.is_empty()),
        "{refresh:?}"
    );
    let read = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(&read, GitOperation::StagedContents { repository: found, paths }
            if found == repository && paths == &[hidden.to_path_buf()]),
        "{read:?}"
    );
}

/// The batch answer installs bases only for buffers still open when it
/// arrives, like the single read it stands beside.
#[test]
fn a_batch_staged_read_installs_only_live_buffers() {
    let (mut app, operations, automatic) = automatic_attempt();
    let open = app.project_root.join("open.rs");
    let closed = app.project_root.join("closed.rs");
    app.buffers[0].path = Some(open.clone());
    app.buffers[0].kind = crate::buffer::BufferKind::File;
    let repository = Repository::new(&app.project_root);
    answer(
        &mut app,
        2,
        automatic,
        Ok(GitResponse::Discovered(Some(repository))),
    );
    while operations.try_recv().is_ok() {}
    let repository = Repository::new(&app.project_root);
    answer(
        &mut app,
        3,
        GitOperation::StagedContents {
            repository,
            paths: vec![open.clone(), closed.clone()],
        },
        Ok(GitResponse::StagedContents(vec![
            (
                open.clone(),
                crate::git::BaseContent::Text("base\n".to_owned()),
            ),
            (
                closed.clone(),
                crate::git::BaseContent::Text("gone\n".to_owned()),
            ),
        ])),
    );
    assert!(app.git.tracks(&open));
    assert!(!app.git.tracks(&closed));
}

/// A repository attached by the initial discovery, with its first refresh
/// drained, and a log view of it open in the active pane.
fn attached_with_log_view(repository: &Repository) -> (App, Receiver<GitOperation>, usize) {
    let (mut app, operations) = discovery_app();
    answer(
        &mut app,
        1,
        next_discovery(&operations),
        Ok(GitResponse::Discovered(Some(repository.clone()))),
    );
    assert!(matches!(
        operations.recv_timeout(Duration::from_secs(2)).unwrap(),
        GitOperation::Refresh { .. }
    ));
    let mut log = Buffer::scratch();
    log.kind = crate::buffer::BufferKind::GitLog;
    app.buffers.push(log);
    app.syntax.push(None);
    let log = app.buffers.len() - 1;
    app.active_mut().retarget(log);
    (app, operations, log)
}

pub(super) fn empty_snapshot(repository: &Repository, generation: u64) -> RepositorySnapshot {
    RepositorySnapshot {
        repository: repository.clone(),
        generation: RepositoryGeneration::from_raw(generation),
        started_at: Instant::now(),
        requested: RefreshSpec::default(),
        status: crate::git::RepositoryStatus {
            head: crate::git::Head::Branch("main".to_owned()),
            upstream: None,
            divergence: crate::git::Divergence::default(),
            files: Vec::new(),
        },
        stats: crate::git::StatusStats::default(),
        head_oid: Some("1".repeat(40)),
        staged: Vec::new(),
        branches: None,
        staged_diff: None,
        file_diffs: Vec::new(),
        worktrees: None,
        log: None,
        requested_log_anchors: Vec::new(),
        reachable_log_anchors: Vec::new(),
        stashes: None,
        changes: None,
    }
}

/// With a repository attached, `:git-refresh` looks for the repository
/// before reading it, and an unchanged answer is an ordinary refresh: the
/// same repository, its views left open, nothing more announced.
#[test]
fn git_refresh_confirms_an_unchanged_repository_before_refreshing_it() {
    let repository = Repository::new(std::env::temp_dir().join("runyte-unchanged"));
    let (mut app, operations, log) = attached_with_log_view(&repository);

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    assert_eq!(app.status, "refreshing Git in the background");
    // The attached repository stays usable while discovery answers, but a
    // second request waits for this one, and the palette says so.
    assert!(app.command_capabilities().git_project.is_available());
    assert!(!refresh_available(&app));
    app.execute_command("git-refresh").unwrap();
    assert_eq!(app.status, "Git repository discovery is still in progress");
    assert!(operations.try_recv().is_err(), "one attempt at a time");

    answer(
        &mut app,
        2,
        discovery,
        Ok(GitResponse::Discovered(Some(repository.clone()))),
    );
    assert_eq!(app.git.repository(), Some(&repository));
    assert!(!app.closed_buffers.contains(&log));
    let refresh = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(&refresh, GitOperation::Refresh { repository: found, .. } if *found == repository),
        "{refresh:?}"
    );
    assert!(
        operations.try_recv().is_err(),
        "an unchanged repository needs no read of hidden files"
    );
}

/// Issue #211: deleting `.git` under a running editor. `:git-refresh` leaves
/// the workspace as a project found outside Git would start: no repository,
/// Git commands refused with the way back, the root watched for `.git`, and
/// no view of the old repository left open. A read queued before the change
/// cannot attach it again.
#[test]
fn git_refresh_detaches_a_repository_that_is_gone() {
    use crate::git_monitor::GitMonitorTarget;

    let repository = Repository::new(std::env::temp_dir().join("runyte-gone"));
    let (mut app, operations, log) = attached_with_log_view(&repository);
    app.apply_repository_snapshot(empty_snapshot(&repository, 4), true, false);
    assert!(app.git.status().is_some());

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    answer(&mut app, 2, discovery, Ok(GitResponse::Discovered(None)));

    assert!(app.git.repository().is_none());
    assert!(app.git.status().is_none());
    assert_eq!(
        app.status,
        "the Git repository is gone; this project is not in a Git repository"
    );
    assert!(!app.status_error);
    assert_eq!(
        app.command_capabilities().git_project,
        CommandAvailability::Unavailable(NOT_A_REPOSITORY_REASON.to_owned())
    );
    assert!(refresh_available(&app));
    assert_eq!(
        app.git_monitor_target(),
        Some(GitMonitorTarget::UnattachedRoot(app.project_root.clone()))
    );
    assert!(app.closed_buffers.contains(&log));
    assert!(operations.try_recv().is_err(), "nothing is left to read");

    app.apply_repository_snapshot(empty_snapshot(&repository, 5), true, false);
    assert!(app.git.repository().is_none(), "a late read stays dropped");
}

/// Issue #211: `git init` in a project that discovery had placed in a parent
/// repository. The nearer repository replaces the parent, its generations
/// start afresh, and every open file is read against it.
#[test]
fn git_refresh_moves_to_a_nested_repository() {
    let parent = Repository::new(std::env::temp_dir());
    let (mut app, operations, log) = attached_with_log_view(&parent);
    app.apply_repository_snapshot(empty_snapshot(&parent, 9), true, false);
    // Hidden behind the log view now; shown again once the view closes.
    let file = app.project_root.join("file.rs");
    app.buffers[0].path = Some(file.clone());
    app.buffers[0].kind = crate::buffer::BufferKind::File;

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    let nested = Repository::new(&app.project_root);
    answer(
        &mut app,
        2,
        discovery,
        Ok(GitResponse::Discovered(Some(nested.clone()))),
    );

    assert_eq!(app.git.repository(), Some(&nested));
    assert_eq!(
        app.status,
        "the project is in a different Git repository now; refreshing Git in the background"
    );
    assert!(app.closed_buffers.contains(&log));
    assert_eq!(app.active().buffer, 0);
    assert!(app.command_capabilities().git_project.is_available());
    let refresh = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(&refresh, GitOperation::Refresh { repository: found, spec }
            if *found == nested && spec.staged_paths == [file.clone()]),
        "{refresh:?}"
    );

    // The parent's late answer is dropped; the nested repository's first
    // snapshot applies although the parent had counted further.
    app.apply_repository_snapshot(empty_snapshot(&parent, 10), true, false);
    assert_eq!(app.git.repository(), Some(&nested));
    assert!(app.git.status().is_none());
    app.apply_repository_snapshot(empty_snapshot(&nested, 1), true, false);
    assert!(app.git.status().is_some());
}

/// A refresh whose discovery fails leaves the project where a failed first
/// discovery would: no repository, the diagnostic kept, and only another
/// `:git-refresh` to try again.
#[test]
fn a_failed_rediscovery_detaches_the_repository_until_retried() {
    let repository = Repository::new(std::env::temp_dir().join("runyte-refused"));
    let (mut app, operations, log) = attached_with_log_view(&repository);

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    answer(&mut app, 2, discovery, Err(launch_failure()));

    assert!(app.git.repository().is_none());
    assert!(app.closed_buffers.contains(&log));
    assert!(app.status_error);
    assert!(
        app.status.contains("Git repository discovery failed"),
        "{}",
        app.status
    );
    assert!(matches!(
        app.command_capabilities().git_project,
        CommandAvailability::Unavailable(reason) if reason.contains("use :git-refresh to retry")
    ));
    assert_eq!(app.git_monitor_target(), None);
    assert!(refresh_available(&app));
    assert!(operations.try_recv().is_err());
}

/// Runs `git` in `directory` with nothing inherited that could point it at
/// another repository, as the editor's own children run.
fn real_git(directory: &std::path::Path, args: &[&str]) {
    let mut command = std::process::Command::new("git");
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
    ] {
        command.env_remove(variable);
    }
    let output = command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn real_repository(directory: &std::path::Path) {
    real_git(directory, &["init", "-q", "-b", "main"]);
    real_git(directory, &["config", "user.name", "Runyte Test"]);
    real_git(
        directory,
        &["config", "user.email", "runyte@example.invalid"],
    );
}

/// Issue #211 through a real `git`: a project inside a parent repository
/// moves to its own repository after `git init` and `:git-refresh`, back to
/// the parent when that `.git` is deleted, and out of Git when the parent's
/// is deleted too.
#[test]
fn git_refresh_follows_the_repository_that_owns_the_project() {
    use crate::git::GitCliProvider;

    let parent = super::language::temporary("git-nested");
    let project = parent.join("project");
    fs::create_dir_all(&project).unwrap();
    let _removed = RemovedOnDrop(parent.clone());
    let parent = parent.canonicalize().unwrap();
    #[cfg(windows)]
    let parent = crate::windows_fs::ordinary_working_directory(&parent).unwrap();
    let project = parent.join("project");
    real_repository(&parent);
    fs::write(project.join("tracked.txt"), "base\n").unwrap();
    real_git(&parent, &["add", "project/tracked.txt"]);
    real_git(&parent, &["commit", "-qm", "base"]);

    let mut ports = HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
        String::new(),
    )))));
    ports.replace_git(Box::new(
        GitCliProvider::discover(std::env::var_os("PATH").as_deref())
            .expect("these tests need `git` on PATH"),
    ));
    let mut app = App::new_in_isolated_project(&project, ports).unwrap();
    // Windows spells one directory both with and without the `\\?\`
    // prefix, so each side is compared in its canonical spelling.
    let workdir = |app: &App| {
        app.git
            .repository()
            .map(|found| found.workdir().canonicalize().unwrap())
    };
    let canonical_parent = parent.canonicalize().unwrap();
    let canonical_project = project.canonicalize().unwrap();
    assert_eq!(workdir(&app), Some(canonical_parent.clone()));

    real_repository(&project);
    app.execute_command("git-refresh").unwrap();
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(workdir(&app), Some(canonical_project));

    fs::remove_dir_all(project.join(".git")).unwrap();
    app.execute_command("git-refresh").unwrap();
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(workdir(&app), Some(canonical_parent));
    for character in [' ', 'g', 'g'] {
        press(&mut app, character);
    }
    assert!(app.active_buffer().is_git_status(), "{}", app.status);

    fs::remove_dir_all(parent.join(".git")).unwrap();
    app.execute_command("git-refresh").unwrap();
    assert_eq!(workdir(&app), None);
    assert!(!app.active_buffer().is_git_status(), "the list closed");
    for character in [' ', 'g', 'g'] {
        press(&mut app, character);
    }
    assert!(!app.active_buffer().is_git_status());
    assert!(
        app.status.contains("not in a Git repository"),
        "{}",
        app.status
    );
}

/// Removes a fixture directory however the test that made it ends.
struct RemovedOnDrop(std::path::PathBuf);

impl Drop for RemovedOnDrop {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `:git-cancel` on the discovery a refresh starts with stops the refresh;
/// it says nothing about the repository, which stays attached with its
/// views and no latched diagnostic.
#[test]
fn cancelling_a_rediscovery_keeps_the_attached_repository() {
    let repository = Repository::new(std::env::temp_dir().join("runyte-cancelled"));
    let (mut app, operations, log) = attached_with_log_view(&repository);

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    app.apply_git_service_event(GitServiceEvent::Completed {
        id: GitRequestId::from_raw(2),
        operation: discovery,
        result: Box::new(Err(GitError::Unavailable {
            detail: "cancelled; the read result was discarded".to_owned(),
        })),
        state: GitServiceState::Cancelled,
        coalesced: false,
    });

    assert_eq!(app.git.repository(), Some(&repository));
    assert!(app.git_state.discovery_error().is_none());
    assert!(!app.closed_buffers.contains(&log));
    assert!(app.command_capabilities().git_project.is_available());
    assert!(refresh_available(&app));
    assert_eq!(
        app.status,
        "Git repository discovery cancelled; the attached repository is unchanged"
    );
}

/// Reads of the parent repository still in flight when a nested one
/// replaces it are not applied: a staged base would become the new
/// repository's gutter marks, and a merge it knew about would steer commits
/// in the repository attached now.
#[test]
fn reads_of_a_replaced_repository_are_not_applied() {
    let parent = Repository::new(std::env::temp_dir());
    let (mut app, operations, _) = attached_with_log_view(&parent);
    let file = app.project_root.join("file.rs");
    app.buffers[0].path = Some(file.clone());
    app.buffers[0].kind = crate::buffer::BufferKind::File;
    app.merge_ui.inventory = Some(crate::git::ConflictInventory {
        operation: crate::git::RepositoryOperation::Merge {
            parents: vec!["2".repeat(40)],
        },
        head_oid: Some("1".repeat(40)),
        entries: Vec::new(),
        index_identity: String::new(),
        current_identity: String::new(),
        other_identity: String::new(),
    });

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    let nested = Repository::new(&app.project_root);
    answer(
        &mut app,
        2,
        discovery,
        Ok(GitResponse::Discovered(Some(nested.clone()))),
    );
    assert!(app.merge_ui.inventory.is_none());

    answer(
        &mut app,
        3,
        GitOperation::StagedContent {
            repository: parent,
            path: file.clone(),
        },
        Ok(GitResponse::StagedContent {
            path: file.clone(),
            content: crate::git::BaseContent::Text("parent\n".to_owned()),
        }),
    );
    assert!(!app.git.tracks(&file), "the parent's base is not installed");
    answer(
        &mut app,
        4,
        GitOperation::StagedContent {
            repository: nested,
            path: file.clone(),
        },
        Ok(GitResponse::StagedContent {
            path: file.clone(),
            content: crate::git::BaseContent::Text("nested\n".to_owned()),
        }),
    );
    assert!(app.git.tracks(&file), "the attached repository's base is");
}

/// A revision comparison names its repository, so `:git-refresh` there
/// re-runs it only after discovery confirms that repository is still the
/// project's; a deleted one closes the comparison instead.
#[test]
fn a_comparison_is_rerun_only_after_discovery_confirms_its_repository() {
    use crate::git::{ComparisonTarget, RevisionComparison};

    let repository = Repository::new(std::env::temp_dir().join("runyte-comparison"));
    let (mut app, operations, _) = attached_with_log_view(&repository);
    let comparison = RevisionComparison {
        target: ComparisonTarget::Branch {
            reference: "refs/heads/feature".into(),
            label: "feature".into(),
        },
        left_label: "main".into(),
        right_label: "feature".into(),
        left_oid: "a".repeat(40),
        right_oid: "b".repeat(40),
        files: Vec::new(),
    };
    app.show_revision_comparison(repository.clone(), comparison.clone(), true);
    let view = app.active().buffer;

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    assert!(
        operations.try_recv().is_err(),
        "nothing runs before discovery"
    );
    answer(
        &mut app,
        2,
        discovery,
        Ok(GitResponse::Discovered(Some(repository.clone()))),
    );
    let mut followed = Vec::new();
    while let Ok(operation) = operations.try_recv() {
        followed.push(operation);
    }
    assert!(
        followed
            .iter()
            .any(|operation| matches!(operation, GitOperation::CompareRevisions { .. })),
        "{followed:?}"
    );

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    answer(&mut app, 3, discovery, Ok(GitResponse::Discovered(None)));
    assert!(app.closed_buffers.contains(&view));
    assert!(
        operations.try_recv().is_err(),
        "{:?}",
        operations.try_recv()
    );
}

/// A merge still running in the parent when a nested repository replaces it
/// is reported when it ends, but its conflicts do not become the merge state
/// of the repository attached now.
#[test]
fn a_late_merge_in_a_replaced_repository_does_not_restore_its_conflicts() {
    let parent = Repository::new(std::env::temp_dir());
    let (mut app, operations, _) = attached_with_log_view(&parent);
    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    let nested = Repository::new(&app.project_root);
    answer(
        &mut app,
        2,
        discovery,
        Ok(GitResponse::Discovered(Some(nested.clone()))),
    );

    let mutation = GitMutation::Stage(Vec::new());
    answer(
        &mut app,
        3,
        GitOperation::Mutate {
            repository: parent.clone(),
            mutation: mutation.clone(),
            refresh: RefreshSpec::default(),
        },
        Ok(GitResponse::Merged {
            applied: crate::git::MergeApplyResult {
                diagnostic: None,
                outcome: crate::git::MergeApplied::Conflicted,
                inventory: crate::git::ConflictInventory {
                    operation: crate::git::RepositoryOperation::Merge {
                        parents: vec!["2".repeat(40)],
                    },
                    head_oid: Some("1".repeat(40)),
                    entries: Vec::new(),
                    index_identity: String::new(),
                    current_identity: String::new(),
                    other_identity: String::new(),
                },
            },
            response: Box::new(GitResponse::Mutation {
                mutation,
                applied_paths: Vec::new(),
                summary: None,
                failure: None,
                snapshot: Box::new(Ok(empty_snapshot(&parent, 1))),
            }),
        }),
    );

    assert_eq!(app.git.repository(), Some(&nested));
    assert!(app.merge_ui.inventory.is_none());
    assert!(app.merge_ui.conflict_buffer.is_none());
}

/// A `:git-refresh` whose look cannot be queued says nothing about the
/// attached repository: it stays attached and usable, with no failure
/// latched over it, and the refresh can simply be asked for again.
#[test]
fn a_rediscovery_the_queue_rejects_keeps_the_attached_repository() {
    let mut app = App::new(Config::default(), None).unwrap();
    let (service, paused) = GitServiceHandle::saturated_for_test();
    app.attach_git_service(service);
    paused.next_operation();
    app.execute_command("git-refresh").unwrap();
    let discovery = GitOperation::Discover {
        start: app.project_root.clone(),
    };
    let repository = Repository::new(std::env::temp_dir().join("runyte-busy"));
    answer(
        &mut app,
        1,
        discovery,
        Ok(GitResponse::Discovered(Some(repository.clone()))),
    );
    assert_eq!(app.git.repository(), Some(&repository));
    assert!(app.git_state.discovery_error().is_none());

    app.execute_command("git-refresh").unwrap();

    assert_eq!(app.git.repository(), Some(&repository));
    assert!(app.git_state.discovery_error().is_none());
    assert!(app.git_state.discovery_complete());
    assert!(
        app.status.contains("could not be queued")
            && app.status.contains("the attached repository is unchanged"),
        "{}",
        app.status
    );
    assert!(app.command_capabilities().git_project.is_available());
    assert!(refresh_available(&app));
}

/// A read of the parent that fails or is cancelled after a nested repository
/// replaced it reports nothing and leaves the nested repository's state
/// alone: no stale mark, no refresh asked for on its account.
#[test]
fn late_failures_in_a_replaced_repository_are_not_reported() {
    let parent = Repository::new(std::env::temp_dir());
    let (mut app, operations, _) = attached_with_log_view(&parent);
    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    let nested = Repository::new(&app.project_root);
    answer(
        &mut app,
        2,
        discovery,
        Ok(GitResponse::Discovered(Some(nested.clone()))),
    );
    while operations.try_recv().is_ok() {}
    app.apply_repository_snapshot(empty_snapshot(&nested, 1), true, false);
    let status = app.status.clone();

    answer(
        &mut app,
        3,
        GitOperation::Refresh {
            repository: parent.clone(),
            spec: RefreshSpec::default(),
        },
        Err(GitError::Failed {
            command: "git status".to_owned(),
            code: Some(128),
            signal: None,
            stderr: "not a git repository".to_owned(),
        }),
    );
    assert_eq!(app.status, status);
    assert!(!app.status_error);
    assert!(!app.git_state.snapshot_stale());

    for state in [
        GitServiceState::Cancelled,
        GitServiceState::CompletedWithUncertainState,
    ] {
        app.apply_git_service_event(GitServiceEvent::Completed {
            id: GitRequestId::from_raw(4),
            operation: GitOperation::Refresh {
                repository: parent.clone(),
                spec: RefreshSpec::default(),
            },
            result: Box::new(Err(GitError::Cancelled {
                command: "git status".to_owned(),
            })),
            state,
            coalesced: false,
        });
    }
    assert_eq!(app.status, status);
    assert!(!app.git_state.snapshot_stale());
    assert!(
        operations.try_recv().is_err(),
        "nothing is refreshed for a repository no longer attached"
    );
    assert_eq!(app.git.repository(), Some(&nested));
}

/// `Space g c` that joined a refresh of the parent asks for one more read
/// when that refresh answers. If a nested repository replaced the parent in
/// between, the late answer asks the nested repository for nothing.
#[test]
fn a_late_commit_open_read_of_a_replaced_repository_is_not_retried() {
    let parent = Repository::new(std::env::temp_dir());
    let (mut app, operations, _) = attached_with_log_view(&parent);
    app.execute_command("git-commit").unwrap();
    let preflight = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(preflight, GitOperation::Conflicts { .. }),
        "{preflight:?}"
    );
    answer(
        &mut app,
        3,
        preflight,
        Ok(GitResponse::Conflicts(crate::git::ConflictInventory {
            operation: crate::git::RepositoryOperation::Idle,
            head_oid: Some("1".repeat(40)),
            entries: Vec::new(),
            index_identity: String::new(),
            current_identity: String::new(),
            other_identity: String::new(),
        })),
    );
    let commit_read = operations.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(
        matches!(&commit_read, GitOperation::Refresh { repository, .. } if *repository == parent),
        "{commit_read:?}"
    );

    app.execute_command("git-refresh").unwrap();
    let discovery = next_discovery(&operations);
    let nested = Repository::new(&app.project_root);
    answer(
        &mut app,
        5,
        discovery,
        Ok(GitResponse::Discovered(Some(nested.clone()))),
    );
    while operations.try_recv().is_ok() {}

    app.apply_git_service_event(GitServiceEvent::Completed {
        id: GitRequestId::from_raw(4),
        operation: commit_read,
        result: Box::new(Ok(GitResponse::Snapshot(Box::new(empty_snapshot(
            &parent, 1,
        ))))),
        state: GitServiceState::Completed,
        coalesced: true,
    });

    assert!(
        operations.try_recv().is_err(),
        "nothing is read on the replaced repository's account"
    );
    assert!(!app.active_buffer().is_commit_message());
    assert_eq!(app.git.repository(), Some(&nested));
}
