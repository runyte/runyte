// SPDX-License-Identifier: MPL-2.0

use super::changes_tree::{labels, three, tree};
use super::git_merges::MergeFixture;
use super::late_answers::{answer, git_app};
use super::live_diff::{
    NEW, changed, content, draw, go_to, names, open, review as review_of_two_files, run, set,
    wait_for_text, with_terminal,
};
use super::review_comparison::{
    UNCOMMITTED, choose, commit, feedback, list_title, review, rows, said, title, wanted,
};
use super::*;
use crate::git::{
    ChangesComparison, CommitSearchResult, ComparedBranch, ComparisonChoices, Divergence, GitError,
    GitRequestId, GitServiceHandle, Head, MemoryGitProvider, RefreshSpec, Repository,
    RepositoryGeneration, RepositorySnapshot, RepositoryStatus, ReviewBase, SnapshotOmissions,
    StatusStats, WorkingTreeSnapshot, Worktree,
};
use std::sync::atomic::{AtomicU64, Ordering};

const OLD: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

fn status(head: Head) -> RepositoryStatus {
    RepositoryStatus {
        head,
        upstream: None,
        divergence: Divergence::default(),
        files: Vec::new(),
    }
}

fn on_branch(name: &str) -> RepositoryStatus {
    status(Head::Branch(name.to_owned()))
}

/// A worktree as Git lists it, with a branch checked out or none.
fn worktree(app: &App, path: &Path, branch: Option<&str>) -> Worktree {
    let project = app.git.repository().expect("a repository");
    Worktree {
        path: path.to_path_buf(),
        head: Some("a".repeat(40)),
        branch: branch.map(|branch| format!("refs/heads/{branch}")),
        detached: branch.is_none(),
        bare: false,
        locked: None,
        prunable: None,
        missing: false,
        common_dir: project.common_dir().to_path_buf(),
    }
}

/// The project's own worktree as Git lists it.
fn own(app: &App) -> Worktree {
    let path = app.git.repository().expect("a repository").workdir();
    worktree(app, path, Some("main"))
}

/// A worktree below the project, where agents are often given one.
fn inside(app: &App) -> PathBuf {
    let project = app.git.repository().expect("a repository").workdir();
    project
        .join(".agents")
        .join("worktrees")
        .join("diff-trailing")
}

/// A worktree that is nowhere near the project. Nothing is at the path.
fn outside(name: &str) -> PathBuf {
    temporary_directory().join(format!(
        "runyte-review-outside-{name}-{}",
        std::process::id()
    ))
}

fn since_main() -> ChangesComparison {
    ChangesComparison::SinceBranch("refs/heads/main".to_owned())
}

/// A review of a project that has `main` checked out.
fn review_on_main() -> App {
    let mut app = review();
    app.git.apply_status(on_branch("main"));
    app
}

/// Reviews a worktree as choosing it from the list does.
fn choose_worktree(app: &mut App, path: &Path, branch: Option<&str>) -> Repository {
    let listed = worktree(app, path, branch);
    app.review_worktree(listed);
    assert!(!app.status_error, "{}", app.status);
    app.reviewed_worktree().expect("another worktree").clone()
}

/// Reviews the worktree below the project, with a branch checked out or none.
fn choose_inside(app: &mut App, branch: Option<&str>) -> Repository {
    let path = inside(app);
    choose_worktree(app, &path, branch)
}

