// SPDX-License-Identifier: MPL-2.0

//! Git can be slow to answer a command that opens a page. Whoever is typing
//! elsewhere by then must not lose a key to the page.

use super::git_discovery::empty_snapshot;
use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app, run_command};
use super::merge_review_keys::configure;
use super::*;
use crate::git::{DiffScope, GitProvider};
use std::sync::mpsc::Receiver;

/// What Git says to one of the requests for a page.
fn git_says(fixture: &MergeFixture, operation: &GitOperation) -> GitResponse {
    let git = fixture.provider();
    match operation {
        GitOperation::Diff {
            repository,
            scope,
            path,
        } => GitResponse::Diff {
            scope: *scope,
            path: path.clone(),
            text: git.diff(repository, *scope, path.as_deref()).unwrap(),
        },
        GitOperation::FileComparison {
            repository,
            scope,
            path,
        } => GitResponse::FileComparison {
            scope: *scope,
            path: path.clone(),
            comparison: git.file_comparison(repository, *scope, path).unwrap(),
        },
        GitOperation::Branches { repository } => {
            GitResponse::Branches(git.branch_list(repository).unwrap())
        }
        GitOperation::Worktrees { repository } => {
            GitResponse::Worktrees(git.worktrees(repository).unwrap())
        }
        GitOperation::Stashes { repository } => {
            GitResponse::Stashes(git.stashes(repository).unwrap())
        }
        GitOperation::SearchCommits { repository } => {
            GitResponse::SearchCommits(git.search_commits(repository).unwrap())
        }
        GitOperation::Conflicts { repository } => {
            GitResponse::Conflicts(git.conflicts(repository).unwrap())
        }
        GitOperation::Log {
            repository,
            request,
        } => GitResponse::Log {
            request: request.clone(),
            page: git.log_page(repository, request).unwrap(),
        },
        GitOperation::Network {
            repository,
            request,
        } => GitResponse::Network {
            request: request.clone(),
            page: git.network_page(repository, request).unwrap(),
        },
        GitOperation::CommitDetail { repository, oid } => {
            GitResponse::CommitDetail(git.commit_detail(repository, oid).unwrap())
        }
        GitOperation::Blame {
            repository,
            request,
            source,
        } => GitResponse::Blame {
            source: source.clone(),
            lines: git.blame(repository, request).unwrap(),
        },
        GitOperation::CompareRevisions { repository, target } => {
            GitResponse::RevisionComparison(git.compare_revisions(repository, target).unwrap())
        }
        GitOperation::RevisionFile {
            repository,
            comparison,
            file,
            split,
        } => GitResponse::RevisionFile(
            git.revision_file(repository, comparison, file, *split)
                .unwrap(),
        ),
        GitOperation::Refresh { repository, .. } => {
            let mut snapshot = empty_snapshot(repository, 1);
            snapshot.status = git.status(repository).unwrap();
            snapshot.staged_diff = Some(git.diff(repository, DiffScope::Staged, None).unwrap());
            GitResponse::Snapshot(Box::new(snapshot))
        }
        _ => panic!("unexpected {operation:?}"),
    }
}

/// One page, the place it is asked for from, and how to tell that it is open.
pub(super) struct Page {
    pub(super) name: &'static str,
    /// Pages to open first.
    from: &'static [fn(&mut App)],
    pub(super) ask: fn(&mut App),
    pub(super) is_open: fn(&App) -> bool,
}

fn scope(app: &App) -> BindingScope {
    app.key_binding_scope()
}

fn select_row(app: &mut App, needle: &str) {
    let text = app.active_buffer().to_string();
    let row = text
        .lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no {needle} in {text}"));
    let offset = app.active_buffer().line_to_offset(row);
    app.active_mut().replace_selection(Selection::point(offset));
}

fn compare_feature(app: &mut App) {
    select_row(app, "feature");
    run_command(app, "git-compare");
}

fn generated(app: &App, matches: fn(&GeneratedViewIdentity) -> bool) -> bool {
    app.active_buffer()
        .generated_view_identity()
        .is_some_and(matches)
}

