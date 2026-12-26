// SPDX-License-Identifier: MPL-2.0

//! The change set, read from real repositories.

use super::*;
use crate::git::{
    ChangeSet, ChangeSize, ChangedEntry, ChangedFile, ChangesComparison, FileState, NewSide,
    ReviewBase, ReviewBaseSource,
};
use std::{
    fs,
    sync::atomic::AtomicU64,
    time::{Duration, SystemTime},
};

/// A real repository in a temporary directory. The tests of snapshots use
/// it as well.
pub(super) struct Fixture {
    pub(super) root: PathBuf,
    pub(super) git: GitCliProvider,
    pub(super) repository: Repository,
}

impl Fixture {
    pub(super) fn new(arguments: &[&str]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "runyte-changes-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        #[cfg(windows)]
        let root = crate::windows_fs::ordinary_working_directory(&root).unwrap();
        run(&root, &[&["init", "-q", "-b", "main"], arguments].concat());
        run(&root, &["config", "user.name", "Runyte Test"]);
        run(&root, &["config", "user.email", "runyte@example.invalid"]);
        run(&root, &["config", "core.autocrlf", "false"]);
        let git = GitCliProvider::discover(std::env::var_os("PATH").as_deref())
            .expect("these tests need `git` on PATH");
        let repository = git.discover(&root).unwrap().expect("a repository");
        Self {
            root,
            git,
            repository,
        }
    }

    pub(super) fn with(files: &[(&str, &[u8])]) -> Self {
        let fixture = Self::new(&[]);
        for (path, content) in files {
            fixture.write(path, content);
        }
        fixture.commit();
        fixture
    }

    pub(super) fn write(&self, path: &str, content: &[u8]) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    pub(super) fn run(&self, arguments: &[&str]) {
        run(&self.root, arguments);
    }