/// A path as feedback names it: in the usual form of the system, with `/`.
fn slashes(path: &Path) -> String {
    let path = path.to_string_lossy();
    let usual = path.strip_prefix(r"\\?\").unwrap_or(&path);
    usual.replace('\\', "/")
}

fn last_entry(app: &App) -> String {
    feedback(app).rsplit("\n\n").next().unwrap().to_owned()
}

/// What a refresh of the project brings when it read changes for a review.
fn project_snapshot(app: &App, comparison: &ChangesComparison) -> RepositorySnapshot {
    RepositorySnapshot {
        repository: app.git.repository().expect("a repository").clone(),
        generation: RepositoryGeneration::default(),
        started_at: Instant::now(),
        requested: RefreshSpec {
            changes: Some(comparison.clone()),
            ..RefreshSpec::default()
        },
        status: on_branch("main"),
        stats: StatusStats::default(),
        head_oid: Some("a".repeat(40)),
        staged: Vec::new(),
        branches: None,
        staged_diff: None,
        file_diffs: Vec::new(),
        worktrees: None,
        log: None,
        requested_log_anchors: Vec::new(),
        reachable_log_anchors: Vec::new(),
        stashes: None,
        changes: Some(Ok(three())),
    }
}

#[test]
fn another_worktree_is_read_with_everything_since_the_projects_branch() {
    let mut app = review_on_main();
    let path = inside(&app);
    let project = app.git.repository().unwrap().clone();
    let reviewed = choose_worktree(&mut app, &path, Some("diff-trailing"));
    assert_eq!(app.status, "reviewing diff-trailing: since main");
    assert_eq!(reviewed.workdir(), path);
    assert_eq!(reviewed.common_dir(), project.common_dir());
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");
    assert_eq!(said(&mut app), "Reading changes…");
    // The project is where it was.
    assert_eq!(app.git.repository(), Some(&project));
    assert_eq!(app.reviewed_repository(), Some(&reviewed));

    // A refresh of the project reads no changes for the review now, and the
    // ones it was asked for before are not shown as this worktree's.
    assert_eq!(wanted(&app), None);
    let late = project_snapshot(&app, &since_main());
    app.apply_repository_snapshot(late, true, false);
    assert_eq!(said(&mut app), "Reading changes…");

    app.receive_review_changes(&reviewed, &since_main(), Ok(three()));
    assert_eq!(labels(&mut app), ["src", "one.rs", "two.rs", "a.txt"]);

    // Choosing it again changes nothing.
    app.review_worktree(worktree(&app, &path, Some("diff-trailing")));
    assert_eq!(app.status, "the review already reads diff-trailing");
    assert_eq!(labels(&mut app).len(), 4);
}

#[test]
fn changes_of_a_worktree_that_is_no_longer_reviewed_are_dropped() {
    let mut app = review_on_main();
    let first = choose_inside(&mut app, Some("diff-trailing"));
    let second = choose_worktree(&mut app, &outside("second"), Some("other"));
    assert_eq!(
        title(&mut app),
        format!(
            "[changes: runyte-review-outside-second-{} · since main]",
            std::process::id()
        )
    );
    app.receive_review_changes(&first, &since_main(), Ok(three()));
    assert_eq!(said(&mut app), "Reading changes…");
    // Changes for a comparison that the worktree doesn't have are too late.
    app.receive_review_changes(&second, &UNCOMMITTED, Ok(three()));
    assert_eq!(said(&mut app), "Reading changes…");
    app.receive_review_changes(&second, &since_main(), Ok(three()));
    assert_eq!(labels(&mut app).len(), 4);
}

#[test]
fn the_projects_own_worktree_is_in_the_list_and_leads_back() {
    let mut app = review_on_main();
    let reviewed = choose_inside(&mut app, Some("diff-trailing"));
    app.receive_review_changes(&reviewed, &since_main(), Ok(three()));

    app.review_worktree(own(&app));
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.status, "reviewing this project's worktree: uncommitted");
    assert_eq!(app.reviewed_worktree(), None);
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(said(&mut app), "Reading changes…");
    // The refresh of the project reads the changes again.
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
    let read = project_snapshot(&app, &UNCOMMITTED);
    app.apply_repository_snapshot(read, true, false);
    assert_eq!(labels(&mut app).len(), 4);
    // Changes of the worktree before are too late.
    app.receive_review_changes(&reviewed, &since_main(), Err(gone()));
    assert_eq!(labels(&mut app).len(), 4);

    // The comparison of a worktree is not remembered.
    let again = choose_inside(&mut app, Some("diff-trailing"));
    app.compare_in_review(UNCOMMITTED);
    app.receive_review_changes(&again, &UNCOMMITTED, Ok(three()));
    assert_eq!(title(&mut app), "[changes: diff-trailing · uncommitted]");
    app.review_worktree(own(&app));
    choose_inside(&mut app, Some("diff-trailing"));
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");
}

fn gone() -> GitError {
    GitError::Failed {
        command: "git status".to_owned(),
        code: Some(128),
        signal: None,
        stderr: "fatal: cannot change to the worktree: No such file or directory".to_owned(),
    }
}

#[test]
fn a_project_without_a_branch_of_its_own_starts_with_uncommitted_changes() {
    let mut app = review();
    app.git.apply_status(status(Head::Detached("a".repeat(40))));
    choose_inside(&mut app, Some("diff-trailing"));
    assert_eq!(
        app.status,
        "reviewing diff-trailing: uncommitted, because this project has no branch checked out \
         to compare with"
    );
    assert_eq!(title(&mut app), "[changes: diff-trailing · uncommitted]");

    // The same branch in both worktrees has nothing since itself.
    let mut app = review_on_main();
    choose_inside(&mut app, Some("main"));
    assert_eq!(
        app.status,
        "reviewing diff-trailing: uncommitted, because it has main checked out as this project \
         does"
    );
    assert_eq!(title(&mut app), "[changes: diff-trailing · uncommitted]");

    // A worktree without a branch is compared with the project's branch.
    let mut app = review_on_main();
    choose_inside(&mut app, None);
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");

    // A branch without a commit has nothing to compare with.
    let mut app = review();
    app.git
        .apply_status(status(Head::Unborn("main".to_owned())));
    choose_inside(&mut app, Some("diff-trailing"));
    assert_eq!(
        app.status,
        "reviewing diff-trailing: uncommitted, because the branch of this project has no commit \
         yet"
    );
    assert_eq!(title(&mut app), "[changes: diff-trailing · uncommitted]");

    // Neither has a project whose state Git has not read yet.
    let mut app = review();
    assert!(app.git.status().is_none());
    choose_inside(&mut app, Some("diff-trailing"));
    assert_eq!(
        app.status,
        "reviewing diff-trailing: uncommitted, because the branch of this project is not known \
         yet"
    );
    assert_eq!(title(&mut app), "[changes: diff-trailing · uncommitted]");
}

