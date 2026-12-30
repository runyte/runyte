// SPDX-License-Identifier: MPL-2.0

use super::changes_tree::{changes, file};
use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app};
use super::live_diff::{NEW, content, draw, names, open, run};
use super::review_comparison::{
    UNCOMMITTED, choose, compare, feedback, list_title, review_of, rows, said, select_rows, title,
    wanted,
};
use super::*;
use crate::app::review_snapshots::MAX_SNAPSHOTS;
use crate::git::{
    ChangeSet, ChangedFile, ChangesComparison, ComparedSnapshot, FileState, GitError,
    MemoryGitProvider, Repository, ReviewBaseSource, SnapshotOmissions, WorkingTreeSnapshot,
    Worktree,
};
use chrono::{DateTime, Duration as Span, Local, TimeZone};

const OLD: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
const HEAD: &str = "1a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d";

/// The tree of the snapshot that a test takes as its `digit`th.
fn tree_of(digit: usize) -> String {
    digit.to_string().repeat(40)
}

fn written(digit: usize) -> WorkingTreeSnapshot {
    WorkingTreeSnapshot {
        tree: tree_of(digit),
        head: Some(HEAD.to_owned()),
        omitted: SnapshotOmissions::default(),
    }
}

/// A day in winter, when no clock is moved.
fn at(hour: u32, minute: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, 12, 26, hour, minute, 0)
        .single()
        .unwrap()
}

fn set_clock(app: &mut App, now: DateTime<Local>) {
    app.review.changes.snapshots.set_clock(now);
}

/// A review whose Git writes `count` snapshots, at 14:32.
fn review_with(count: usize) -> App {
    let mut app = review_of(140, |git| with_snapshots(git, count));
    set_clock(&mut app, at(14, 32));
    app
}

fn with_snapshots(mut git: MemoryGitProvider, count: usize) -> MemoryGitProvider {
    for digit in 1..=count {
        git = git.with_snapshot(Ok(written(digit)));
    }
    git.with_head("a.txt", OLD)
}

/// Takes a snapshot with the key.
fn take(app: &mut App) {
    run(app, 'p');
    assert!(!app.status_error, "{}", app.status);
}

/// The snapshots of the reviewed worktree that the session remembers, by
/// number.
fn remembered(app: &App) -> Vec<usize> {
    let Some(reviewed) = app.reviewed_repository() else {
        return Vec::new();
    };
    let snapshots = &app.review.changes.snapshots;
    let taken = snapshots.taken(reviewed.workdir());
    taken.map(|snapshot| snapshot.number).collect()
}

fn compared(number: usize, time: &str) -> ComparedSnapshot {
    ComparedSnapshot {
        number,
        time: time.to_owned(),
        tree: tree_of(number),
    }
}

fn since(number: usize, time: &str) -> ChangesComparison {
    ChangesComparison::SinceSnapshot(compared(number, time))
}

/// The changes that Git reads for a comparison with a snapshot.
fn since_snapshot(number: usize, time: &str, files: Vec<ChangedFile>) -> ChangeSet {
    ChangeSet {
        base: None,
        snapshot: Some(compared(number, time)),
        ..changes(files)
    }
}