pub(super) const PAGES: &[Page] = &[
    Page {
        name: "git-log",
        from: &[],
        ask: |app| run_command(app, "git-log"),
        is_open: |app| app.active_buffer().is_git_log(),
    },
    Page {
        name: "git-branches",
        from: &[],
        ask: |app| run_command(app, "git-branches"),
        is_open: |app| app.active_buffer().is_git_branches(),
    },
    Page {
        name: "git-worktrees",
        from: &[],
        ask: |app| run_command(app, "git-worktrees"),
        is_open: |app| app.active_buffer().is_git_worktrees(),
    },
    Page {
        name: "git-stashes",
        from: &[],
        ask: |app| run_command(app, "git-stashes"),
        is_open: |app| app.active_buffer().is_git_stash(),
    },
    Page {
        name: "git-diff",
        from: &[],
        ask: |app| run_command(app, "git-diff"),
        is_open: |app| {
            generated(app, |id| {
                matches!(id, GeneratedViewIdentity::GitDiff { .. })
            })
        },
    },
    Page {
        name: "git-blame-file",
        from: &[],
        ask: |app| run_command(app, "git-blame-file"),
        is_open: |app| app.active_buffer().is_git_blame(),
    },
    Page {
        name: "git-index",
        from: &[],
        ask: |app| run_command(app, "git-index"),
        is_open: |app| generated(app, |id| matches!(id, GeneratedViewIdentity::GitIndex)),
    },
    Page {
        name: "git-diff-side-by-side",
        from: &[],
        ask: |app| run_command(app, "git-diff-side-by-side"),
        is_open: |app| app.panes.len() == 2,
    },
    Page {
        name: "git-search-commits",
        from: &[],
        ask: |app| run_command(app, "git-search-commits"),
        is_open: |app| app.list.is_some(),
    },
    Page {
        name: "git-conflicts",
        from: &[],
        ask: |app| run_command(app, "git-conflicts"),
        is_open: |app| app.active_buffer().is_git_conflicts(),
    },
    Page {
        name: "git-network",
        from: &[],
        ask: |app| run_command(app, "git-network"),
        is_open: |app| app.active_buffer().is_git_network(),
    },
    Page {
        name: "a commit in the log",
        from: &[|app| run_command(app, "git-log")],
        ask: |app| key(app, KeyCode::Enter, Modifiers::NONE),
        is_open: |app| matches!(app.active_buffer().kind, BufferKind::GitCommit { .. }),
    },
    Page {
        name: "a commit in the network",
        from: &[|app| run_command(app, "git-network")],
        ask: |app| key(app, KeyCode::Enter, Modifiers::NONE),
        is_open: |app| matches!(app.active_buffer().kind, BufferKind::GitCommit { .. }),
    },
    Page {
        name: "a comparison",
        from: &[|app| run_command(app, "git-branches")],
        ask: compare_feature,
        is_open: |app| scope(app) == BindingScope::GitComparison,
    },
    Page {
        name: "a file of a comparison",
        from: &[|app| run_command(app, "git-branches"), compare_feature],
        ask: |app| {
            select_row(app, "other");
            key(app, KeyCode::Enter, Modifiers::NONE);
        },
        is_open: |app| scope(app) != BindingScope::GitComparison,
    },
    Page {
        name: "both sides of a file of a comparison",
        from: &[|app| run_command(app, "git-branches"), compare_feature],
        ask: |app| {
            select_row(app, "other");
            context_action(app, 'd');
        },
        is_open: |app| app.panes.len() == 2,
    },
];

/// A repository with a staged and an unstaged change.
pub(super) fn changed() -> MergeFixture {
    let fixture = MergeFixture::new(true, false);
    fs::write(fixture.0.join("file"), "staged\n").unwrap();
    fixture.git(&["add", "file"]);
    fs::write(fixture.0.join("file"), "one two three\nfour\n").unwrap();
    fixture
}

