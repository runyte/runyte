// SPDX-License-Identifier: MPL-2.0

//! The change set, read from real repositories.

use super::*;
use crate::git::{
    ChangeSet, ChangeSize, ChangedEntry, ChangedFile, FileState, ReviewBase, ReviewBaseSource,
};
use std::{
    fs,
    sync::atomic::AtomicU64,
    time::{Duration, SystemTime},
};

struct Fixture {
    root: PathBuf,
    git: GitCliProvider,
    repository: Repository,
}

impl Fixture {
    fn new(arguments: &[&str]) -> Self {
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

    fn with(files: &[(&str, &[u8])]) -> Self {
        let fixture = Self::new(&[]);
        for (path, content) in files {
            fixture.write(path, content);
        }
        fixture.commit();
        fixture
    }

    fn write(&self, path: &str, content: &[u8]) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn run(&self, arguments: &[&str]) {
        run(&self.root, arguments);
    }

    fn commit(&self) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-qm", "commit"]);
    }

    fn try_changes(&self) -> Result<ChangeSet> {
        let status = self.git.status(&self.repository).unwrap();
        let head = match status.head {
            Head::Unborn(_) => None,
            _ => self.git.head_oid(&self.repository).unwrap(),
        };
        self.git
            .change_set(&self.repository, &status, head.as_deref())
    }

    fn changes(&self) -> ChangeSet {
        self.try_changes().unwrap()
    }

    fn index(&self) -> Vec<u8> {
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

fn run(root: &Path, arguments: &[&str]) {
    let output = try_run(root, arguments);
    assert!(
        output.status.success(),
        "{arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn try_run(root: &Path, arguments: &[&str]) -> std::process::Output {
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

fn lines(added: usize, removed: usize) -> ChangeSize {
    ChangeSize::Lines(LineStats::new(added, removed))
}

fn file<'a>(changes: &'a ChangeSet, path: &str) -> &'a ChangedFile {
    changes
        .get(Path::new(path))
        .unwrap_or_else(|| panic!("{path} is missing from {changes:#?}"))
}

fn paths(changes: &ChangeSet) -> Vec<String> {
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
    assert!(matches!(
        fixture
            .git
            .change_set(&fixture.repository, &status, head.as_deref()),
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
        .review_base(&fixture.repository, path, &source, limit)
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
        git.review_base(&fixture.repository, Path::new("a"), &source, 100)
            .unwrap_err();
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