/// The rows of the list of comparisons that stand for a snapshot.
fn offered(app: &mut App) -> Vec<String> {
    app.choose_review_comparison();
    let rows = rows(app);
    key(app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(
        rows[..4],
        ["Uncommitted", "Staged", "Since a branch…", "One commit…"]
    );
    // The row that leads to the other worktrees is the last one.
    let (last, snapshots) = rows[4..].split_last().expect("a row for the worktrees");
    assert_eq!(last, "Another worktree…");
    snapshots.to_vec()
}

fn gone(number: usize) -> GitError {
    GitError::Refused {
        reason: format!("snapshot {number} is gone: Git has removed its objects"),
    }
}

#[test]
fn the_key_takes_a_snapshot_and_says_which() {
    let mut app = review_with(2);
    app.receive_changes(&UNCOMMITTED, Ok(changes(Vec::new())));
    take(&mut app);
    assert_eq!(app.status, "took snapshot 1 (14:32)");
    assert_eq!(remembered(&app), [1]);
    // What the tree compares is as before.
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
    assert!(app.list.is_none());

    // The focused tree hands the key on.
    app.enter_directory_tree();
    set_clock(&mut app, at(15, 5));
    take(&mut app);
    assert_eq!(app.status, "took snapshot 2 (15:05)");
    assert_eq!(remembered(&app), [1, 2]);
    assert_eq!(title(&mut app), "[changes: uncommitted]");
}

#[test]
fn the_notice_says_what_a_snapshot_leaves_out() {
    let mut app = review_of(140, |git| {
        git.with_snapshot(Ok(WorkingTreeSnapshot {
            omitted: SnapshotOmissions {
                large: 1,
                runtime: 2,
                ..SnapshotOmissions::default()
            },
            ..written(1)
        }))
        .with_snapshot(Ok(WorkingTreeSnapshot {
            omitted: SnapshotOmissions {
                repositories: 1,
                ..SnapshotOmissions::default()
            },
            ..written(2)
        }))
    });
    set_clock(&mut app, at(9, 7));
    take(&mut app);
    assert_eq!(
        app.status,
        "took snapshot 1 (09:07); 3 files left out and shown as new afterwards: \
         1 larger than 4 MiB, 2 under .runyte/"
    );
    take(&mut app);
    assert_eq!(
        app.status,
        "took snapshot 2 (09:07); 1 file left out and shown as new afterwards: \
         1 a repository of its own"
    );
    app.choose_review_comparison();
    let list = app.list.as_ref().expect("a list");
    let details = list.items[4..6]
        .iter()
        .map(|item| item.detail.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        details,
        [
            "the working tree as it was at 2026-12-26 09:07, with the working tree now \
             · HEAD was 1a2b3c4 · 1 file left out",
            "the working tree as it was at 2026-12-26 09:07, with the working tree now \
             · HEAD was 1a2b3c4 · 3 files left out"
        ]
    );
}

#[test]
fn a_snapshot_is_only_taken_in_a_review_and_when_git_can() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.take_review_snapshot();
    assert!(app.status_error);
    assert_eq!(app.status, "open the agent review first");

    let reason = "there are more than 2000 untracked files";
    let mut app = review_of(140, |git| {
        git.with_snapshot(Err(GitError::Refused {
            reason: reason.to_owned(),
        }))
        .with_snapshot(Ok(written(1)))
    });
    set_clock(&mut app, at(14, 32));
    run(&mut app, 'p');
    assert!(app.status_error);
    assert_eq!(app.status, reason);
    assert_eq!(remembered(&app), [0; 0]);
    assert_eq!(offered(&mut app), [""; 0]);
    // The next one is the first.
    take(&mut app);
    assert_eq!(app.status, "took snapshot 1 (14:32)");
}

#[test]
fn each_snapshot_is_offered_as_a_comparison() {
    let mut app = review_with(2);
    app.receive_changes(&UNCOMMITTED, Ok(changes(Vec::new())));
    assert_eq!(offered(&mut app), [""; 0]);
    take(&mut app);
    set_clock(&mut app, at(14, 40));
    take(&mut app);
    // The newest is the first.
    assert_eq!(
        offered(&mut app),
        ["Since snapshot 2 (14:40)", "Since snapshot 1 (14:32)"]
    );

    app.choose_review_comparison();
    choose(&mut app, 5);
    assert!(app.list.is_none());
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.status, "reading changes: since snapshot 1 (14:32)");
    let first = since(1, "14:32");
    assert_eq!(wanted(&app), Some(first.clone()));
    // The tree is as before until the changes are read.
    assert_eq!(title(&mut app), "[changes: uncommitted]");

    app.receive_changes(&first, Ok(since_snapshot(1, "14:32", Vec::new())));
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.status, "comparing snapshot 1 with the working tree");
    assert_eq!(title(&mut app), "[changes: since snapshot 1 (14:32)]");
    assert_eq!(said(&mut app), "No changes since snapshot 1 (14:32)");

    // The list names it, and marks its row.
    app.choose_review_comparison();
    assert_eq!(list_title(&app), "Compare · now: since snapshot 1 (14:32)");
    let list = app.list.as_ref().expect("a list");
    let current = list
        .items
        .iter()
        .filter(|item| item.trailing_detail == "current")
        .map(|item| item.label.as_str())
        .collect::<Vec<_>>();
    assert_eq!(current, ["Since snapshot 1 (14:32)"]);

    // Taking another one doesn't change what is compared.
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(wanted(&app), Some(first));
}