#[test]
fn a_worktree_that_is_gone_leaves_its_reason_in_the_tree() {
    let mut app = review_of_two_files(140);
    app.git.apply_status(on_branch("main"));
    let path = outside("gone");
    assert!(!path.exists());

    // One that Git lists as missing or bare has no files to review.
    for (missing, bare) in [(true, false), (false, true)] {
        let listed = Worktree {
            missing,
            bare,
            ..worktree(&app, &path, Some("other"))
        };
        app.review_worktree(listed);
        assert!(app.status_error);
        assert_eq!(app.status, "this worktree has no files to review");
        assert_eq!(app.reviewed_worktree(), None);
    }

    // One that went away after Git listed it is read, and the read fails.
    let reviewed = choose_worktree(&mut app, &path, Some("other"));
    app.receive_review_changes(&reviewed, &since_main(), Err(gone()));
    assert!(said(&mut app).contains("No such file or directory"));
    assert_eq!(
        title(&mut app),
        format!(
            "[changes: runyte-review-outside-gone-{} · since main]",
            std::process::id()
        )
    );

    // Its directory can also go away while its changes are shown. The diff
    // then has no new text, and there is no file to open.
    let files = vec![changed("a.txt"), changed("b.txt")];
    app.receive_review_changes(&reviewed, &since_main(), Ok(set("1a2b3c4d5e6f", files)));
    draw(&mut app, 140, 40);
    app.enter_directory_tree();
    app.review.changes.tree.reveal(Path::new("a.txt"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while names(&app) != ["[1a2b3c4 a.txt]", "[deleted a.txt]"] {
        assert!(std::time::Instant::now() < limit, "{:?}", names(&app));
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.poll_followed_files();
        draw(&mut app, 140, 40);
    }
    run(&mut app, 'e');
    assert_eq!(app.status, "this change has no file to open");
    assert!(tree(&mut app).rows.iter().all(|row| !row.unsaved));

    // The list leads back to the project's own worktree.
    app.review_worktree(own(&app));
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(names(&app), ["[agent review]"]);
}

/// A review of a project in a directory of its own, with another worktree
/// below it. Both have `a.txt` and `b.txt`, whose old text is [`OLD`].
fn on_disk(name: &str) -> (PathBuf, PathBuf, App) {
    let root = temporary_directory().join(format!(
        "runyte-review-worktree-{name}-{}",
        std::process::id()
    ));
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    #[cfg(windows)]
    let root = crate::windows_fs::ordinary_working_directory(&root).unwrap();
    let other = root.join(".agents").join("worktrees").join("other");
    fs::create_dir_all(&other).unwrap();
    let mut app = review_of_two_files(140);
    let repository = Repository::new(root.clone());
    let git = MemoryGitProvider::new(repository.clone())
        .with_head("a.txt", OLD)
        .with_head("b.txt", OLD);
    app.ports.replace_git(Box::new(git));
    app.git.attach(Some(repository));
    app.git.apply_status(on_branch("main"));
    draw(&mut app, 140, 40);
    (root, other, app)
}

#[test]
fn the_diff_the_file_and_the_unsaved_mark_are_of_the_reviewed_worktree() {
    let (root, other, mut app) = on_disk("files");
    // The project's own file is as the commit has it.
    fs::write(root.join("a.txt"), OLD).unwrap();
    fs::write(other.join("a.txt"), NEW).unwrap();
    let reviewed = choose_worktree(&mut app, &other, Some("topic"));
    let files = vec![changed("a.txt"), changed("b.txt")];
    app.receive_review_changes(&reviewed, &since_main(), Ok(set("1a2b3c4d5e6f", files)));

    // The diff follows the file in the other worktree.
    app.enter_directory_tree();
    app.review.changes.tree.reveal(Path::new("a.txt"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    wait_for_text(&mut app, NEW);
    assert!(app.review.diff.follows_a_file());
    let more = format!("{NEW}eleven\n");
    fs::write(other.join("a.txt"), &more).unwrap();
    wait_for_text(&mut app, &more);

    // The file that opens is the one in the other worktree.
    go_to(&mut app, 7);
    run(&mut app, 'e');
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.active_buffer().path, Some(other.join("a.txt")));
    assert!(!app.active_buffer().is_read_only());
    let opened = app.active().buffer;

    // A quote from the file itself names it as a quote from its diff does.
    // This worktree is outside the directory of the project.
    assert!(!other.starts_with(&app.project_root));
    run(&mut app, 'c');
    assert!(!app.status_error, "{}", app.status);
    let quoted = last_entry(&app);
    let named = format!("{}/a.txt:", slashes(&other));
    assert!(quoted.starts_with(&named), "{quoted}");
    assert!(quoted.contains(" (working tree)\n"), "{quoted}");

    // An unsaved edit of it is marked, and one of the project's file with
    // the same name is not.
    let unsaved = |app: &mut App| {
        let rows = tree(app).rows.into_iter();
        let marked = rows.filter(|row| row.unsaved).map(|row| row.label);
        marked.collect::<Vec<_>>()
    };
    assert_eq!(unsaved(&mut app), [""; 0]);
    app.buffers[opened].dirty = true;
    assert_eq!(unsaved(&mut app), ["a.txt"]);
    app.buffers[opened].path = Some(root.join("a.txt"));
    assert_eq!(unsaved(&mut app), [""; 0]);
    app.buffers[opened].dirty = false;
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_diff_of_another_worktree_is_as_private_as_its_file() {
    let (root, other, mut app) = on_disk("private");
    let reviewed = choose_worktree(&mut app, &other, Some("topic"));
    let files = vec![changed("a.txt"), changed("b.txt")];
    app.receive_review_changes(&reviewed, &since_main(), Ok(set("1a2b3c4d5e6f", files)));
    open(&mut app, "a.txt", content(NEW));
    let buffers = app
        .arranged_panes()
        .map(|(_, pane)| pane.buffer)
        .collect::<Vec<_>>();
    let private = |app: &App| {
        let read = buffers
            .iter()
            .map(|buffer| app.context_buffer_is_private(*buffer));
        read.collect::<Vec<_>>()
    };
    assert_eq!(private(&app), [false, false]);

    // A private file in the other worktree makes its diff private.
    let mut file = Buffer::scratch();
    file.kind = BufferKind::File;
    file.path = Some(other.join("b.txt"));
    app.buffers.push(file);
    app.syntax.push(None);
    app.mark_context_buffer_private(app.buffers.len() - 1);
    open(&mut app, "b.txt", content(NEW));
    assert_eq!(private(&app), [true, true]);
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(private(&app), [false, false]);

    // The file of the same name in the project is another file.
    app.review_worktree(own(&app));
    let files = vec![changed("a.txt"), changed("b.txt")];
    app.receive_changes(&UNCOMMITTED, Ok(set("1a2b3c4d5e6f", files)));
    open(&mut app, "b.txt", content(NEW));
    assert_eq!(private(&app), [false, false]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn feedback_names_a_file_of_another_worktree_from_the_projects_repository() {
    let mut app = review_of_two_files(140);
    app.git.apply_status(on_branch("main"));
    let project = app.git.repository().unwrap().workdir().to_path_buf();
    let files = || vec![changed("a.txt"), changed("b.txt")];

    // A worktree inside the project's repository is named from its root.
    let reviewed = choose_inside(&mut app, Some("diff-trailing"));
    app.receive_review_changes(&reviewed, &since_main(), Ok(set("1a2b3c4d5e6f", files())));
    open(&mut app, "a.txt", content(NEW));
    run(&mut app, 'c');
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(
        last_entry(&app),
        ".agents/worktrees/diff-trailing/a.txt:6 (working tree)\n```\nSIX\n```\n"
    );

    // One outside it is named by its whole path, with `/` on every system.
    let path = outside("quoted");
    let reviewed = choose_worktree(&mut app, &path, Some("other"));
    app.receive_review_changes(&reviewed, &since_main(), Ok(set("1a2b3c4d5e6f", files())));
    open(&mut app, "a.txt", content(NEW));
    run(&mut app, 'c');
    assert!(!app.status_error, "{}", app.status);
    let quoted = format!("{}/a.txt:6 (working tree)\n```\nSIX\n```\n", slashes(&path));
    assert_eq!(last_entry(&app), quoted);
    assert!(!quoted.contains('\\'), "{quoted}");
    assert!(!quoted.starts_with(".."), "{quoted}");

    // A file of the project is named as before, also while the review
    // reads another worktree.
    assert_eq!(
        app.quoted_path(&project.join("src").join("x.rs")),
        "src/x.rs"
    );

    // And so is every file once the review reads the project's own again.
    app.review_worktree(own(&app));
    app.receive_changes(&UNCOMMITTED, Ok(set("1a2b3c4d5e6f", files())));
    open(&mut app, "a.txt", content(NEW));
    run(&mut app, 'c');
    assert_eq!(last_entry(&app), "a.txt:6 (working tree)\n```\nSIX\n```\n");
}

#[test]
fn the_terminal_stays_when_the_review_reads_another_worktree() {
    let (mut app, terminal) = with_terminal();
    app.git.apply_status(on_branch("main"));
    assert_eq!(app.review_terminal(), Some(terminal));
    open(&mut app, "a.txt", content(NEW));
    assert_eq!(draw(&mut app, 140, 40).len(), 3);

    choose_inside(&mut app, Some("diff-trailing"));
    // The diff of the worktree before closes, and the terminal stays below.
    assert_eq!(draw(&mut app, 140, 40).len(), 2);
    assert_eq!(names(&app)[0], "[agent review]");
    assert_eq!(app.review_terminal(), Some(terminal));

    app.review_worktree(own(&app));
    draw(&mut app, 140, 40);
    assert_eq!(app.review_terminal(), Some(terminal));
}

#[test]
fn the_list_names_the_worktrees_and_marks_the_reviewed_one() {
    let mut app = review_on_main();
    let project = app.git.repository().unwrap().workdir().to_path_buf();
    let linked = inside(&app);
    let listed = vec![
        own(&app),
        worktree(&app, &linked, Some("diff-trailing")),
        worktree(&app, &outside("detached"), None),
        Worktree {
            bare: true,
            ..worktree(&app, &outside("bare"), None)
        },
        Worktree {
            missing: true,
            ..worktree(&app, &outside("missing"), Some("lost"))
        },
    ];
    let git = MemoryGitProvider::new(app.git.repository().unwrap().clone());
    app.ports
        .replace_git(Box::new(git.with_worktrees(listed.clone())));

    // The key lists them, without the ones that have no files.
    run(&mut app, 'w');
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(list_title(&app), "Review a worktree");
    let shown = |app: &App| {
        let list = app.list.as_ref().expect("a list");
        let items = list.items.iter();
        let rows = items.map(|item| {
            (
                item.label.clone(),
                item.detail.clone(),
                item.trailing_detail.clone(),
            )
        });
        rows.collect::<Vec<_>>()
    };
    let row = |path: &Path, detail: &str, current: &str| {
        (
            path.to_string_lossy().into_owned(),
            detail.to_owned(),
            current.to_owned(),
        )
    };
    let detached = outside("detached");
    assert_eq!(
        shown(&app),
        [
            row(&project, "main · this project", "current"),
            row(&linked, "diff-trailing", ""),
            row(&detached, "detached", ""),
        ]
    );

    // Choosing one makes the review read it.
    choose(&mut app, 1);
    assert!(app.list.is_none());
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");

    // The list of comparisons leads to the same list, which marks it.
    app.enter_directory_tree();
    press(&mut app, 'c');
    assert_eq!(rows(&app).last().unwrap(), "Another worktree…");
    let last = rows(&app).len() - 1;
    choose(&mut app, last);
    assert_eq!(list_title(&app), "Review a worktree");
    assert_eq!(
        shown(&app),
        [
            row(&project, "main · this project", ""),
            row(&linked, "diff-trailing", "current"),
            row(&detached, "detached", ""),
        ]
    );
    choose(&mut app, 0);
    assert_eq!(title(&mut app), "[changes: uncommitted]");
}

#[test]
fn the_key_opens_the_review_for_a_worktree_from_outside_it() {
    let mut app = review_on_main();
    let linked = inside(&app);
    let listed = vec![own(&app), worktree(&app, &linked, Some("diff-trailing"))];
    let git = MemoryGitProvider::new(app.git.repository().unwrap().clone());
    app.ports
        .replace_git(Box::new(git.with_worktrees(listed.clone())));
    app.toggle_agent_review();
    assert!(!app.reviewing());

    // The key in the Agent menu lists the worktrees there too.
    run(&mut app, 'w');
    assert_eq!(list_title(&app), "Review a worktree");
    choose(&mut app, 1);
    assert!(app.reviewing());
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");

    // The worktree list has a key for the worktree on the selected row.
    app.review_worktree(own(&app));
    app.toggle_agent_review();
    app.open_git_worktrees_result(listed, true);
    let buffer = app.active().buffer;
    let offset = app.buffers[buffer].line_to_offset(1);
    app.active_mut().replace_selection(Selection::point(offset));
    context_action(&mut app, 'r');
    assert!(!app.status_error, "{}", app.status);
    assert!(app.reviewing());
    assert_eq!(app.status, "reviewing diff-trailing: since main");
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");
}

/// The Git requests that were made since the last look.
fn asked(operations: &std::sync::mpsc::Receiver<GitOperation>) -> Vec<GitOperation> {
    std::iter::from_fn(|| operations.try_recv().ok()).collect()
}

/// The identity of a request that no action waits for.
fn unasked() -> GitRequestId {
    static NEXT: AtomicU64 = AtomicU64::new(1 << 40);
    GitRequestId::from_raw(NEXT.fetch_add(1, Ordering::Relaxed))
}

/// What the Git service says when a request is over.
fn completed(
    app: &mut App,
    id: GitRequestId,
    operation: GitOperation,
    result: Result<GitResponse, GitError>,
    state: GitServiceState,
) {
    app.apply_git_service_event(GitServiceEvent::Completed {
        id,
        state,
        operation,
        result: Box::new(result),
        coalesced: false,
    });
}

/// Answers a request that no action waits for.
fn finish(app: &mut App, operation: GitOperation, result: Result<GitResponse, GitError>) {
    let state = if result.is_ok() {
        GitServiceState::Completed
    } else {
        GitServiceState::Failed
    };
    completed(app, unasked(), operation, result, state);
}

/// A review of the worktree below the project, which the Git service reads
/// for. Nothing has been answered yet.
fn review_with_service(
    fixture: &MergeFixture,
) -> (App, std::sync::mpsc::Receiver<GitOperation>, Repository) {
    let (mut app, operations) = git_app(fixture);
    app.git.apply_status(on_branch("main"));
    draw(&mut app, 140, 40);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    let reviewed = choose_inside(&mut app, Some("diff-trailing"));
    asked(&operations);
    app.git_state.action_origins_mut().clear();
    (app, operations, reviewed)
}

/// Waits until the panes show these buffers.
fn wait_for_names(app: &mut App, wanted: &[&str]) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while names(app) != wanted {
        assert!(std::time::Instant::now() < limit, "{:?}", names(app));
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.poll_followed_files();
        draw(app, 140, 40);
    }
}

/// Waits until a directory that was removed is gone.
fn wait_until_gone(path: &Path) {
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while path.exists() {
        assert!(
            std::time::Instant::now() < limit,
            "{} is still there",
            path.display()
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn the_old_text_of_a_file_in_another_worktree_arrives_for_its_diff() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations, reviewed) = review_with_service(&fixture);
    let files = vec![changed("a.txt"), changed("b.txt")];
    app.receive_review_changes(&reviewed, &since_main(), Ok(set("1a2b3c4d5e6f", files)));
    draw(&mut app, 140, 40);
    app.enter_directory_tree();
    app.review.changes.tree.reveal(Path::new("a.txt"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    draw(&mut app, 140, 40);

    // Git is asked for the old text in the reviewed worktree, and the
    // answer is taken although the project is in another one.
    let wanted = asked(&operations);
    let base = wanted
        .into_iter()
        .find(|operation| matches!(operation, GitOperation::ReviewBase { .. }))
        .expect("a request for the old text");
    assert_eq!(base.repository(), Some(&reviewed));
    assert_ne!(names(&app), ["[1a2b3c4 a.txt]", "[deleted a.txt]"]);
    let old = ReviewBase::Text(OLD.to_owned());
    finish(
        &mut app,
        base.clone(),
        Ok(GitResponse::ReviewBase(old.clone())),
    );
    assert!(!app.status_error, "{}", app.status);
    // Nothing is at the path of this worktree, so the new side is empty.
    wait_for_names(&mut app, &["[1a2b3c4 a.txt]", "[deleted a.txt]"]);

    // The same answer for a worktree that the review has left is dropped.
    app.review_worktree(own(&app));
    let files = vec![changed("a.txt"), changed("b.txt")];
    app.receive_changes(&UNCOMMITTED, Ok(set("1a2b3c4d5e6f", files)));
    draw(&mut app, 140, 40);
    app.enter_directory_tree();
    app.review.changes.tree.reveal(Path::new("a.txt"));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    draw(&mut app, 140, 40);
    let before = names(&app);
    finish(&mut app, base, Ok(GitResponse::ReviewBase(old)));
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), before);
    assert_ne!(before, ["[1a2b3c4 a.txt]", "[deleted a.txt]"]);
}

#[test]
fn the_lists_of_another_worktree_open_and_a_late_one_is_dropped() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations, reviewed) = review_with_service(&fixture);
    app.receive_review_changes(&reviewed, &since_main(), Ok(three()));
    draw(&mut app, 140, 40);
    app.enter_directory_tree();
    let choices = |operation: &GitOperation| {
        let GitOperation::ReviewChoices { repository } = operation else {
            panic!("{operation:?}");
        };
        assert_eq!(*repository, reviewed);
        Ok(GitResponse::ReviewChoices(ComparisonChoices {
            default_branch: None,
            branches: vec![ComparedBranch::new("refs/heads/feature".to_owned())],
        }))
    };
    let commits = || CommitSearchResult {
        commits: vec![commit('a', "Newest")],
        limited: false,
    };

    // The branches and the commits to choose from are those of the
    // reviewed worktree, and their lists open for it.
    press(&mut app, 'c');
    assert!(app.list.is_none(), "Git has not answered yet");
    answer(&mut app, &operations, choices);
    assert_eq!(list_title(&app), "Compare · now: since main");
    choose(&mut app, 3);
    assert!(app.list.is_none(), "Git has not answered yet");
    answer(&mut app, &operations, |operation| {
        let GitOperation::SearchCommits { repository } = operation else {
            panic!("{operation:?}");
        };
        assert_eq!(*repository, reviewed);
        Ok(GitResponse::SearchCommits(commits()))
    });
    assert_eq!(list_title(&app), "Changes of one commit");
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert!(app.list.is_none());

    // The review goes to the project's worktree and comes back before Git
    // has answered with the commits. It no longer waits for them, and they
    // are not the commits of the project either: no list opens.
    press(&mut app, 'c');
    answer(&mut app, &operations, choices);
    choose(&mut app, 3);
    let late = asked(&operations);
    let [late] = <[GitOperation; 1]>::try_from(late).unwrap();
    assert!(
        matches!(late, GitOperation::SearchCommits { .. }),
        "{late:?}"
    );
    let origins = app.git_state.action_origins_mut();
    assert_eq!(origins.len(), 1);
    let id = *origins.keys().next().unwrap();
    app.review_worktree(own(&app));
    app.review_worktree(worktree(&app, reviewed.workdir(), Some("diff-trailing")));
    assert_eq!(app.reviewed_worktree(), Some(&reviewed));
    asked(&operations);
    let found = Ok(GitResponse::SearchCommits(commits()));
    completed(&mut app, id, late, found, GitServiceState::Completed);
    assert!(app.list.is_none());
    assert!(!app.status_error, "{}", app.status);
}

#[test]
fn a_snapshot_of_another_worktree_is_taken_by_the_git_service() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations, reviewed) = review_with_service(&fixture);
    let project = app.git.repository().unwrap().clone();
    run(&mut app, 'p');
    assert!(!app.status_error, "{}", app.status);
    answer(&mut app, &operations, |operation| {
        let GitOperation::ReviewSnapshot { repository } = operation else {
            panic!("{operation:?}");
        };
        assert_eq!(*repository, reviewed);
        Ok(GitResponse::ReviewSnapshot(WorkingTreeSnapshot {
            tree: "1".repeat(40),
            head: None,
            omitted: SnapshotOmissions::default(),
        }))
    });
    assert!(!app.status_error, "{}", app.status);
    assert!(
        app.status.starts_with("took snapshot 1 ("),
        "{}",
        app.status
    );
    assert!(!app.status.contains(" of "), "{}", app.status);
    let snapshots = &app.review.changes.snapshots;
    assert_eq!(snapshots.taken(reviewed.workdir()).count(), 1);
    assert_eq!(snapshots.taken(project.workdir()).count(), 0);
}

#[test]
fn a_cancelled_read_of_another_worktree_leaves_the_projects_git_state() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations, reviewed) = review_with_service(&fixture);
    let project = app.git.repository().unwrap().clone();
    assert!(!app.git_state.snapshot_stale());
    let cancelled = || {
        Err(GitError::Cancelled {
            command: "git status".to_owned(),
        })
    };

    // Nothing about the project is stale, and it is not read again.
    let read = GitOperation::ReviewChanges {
        repository: reviewed.clone(),
        comparison: since_main(),
    };
    let state = GitServiceState::Cancelled;
    completed(&mut app, unasked(), read, cancelled(), state);
    assert!(!app.git_state.snapshot_stale());
    assert_eq!(asked(&operations).len(), 0);
    assert_eq!(app.reviewed_worktree(), Some(&reviewed));

    // A cancelled read of the project's own worktree is as it was before.
    let read = GitOperation::Worktrees {
        repository: project.clone(),
    };
    completed(&mut app, unasked(), read, cancelled(), state);
    assert!(app.git_state.snapshot_stale());
    let again = asked(&operations);
    assert!(
        matches!(
            &again[..],
            [
                GitOperation::Refresh { repository, .. },
                GitOperation::ReviewChanges { .. }
            ] if *repository == project
        ),
        "{again:?}"
    );
}