/// The place that the page is asked for from.
pub(super) fn before(fixture: &MergeFixture, page: &Page) -> (App, Receiver<GitOperation>) {
    let (mut app, operations) = git_app(fixture);
    for open in page.from {
        open(&mut app);
        reply(fixture, &mut app, &operations);
        settle(&mut app, &operations);
    }
    (app, operations)
}

pub(super) fn reply(fixture: &MergeFixture, app: &mut App, operations: &Receiver<GitOperation>) {
    answer(app, operations, |operation| {
        Ok(git_says(fixture, operation))
    });
}

/// Leaves out what opening a page reads in the background.
fn settle(app: &mut App, operations: &Receiver<GitOperation>) {
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();
}

/// What someone did since the command, and whether it is undisturbed.
type Case = (&'static str, fn(&mut App), fn(&App) -> bool);

fn focus_tree(app: &mut App) {
    app.directory_tree.visible = true;
    app.directory_tree.focused = true;
}

const OCCUPIED: &[Case] = &[
    (
        "a prompt",
        |app| type_text(app, ":ab"),
        |app| app.mode == Mode::Command && app.command == "ab",
    ),
    (
        "a search prompt",
        |app| type_text(app, "/ab"),
        |app| app.mode == Mode::Command && app.command == "ab",
    ),
    (
        "the finder",
        |app| type_text(app, " f"),
        |app| app.picker.is_some(),
    ),
    (
        "a list",
        |app| type_text(app, " bb"),
        |app| app.list.is_some(),
    ),
    (
        "half a key sequence",
        |app| press(app, 'g'),
        |app| !app.pending_sequence().is_empty(),
    ),
    (
        "a Vim operator",
        |app| {
            configure(app, "keys: {preset: vim}");
            press(app, 'd');
        },
        |app| app.binding_mode_name().as_deref() == Some("delete-pending"),
    ),
    (
        "a macro",
        |app| {
            let left = InputEvent::Key(KeyStroke::plain(KeyCode::Left));
            app.macros.insert('a', vec![left; 400]);
            app.replay_macro('a', 1).unwrap();
        },
        |app| app.macro_replay_pending(),
    ),
    (
        "another pane",
        |app| type_text(app, " wv"),
        |app| app.panes.len() == 2,
    ),
    (
        "another buffer",
        |app| app.open_scratch_buffer(),
        |app| app.active_buffer().path.is_none(),
    ),
    (
        "a terminal",
        |app| {
            let terminal = app.terminals.insert_test_session(80, 24);
            app.active_mut().terminal = Some(terminal);
            app.mode = Mode::Insert;
        },
        |app| app.active_terminal().is_some() && app.mode == Mode::Insert,
    ),
    ("the directory tree", focus_tree, |app| {
        app.directory_tree.focused
    }),
];

#[test]
fn a_git_page_does_not_open_while_someone_does_something_else() {
    let fixture = changed();
    for page in PAGES {
        for (case, occupy, undisturbed) in OCCUPIED {
            // All pages follow one rule, so two of them go through every case.
            if !matches!(page.name, "git-log" | "git-diff-side-by-side")
                && !matches!(*case, "a prompt" | "the finder" | "another pane")
            {
                continue;
            }
            let case = format!("{} under {case}", page.name);
            let (mut app, operations) = before(&fixture, page);
            (page.ask)(&mut app);
            occupy(&mut app);
            assert!(undisturbed(&app), "{case}: {:?}", app.status);
            let shown = (app.active().buffer, app.panes.len(), app.command.clone());
            reply(&fixture, &mut app, &operations);
            assert!(undisturbed(&app), "{case}: {:?}", app.status);
            let now = (app.active().buffer, app.panes.len(), app.command.clone());
            assert_eq!(now, shown, "{case}");
            assert!(
                app.status.contains("the Git page did not open")
                    && app.status.ends_with("ask for it again"),
                "{case}: {:?}",
                app.status
            );
            assert_eq!(app.unread_notification_counts().warnings, 1, "{case}");
            let kept = app.notifications().render().text;
            assert!(kept.contains("Git page did not open"), "{case}: {kept}");
        }
    }
}

/// Nothing can be typed into these pages, so having moved is no reason.
#[test]
fn a_git_page_opens_after_the_cursor_moved() {
    let fixture = changed();
    for page in PAGES {
        for keys in ["", "l", "j"] {
            let (mut app, operations) = before(&fixture, page);
            (page.ask)(&mut app);
            type_text(&mut app, keys);
            reply(&fixture, &mut app, &operations);
            assert!(
                (page.is_open)(&app),
                "{} {keys:?}: {:?}",
                page.name,
                app.status
            );
            assert_eq!(app.unread_notification_counts().warnings, 0);
        }
    }
}

#[test]
fn what_was_typed_goes_on_after_a_late_git_page() {
    let fixture = changed();
    for page in PAGES {
        let (mut app, operations) = before(&fixture, page);
        (page.ask)(&mut app);
        type_text(&mut app, ":ab");
        reply(&fixture, &mut app, &operations);
        press(&mut app, 'c');
        assert_eq!(app.command, "abc", "{}", page.name);
        assert_eq!(app.mode, Mode::Command, "{}", page.name);
        // The prompt covers the message line, so the reason waits for it.
        key(&mut app, KeyCode::Escape, Modifiers::NONE);
        let shown = app.displayed_status_message();
        assert!(shown.contains("did not open"), "{}: {shown}", page.name);
        assert!(app.displayed_status_message_is_error(), "{}", page.name);
        // Asked for again, it opens.
        settle(&mut app, &operations);
        (page.ask)(&mut app);
        reply(&fixture, &mut app, &operations);
        assert!((page.is_open)(&app), "{}: {:?}", page.name, app.status);
    }
}

#[test]
fn a_git_page_opens_from_wherever_it_was_asked_for() {
    const BOUND: &str = r#"
key-tables:
  text-normal:
    bind:
      F6: git-log
      F7 a: git-log
      F8: [move-right, move-left, git-log]
      F9: {action: mode-enter, arg: log-keys}
  log-keys:
    inherits: text-normal
    after-each: [{action: mode-enter, arg: normal}]
    bind:
      a: git-log
"#;
    fn function(app: &mut App, number: u8) {
        key(app, KeyCode::Function(number), Modifiers::NONE);
    }
    type Case = (&'static str, fn(&mut App));
    let cases: &[Case] = &[
        ("the palette", |app| {
            type_text(app, ":git-lo");
            key(app, KeyCode::Tab, Modifiers::NONE);
            key(app, KeyCode::Enter, Modifiers::NONE);
        }),
        ("a default key", |app| type_text(app, " gl")),
        ("Vim", |app| {
            configure(app, "keys: {preset: vim}");
            run_command(app, "git-log");
        }),
        ("one command from Insert", |app| {
            configure(app, "keys: {preset: vim}");
            press(app, 'i');
            key(app, KeyCode::Char('o'), Modifiers::CONTROL);
            run_command(app, "git-log");
        }),
        ("Normal that types text", |app| {
            configure(
                app,
                "key-tables: {text-normal: {unbound-keys: pass-to-buffer}}",
            );
            run_command(app, "git-log");
        }),
        ("a binding", |app| function(app, 6)),
        ("a key sequence", |app| {
            function(app, 7);
            press(app, 'a');
        }),
        ("the last step of a program", |app| function(app, 8)),
        ("a submode", |app| {
            function(app, 9);
            press(app, 'a');
        }),
        ("the end of a macro", |app| {
            let mut inputs: Vec<InputEvent> = vec![KeyStroke::plain(KeyCode::Left).into(); 127];
            inputs.push(KeyStroke::plain(KeyCode::Function(6)).into());
            app.macros.insert('a', inputs);
            app.replay_macro('a', 1).unwrap();
            app.advance_macro_replay().unwrap();
            assert!(!app.macro_replay_pending());
        }),
        ("a macro being recorded", |app| {
            app.recording_macro = Some('b');
            run_command(app, "git-log");
        }),
        ("a split", |app| {
            type_text(app, " wv");
            run_command(app, "git-log");
        }),
        ("a terminal", |app| {
            let terminal = app.terminals.insert_test_session(80, 24);
            app.active_mut().terminal = Some(terminal);
            run_command(app, "git-log");
        }),
    ];
    let fixture = changed();
    for (case, ask) in cases {
        let (mut app, operations) = before(&fixture, &PAGES[0]);
        configure(&mut app, BOUND);
        ask(&mut app);
        reply(&fixture, &mut app, &operations);
        assert!(app.active_buffer().is_git_log(), "{case}: {:?}", app.status);
        assert!(app.active_terminal().is_none(), "{case}");
        assert_eq!(app.mode, Mode::Normal, "{case}");
        assert_eq!(app.unread_notification_counts().warnings, 0, "{case}");
    }
}

fn complete(app: &mut App, id: GitRequestId, operation: GitOperation, response: GitResponse) {
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        state: GitServiceState::Completed,
        operation,
        result: Box::new(Ok(response)),
        coalesced: false,
    });
}