#[test]
fn the_sixth_snapshot_forgets_the_oldest() {
    let mut app = review_with(MAX_SNAPSHOTS + 2);
    for _ in 0..MAX_SNAPSHOTS {
        take(&mut app);
    }
    assert_eq!(remembered(&app), [1, 2, 3, 4, 5]);
    take(&mut app);
    assert_eq!(app.status, "took snapshot 6 (14:32)");
    assert_eq!(remembered(&app), [2, 3, 4, 5, 6]);
    take(&mut app);
    assert_eq!(remembered(&app), [3, 4, 5, 6, 7]);
    assert_eq!(
        offered(&mut app),
        [
            "Since snapshot 7 (14:32)",
            "Since snapshot 6 (14:32)",
            "Since snapshot 5 (14:32)",
            "Since snapshot 4 (14:32)",
            "Since snapshot 3 (14:32)"
        ]
    );
}

#[test]
fn a_snapshot_is_forgotten_after_a_week() {
    let mut app = review_with(3);
    let start = at(14, 32);
    take(&mut app);
    set_clock(&mut app, start + Span::days(3));
    take(&mut app);

    set_clock(&mut app, start + Span::days(7));
    assert_eq!(remembered(&app), [1, 2]);
    assert_eq!(offered(&mut app).len(), 2);

    set_clock(&mut app, start + Span::days(7) + Span::minutes(1));
    assert_eq!(offered(&mut app), ["Since snapshot 2 (14:32)"]);
    assert_eq!(remembered(&app), [2]);

    // Taking one forgets the old ones as well, and the numbers go on.
    set_clock(&mut app, start + Span::days(11));
    take(&mut app);
    assert_eq!(app.status, "took snapshot 3 (14:32)");
    assert_eq!(remembered(&app), [3]);
}

#[test]
fn a_snapshot_that_is_forgotten_stays_compared() {
    let mut app = review_with(MAX_SNAPSHOTS + 1);
    take(&mut app);
    let first = since(1, "14:32");
    compare(&mut app, &first, since_snapshot(1, "14:32", Vec::new()));
    for _ in 0..MAX_SNAPSHOTS {
        take(&mut app);
    }
    assert_eq!(remembered(&app), [2, 3, 4, 5, 6]);
    assert_eq!(title(&mut app), "[changes: since snapshot 1 (14:32)]");
    assert_eq!(wanted(&app), Some(first));
    app.choose_review_comparison();
    assert_eq!(list_title(&app), "Compare · now: since snapshot 1 (14:32)");
}

#[test]
fn another_repository_forgets_the_snapshots() {
    let mut app = review_with(3);
    take(&mut app);
    take(&mut app);
    let second = since(2, "14:32");
    compare(&mut app, &second, since_snapshot(2, "14:32", Vec::new()));

    let other = app.project_root.join("other");
    app.git.attach(Some(Repository::new(other)));
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
    assert_eq!(offered(&mut app), [""; 0]);
    assert_eq!(remembered(&app), [0; 0]);
    // Changes that were read for the snapshot are too late.
    let late = vec![file("late.txt", FileState::Modified)];
    app.receive_changes(&second, Ok(since_snapshot(2, "14:32", late)));
    assert_eq!(title(&mut app), "[changes: uncommitted]");

    // The first snapshot of this repository is its first.
    take(&mut app);
    assert_eq!(app.status, "took snapshot 1 (14:32)");
    assert_eq!(offered(&mut app), ["Since snapshot 1 (14:32)"]);
}

/// A worktree of the project's repository as Git lists it.
fn listed(app: &App, path: &Path) -> Worktree {
    let project = app.git.repository().expect("a repository");
    Worktree {
        path: path.to_path_buf(),
        head: Some(HEAD.to_owned()),
        branch: Some("refs/heads/topic".to_owned()),
        detached: false,
        bare: false,
        locked: None,
        prunable: None,
        missing: false,
        common_dir: project.common_dir().to_path_buf(),
    }
}