#[test]
fn changes_for_a_comparison_that_the_worktree_had_before_are_dropped() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations, first) = review_with_service(&fixture);
    // The worktree is compared in another way, then left, then chosen
    // again, which starts with the first comparison.
    app.compare_in_review(UNCOMMITTED);
    let late = asked(&operations);
    let [late] = <[GitOperation; 1]>::try_from(late).unwrap();
    assert!(
        matches!(
            &late,
            GitOperation::ReviewChanges { repository, comparison }
                if *repository == first && *comparison == UNCOMMITTED
        ),
        "{late:?}"
    );
    choose_worktree(&mut app, &outside("between"), Some("other"));
    let again = choose_worktree(&mut app, first.workdir(), Some("diff-trailing"));
    assert_eq!(again, first);
    let wanted = asked(&operations);
    let now = wanted.last().expect("a read of the worktree").clone();
    assert!(
        matches!(
            &now,
            GitOperation::ReviewChanges { repository, comparison }
                if *repository == first && *comparison == since_main()
        ),
        "{now:?}"
    );

    // The answer for the comparison before is for the right worktree and
    // the wrong comparison.
    finish(&mut app, late, Ok(GitResponse::ReviewChanges(Ok(three()))));
    assert_eq!(said(&mut app), "Reading changes…");
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");
    finish(&mut app, now, Ok(GitResponse::ReviewChanges(Ok(three()))));
    assert_eq!(labels(&mut app), ["src", "one.rs", "two.rs", "a.txt"]);
}