/// The page asked for last is the one to see, whichever answer comes first.
#[test]
fn only_the_last_git_page_asked_for_opens() {
    let fixture = changed();
    for (first, second) in [
        ("git-log", "git-worktrees"),
        ("git-log", "git-log"),
        ("git-conflicts", "git-stashes"),
        ("git-stashes", "git-conflicts"),
        ("git-network", "git-index"),
    ] {
        for newest_first in [false, true] {
            let case = format!("{first}, {second}, {newest_first}");
            let (mut app, operations) = before(&fixture, &PAGES[0]);
            run_command(&mut app, first);
            run_command(&mut app, second);
            let mut ids: Vec<_> = app.git_state.action_origins_mut().keys().copied().collect();
            ids.sort_by_key(|id| id.get());
            let mut waiting: Vec<_> = ids.into_iter().zip(operations.try_iter()).collect();
            assert_eq!(waiting.len(), 2, "{case}");
            if newest_first {
                waiting.reverse();
            }
            for (id, operation) in waiting {
                let response = git_says(&fixture, &operation);
                complete(&mut app, id, operation, response);
            }
            let page = PAGES.iter().find(|page| page.name == second).unwrap();
            assert!((page.is_open)(&app), "{case}: {:?}", app.status);
            assert_eq!(app.unread_notification_counts().warnings, 0, "{case}");
        }
    }
}

