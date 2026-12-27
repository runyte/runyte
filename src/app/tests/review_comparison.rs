// SPDX-License-Identifier: MPL-2.0

use super::changes_tree::{
    changes, file, joined, labels, numbered, three, three_hunks, tree, wait_for_rows,
};
use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app};
use super::live_diff::{NEW, content, draw, names, open, run};
use super::*;
use crate::git::{
    ChangeSet, ChangedFile, ChangesComparison, CommitSearchEntry, CommitSearchResult,
    CommitSummary, ComparedBranch, ComparisonChoices, FileState, GitError, MemoryGitProvider,
    NewSide, Repository,
};

const OLD: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
const COMMIT: &str = "9f8e7d6c5b4a39281706f5e4d3c2b1a098765432";
const STAGED: ChangesComparison = ChangesComparison::Staged;
pub(super) const UNCOMMITTED: ChangesComparison = ChangesComparison::Uncommitted;

/// A review of a repository that `git` describes, drawn `width` columns wide.
pub(super) fn review_of(
    width: u16,
    git: impl FnOnce(MemoryGitProvider) -> MemoryGitProvider,
) -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    let repository = Repository::new(app.project_root.clone());
    let git = git(MemoryGitProvider::new(repository.clone()));
    app.ports.replace_git(Box::new(git));
    app.git.attach(Some(repository));
    draw(&mut app, width, 40);
    app.toggle_agent_review();
    draw(&mut app, width, 40);
    app
}

pub(super) fn review() -> App {
    review_of(140, |git| git)
}

fn one_commit() -> ChangesComparison {
    ChangesComparison::Commit(COMMIT.into())
}

fn since(reference: &str) -> ChangesComparison {
    ChangesComparison::SinceBranch(reference.into())
}

fn staged(files: Vec<ChangedFile>) -> ChangeSet {
    ChangeSet {
        new_side: NewSide::Index,
        ..changes(files)
    }
}

fn of_commit(files: Vec<ChangedFile>) -> ChangeSet {
    ChangeSet {
        new_side: NewSide::Commit(COMMIT.into()),
        ..changes(files)
    }
}

/// A file whose two texts are in Git. The old one is what the commit has
/// under the path, and the new one is the object `new`.
fn stored(path: &str, new: &str) -> ChangedFile {
    ChangedFile {
        old_object: Some(format!("{path} before")),
        new_object: Some(new.into()),
        ..file(path, FileState::Modified)
    }
}

/// Makes the tree compare something else, as the answer of Git does.
pub(super) fn compare(app: &mut App, comparison: &ChangesComparison, changes: ChangeSet) {
    app.compare_in_review(comparison.clone());
    app.receive_changes(comparison, Ok(changes));
    assert!(!app.status_error, "{}", app.status);
}

pub(super) fn wanted(app: &App) -> Option<ChangesComparison> {
    let repository = app.git.repository().unwrap().clone();
    app.git_refresh_spec(&repository).changes
}

pub(super) fn title(app: &mut App) -> String {
    tree(app).title
}

/// What an empty tree says, which can take more than one row.
pub(super) fn said(app: &mut App) -> String {
    labels(app).join(" ")
}

pub(super) fn list_title(app: &App) -> &str {
    app.list.as_ref().expect("a list").title.as_str()
}

pub(super) fn rows(app: &App) -> Vec<String> {
    let list = app.list.as_ref().expect("a list");
    list.items.iter().map(|item| item.label.clone()).collect()
}

/// Takes a row of the open list, counted from the first.
pub(super) fn choose(app: &mut App, row: usize) {
    for _ in 0..row {
        key(app, KeyCode::Char('n'), Modifiers::CONTROL);
    }
    key(app, KeyCode::Enter, Modifiers::NONE);
}

/// Opens a file whose new text is not on disk.
pub(super) fn open_stored(app: &mut App, path: &str, width: u16) {
    app.enter_directory_tree();
    app.review.changes.tree.reveal(Path::new(path));
    key(app, KeyCode::Enter, Modifiers::NONE);
    app.settle_review_diff();
    draw(app, width, 40);
}

pub(super) fn feedback(app: &App) -> String {
    let buffer = app.buffers.iter().find(|buffer| buffer.is_agent_feedback());
    buffer.map(ToString::to_string).unwrap_or_default()
}