#[test]
fn each_worktree_has_its_own_snapshots() {
    let mut app = review_with(MAX_SNAPSHOTS + 4);
    let own = app.git.repository().unwrap().workdir().to_path_buf();
    let other = own.join(".agents").join("worktrees").join("diff-trailing");
    take(&mut app);
    assert_eq!(app.status, "took snapshot 1 (14:32)");

    // The key takes a snapshot of the worktree that the review reads, and
    // the numbers go on across the worktrees.
    app.review_worktree(listed(&app, &other));
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(offered(&mut app), [""; 0]);
    take(&mut app);
    assert_eq!(app.status, "took snapshot 2 (14:32)");
    take(&mut app);
    assert_eq!(remembered(&app), [2, 3]);
    assert_eq!(
        offered(&mut app),
        ["Since snapshot 3 (14:32)", "Since snapshot 2 (14:32)"]
    );
    // The worktree is compared with a snapshot of its own.
    let second = since(2, "14:32");
    app.compare_in_review(second.clone());
    let reviewed = app.reviewed_worktree().unwrap().clone();
    app.receive_review_changes(
        &reviewed,
        &second,
        Ok(since_snapshot(2, "14:32", Vec::new())),
    );
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(
        title(&mut app),
        "[changes: diff-trailing · since snapshot 2 (14:32)]"
    );

    // The project's own worktree is offered its own, and the others stay.
    app.review_worktree(listed(&app, &own));
    assert_eq!(remembered(&app), [1]);
    assert_eq!(offered(&mut app), ["Since snapshot 1 (14:32)"]);
    app.review_worktree(listed(&app, &other));
    assert_eq!(remembered(&app), [2, 3]);

    // Five are remembered of each worktree.
    for _ in 0..MAX_SNAPSHOTS {
        take(&mut app);
    }
    assert_eq!(remembered(&app), [4, 5, 6, 7, 8]);
    app.review_worktree(listed(&app, &own));
    assert_eq!(remembered(&app), [1]);

    // A snapshot that Git has written after the review went elsewhere is
    // one of its own worktree, and the notice names that worktree.
    app.receive_review_snapshot(&other, written(9));
    assert_eq!(app.status, "took snapshot 9 (14:32) of diff-trailing");
    assert_eq!(remembered(&app), [1]);
    app.review_worktree(listed(&app, &other));
    assert_eq!(remembered(&app), [5, 6, 7, 8, 9]);

    // Another repository forgets the snapshots of every worktree.
    app.git
        .attach(Some(Repository::new(app.project_root.join("other"))));
    assert_eq!(offered(&mut app), [""; 0]);
    assert_eq!(app.reviewed_worktree(), None);
    let snapshots = &app.review.changes.snapshots;
    assert_eq!(snapshots.taken(&own).count(), 0);
    assert_eq!(snapshots.taken(&other).count(), 0);
}

#[test]
fn a_snapshot_that_git_removed_gives_way_to_uncommitted_changes() {
    let mut app = review_with(2);
    take(&mut app);
    take(&mut app);
    let first = since(1, "14:32");
    let files = vec![file("a.txt", FileState::Modified)];
    compare(&mut app, &first, since_snapshot(1, "14:32", files));
    assert_eq!(title(&mut app), "[changes: since snapshot 1 (14:32)]");

    // Any other failure is shown, and the comparison stays.
    let failed = GitError::Malformed {
        command: "git diff".into(),
        detail: "truncated".into(),
    };
    app.receive_changes(&first, Err(failed));
    assert_eq!(title(&mut app), "[changes: since snapshot 1 (14:32)]");
    assert_eq!(remembered(&app), [1, 2]);

    app.receive_changes(&first, Err(gone(1)));
    assert!(app.status_error);
    assert_eq!(
        app.status,
        "snapshot 1 is gone: Git has removed its objects. The comparison is: uncommitted"
    );
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
    assert_eq!(said(&mut app), "Reading changes…");
    assert_eq!(remembered(&app), [2]);
    assert_eq!(offered(&mut app), ["Since snapshot 2 (14:32)"]);
    app.receive_changes(&UNCOMMITTED, Ok(changes(Vec::new())));
    assert_eq!(said(&mut app), "No uncommitted changes since 1a2b3c4");

    // One that is chosen and gone is not compared at all.
    app.choose_review_comparison();
    choose(&mut app, 4);
    let second = since(2, "14:32");
    assert_eq!(wanted(&app), Some(second.clone()));
    app.receive_changes(&second, Err(gone(2)));
    assert!(app.status_error);
    assert_eq!(
        app.status,
        "since snapshot 2 (14:32): snapshot 2 is gone: Git has removed its objects. \
         The comparison stays: uncommitted"
    );
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
    assert_eq!(remembered(&app), [0; 0]);
    assert_eq!(offered(&mut app), [""; 0]);
}