/// Reading an open page again is no reason to speak up or to take the focus.
#[test]
fn an_open_git_page_is_refreshed_in_silence() {
    for command in [
        "git-log",
        "git-branches",
        "git-worktrees",
        "git-stashes",
        "git-network",
        "git-conflicts",
    ] {
        let page = PAGES.iter().find(|page| page.name == command).unwrap();
        let fixture = changed();
        let (mut app, operations) = before(&fixture, page);
        run_command(&mut app, command);
        reply(&fixture, &mut app, &operations);
        settle(&mut app, &operations);
        let list = app.active().buffer;
        if command == "git-log" || command == "git-network" {
            fixture.git(&["commit", "-qm", "another commit"]);
        } else if command == "git-branches" {
            fixture.git(&["branch", "another"]);
        }
        let before = app.buffers[list].to_string();
        run_command(&mut app, command);
        type_text(&mut app, ":ab");
        answer(&mut app, &operations, |operation| {
            let mut response = git_says(&fixture, operation);
            if let (GitOperation::Refresh { repository, spec }, GitResponse::Snapshot(snapshot)) =
                (operation, &mut response)
            {
                let git = fixture.provider();
                snapshot.requested = spec.clone();
                snapshot.requested_log_anchors = spec.log_anchors.clone();
                snapshot.log = Some(git.log_page(repository, &Default::default()).unwrap());
            }
            Ok(response)
        });
        assert_eq!(app.command, "ab", "{command}");
        assert_eq!(app.active().buffer, list, "{command}");
        assert_eq!(app.unread_notification_counts().warnings, 0, "{command}");
        if matches!(command, "git-log" | "git-network" | "git-branches") {
            assert_ne!(app.buffers[list].to_string(), before, "{command}");
        }
    }
}