#[test]
fn a_refresh_that_is_not_queued_asks_for_no_changes_of_the_worktree() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, _operations, reviewed) = review_with_service(&fixture);
    // The queue of the Git service is full.
    let (service, _paused) = GitServiceHandle::saturated_for_test();
    app.attach_git_service(service);
    assert_eq!(app.reviewed_worktree(), Some(&reviewed));
    let said = app.status_revision;
    assert!(!app.request_git_refresh());
    assert!(app.status_error);
    // The failure is said once, for the refresh.
    assert_eq!(app.status_revision.wrapping_sub(said), 1);
}

#[test]
fn removing_the_reviewed_worktree_takes_the_review_back_to_the_project() {
    let (root, other, mut app) = on_disk("removed");
    let open = |app: &mut App| {
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("a.txt"), NEW).unwrap();
        let reviewed = choose_worktree(app, &other, Some("topic"));
        let files = vec![changed("a.txt"), changed("b.txt")];
        app.receive_review_changes(&reviewed, &since_main(), Ok(set("1a2b3c4d5e6f", files)));
        draw(app, 140, 40);
        app.enter_directory_tree();
        app.review.changes.tree.reveal(Path::new("a.txt"));
        key(app, KeyCode::Enter, Modifiers::NONE);
        wait_for_text(app, NEW);
        assert!(app.review.diff.follows_a_file());
        reviewed
    };
    let reviewed = open(&mut app);

    // The removal of another directory changes nothing.
    assert!(!app.stop_reviewing_removed_worktree(&root.join("elsewhere")));
    assert_eq!(app.reviewed_worktree(), Some(&reviewed));
    assert!(app.review.diff.follows_a_file());

    // Before Git is asked to remove the reviewed worktree, the review reads
    // the project's own again and lets go of the file that its diff follows.
    // A list that offers the worktree closes with it.
    let listed = worktree(&app, &other, Some("topic"));
    app.open_review_worktree_list(vec![listed]);
    assert!(app.list.is_some());
    assert!(app.stop_reviewing_removed_worktree(&other));
    assert!(app.list.is_none());
    assert_eq!(
        app.status,
        "the review reads this project's worktree again, because other is being removed"
    );
    assert_eq!(app.reviewed_worktree(), None);
    assert!(!app.review.diff.follows_a_file());
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), ["[agent review]"]);
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    assert_eq!(wanted(&app), Some(UNCOMMITTED));
    fs::remove_dir_all(&other).unwrap();
    wait_until_gone(&other);
    // The directory is not asked for twice.
    assert!(!app.stop_reviewing_removed_worktree(&other));

    // A review that isn't shown lets go of the file as well. Its panes are
    // put right when it is shown again.
    open(&mut app);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    assert!(!app.reviewing());
    // The directory above the worktree goes with everything in it.
    let above = other.parent().unwrap().to_path_buf();
    assert!(app.stop_reviewing_removed_worktree(&above));
    assert_eq!(app.reviewed_worktree(), None);
    assert!(!app.review.diff.follows_a_file());
    fs::remove_dir_all(&above).unwrap();
    wait_until_gone(&above);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    draw(&mut app, 140, 40);
    assert!(app.reviewing());
    assert_eq!(names(&app), ["[agent review]"]);
    assert_eq!(title(&mut app), "[changes: uncommitted]");
    // Where the reader was in the file of the removed worktree is not a
    // place in the project's file of that name.
    assert!(!app.review.diff.remembers_a_place());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn feedback_names_a_file_from_the_project_where_it_is_inside_the_project() {
    let file = |directory: &Path| directory.join("src").join("x.rs");

    // The project is a directory below the root of its repository, and
    // the reviewed worktree is beside it. The session can't reach that
    // worktree from the root of the repository, so its file has its whole
    // path, and a file of the project is named as ever.
    let mut app = review();
    let project = app.project_root.clone();
    let above = project.parent().expect("a directory above").to_path_buf();
    app.git.attach(Some(Repository::new(above.clone())));
    app.git.apply_status(on_branch("main"));
    let nested = above
        .join(".agents")
        .join("worktrees")
        .join("diff-trailing");
    assert!(!nested.starts_with(&project));
    choose_worktree(&mut app, &nested, Some("diff-trailing"));
    assert_eq!(
        app.quoted_path(&file(&nested)),
        format!("{}/src/x.rs", slashes(&nested))
    );
    assert_eq!(app.quoted_path(&file(&project)), "src/x.rs");

    // The reviewed worktree encloses the project, as when the session is
    // in a worktree below the main one. The project's own files are inside
    // both, and are named from the project.
    let mut app = review_on_main();
    choose_worktree(&mut app, &above, Some("other"));
    assert_eq!(app.quoted_path(&file(&project)), "src/x.rs");
    assert_eq!(
        app.quoted_path(&above.join("notes.md")),
        format!("{}/notes.md", slashes(&above))
    );

    // A worktree inside the project is named from the project.
    let mut app = review_on_main();
    let inside = inside(&app);
    choose_worktree(&mut app, &inside, Some("diff-trailing"));
    assert_eq!(
        app.quoted_path(&file(&inside)),
        ".agents/worktrees/diff-trailing/src/x.rs"
    );
}