pub(super) fn select_rows(app: &mut App, first: usize, last: usize) {
    let buffer = app.active_buffer();
    let end = (buffer.line_to_offset(last) + 1).min(buffer.len_chars());
    let range = Range::new(buffer.line_to_offset(first), end);
    app.active_mut().replace_selection(Selection::single(range));
}

pub(super) fn commit(digit: char, subject: &str) -> CommitSearchEntry {
    let oid = digit.to_string().repeat(40);
    CommitSearchEntry {
        summary: CommitSummary {
            abbreviated: oid[..12].to_owned(),
            oid,
            parents: Vec::new(),
            author: "Ada".to_owned(),
            author_time: 1,
            author_date: "2026-08-12".to_owned(),
            author_datetime: "2026-08-12 12:34".to_owned(),
            subject: subject.to_owned(),
            decorations: Vec::new(),
        },
        message: format!("{subject}\n"),
    }
}

#[test]
fn the_tree_key_lists_what_can_be_compared() {
    let mut app = review();
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    press(&mut app, 'c');
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(list_title(&app), "Compare · now: uncommitted");
    assert_eq!(
        rows(&app),
        [
            "Uncommitted",
            "Staged",
            "Since a branch…",
            "One commit…",
            "Another worktree…"
        ]
    );
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.list.is_none());
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
}

#[test]
fn the_default_branch_of_the_origin_is_offered_by_name() {
    let mut app = review_of(140, |git| {
        git.with_branches(&["topic"], "topic")
            .with_remote_branch("origin", "main")
            .with_default_branch("refs/remotes/origin/main")
    });
    press(&mut app, 'c');
    assert_eq!(
        rows(&app),
        [
            "Uncommitted",
            "Staged",
            "Since origin/main",
            "Since another branch…",
            "One commit…",
            "Another worktree…"
        ]
    );
    choose(&mut app, 2);
    assert!(app.list.is_none());
    assert_eq!(wanted(&app), Some(since("refs/remotes/origin/main")));
}

#[test]
fn the_key_says_so_outside_a_review() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.choose_review_comparison();
    assert!(app.status_error);
    assert_eq!(app.status, "open the agent review first");
    assert!(app.list.is_none());
}

#[test]
fn a_choice_is_the_comparison_once_its_changes_are_read() {
    let mut app = review();
    app.receive_changes(&UNCOMMITTED, Ok(three()));
    let before = labels(&mut app);
    press(&mut app, 'c');
    choose(&mut app, 1);
    assert!(app.list.is_none());
    assert_eq!(wanted(&app), Some(STAGED));
    // The tree keeps what it shows until Git has answered.
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(labels(&mut app), before);
    // The changes of the comparison that it shows still arrive.
    app.receive_changes(&UNCOMMITTED, Ok(changes(Vec::new())));
    assert_eq!(said(&mut app), "No uncommitted changes since 1a2b3c4");

    let files = vec![file("a.txt", FileState::Modified)];
    app.receive_changes(&STAGED, Ok(staged(files)));
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(title(&mut app), "[changes: staged]");
    assert_eq!(labels(&mut app), ["a.txt"]);
    assert_eq!(wanted(&app), Some(STAGED));

    // The choice stays while the review is away.
    app.toggle_agent_review();
    assert_eq!(wanted(&app), None);
    app.toggle_agent_review();
    assert_eq!(wanted(&app), Some(STAGED));
    assert_eq!(title(&mut app), "[changes: staged]");
    app.enter_directory_tree();
    press(&mut app, 'c');
    assert_eq!(list_title(&app), "Compare · now: staged");
}

#[test]
fn a_comparison_that_cannot_be_made_keeps_the_current_one() {
    let mut app = review();
    app.receive_changes(&UNCOMMITTED, Ok(three()));
    let before = labels(&mut app);
    let main = since("refs/heads/main");
    app.compare_in_review(main.clone());
    assert_eq!(wanted(&app), Some(main.clone()));
    let reason = "main and the current commit have no commit in common";
    let refused = GitError::Refused {
        reason: reason.into(),
    };
    app.receive_changes(&main, Err(refused));
    assert!(app.status_error);
    assert_eq!(
        app.status,
        format!("since main: {reason}. The comparison stays: uncommitted")
    );
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(labels(&mut app), before);
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
}