/// Someone who has gone to the page by then has it in front of them.
#[test]
fn a_git_page_that_someone_went_to_meanwhile_says_nothing() {
    let fixture = changed();
    for name in [
        "git-log",
        "git-network",
        "git-diff",
        "git-index",
        "a commit in the log",
        "a comparison",
    ] {
        let page = PAGES.iter().find(|page| page.name == name).unwrap();
        for goes_there in [true, false] {
            let (mut app, operations) = before(&fixture, page);
            (page.ask)(&mut app);
            reply(&fixture, &mut app, &operations);
            let opened = app.active().buffer;
            key(&mut app, KeyCode::Char('o'), Modifiers::CONTROL);
            assert!(!(page.is_open)(&app), "{name}");
            settle(&mut app, &operations);
            (page.ask)(&mut app);
            if goes_there {
                key(&mut app, KeyCode::Char('i'), Modifiers::CONTROL);
                assert_eq!(app.active().buffer, opened, "{name}");
            } else {
                app.open_scratch_buffer();
            }
            reply(&fixture, &mut app, &operations);
            assert_eq!((page.is_open)(&app), goes_there, "{name}");
            assert_eq!(
                app.status.contains("did not open"),
                !goes_there,
                "{name}: {:?}",
                app.status
            );
            let warnings = app.unread_notification_counts().warnings;
            assert_eq!(warnings, usize::from(!goes_there), "{name}");
        }
    }
}

/// Hidden, the page is shown again, and the refreshes nobody asked for leave
/// it hidden.
#[test]
fn git_index_shows_its_hidden_page_again_only_when_asked() {
    let page = PAGES.iter().find(|page| page.name == "git-index").unwrap();
    let fixture = changed();
    let (mut app, operations) = before(&fixture, page);
    let file = app.active().buffer;
    run_command(&mut app, "git-index");
    reply(&fixture, &mut app, &operations);
    let index = app.active().buffer;
    assert!((page.is_open)(&app));
    press(&mut app, 'j');
    // Another pane keeps its place in the page.
    app.split(Axis::Horizontal, None).unwrap();
    let kept = app
        .panes
        .keys()
        .copied()
        .find(|pane| *pane != app.active_pane)
        .unwrap();
    let place = app.panes[&kept].selection.clone();
    key(&mut app, KeyCode::Char('o'), Modifiers::CONTROL);
    assert_eq!(app.active().buffer, file);
    settle(&mut app, &operations);

    fs::write(fixture.0.join("added"), "added\n").unwrap();
    fixture.git(&["add", "added"]);
    let repository = fixture.repository();
    let mut snapshot = empty_snapshot(&repository, 1);
    snapshot.status = fixture.provider().status(&repository).unwrap();
    snapshot.staged_diff = Some("refreshed\n".to_owned());
    app.apply_repository_snapshot(snapshot, true, false);
    assert_eq!(app.active().buffer, file);
    assert!(app.buffers[index].to_string().contains("refreshed"));

    // Typing elsewhere, only the text is brought up to date.
    run_command(&mut app, "git-index");
    type_text(&mut app, ":ab");
    reply(&fixture, &mut app, &operations);
    assert_eq!(app.active().buffer, file);
    assert_eq!(app.command, "ab");
    assert!(app.status.contains("the Git page did not open"));
    assert!(app.buffers[index].to_string().contains("+added"));
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    settle(&mut app, &operations);

    run_command(&mut app, "git-index");
    reply(&fixture, &mut app, &operations);
    assert_eq!(app.active().buffer, index, "{:?}", app.status);
    assert_eq!(app.panes[&kept].selection, place);
    assert_eq!(app.unread_notification_counts().warnings, 1);
    key(&mut app, KeyCode::Char('o'), Modifiers::CONTROL);
    assert_eq!(app.active().buffer, file);
    // In front already, the page keeps the cursor where it is.
    key(&mut app, KeyCode::Char('i'), Modifiers::CONTROL);
    assert_eq!(app.active().buffer, index);
    press(&mut app, 'j');
    let place = app.active().selection.clone();
    settle(&mut app, &operations);
    run_command(&mut app, "git-index");
    reply(&fixture, &mut app, &operations);
    assert_eq!(app.active().selection, place);
}