    pub(super) fn commit(&self) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-qm", "commit"]);
    }

    /// What one refresh does: the status, the commits that the comparison
    /// means now, and the files that differ between them.
    pub(super) fn try_compared(&self, comparison: &ChangesComparison) -> Result<ChangeSet> {
        let status = self.git.status(&self.repository).unwrap();
        let head = match status.head {
            Head::Unborn(_) => None,
            _ => self.git.head_oid(&self.repository).unwrap(),
        };
        let sides = self
            .git
            .resolve_comparison(&self.repository, comparison, head.as_deref())?;
        self.git.change_set(&self.repository, &status, &sides)
    }

    pub(super) fn compared(&self, comparison: &ChangesComparison) -> ChangeSet {
        self.try_compared(comparison).unwrap()
    }

    fn try_changes(&self) -> Result<ChangeSet> {
        self.try_compared(&ChangesComparison::Uncommitted)
    }

    pub(super) fn changes(&self) -> ChangeSet {
        self.try_changes().unwrap()
    }

    /// The full object ID that a revision names.
    pub(super) fn rev(&self, revision: &str) -> String {
        let output = try_run(&self.root, &["rev-parse", "--verify", revision]);
        assert!(output.status.success(), "{revision}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// Holds the lock of the index, as a Git command of somebody else does
    /// while it runs.
    pub(super) fn lock_index(&self) {
        fs::write(self.root.join(".git/index.lock"), b"").unwrap();
    }

    pub(super) fn unlock_index(&self) {
        fs::remove_file(self.root.join(".git/index.lock")).unwrap();
    }

    pub(super) fn index(&self) -> Vec<u8> {
        fs::read(self.root.join(".git/index")).unwrap()
    }

    /// Gives a file another time without changing its content, so Git can't
    /// tell from the time alone that nothing changed.
    fn touch(&self, path: &str) {
        fs::File::options()
            .write(true)
            .open(self.root.join(path))
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(super) fn run(root: &Path, arguments: &[&str]) {
    let output = try_run(root, arguments);
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn try_run(root: &Path, arguments: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .output()
        .unwrap()
}

pub(super) fn lines(added: usize, removed: usize) -> ChangeSize {
    ChangeSize::Lines(LineStats::new(added, removed))
}

pub(super) fn file<'a>(changes: &'a ChangeSet, path: &str) -> &'a ChangedFile {
    changes
        .get(Path::new(path))
        .unwrap_or_else(|| panic!("{path} is missing from {changes:#?}"))
}

pub(super) fn paths(changes: &ChangeSet) -> Vec<String> {
    changes
        .files
        .iter()
        .map(|file| file.path.to_string_lossy().replace('\\', "/"))
        .collect()
}

#[test]
fn staged_unstaged_and_untracked_changes_are_one_list() {
    let fixture = Fixture::with(&[
        ("both.txt", b"1\n2\n3\n"),
        ("deleted.txt", b"1\n2\n"),
        ("same.txt", b"same\n"),
        ("old/name.txt", b"a\nb\nc\nd\ne\nf\ng\nh\n"),
    ]);
    fixture.write("both.txt", b"1\n2\n3\nstaged\n");
    fixture.run(&["add", "both.txt"]);
    fixture.write("both.txt", b"1\n2\n3\nstaged\nunstaged\n");
    fs::remove_file(fixture.root.join("deleted.txt")).unwrap();
    fixture.run(&["mv", "old/name.txt", "new name.txt"]);
    fixture.write("added/one.txt", b"1\n2\n");
    fixture.write("added/two.txt", b"no line break");

    let changes = fixture.changes();
    assert_eq!(
        paths(&changes),
        [
            "added/one.txt",
            "added/two.txt",
            "both.txt",
            "deleted.txt",
            "new name.txt"
        ]
    );
    assert_eq!(changes.base.as_deref().map(str::len), Some(40));
    let both = file(&changes, "both.txt");
    assert_eq!((both.state, both.size), (FileState::Modified, lines(2, 0)));
    assert!(both.old_object.is_some());
    let deleted = file(&changes, "deleted.txt");
    assert_eq!(
        (deleted.state, deleted.size),
        (FileState::Deleted, lines(0, 2))
    );
    let renamed = file(&changes, "new name.txt");
    assert_eq!(renamed.state, FileState::Renamed);
    assert_eq!(
        renamed.original_path.as_deref(),
        Some(Path::new("old/name.txt"))
    );
    let added = file(&changes, "added/two.txt");
    assert_eq!(
        (added.state, added.size),
        (FileState::Untracked, lines(1, 0))
    );
    assert_eq!(changes.total(), LineStats::new(5, 2));
}

#[test]
fn reading_changes_never_writes_the_index_or_needs_its_lock() {
    let fixture = Fixture::with(&[
        ("same.txt", b"same\n"),
        ("same.bin", b"a\0b"),
        ("changed.txt", b"1\n"),
        ("changed.bin", b"a\0b"),
    ]);
    fixture.write("changed.txt", b"2\n");
    fixture.write("changed.bin", b"a\0c");
    fixture.touch("same.txt");
    fixture.touch("same.bin");
    let before = fixture.index();
    fs::write(fixture.root.join(".git/index.lock"), b"").unwrap();

    let changes = fixture.changes();

    assert_eq!(paths(&changes), ["changed.bin", "changed.txt"]);
    assert_eq!(file(&changes, "changed.bin").size, ChangeSize::Binary);
    assert!(before == fixture.index(), "the index was written");
}

#[test]
fn before_the_first_commit_every_file_is_new() {
    for format in ["--object-format=sha1", "--object-format=sha256"] {
        let fixture = Fixture::new(&[format]);
        fixture.write("staged.txt", b"1\n");
        fixture.run(&["add", "staged.txt"]);
        fixture.write("untracked.txt", b"1\n2\n");
        let changes = fixture.changes();
        assert_eq!(changes.base, None);
        assert_eq!(file(&changes, "staged.txt").state, FileState::Added);
        assert_eq!(file(&changes, "staged.txt").old_object, None);
        assert_eq!(file(&changes, "untracked.txt").size, lines(2, 0));
    }
}

#[test]
fn a_file_only_the_index_forgot_is_modified_or_unchanged() {
    let fixture = Fixture::with(&[("same.txt", b"1\n"), ("edited.txt", b"1\n2\n")]);
    fixture.run(&["rm", "-q", "--cached", "same.txt", "edited.txt"]);
    fixture.write("edited.txt", b"1\n3\n4\n");
    let changes = fixture.changes();
    assert_eq!(paths(&changes), ["edited.txt"]);
    let edited = file(&changes, "edited.txt");
    assert_eq!(
        (edited.state, edited.size),
        (FileState::Modified, lines(2, 1))
    );
}

#[test]
fn unmerged_files_are_marked() {
    let fixture = Fixture::with(&[("both.txt", b"base\n")]);
    fixture.run(&["checkout", "-qb", "other"]);
    fixture.write("both.txt", b"other\n");
    fixture.commit();
    fixture.run(&["checkout", "-q", "main"]);
    fixture.write("both.txt", b"main\n");
    fixture.commit();
    assert!(!try_run(&fixture.root, &["merge", "other"]).status.success());
    let changes = fixture.changes();
    let both = file(&changes, "both.txt");
    assert_eq!(both.state, FileState::Conflicted);
    // Three markers and the other side.
    assert_eq!(both.size, lines(4, 0));
}

#[test]
fn a_nested_repository_is_one_entry() {
    let fixture = Fixture::with(&[("file.txt", b"1\n")]);
    let nested = fixture.root.join("nested");
    fs::create_dir(&nested).unwrap();
    run(&nested, &["init", "-q"]);
    fs::write(nested.join("inside.txt"), "1\n").unwrap();
    let changes = fixture.changes();
    assert_eq!(paths(&changes), ["nested"]);
    assert_eq!(file(&changes, "nested").entry, ChangedEntry::Repository);
}

#[test]
fn configuration_does_not_change_what_is_listed() {
    let fixture = Fixture::with(&[("dir/a.txt", b"1\n2\n3\n4\n5\n"), ("b.txt", b"1\n")]);
    for (key, value) in [
        ("status.showUntrackedFiles", "no"),
        ("diff.renames", "false"),
        ("diff.noprefix", "true"),
        ("diff.relative", "true"),
        ("diff.external", "a-program-that-does-not-exist"),
        ("core.quotePath", "true"),
        ("color.ui", "always"),
    ] {
        fixture.run(&["config", key, value]);
    }
    fixture.run(&["mv", "dir/a.txt", "dir/ä.txt"]);
    fixture.write("b.txt", b"2\n");
    fixture.write("new/c.txt", b"1\n");
    let changes = fixture.changes();
    assert_eq!(paths(&changes), ["b.txt", "dir/ä.txt", "new/c.txt"]);
    assert_eq!(file(&changes, "dir/ä.txt").state, FileState::Renamed);
}

#[test]
fn more_output_than_the_limit_is_an_error_and_not_a_shorter_list() {
    let mut fixture = Fixture::with(&[("file.txt", b"1\n")]);
    for index in 0..64 {
        fixture.write(&format!("a-longer-file-name-{index}.txt"), b"1\n");
    }
    fixture.git = fixture.git.clone().with_max_output_bytes(512);
    let status = RepositoryStatus {
        head: Head::Branch("main".into()),
        upstream: None,
        divergence: Divergence::default(),
        files: Vec::new(),
    };
    let head = fixture.git.head_oid(&fixture.repository).unwrap();
    let sides = crate::git::ChangeSides::of_head(head.as_deref(), NewSide::WorkingTree);
    assert!(matches!(
        fixture.git.change_set(&fixture.repository, &status, &sides),
        Err(GitError::TooLarge { .. })
    ));
}

#[cfg(unix)]
#[test]
fn links_and_the_executable_bit_are_reported() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let fixture = Fixture::with(&[("tool", b"1\n"), ("file", b"1\n")]);
    fs::set_permissions(fixture.root.join("tool"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_file(fixture.root.join("file")).unwrap();
    symlink("tool", fixture.root.join("file")).unwrap();
    symlink("/etc/hosts", fixture.root.join("outside")).unwrap();
    let changes = fixture.changes();
    let tool = file(&changes, "tool");
    assert!(tool.mode_changed);
    assert_eq!(tool.size, lines(0, 0));
    assert_eq!(file(&changes, "file").state, FileState::TypeChanged);
    assert_eq!(file(&changes, "file").entry, ChangedEntry::SymbolicLink);
    let outside = file(&changes, "outside");
    assert_eq!(outside.entry, ChangedEntry::SymbolicLink);
    assert_eq!(outside.size, ChangeSize::Unknown);
}

fn base(fixture: &Fixture, path: &str, source: ReviewBaseSource, limit: usize) -> ReviewBase {
    let path = Path::new(path);
    let provider = &fixture.git;
    provider
        .review_base(&fixture.repository, path, &source, true, limit)
        .unwrap()
}

/// A text that is compared with another text from Git and not with a file.
fn stored(fixture: &Fixture, path: &str, source: ReviewBaseSource) -> ReviewBase {
    let provider = &fixture.git;
    provider
        .review_base(&fixture.repository, Path::new(path), &source, false, 100)
        .unwrap()
}

fn object(fixture: &Fixture, path: &str) -> ReviewBaseSource {
    let changes = fixture.changes();
    ReviewBaseSource::Object(file(&changes, path).old_object.clone().unwrap())
}

#[test]
fn the_old_text_of_a_change_is_read_without_touching_the_index() {
    let fixture = Fixture::with(&[
        ("src/a [1].txt", b"one\ntwo\n"),
        ("image", b"\0\x01\x02"),
        ("kept.txt", b"kept\n"),
    ]);
    fixture.write("src/a [1].txt", b"one\nthree\n");
    fixture.write("image", b"\0\x01\x03");
    let index = fixture.index();
    let text = object(&fixture, "src/a [1].txt");
    let read = |source, limit| base(&fixture, "src/a [1].txt", source, limit);
    assert_eq!(
        read(text.clone(), 100),
        ReviewBase::Text("one\ntwo\n".into())
    );
    assert_eq!(read(text.clone(), 8), ReviewBase::Text("one\ntwo\n".into()));
    assert_eq!(read(text, 7), ReviewBase::TooLarge);
    let image = object(&fixture, "image");
    assert_eq!(base(&fixture, "image", image, 100), ReviewBase::Binary);

    // A file that no longer differs is looked up in the commit.
    let head = fixture.git.head_oid(&fixture.repository).unwrap().unwrap();
    let commit = ReviewBaseSource::Commit(head);
    let kept = base(&fixture, "kept.txt", commit.clone(), 100);
    assert_eq!(kept, ReviewBase::Text("kept\n".into()));
    let missing = base(&fixture, "missing.txt", commit, 100);
    assert_eq!(missing, ReviewBase::Absent);
    assert_eq!(fixture.index(), index);
}

#[test]
fn a_file_with_a_content_filter_has_no_old_text_to_compare() {
    let fixture = Fixture::with(&[
        (".gitattributes", b"*.bin filter=lfs\n*.txt -filter\n"),
        ("large.bin", b"version https://git-lfs.example/spec/v1\n"),
        ("plain.txt", b"plain\n"),
    ]);
    fixture.write("large.bin", b"the real content\n");
    fixture.write("plain.txt", b"changed\n");
    let large = object(&fixture, "large.bin");
    let filtered = ReviewBase::Filtered("lfs".into());
    assert_eq!(base(&fixture, "large.bin", large, 100), filtered);
    let plain = object(&fixture, "plain.txt");
    let text = ReviewBase::Text("plain\n".into());
    assert_eq!(base(&fixture, "plain.txt", plain, 100), text);
}

#[test]
fn an_option_is_not_accepted_as_an_object() {
    let fixture = Fixture::with(&[("a", b"a\n")]);
    for source in [
        ReviewBaseSource::Object("--batch".into()),
        ReviewBaseSource::Commit("HEAD".into()),
    ] {
        let git = &fixture.git;
        for against_file in [true, false] {
            git.review_base(
                &fixture.repository,
                Path::new("a"),
                &source,
                against_file,
                100,
            )
            .unwrap_err();
        }
    }
}

/// Timing, not a check. A refresh reads this once, away from the interface.
#[test]
#[ignore = "manual timing, run with --nocapture"]
fn reading_many_changes_cost() {
    for count in [10, 5_000] {
        let fixture = Fixture::new(&[]);
        for index in 0..count {
            let path = format!("src/{}/file_{index}.rs", index % 50);
            fixture.write(&path, b"one\ntwo\nthree\n");
        }
        fixture.commit();
        for index in 0..count {
            let path = format!("src/{}/file_{index}.rs", index % 50);
            fixture.write(&path, b"one\nTWO\nthree\n");
        }
        let mut samples = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                assert_eq!(fixture.changes().files.len(), count);
                start.elapsed()
            })
            .collect::<Vec<_>>();
        samples.sort_unstable();
        eprintln!(
            "{count} changed files: status and change set {:?}",
            samples[2]
        );
    }
}

#[test]
fn text_whose_line_endings_git_converts_is_marked() {
    let fixture = Fixture::with(&[
        (
            ".gitattributes",
            b"auto text=auto\non text\noff -text\neol eol=crlf\nold crlf\n",
        ),
        ("auto", b"1\n"),
        ("on", b"1\n"),
        ("off", b"1\n"),
        ("eol", b"1\n"),
        ("old", b"1\n"),
        ("none", b"1\n"),
        ("stored", b"1\r\n"),
    ]);
    let head = fixture.git.head_oid(&fixture.repository).unwrap().unwrap();
    let commit = ReviewBaseSource::Commit(head);
    let converted = |path| match base(&fixture, path, commit.clone(), 100) {
        ReviewBase::ConvertedText(_) => true,
        ReviewBase::Text(_) => false,
        other => panic!("{path}: {other:?}"),
    };
    for (path, expected) in [
        ("auto", true),
        ("on", true),
        ("off", false),
        ("eol", true),
        ("old", true),
        ("none", false),
        ("stored", false),
    ] {
        assert_eq!(converted(path), expected, "{path}");
    }
    fixture.run(&["config", "core.autocrlf", "true"]);
    assert!(converted("none"));
    assert!(!converted("off"));
    // Git keeps a CRLF that is stored already.
    assert!(!converted("stored"));
    fixture.run(&["config", "--unset", "core.autocrlf"]);
    fixture.run(&["config", "core.autocrlf", "input"]);
    assert!(converted("none"));
}

const STAGED: ChangesComparison = ChangesComparison::Staged;

fn since(reference: &str) -> ChangesComparison {
    ChangesComparison::SinceBranch(reference.to_owned())
}

fn commit(fixture: &Fixture, revision: &str) -> ChangesComparison {
    ChangesComparison::Commit(fixture.rev(revision))
}

/// Why a comparison was refused, in the words the person reads.
fn refusal(fixture: &Fixture, comparison: &ChangesComparison) -> String {
    match fixture.try_compared(comparison) {
        Err(error @ GitError::Refused { .. }) => error.to_string(),
        other => panic!("{comparison:?} was not refused: {other:?}"),
    }
}

#[test]
fn staged_changes_are_the_index_against_head() {
    let fixture = Fixture::with(&[
        ("both.txt", b"1\n2\n3\n"),
        ("unstaged.txt", b"1\n"),
        ("removed.txt", b"1\n2\n"),
        ("old/name.txt", b"a\nb\nc\nd\ne\nf\ng\nh\n"),
        ("image.bin", b"a\0b"),
        ("same.bin", b"a\0b"),
    ]);
    fixture.write("both.txt", b"1\n2\n3\nstaged\n");
    fixture.write("image.bin", b"a\0c");
    // Not the text of the removed file, which would make it a rename.
    fixture.write("added.txt", b"x\ny\n");
    fixture.run(&["add", "both.txt", "image.bin", "added.txt"]);
    fixture.run(&["rm", "-q", "removed.txt"]);
    fixture.run(&["mv", "old/name.txt", "new name.txt"]);
    // None of this is staged.
    fixture.write("both.txt", b"1\n2\n3\nstaged\nunstaged\n");
    fixture.write("unstaged.txt", b"2\n");
    fixture.write("untracked.txt", b"1\n");
    fixture.touch("same.bin");
    let before = fixture.index();
    fixture.lock_index();

    let changes = fixture.compared(&STAGED);

    assert_eq!(
        paths(&changes),
        [
            "added.txt",
            "both.txt",
            "image.bin",
            "new name.txt",
            "removed.txt"
        ]
    );
    assert_eq!(changes.new_side, NewSide::Index);
    assert_eq!(changes.base, Some(fixture.rev("HEAD")));
    assert_eq!(changes.omitted, 0);
    let both = file(&changes, "both.txt");
    assert_eq!((both.state, both.size), (FileState::Modified, lines(1, 0)));
    // The two texts of the diff are these two objects.
    assert_eq!(both.old_object, Some(fixture.rev("HEAD:both.txt")));
    assert_eq!(both.new_object, Some(fixture.rev(":both.txt")));
    let added = file(&changes, "added.txt");
    assert_eq!((added.state, added.size), (FileState::Added, lines(2, 0)));
    assert_eq!(added.old_object, None);
    let removed = file(&changes, "removed.txt");
    assert_eq!(removed.state, FileState::Deleted);
    assert_eq!(removed.new_object, None);
    assert_eq!(file(&changes, "image.bin").size, ChangeSize::Binary);
    assert_eq!(file(&changes, "new name.txt").state, FileState::Renamed);
    assert!(before == fixture.index(), "the index was written");

    // The texts are read from the index, also for a file that isn't listed.
    let index = ReviewBaseSource::Index;
    let staged = ReviewBase::Text("1\n2\n3\nstaged\n".into());
    assert_eq!(stored(&fixture, "both.txt", index.clone()), staged);
    let object = ReviewBaseSource::Object(both.new_object.clone().unwrap());
    assert_eq!(stored(&fixture, "both.txt", object), staged);
    let unstaged = ReviewBase::Text("1\n".into());
    assert_eq!(stored(&fixture, "unstaged.txt", index.clone()), unstaged);
    assert_eq!(
        stored(&fixture, "removed.txt", index.clone()),
        ReviewBase::Absent
    );
    assert_eq!(stored(&fixture, "untracked.txt", index), ReviewBase::Absent);
    assert!(before == fixture.index(), "the index was written");
    fixture.unlock_index();
}

#[test]
fn nothing_staged_is_an_empty_list_and_everything_staged_before_the_first_commit_is_new() {
    let fixture = Fixture::with(&[("file.txt", b"1\n")]);
    fixture.write("file.txt", b"2\n");
    fixture.write("untracked.txt", b"1\n");
    assert_eq!(paths(&fixture.compared(&STAGED)), [""; 0]);

    for format in ["--object-format=sha1", "--object-format=sha256"] {
        let fixture = Fixture::new(&[format]);
        fixture.write("staged.txt", b"1\n");
        fixture.run(&["add", "staged.txt"]);
        fixture.write("untracked.txt", b"1\n2\n");
        let changes = fixture.compared(&STAGED);
        assert_eq!(changes.base, None);
        assert_eq!(paths(&changes), ["staged.txt"]);
        assert_eq!(file(&changes, "staged.txt").state, FileState::Added);
    }
}

#[test]
fn an_unmerged_file_has_no_staged_text() {
    let fixture = Fixture::with(&[("both.txt", b"base\n")]);
    fixture.run(&["checkout", "-qb", "other"]);
    fixture.write("both.txt", b"other\n");
    fixture.commit();
    fixture.run(&["checkout", "-q", "main"]);
    fixture.write("both.txt", b"main\n");
    fixture.commit();
    assert!(!try_run(&fixture.root, &["merge", "other"]).status.success());
    let changes = fixture.compared(&STAGED);
    let both = file(&changes, "both.txt");
    assert_eq!(both.state, FileState::Conflicted);
    assert_eq!(both.new_object, None);
    let text = stored(&fixture, "both.txt", ReviewBaseSource::Index);
    assert!(matches!(text, ReviewBase::Unreadable(_)), "{text:?}");
}

/// `main` has a commit, `work` leaves it there, and both go on.
fn branched() -> Fixture {
    let fixture = Fixture::with(&[
        ("committed.txt", b"1\n"),
        ("staged.txt", b"1\n"),
        ("unstaged.txt", b"1\n"),
        ("main only.txt", b"1\n"),
        ("same.txt", b"same\n"),
        ("same.bin", b"a\0b"),
        ("moved.bin", b"a\0b"),
    ]);
    fixture.run(&["checkout", "-qb", "work"]);
    fixture.write("committed.txt", b"1\n2\n");
    fixture.write("moved.bin", b"a\0c");
    fixture.write("new in a commit.txt", b"1\n2\n3\n");
    fixture.commit();
    fixture.run(&["checkout", "-q", "main"]);
    fixture.write("main only.txt", b"2\n");
    fixture.commit();
    fixture.run(&["checkout", "-q", "work"]);
    fixture
}

#[test]
fn since_a_branch_lists_committed_staged_unstaged_and_untracked_changes() {
    let fixture = branched();
    let parted = fixture.rev("main~1");
    fixture.write("staged.txt", b"1\nstaged\n");
    fixture.run(&["add", "staged.txt"]);
    fixture.write("unstaged.txt", b"1\nunstaged\n");
    fixture.write("untracked/new.txt", b"1\n");
    // A new time and the same content is no change, whatever the old side.
    fixture.touch("same.txt");
    fixture.touch("same.bin");
    fixture.touch("moved.bin");
    let before = fixture.index();
    fixture.lock_index();

    let changes = fixture.compared(&since("refs/heads/main"));

    // The default comparison doesn't show what was committed.
    assert_eq!(
        paths(&fixture.changes()),
        ["staged.txt", "unstaged.txt", "untracked/new.txt"]
    );
    fixture.unlock_index();
    assert_eq!(
        paths(&changes),
        [
            "committed.txt",
            "moved.bin",
            "new in a commit.txt",
            "staged.txt",
            "unstaged.txt",
            "untracked/new.txt"
        ]
    );
    // The old side is where the branches parted, not the tip of `main`.
    assert_eq!(changes.base, Some(parted.clone()));
    assert_eq!(changes.new_side, NewSide::WorkingTree);
    let committed = file(&changes, "committed.txt");
    assert_eq!(
        (committed.state, committed.size),
        (FileState::Modified, lines(1, 0))
    );
    let old = fixture.rev(&format!("{parted}:committed.txt"));
    assert_eq!(committed.old_object, Some(old));
    assert_eq!(committed.new_object, None);
    assert_eq!(file(&changes, "moved.bin").size, ChangeSize::Binary);
    let new = file(&changes, "new in a commit.txt");
    assert_eq!((new.state, new.size), (FileState::Added, lines(3, 0)));
    assert_eq!(
        file(&changes, "untracked/new.txt").state,
        FileState::Untracked
    );
    assert!(before == fixture.index(), "the index was written");
}

#[test]
fn the_place_where_two_branches_parted_is_looked_up_for_each_read() {
    let fixture = branched();
    let main = since("refs/heads/main");
    let first = fixture.compared(&main);
    assert_eq!(first.base, Some(fixture.rev("main~1")));
    assert_eq!(
        paths(&first),
        ["committed.txt", "moved.bin", "new in a commit.txt"]
    );

    // After taking in `main`, the branches part at its tip.
    fixture.run(&["merge", "-q", "--no-edit", "main"]);
    let merged = fixture.compared(&main);
    assert_eq!(merged.base, Some(fixture.rev("main")));
    assert_eq!(paths(&merged), paths(&first));

    // On the branch itself nothing was committed since, and the comparison
    // is the default one.
    fixture.run(&["checkout", "-q", "main"]);
    fixture.write("same.txt", b"edited\n");
    fixture.touch("same.bin");
    let own = fixture.compared(&main);
    assert_eq!(own.base, Some(fixture.rev("HEAD")));
    assert_eq!(paths(&own), ["same.txt"]);
}

#[test]
fn branches_without_one_place_where_they_parted_are_refused() {
    let fixture = branched();
    fixture.run(&["checkout", "-q", "--orphan", "unrelated"]);
    fixture.commit();
    let reason = refusal(&fixture, &since("refs/heads/main"));
    assert!(reason.contains("main"), "{reason}");
    assert!(reason.contains("no commit in common"), "{reason}");

    // Two branches that have each merged the other's earlier tip have two
    // merge bases.
    let fixture = Fixture::with(&[("base.txt", b"1\n")]);
    fixture.run(&["checkout", "-qb", "one"]);
    fixture.write("one.txt", b"1\n");
    fixture.commit();
    fixture.run(&["checkout", "-qb", "two", "main"]);
    fixture.write("two.txt", b"1\n");
    fixture.commit();
    let (one, two) = (fixture.rev("one"), fixture.rev("two"));
    fixture.run(&["merge", "-q", "--no-edit", &one]);
    fixture.run(&["checkout", "-q", "one"]);
    fixture.run(&["merge", "-q", "--no-edit", &two]);
    let reason = refusal(&fixture, &since("refs/heads/two"));
    assert!(reason.contains("2 merge bases"), "{reason}");

    // A branch that is gone, and a name that is no branch.
    let reason = refusal(&fixture, &since("refs/heads/missing"));
    assert!(reason.contains("missing"), "{reason}");
    let reason = refusal(&fixture, &since("main"));
    assert!(reason.contains("not the name of a branch"), "{reason}");

    // Before the first commit there is nothing to compare a branch with.
    let fixture = Fixture::new(&[]);
    let reason = refusal(&fixture, &since("refs/heads/main"));
    assert!(reason.contains("no commit yet"), "{reason}");
}

#[test]
fn one_commit_is_compared_with_its_first_parent() {
    for format in ["--object-format=sha1", "--object-format=sha256"] {
        let fixture = Fixture::new(&[format]);
        fixture.write("first.txt", b"1\n2\n");
        fixture.write("image.bin", b"a\0b");
        fixture.commit();
        fixture.write("first.txt", b"1\n2\n3\n");
        fixture.write("image.bin", b"a\0c");
        fixture.write("second.txt", b"1\n");
        fixture.commit();
        fixture.run(&["checkout", "-qb", "side", "HEAD~1"]);
        fixture.write("side.txt", b"1\n2\n");
        fixture.commit();
        fixture.run(&["checkout", "-q", "main"]);
        fixture.run(&["merge", "-q", "--no-edit", "side"]);
        // The working tree and the index are no part of a commit.
        fixture.write("first.txt", b"edited\n");
        fixture.write("untracked.txt", b"1\n");
        fixture.write("staged.txt", b"1\n");
        fixture.run(&["add", "staged.txt"]);
        fixture.touch("image.bin");
        let before = fixture.index();
        fixture.lock_index();

        // A commit without a parent adds everything it has.
        let root = fixture.compared(&commit(&fixture, "HEAD~1^"));
        assert_eq!(root.base, None);
        assert_eq!(paths(&root), ["first.txt", "image.bin"]);
        assert_eq!(file(&root, "first.txt").state, FileState::Added);
        assert_eq!(file(&root, "first.txt").size, lines(2, 0));

        let second = fixture.compared(&commit(&fixture, "HEAD~1"));
        assert_eq!(second.base, Some(fixture.rev("HEAD~2")));
        assert_eq!(second.new_side, NewSide::Commit(fixture.rev("HEAD~1")));
        assert_eq!(paths(&second), ["first.txt", "image.bin", "second.txt"]);
        let first = file(&second, "first.txt");
        assert_eq!(
            (first.state, first.size),
            (FileState::Modified, lines(1, 0))
        );
        assert_eq!(first.old_object, Some(fixture.rev("HEAD~2:first.txt")));
        assert_eq!(first.new_object, Some(fixture.rev("HEAD~1:first.txt")));
        assert_eq!(file(&second, "image.bin").size, ChangeSize::Binary);
        assert_eq!(second.omitted, 0);

        // A merge shows what it brought to its first parent.
        let merge = fixture.compared(&commit(&fixture, "HEAD"));
        assert_eq!(merge.base, Some(fixture.rev("HEAD^1")));
        assert_eq!(paths(&merge), ["side.txt"]);

        // The text of a file that the commit didn't change is in the commit.
        let commit = ReviewBaseSource::Commit(fixture.rev("HEAD~1"));
        let text = ReviewBase::Text("1\n".into());
        assert_eq!(stored(&fixture, "second.txt", commit), text);
        assert!(before == fixture.index(), "the index was written");
        fixture.unlock_index();
    }
}

#[test]
fn a_commit_that_is_not_there_is_refused() {
    let fixture = Fixture::with(&[("file.txt", b"1\n")]);
    let missing = ChangesComparison::Commit("1234567".repeat(6)[..40].to_owned());
    let reason = refusal(&fixture, &missing);
    assert!(reason.contains("1234567"), "{reason}");
    // A file's object is no commit.
    let blob = ChangesComparison::Commit(fixture.rev("HEAD:file.txt"));
    refusal(&fixture, &blob);
}

#[test]
fn a_name_is_never_read_as_an_option() {
    let fixture = branched();
    // Git itself accepts such a name for a reference.
    let odd = "refs/heads/--output=leak.txt";
    fixture.run(&["update-ref", odd, "main"]);
    let changes = fixture.compared(&since(odd));
    assert_eq!(changes.base, Some(fixture.rev("main~1")));
    let choices = fixture.git.comparison_choices(&fixture.repository).unwrap();
    assert!(
        choices
            .branches
            .iter()
            .any(|branch| branch.reference == odd)
    );

    for comparison in [
        since("--output=leak.txt"),
        since("-h"),
        since("HEAD"),
        since("refs/tags/v1"),
        ChangesComparison::Commit("--all".to_owned()),
        ChangesComparison::Commit("HEAD".to_owned()),
        ChangesComparison::Commit("main".to_owned()),
    ] {
        fixture.try_compared(&comparison).unwrap_err();
    }
    assert!(!fixture.root.join("leak.txt").exists());

    // The comparing command takes object IDs and nothing else.
    let status = fixture.git.status(&fixture.repository).unwrap();
    for name in ["main", "--cached", "HEAD"] {
        let sides = crate::git::ChangeSides {
            old: crate::git::OldSide::Commit(name.to_owned()),
            new: NewSide::WorkingTree,
            old_is_head: false,
        };
        let git = &fixture.git;
        git.change_set(&fixture.repository, &status, &sides)
            .unwrap_err();
        let sides = crate::git::ChangeSides {
            old: crate::git::OldSide::Commit(fixture.rev("HEAD")),
            new: NewSide::Commit(name.to_owned()),
            old_is_head: true,
        };
        git.change_set(&fixture.repository, &status, &sides)
            .unwrap_err();
    }
}

#[test]
fn the_default_branch_of_the_origin_is_suggested_when_git_knows_it() {
    let fixture = branched();
    let choices = fixture.git.comparison_choices(&fixture.repository).unwrap();
    assert_eq!(choices.default_branch, None);
    let names = |choices: &crate::git::ComparisonChoices| {
        let names = choices.branches.iter().map(|branch| branch.name.clone());
        names.collect::<Vec<_>>()
    };
    assert_eq!(names(&choices), ["main", "work"]);

    fixture.run(&["update-ref", "refs/remotes/origin/main", "main"]);
    fixture.run(&["update-ref", "refs/remotes/origin/topic/x", "work"]);
    let head = "refs/remotes/origin/HEAD";
    fixture.run(&["symbolic-ref", head, "refs/remotes/origin/main"]);
    let choices = fixture.git.comparison_choices(&fixture.repository).unwrap();
    let default = choices.default_branch.clone().unwrap();
    assert_eq!(default.reference, "refs/remotes/origin/main");
    assert_eq!(default.name, "origin/main");
    assert_eq!(
        names(&choices),
        ["main", "work", "origin/main", "origin/topic/x"]
    );
    // What is suggested can be compared with.
    let changes = fixture.compared(&since(&default.reference));
    assert_eq!(changes.base, Some(fixture.rev("main~1")));
}

#[test]
fn configuration_does_not_change_the_other_comparisons() {
    let fixture = branched();
    fixture.write("staged.txt", b"1\nstaged\n");
    fixture.run(&["mv", "same.txt", "s\u{e4}me.txt"]);
    fixture.run(&["add", "staged.txt"]);
    for (key, value) in [
        ("status.showUntrackedFiles", "no"),
        ("diff.renames", "false"),
        ("diff.noprefix", "true"),
        ("diff.relative", "true"),
        ("diff.external", "a-program-that-does-not-exist"),
        ("diff.ignoreSubmodules", "all"),
        ("diff.autoRefreshIndex", "true"),
        ("core.quotePath", "true"),
        ("core.abbrev", "4"),
        ("color.ui", "always"),
        ("merge.conflictStyle", "diff3"),
    ] {
        fixture.run(&["config", key, value]);
    }
    fixture.write("new/c.txt", b"1\n");
    let before = fixture.index();

    let staged = fixture.compared(&STAGED);
    assert_eq!(paths(&staged), ["staged.txt", "s\u{e4}me.txt"]);
    assert_eq!(file(&staged, "s\u{e4}me.txt").state, FileState::Renamed);
    let since = fixture.compared(&since("refs/heads/main"));
    assert_eq!(
        paths(&since),
        [
            "committed.txt",
            "moved.bin",
            // A directory comes before a longer name that starts like it.
            "new/c.txt",
            "new in a commit.txt",
            "staged.txt",
            "s\u{e4}me.txt"
        ]
    );
    let one = fixture.compared(&commit(&fixture, "HEAD"));
    assert_eq!(
        paths(&one),
        ["committed.txt", "moved.bin", "new in a commit.txt"]
    );
    assert_eq!(
        file(&one, "committed.txt")
            .old_object
            .as_ref()
            .map(String::len),
        Some(40)
    );
    assert!(before == fixture.index(), "the index was written");
}

#[test]
fn two_texts_from_git_are_compared_as_they_are_stored() {
    let fixture = Fixture::with(&[
        (".gitattributes", b"*.bin filter=lfs\n*.txt text\n"),
        ("large.bin", b"version https://git-lfs.example/spec/v1\n"),
        ("plain.txt", b"plain\n"),
    ]);
    let head = ReviewBaseSource::Commit(fixture.rev("HEAD"));
    // Against the file on disk the filter and the line endings matter.
    let filtered = ReviewBase::Filtered("lfs".into());
    assert_eq!(base(&fixture, "large.bin", head.clone(), 100), filtered);
    let converted = ReviewBase::ConvertedText("plain\n".into());
    assert_eq!(base(&fixture, "plain.txt", head.clone(), 100), converted);
    // Two stored texts have both been through them.
    let pointer = ReviewBase::Text("version https://git-lfs.example/spec/v1\n".into());
    assert_eq!(stored(&fixture, "large.bin", head.clone()), pointer);
    assert_eq!(
        stored(&fixture, "large.bin", ReviewBaseSource::Index),
        pointer
    );
    let plain = ReviewBase::Text("plain\n".into());
    assert_eq!(stored(&fixture, "plain.txt", head), plain);
}