#[test]
fn the_changes_of_a_choice_that_was_replaced_are_too_late() {
    let mut app = review();
    app.receive_changes(&UNCOMMITTED, Ok(three()));
    let before = labels(&mut app);
    app.compare_in_review(STAGED);
    app.compare_in_review(one_commit());
    app.receive_changes(&STAGED, Ok(staged(Vec::new())));
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(labels(&mut app), before);
    app.receive_changes(&one_commit(), Ok(of_commit(Vec::new())));
    assert_eq!(title(&mut app), "[changes: commit 9f8e7d6]");

    // Choosing what is shown drops a choice that is still being read.
    app.compare_in_review(STAGED);
    app.compare_in_review(one_commit());
    assert_eq!(wanted(&app), Some(one_commit()));
    app.receive_changes(&STAGED, Ok(staged(Vec::new())));
    assert_eq!(title(&mut app), "[changes: commit 9f8e7d6]");
}

#[test]
fn an_empty_tree_names_the_comparison() {
    let mut app = review();
    compare(&mut app, &STAGED, staged(Vec::new()));
    assert_eq!(said(&mut app), "No staged changes since 1a2b3c4");
    let unborn = ChangeSet {
        base: None,
        ..staged(Vec::new())
    };
    app.receive_changes(&STAGED, Ok(unborn));
    assert_eq!(said(&mut app), "Nothing is staged");

    let main = since("refs/heads/main");
    compare(&mut app, &main, changes(Vec::new()));
    assert_eq!(title(&mut app), "[changes: since main]");
    assert_eq!(said(&mut app), "No changes since main (1a2b3c4)");

    compare(&mut app, &one_commit(), of_commit(Vec::new()));
    assert_eq!(said(&mut app), "The commit 9f8e7d6 changes no files");

    compare(&mut app, &UNCOMMITTED, changes(Vec::new()));
    assert_eq!(said(&mut app), "No uncommitted changes since 1a2b3c4");
}

#[test]
fn a_long_branch_name_is_cut_in_the_title() {
    let mut app = review();
    let long = since(&format!("refs/heads/{}", "x".repeat(300)));
    compare(&mut app, &long, changes(Vec::new()));
    let title = title(&mut app);
    assert_eq!(title.chars().count(), "[changes: ]".len() + 60);
    assert!(title.starts_with("[changes: since xxx"), "{title}");
    assert!(title.ends_with("x…]"), "{title}");
}

#[test]
fn a_branch_is_chosen_from_the_branches_of_the_repository() {
    let mut app = review_of(140, |git| {
        git.with_branches(&["main", "topic"], "topic")
            .with_remote_branch("origin", "main")
    });
    press(&mut app, 'c');
    choose(&mut app, 2);
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(list_title(&app), "Changes since a branch");
    assert_eq!(rows(&app), ["main", "topic", "origin/main"]);
    choose(&mut app, 2);
    assert!(app.list.is_none());
    assert_eq!(wanted(&app), Some(since("refs/remotes/origin/main")));
}

#[test]
fn a_commit_is_chosen_from_the_newest_commits() {
    let mut app = review();
    app.open_review_commit_list(CommitSearchResult {
        commits: vec![commit('a', "Newest"), commit('b', "Older")],
        limited: false,
    });
    assert_eq!(list_title(&app), "Changes of one commit");
    assert_eq!(rows(&app), ["aaaaaaaaaaaa Newest", "bbbbbbbbbbbb Older"]);
    choose(&mut app, 1);
    assert!(app.list.is_none());
    let older = ChangesComparison::Commit("b".repeat(40));
    assert_eq!(wanted(&app), Some(older.clone()));
    app.receive_changes(&older, Ok(of_commit(Vec::new())));
    assert_eq!(title(&mut app), "[changes: commit bbbbbbb]");

    app.open_review_commit_list(CommitSearchResult {
        commits: Vec::new(),
        limited: false,
    });
    assert!(app.status_error);
    assert_eq!(app.status, "there is no commit yet");
}

#[test]
fn another_repository_starts_with_uncommitted_changes() {
    let mut app = review();
    compare(&mut app, &STAGED, staged(Vec::new()));
    let other = app.project_root.join("other");
    app.git.attach(Some(Repository::new(other)));
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
}