/// The cursor stays where it has moved to while Git was reading.
#[test]
fn a_refreshed_git_network_keeps_the_cursor_on_its_commit() {
    let page = PAGES.iter().find(|page| page.name == "git-network");
    let fixture = changed();
    let (mut app, operations) = before(&fixture, page.unwrap());
    run_command(&mut app, "git-network");
    reply(&fixture, &mut app, &operations);
    settle(&mut app, &operations);
    let first = app.selected_network_oid().unwrap();
    run_command(&mut app, "git-network");
    press(&mut app, 'j');
    let second = app.selected_network_oid().unwrap();
    assert_ne!(first, second);
    fixture.git(&["commit", "-qm", "another commit"]);
    reply(&fixture, &mut app, &operations);
    assert!(app.active_buffer().to_string().contains("another commit"));
    assert_eq!(app.selected_network_oid(), Some(second));
}

/// An approved merge that stops at conflicts shows them, unless someone has
/// moved on since.
#[test]
fn the_conflicts_of_a_merge_do_not_open_over_a_prompt() {
    for (keys, opens) in [("", true), ("l", true), (":ab", false), (" f", false)] {
        let fixture = MergeFixture::new(true, true);
        let (mut app, operations) = fixture.app();
        fixture.review(&mut app, &operations);
        settle(&mut app, &operations);
        press(&mut app, 'a');
        assert!(app.merge_ui.review.is_none(), "{:?}", app.status);
        let buffer = app.active().buffer;
        type_text(&mut app, keys);
        let operation = operations.recv_timeout(Duration::from_secs(1)).unwrap();
        let GitOperation::Mutate {
            repository,
            mutation,
            ..
        } = &operation
        else {
            panic!("expected the merge, got {operation:?}")
        };
        let GitMutation::Merge(plan) = mutation else {
            panic!("expected the merge, got {mutation:?}")
        };
        let response = GitResponse::Merged {
            applied: fixture.provider().apply_merge(repository, plan).unwrap(),
            response: Box::new(GitResponse::Mutation {
                mutation: mutation.clone(),
                applied_paths: Vec::new(),
                summary: None,
                failure: None,
                snapshot: Box::new(Ok(empty_snapshot(repository, 1))),
            }),
        };
        let id = *app.git_state.action_origins_mut().keys().next().unwrap();
        complete(&mut app, id, operation, response);
        assert_eq!(app.active_buffer().is_git_conflicts(), opens, "{keys:?}");
        assert!(app.merge_ui.inventory.is_some(), "{keys:?}");
        if opens {
            assert_eq!(app.unread_notification_counts().warnings, 0, "{keys:?}");
            continue;
        }
        assert_eq!(app.active().buffer, buffer, "{keys:?}");
        assert!(app.status.ends_with(":git-conflicts"), "{:?}", app.status);
        assert_eq!(app.unread_notification_counts().warnings, 1, "{keys:?}");
        if keys == ":ab" {
            assert_eq!(app.command, "ab");
            key(&mut app, KeyCode::Escape, Modifiers::NONE);
        }
        let shown = app.displayed_status_message();
        assert!(shown.contains("did not open"), "{shown}");
    }
}

/// The blame of one line is a message, which never takes a key.
#[test]
fn the_blame_of_a_line_is_shown_whatever_has_the_keys() {
    let fixture = changed();
    let (mut app, operations) = before(&fixture, &PAGES[0]);
    run_command(&mut app, "git-blame");
    type_text(&mut app, ":ab");
    reply(&fixture, &mut app, &operations);
    assert_eq!(app.command, "ab");
    assert!(!app.status.contains("did not open"), "{:?}", app.status);
    assert_eq!(app.unread_notification_counts().warnings, 0);
}