#[test]
fn the_name_of_a_worktree_is_shown_without_control_characters() {
    let mut app = review_on_main();
    let project = app.git.repository().unwrap().workdir().to_path_buf();
    // A directory can have a name that would move the cursor.
    let odd = project.join("worktrees").join("odd\u{1b}[2Jname");
    choose_worktree(&mut app, &odd, Some("topic"));
    assert_eq!(app.status, "reviewing odd\\u{1b}[2Jname: since main");
    assert_eq!(title(&mut app), "[changes: odd\\u{1b}[2Jname · since main]");
    // The notice of a snapshot that arrives for it later names it too.
    app.review_worktree(own(&app));
    let written = WorkingTreeSnapshot {
        tree: "1".repeat(40),
        head: None,
        omitted: SnapshotOmissions::default(),
    };
    app.receive_review_snapshot(&odd, written);
    assert!(
        app.status.ends_with(" of odd\\u{1b}[2Jname"),
        "{}",
        app.status
    );
}

#[test]
fn the_git_service_reads_the_reviewed_worktree_beside_the_project() {
    let fixture = MergeFixture::new(false, false);
    let (mut app, operations) = git_app(&fixture);
    app.git.apply_status(on_branch("main"));
    draw(&mut app, 140, 40);
    app.toggle_agent_review();
    draw(&mut app, 140, 40);
    asked(&operations);
    app.git_state.action_origins_mut().clear();
    let project = app.git.repository().unwrap().clone();
    let linked = inside(&app);
    let second = outside("service");

    // The worktrees come from Git, and the list opens when it has answered.
    run(&mut app, 'w');
    assert!(app.list.is_none(), "Git has not answered yet");
    let listed = vec![
        own(&app),
        worktree(&app, &linked, Some("diff-trailing")),
        worktree(&app, &second, Some("other")),
    ];
    answer(&mut app, &operations, |operation| {
        let worktrees = matches!(operation, GitOperation::Worktrees { .. });
        assert!(worktrees, "{operation:?}");
        Ok(GitResponse::Worktrees(listed.clone()))
    });
    assert_eq!(list_title(&app), "Review a worktree");
    // They were not asked for to show the worktree list.
    assert!(!app.buffers.iter().any(Buffer::is_git_worktrees));

    // Choosing one asks for its changes alone, with its first comparison.
    choose(&mut app, 1);
    assert_eq!(title(&mut app), "[changes: diff-trailing · since main]");
    answer(&mut app, &operations, |operation| {
        let GitOperation::ReviewChanges {
            repository,
            comparison,
        } = operation
        else {
            panic!("{operation:?}");
        };
        assert_eq!(repository.workdir(), linked);
        assert_eq!(repository.common_dir(), project.common_dir());
        assert_eq!(*comparison, since_main());
        Ok(GitResponse::ReviewChanges(Ok(three())))
    });
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(labels(&mut app), ["src", "one.rs", "two.rs", "a.txt"]);
    let reviewed = app.reviewed_worktree().unwrap().clone();

    // A refresh of the project reads the reviewed worktree as well, and no
    // changes of its own for the review.
    assert!(app.request_git_refresh());
    let both = asked(&operations);
    let read = |operations: &[GitOperation]| match operations {
        [
            GitOperation::Refresh { repository, spec },
            GitOperation::ReviewChanges {
                repository: reviewed,
                comparison,
            },
        ] => {
            assert_eq!(*repository, project);
            assert_eq!(spec.changes, None);
            (reviewed.clone(), comparison.clone())
        }
        operations => panic!("{operations:?}"),
    };
    assert_eq!(read(&both), (reviewed.clone(), since_main()));

    // So does the automatic refresh, which keeps the tree current.
    let spec = app.git_refresh_spec(&project);
    app.last_interaction -= Duration::from_secs(60);
    assert!(app.request_automatic_git_refresh(spec).is_some());
    let automatic = asked(&operations);
    assert_eq!(read(&automatic), (reviewed.clone(), since_main()));

    // Why a worktree can't be read is shown below the rows that were read.
    let [_, changes] = <[GitOperation; 2]>::try_from(automatic).unwrap();
    finish(
        &mut app,
        changes.clone(),
        Ok(GitResponse::ReviewChanges(Err(gone()))),
    );
    assert_eq!(labels(&mut app).len(), 4);
    let legend = tree(&mut app).legend.join(" ");
    assert!(legend.contains("No such file or directory"), "{legend}");

    // A new comparison of the worktree is read alone.
    app.compare_in_review(UNCOMMITTED);
    let wanted = asked(&operations);
    assert!(
        matches!(
            &wanted[..],
            [GitOperation::ReviewChanges { repository, comparison }]
                if *repository == reviewed && *comparison == UNCOMMITTED
        ),
        "{wanted:?}"
    );

    // An answer for a worktree that the review has left is dropped.
    app.review_worktree(worktree(&app, &second, Some("other")));
    assert_eq!(asked(&operations).len(), 1);
    let [late] = <[GitOperation; 1]>::try_from(wanted).unwrap();
    finish(&mut app, late, Ok(GitResponse::ReviewChanges(Ok(three()))));
    finish(
        &mut app,
        changes,
        Ok(GitResponse::ReviewChanges(Ok(three()))),
    );
    assert_eq!(said(&mut app), "Reading changes…");
    assert!(!app.status_error, "{}", app.status);

    // Back in the project's own worktree, its refresh reads the changes.
    app.review_worktree(own(&app));
    let back = asked(&operations);
    assert!(
        matches!(
            &back[..],
            [GitOperation::Refresh { spec, .. }] if spec.changes == Some(UNCOMMITTED)
        ),
        "{back:?}"
    );
}