#[test]
fn the_diff_names_the_snapshot_as_its_old_side() {
    let mut app = review_with(1);
    take(&mut app);
    let first = since(1, "14:32");
    let edited = ChangedFile {
        old_object: Some("a.txt in the snapshot".into()),
        ..file("a.txt", FileState::Modified)
    };
    let new = ChangedFile {
        old_object: None,
        ..file("new.txt", FileState::Untracked)
    };
    let files = vec![edited, new];
    compare(&mut app, &first, since_snapshot(1, "14:32", files));

    // The text of the snapshot is what the file is compared with.
    open(&mut app, "a.txt", content(OLD));
    assert_eq!(names(&app), ["[a.txt]"]);
    assert_eq!(
        text(&app).trim_end(),
        "This file no longer differs from snapshot 1."
    );
    app.review.diff.receive_content(content(NEW));
    app.settle_review_diff();
    assert_eq!(names(&app), ["[snapshot 1 a.txt]", "[on disk a.txt]"]);
    assert_eq!(text(&app), NEW);

    open(&mut app, "new.txt", content(NEW));
    assert_eq!(names(&app), ["[not in snapshot 1]", "[on disk new.txt]"]);

    // A file that the changes don't list is looked up in the tree of the
    // snapshot, which is no commit.
    let unlisted = app.reviewed_file(Path::new("unlisted.txt"));
    assert_eq!(unlisted.source, Some(ReviewBaseSource::Tree(tree_of(1))));
}

#[test]
fn feedback_names_the_snapshot_that_a_line_is_from() {
    let mut app = review_of(90, |git| with_snapshots(git, 1));
    set_clock(&mut app, at(14, 32));
    take(&mut app);
    let first = since(1, "14:32");
    let edited = ChangedFile {
        old_object: Some("a.txt in the snapshot".into()),
        ..file("a.txt", FileState::Modified)
    };
    compare(&mut app, &first, since_snapshot(1, "14:32", vec![edited]));
    open(&mut app, "a.txt", content(NEW));
    draw(&mut app, 90, 40);
    assert_eq!(names(&app), ["[snapshot 1 → on disk a.txt]"]);
    assert_eq!(app.active_buffer().line_string(4), "-six");

    let diff = app.active_pane;
    let mut quote = |first: usize, last: usize| {
        app.activate_pane(diff);
        select_rows(&mut app, first, last);
        run(&mut app, 'c');
        assert!(!app.status_error, "{}", app.status);
        feedback(&app).rsplit("\n\n").next().unwrap().to_owned()
    };
    assert_eq!(quote(4, 4), "a.txt:6 (snapshot 1)\n```\nsix\n```\n");
    assert_eq!(quote(5, 5), "a.txt:6 (working tree)\n```\nSIX\n```\n");
    assert_eq!(
        quote(3, 5),
        "a.txt:5-6 (snapshot 1 → working tree)\n```diff\n five\n-six\n+SIX\n```\n"
    );
}

#[test]
fn the_git_service_takes_the_snapshot() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations) = git_app(&fixture);
    draw(&mut app, 140, 40);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();
    set_clock(&mut app, at(14, 32));

    run(&mut app, 'p');
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.status, "taking a snapshot of the working tree…");
    assert_eq!(remembered(&app), [0; 0]);
    answer(&mut app, &operations, |operation| {
        let snapshot = matches!(operation, GitOperation::ReviewSnapshot { .. });
        assert!(snapshot, "{operation:?}");
        assert!(!operation.is_mutation());
        Ok(GitResponse::ReviewSnapshot(written(1)))
    });
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.status, "took snapshot 1 (14:32)");
    assert_eq!(remembered(&app), [1]);

    // A snapshot that Git refuses is none, and the reason is shown.
    run(&mut app, 'p');
    answer(&mut app, &operations, |_| {
        Err(GitError::Refused {
            reason: "the untracked files have 65 MiB of content".to_owned(),
        })
    });
    assert!(app.status_error);
    assert!(app.status.contains("65 MiB of content"), "{}", app.status);
    assert_eq!(remembered(&app), [1]);

    // One of a repository that the project has left is dropped.
    run(&mut app, 'p');
    let other = app.project_root.join("other");
    app.git.attach(Some(Repository::new(other)));
    answer(&mut app, &operations, |_| {
        Ok(GitResponse::ReviewSnapshot(written(2)))
    });
    assert_eq!(app.status, "taking a snapshot of the working tree…");
    assert_eq!(offered_without_git(&mut app), [0; 0]);
}

/// The snapshots that the session remembers, once it has noticed another
/// repository. The list of comparisons isn't asked for: Git would be.
fn offered_without_git(app: &mut App) -> Vec<usize> {
    let offered = app.offered_review_snapshots();
    offered.iter().map(|snapshot| snapshot.number).collect()
}