#[test]
fn staged_changes_show_the_text_that_the_index_has() {
    let mut app = review_of(140, |git| {
        git.with_head("a.txt", OLD).with_object("a.txt staged", NEW)
    });
    compare(
        &mut app,
        &STAGED,
        staged(vec![stored("a.txt", "a.txt staged")]),
    );
    open_stored(&mut app, "a.txt", 140);
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[staged a.txt]"]);
    assert_eq!(text(&app), NEW);
    // No file is followed, and what one would say is not shown.
    assert!(!app.review.diff.follows_a_file());
    assert!(!app.review.diff.receive_content(content("other\n")));
    app.settle_review_diff();
    assert_eq!(text(&app), NEW);

    run(&mut app, 'c');
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(feedback(&app), "a.txt:6 (staged)\n```\nSIX\n```\n");
}

#[test]
fn a_commit_shows_its_text_beside_the_text_of_its_parent() {
    let mut app = review_of(90, |git| {
        git.with_head("a.txt", OLD)
            .with_object("a.txt in the commit", NEW)
    });
    let files = vec![stored("a.txt", "a.txt in the commit")];
    compare(&mut app, &one_commit(), of_commit(files));
    open_stored(&mut app, "a.txt", 90);
    assert_eq!(names(&app), ["[1a2b3c4 → 9f8e7d6 a.txt]"]);
    assert!(!app.review.diff.follows_a_file());
    assert_eq!(app.active_buffer().line_string(4), "-six");

    let diff = app.active_pane;
    let mut quote = |first: usize, last: usize| {
        app.activate_pane(diff);
        select_rows(&mut app, first, last);
        run(&mut app, 'c');
        assert!(!app.status_error, "{}", app.status);
        feedback(&app).rsplit("\n\n").next().unwrap().to_owned()
    };
    assert_eq!(quote(4, 4), "a.txt:6 (commit 1a2b3c4)\n```\nsix\n```\n");
    assert_eq!(quote(5, 5), "a.txt:6 (commit 9f8e7d6)\n```\nSIX\n```\n");
    assert_eq!(
        quote(3, 5),
        "a.txt:5-6 (commit 1a2b3c4 → commit 9f8e7d6)\n```diff\n five\n-six\n+SIX\n```\n"
    );
}

#[test]
fn files_that_one_side_does_not_have_say_which_side() {
    let mut app = review_of(140, |git| {
        git.with_head("gone.txt", OLD)
            .with_object("new in the commit", NEW)
    });
    let new = ChangedFile {
        old_object: None,
        new_object: Some("new in the commit".into()),
        ..file("new.txt", FileState::Added)
    };
    let gone = ChangedFile {
        old_object: Some("gone.txt before".into()),
        ..file("gone.txt", FileState::Deleted)
    };
    let files = vec![gone.clone(), new.clone()];
    compare(&mut app, &one_commit(), of_commit(files));
    open_stored(&mut app, "new.txt", 140);
    assert_eq!(names(&app), ["[not in 1a2b3c4]", "[9f8e7d6 new.txt]"]);
    assert_eq!(text(&app), NEW);
    open_stored(&mut app, "gone.txt", 140);
    assert_eq!(
        names(&app),
        ["[1a2b3c4 gone.txt]", "[deleted in 9f8e7d6 gone.txt]"]
    );

    // A commit without a parent is compared with nothing.
    let root = ChangeSet {
        base: None,
        ..of_commit(vec![new])
    };
    app.receive_changes(&one_commit(), Ok(root));
    open_stored(&mut app, "new.txt", 140);
    assert_eq!(names(&app), ["[no parent]", "[9f8e7d6 new.txt]"]);

    compare(&mut app, &STAGED, staged(vec![gone]));
    open_stored(&mut app, "gone.txt", 140);
    assert_eq!(
        names(&app),
        ["[1a2b3c4 gone.txt]", "[deleted in the index gone.txt]"]
    );
}

#[test]
fn an_open_diff_follows_the_comparison() {
    let index = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nNINE\nten\n";
    let mut app = review_of(140, |git| {
        git.with_head("a.txt", OLD)
            .with_object("a.txt staged", index)
    });
    let unstaged = ChangedFile {
        old_object: Some("a.txt before".into()),
        ..file("a.txt", FileState::Modified)
    };
    app.receive_changes(&UNCOMMITTED, Ok(changes(vec![unstaged.clone()])));
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[on disk a.txt]"]);
    assert_eq!(text(&app), NEW);

    // Nothing changes before the changes of the choice are read.
    app.compare_in_review(STAGED);
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[on disk a.txt]"]);

    let files = vec![stored("a.txt", "a.txt staged")];
    app.receive_changes(&STAGED, Ok(staged(files)));
    // The text of the file is put away at once.
    assert_eq!(text(&app), "Reading the two texts of this comparison…\n");
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[staged a.txt]"]);
    assert_eq!(text(&app), index);
    assert!(!app.review.diff.follows_a_file());

    // The file is followed again when it is a side again.
    compare(&mut app, &UNCOMMITTED, changes(vec![unstaged]));
    assert!(app.review.diff.follows_a_file());
    app.review.diff.stop_watching();
    app.review.diff.receive_content(content(NEW));
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[on disk a.txt]"]);
    assert_eq!(text(&app), NEW);
}

#[test]
fn an_unmerged_file_says_why_it_has_no_staged_text() {
    let mut app = review_of(140, |git| git.with_head("a.txt", OLD));
    let unmerged = ChangedFile {
        old_object: Some("a.txt before".into()),
        ..file("a.txt", FileState::Conflicted)
    };
    compare(&mut app, &STAGED, staged(vec![unmerged]));
    assert_eq!(
        app.reviewed_file(Path::new("a.txt")).new_source,
        Some(crate::git::ReviewBaseSource::Index)
    );
}

#[test]
fn hunks_are_listed_from_the_two_texts_of_the_comparison() {
    let old = joined(&numbered(60));
    let mut one = numbered(60);
    one[4] = "five".into();
    let one = joined(&one);
    let mut app = review_of(180, |git| {
        git.with_head("a.txt", &old)
            .with_object("a.txt staged", &three_hunks())
            .with_object("a.txt in the commit", &one)
    });
    let files = vec![
        stored("a.txt", "a.txt staged"),
        stored("b.txt", "b.txt staged"),
    ];
    compare(&mut app, &STAGED, staged(files));
    // The file is not on disk, so the rows are those of the index.
    press(&mut app, 'l');
    wait_for_rows(&mut app, &["a.txt", "5", "30", "51", "b.txt"]);

    // Another comparison lists them again from its own texts.
    let files = vec![stored("a.txt", "a.txt in the commit")];
    compare(&mut app, &one_commit(), of_commit(files));
    wait_for_rows(&mut app, &["a.txt", "5"]);

    // The diff has the same texts.
    open_stored(&mut app, "a.txt", 180);
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[9f8e7d6 a.txt]"]);
    assert_eq!(text(&app), one);
    wait_for_rows(&mut app, &["a.txt", "5"]);
}

#[test]
fn the_lists_open_when_git_has_answered() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations) = git_app(&fixture);
    draw(&mut app, 140, 40);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    while operations.try_recv().is_ok() {}
    app.git_state.action_origins_mut().clear();

    press(&mut app, 'c');
    assert!(app.list.is_none(), "Git has not answered yet");
    answer(&mut app, &operations, |operation| {
        let choices = matches!(operation, GitOperation::ReviewChoices { .. });
        assert!(choices, "{operation:?}");
        Ok(GitResponse::ReviewChoices(ComparisonChoices {
            default_branch: None,
            branches: vec![ComparedBranch::new("refs/heads/feature".to_owned())],
        }))
    });
    assert_eq!(list_title(&app), "Compare · now: uncommitted");

    // The commits that this list asks for are not those of the commit search.
    choose(&mut app, 3);
    assert!(app.list.is_none(), "Git has not answered yet");
    answer(&mut app, &operations, |operation| {
        let commits = matches!(operation, GitOperation::SearchCommits { .. });
        assert!(commits, "{operation:?}");
        Ok(GitResponse::SearchCommits(CommitSearchResult {
            commits: vec![commit('a', "Newest")],
            limited: false,
        }))
    });
    assert_eq!(list_title(&app), "Changes of one commit");
    choose(&mut app, 0);
    let newest = ChangesComparison::Commit("a".repeat(40));
    assert_eq!(wanted(&app), Some(newest));
}
