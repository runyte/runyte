// SPDX-License-Identifier: MPL-2.0

//! Snapshots of the working tree, taken in real repositories.

use super::changes_tests::{Fixture, file, lines, paths, run, try_run};
use super::*;
use crate::git::{
    ChangeSet, ChangeSize, ChangesComparison, ComparedSnapshot, FileState, ReviewBase,
    ReviewBaseSource, SnapshotOmissions, WorkingTreeSnapshot,
    snapshots::{MAX_SNAPSHOT_FILE_BYTES, MAX_SNAPSHOT_UNTRACKED_FILES},
};
use std::{
    collections::BTreeMap,
    fs,
    sync::atomic::AtomicU64,
    time::{Duration, SystemTime},
};

/// A directory for the copy of the index, so a test can see that nothing is
/// left in it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "runyte-snapshot-scratch-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn entries(&self) -> usize {
        fs::read_dir(&self.0).unwrap().count()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Takes a snapshot, and checks that the copy of the index is gone.
fn try_snapshot(fixture: &Fixture) -> Result<WorkingTreeSnapshot> {
    let scratch = Scratch::new();
    let taken = fixture
        .git
        .take_snapshot_in(&fixture.repository, &scratch.0);
    assert_eq!(
        scratch.entries(),
        0,
        "the copy of the index was left behind"
    );
    taken
}

fn snapshot(fixture: &Fixture) -> WorkingTreeSnapshot {
    try_snapshot(fixture).unwrap()
}

/// The comparison of a snapshot with the working tree as it is now.
fn since(snapshot: &WorkingTreeSnapshot) -> ChangesComparison {
    ChangesComparison::SinceSnapshot(ComparedSnapshot {
        number: 1,
        time: "14:32".to_owned(),
        tree: snapshot.tree.clone(),
    })
}

fn changes_since(fixture: &Fixture, snapshot: &WorkingTreeSnapshot) -> ChangeSet {
    fixture.compared(&since(snapshot))
}

/// The files of a tree with their content, by path.
fn held(fixture: &Fixture, tree: &str) -> BTreeMap<String, Vec<u8>> {
    let output = try_run(&fixture.root, &["ls-tree", "-r", "-z", tree]);
    assert!(output.status.success(), "{tree}");
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            // `<mode> <type> <object>`, a tab, and the path.
            let tab = record.iter().position(|byte| *byte == b'\t').unwrap();
            let header = std::str::from_utf8(&record[..tab]).unwrap();
            let object = header.split(' ').nth(2).unwrap();
            let path = String::from_utf8_lossy(&record[tab + 1..]).into_owned();
            let content = try_run(&fixture.root, &["cat-file", "blob", object]);
            assert!(content.status.success(), "{path}");
            (path, content.stdout)
        })
        .collect()
}

/// The paths of the files of a tree, in the order of Git, which is that of
/// their bytes. No content is read.
fn held_paths(fixture: &Fixture, tree: &str) -> Vec<String> {
    let output = try_run(&fixture.root, &["ls-tree", "-r", "-z", "--name-only", tree]);
    assert!(output.status.success(), "{tree}");
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .map(|record| String::from_utf8_lossy(record).into_owned())
        .collect()
}

/// Every file below a directory with its content, by path. The directory of
/// Git itself is passed over.
fn files_below(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn collect(root: &Path, directory: &Path, found: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            let kind = fs::symlink_metadata(&path).unwrap().file_type();
            if kind.is_dir() {
                collect(root, &path, found);
            } else if kind.is_file() {
                let relative = path.strip_prefix(root).unwrap().to_path_buf();
                found.insert(relative, fs::read(&path).unwrap());
            }
        }
    }
    let mut found = BTreeMap::new();
    collect(root, root, &mut found);
    found
}

/// What a snapshot must leave as it is: the index, the references with the
/// stash among them, what `HEAD` names, and the files.
#[derive(Debug, PartialEq)]
struct Untouched {
    index: Option<Vec<u8>>,
    references: Vec<u8>,
    head: Vec<u8>,
    stash: Vec<u8>,
    files: BTreeMap<PathBuf, Vec<u8>>,
}

fn untouched(fixture: &Fixture) -> Untouched {
    let output = |arguments: &[&str]| try_run(&fixture.root, arguments).stdout;
    Untouched {
        index: fs::read(fixture.root.join(".git/index")).ok(),
        references: output(&["for-each-ref"]),
        head: output(&["symbolic-ref", "HEAD"]),
        stash: output(&["stash", "list"]),
        files: files_below(&fixture.root),
    }
}

/// How many files the object database has.
fn stored_objects(fixture: &Fixture) -> usize {
    files_below(&fixture.root.join(".git/objects")).len()
}

fn text(content: &str) -> ReviewBase {
    ReviewBase::Text(content.to_owned())
}

/// The text that Git has for an object or for a path of a tree.
fn stored(fixture: &Fixture, path: &str, source: ReviewBaseSource) -> ReviewBase {
    let provider = &fixture.git;
    provider
        .review_base(&fixture.repository, Path::new(path), &source, true, 1000)
        .unwrap()
}

#[test]
fn a_snapshot_holds_the_working_tree_and_changes_nothing_else() {
    let fixture = Fixture::with(&[
        (".gitignore", b"*.log\nbuild/\n"),
        ("same.txt", b"same\n"),
        ("edited.txt", b"1\n2\n"),
        ("staged.txt", b"1\n"),
        ("deleted.txt", b"1\n"),
        ("removed.txt", b"1\n"),
        ("dir/kept.txt", b"kept\n"),
    ]);
    fixture.write("edited.txt", b"1\n2\nedited\n");
    fixture.write("staged.txt", b"staged\n");
    fixture.run(&["add", "staged.txt"]);
    fixture.write("staged.txt", b"staged\nand edited again\n");
    fs::remove_file(fixture.root.join("deleted.txt")).unwrap();
    fixture.run(&["rm", "-q", "removed.txt"]);
    fixture.write("added.txt", b"added\n");
    fixture.run(&["add", "added.txt"]);
    fixture.write("untracked.txt", b"untracked\n");
    fixture.write("dir/new/deep.txt", b"deep\n");
    fixture.write("debug.log", b"ignored\n");
    fixture.write("build/output.txt", b"ignored\n");
    // A stash of somebody else, which stays the only one.
    fixture.write("same.txt", b"stashed\n");
    fixture.run(&["stash", "push", "-q", "--", "same.txt"]);
    let before = untouched(&fixture);
    assert!(!before.stash.is_empty());

    let taken = snapshot(&fixture);

    assert_eq!(untouched(&fixture), before);
    assert_eq!(taken.head, Some(fixture.rev("HEAD")));
    assert_eq!(taken.omitted, SnapshotOmissions::default());
    let held = held(&fixture, &taken.tree);
    let expected: [(&str, &[u8]); 8] = [
        (".gitignore", b"*.log\nbuild/\n"),
        ("added.txt", b"added\n"),
        ("dir/kept.txt", b"kept\n"),
        ("dir/new/deep.txt", b"deep\n"),
        ("edited.txt", b"1\n2\nedited\n"),
        ("same.txt", b"same\n"),
        ("staged.txt", b"staged\nand edited again\n"),
        ("untracked.txt", b"untracked\n"),
    ];
    let expected = expected
        .iter()
        .map(|(path, content)| ((*path).to_owned(), content.to_vec()))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(held, expected);

    // The same working tree is the same tree, and nothing differs from it.
    assert_eq!(snapshot(&fixture).tree, taken.tree);
    let changes = changes_since(&fixture, &taken);
    assert_eq!(paths(&changes), [""; 0]);
    assert_eq!(changes.base, None);
    assert_eq!(
        changes.snapshot.map(|snapshot| snapshot.tree),
        Some(taken.tree)
    );
    assert_eq!(untouched(&fixture), before);
}

#[test]
fn a_snapshot_does_not_need_the_lock_of_the_index() {
    let fixture = Fixture::with(&[("a.txt", b"1\n")]);
    fixture.write("a.txt", b"2\n");
    fixture.write("new.txt", b"new\n");
    fixture.lock_index();
    let before = untouched(&fixture);

    let taken = snapshot(&fixture);
    let changes = changes_since(&fixture, &taken);

    assert_eq!(paths(&changes), [""; 0]);
    assert_eq!(untouched(&fixture), before);
    assert!(fixture.root.join(".git/index.lock").exists());
    fixture.unlock_index();
    assert_eq!(held_paths(&fixture, &taken.tree), ["a.txt", "new.txt"]);
}

/// Gives a file a time of modification, and returns the time that it has
/// then.
fn set_time(path: &Path, time: SystemTime) -> SystemTime {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
    drop(file);
    fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn a_file_edited_in_the_second_of_its_entry_is_in_the_snapshot() {
    let fixture = Fixture::with(&[("a.txt", b"1\n"), ("b.txt", b"1\n")]);
    // Git takes a file for unchanged when its size and times are those of
    // its entry, unless the entry is as new as the index: then it reads the
    // file. Here the file, its entry and the index have one time, which is
    // well before the snapshot is taken.
    fixture.run(&["config", "core.trustctime", "false"]);
    let then = SystemTime::now() - Duration::from_secs(120);
    let file = fixture.root.join("a.txt");
    let index = fixture.root.join(".git/index");
    set_time(&file, then);
    fixture.run(&["update-index", "--refresh"]);
    let written = set_time(&index, then);
    // An edit that keeps the size, in the same second.
    fixture.write("a.txt", b"2\n");
    set_time(&file, then);
    let before = untouched(&fixture);
    // Git itself sees the edit only through the time of the index.
    assert_eq!(paths(&fixture.changes()), ["a.txt"]);

    let taken = snapshot(&fixture);

    assert_eq!(held(&fixture, &taken.tree)["a.txt"], b"2\n");
    assert_eq!(paths(&changes_since(&fixture, &taken)), [""; 0]);
    assert_eq!(untouched(&fixture), before);
    assert_eq!(fs::metadata(&index).unwrap().modified().unwrap(), written);
}

#[test]
fn configuration_does_not_change_a_snapshot() {
    let fixture = Fixture::with(&[("a.txt", b"1\n"), ("b.txt", b"1\n")]);
    // An index in two parts, of which the copy has only the first.
    fixture.run(&["update-index", "--split-index"]);
    for (key, value) in [
        // Alone, these two stop `git add` at a file whose line endings
        // don't survive the round trip.
        ("core.autocrlf", "true"),
        ("core.safecrlf", "true"),
        ("core.splitIndex", "true"),
        ("status.showUntrackedFiles", "no"),
        ("core.quotePath", "true"),
        ("add.ignoreErrors", "true"),
    ] {
        fixture.run(&["config", key, value]);
    }
    fixture.write("a.txt", b"only\nline feeds\n");
    fixture.write("mixed.txt", b"both\r\nkinds\n");
    fixture.write("zażółć.txt", b"name\n");
    // Storing a file is what `git add` does first, and Git refuses it here.
    // Nothing is written by the attempt.
    for path in ["a.txt", "mixed.txt"] {
        assert!(
            !try_run(&fixture.root, &["hash-object", "-w", "--", path])
                .status
                .success(),
            "the configuration of this test doesn't stop `git add` at {path}"
        );
    }
    let shared = |fixture: &Fixture| {
        files_below(&fixture.root.join(".git"))
            .into_iter()
            .filter(|(path, _)| path.to_string_lossy().starts_with("sharedindex."))
            .collect::<Vec<_>>()
    };
    let parts = shared(&fixture);
    assert_eq!(parts.len(), 1, "the index of this test is not split");
    let before = untouched(&fixture);

    let taken = snapshot(&fixture);

    assert_eq!(untouched(&fixture), before);
    assert_eq!(shared(&fixture), parts);
    assert_eq!(
        held_paths(&fixture, &taken.tree),
        ["a.txt", "b.txt", "mixed.txt", "zażółć.txt"]
    );
    // What was stored is what comparing names, so nothing has changed.
    assert_eq!(paths(&changes_since(&fixture, &taken)), [""; 0]);
    assert_eq!(untouched(&fixture), before);
}

#[test]
fn unmerged_files_are_in_a_snapshot_with_their_conflict_markers() {
    let fixture = Fixture::with(&[("both.txt", b"base\n"), ("gone.txt", b"base\n")]);
    fixture.run(&["checkout", "-qb", "other"]);
    fixture.write("both.txt", b"other\n");
    fixture.write("gone.txt", b"other\n");
    fixture.commit();
    fixture.run(&["checkout", "-q", "main"]);
    fixture.write("both.txt", b"main\n");
    fixture.write("gone.txt", b"main\n");
    fixture.commit();
    assert!(!try_run(&fixture.root, &["merge", "other"]).status.success());
    // One unmerged file is no longer on disk.
    fs::remove_file(fixture.root.join("gone.txt")).unwrap();
    let before = untouched(&fixture);

    let taken = snapshot(&fixture);

    // The index still has the three texts of each file.
    assert_eq!(untouched(&fixture), before);
    let held = held(&fixture, &taken.tree);
    assert_eq!(held.keys().collect::<Vec<_>>(), ["both.txt"]);
    let both = String::from_utf8_lossy(&held["both.txt"]).into_owned();
    assert!(both.starts_with("<<<<<<< "), "{both}");
    assert!(both.contains("\nmain\n=======\nother\n>>>>>>> "), "{both}");
    // Nothing changed since, and the file is still marked as unmerged.
    let changes = changes_since(&fixture, &taken);
    assert_eq!(paths(&changes), ["both.txt", "gone.txt"]);
    assert_eq!(file(&changes, "both.txt").state, FileState::Conflicted);
}

#[test]
fn a_snapshot_leaves_out_what_is_no_work_to_review() {
    let fixture = Fixture::with(&[
        // No configuration has a filter of this name, so Git runs none.
        (
            ".gitattributes",
            b"*.lfs filter=unconfigured\n*.txt -filter\n",
        ),
        ("tracked.lfs", b"a pointer\n"),
    ]);
    let large = vec![b'x'; usize::try_from(MAX_SNAPSHOT_FILE_BYTES).unwrap() + 1];
    fixture.write("large.bin", &large);
    fixture.write("at the limit.bin", &large[1..]);
    fixture.write("untracked.lfs", b"would run the filter\n");
    fixture.write("plain.txt", b"plain\n");
    fixture.write(".runyte/cache/images/1.png", b"an image\n");
    fixture.write("sub/.runyte/state", b"state\n");
    let nested = fixture.root.join("nested");
    fs::create_dir(&nested).unwrap();
    run(&nested, &["init", "-q"]);
    fs::write(nested.join("inside.txt"), "1\n").unwrap();
    let before = untouched(&fixture);

    let taken = snapshot(&fixture);

    assert_eq!(untouched(&fixture), before);
    assert_eq!(
        taken.omitted,
        SnapshotOmissions {
            repositories: 1,
            large: 1,
            filtered: 1,
            runtime: 2,
            special: 0,
        }
    );
    assert_eq!(
        held_paths(&fixture, &taken.tree),
        [
            ".gitattributes",
            "at the limit.bin",
            "plain.txt",
            "tracked.lfs"
        ]
    );
    // What was left out is new afterwards.
    let changes = changes_since(&fixture, &taken);
    assert_eq!(
        paths(&changes),
        [
            ".runyte/cache/images/1.png",
            "large.bin",
            "nested",
            "sub/.runyte/state",
            "untracked.lfs"
        ]
    );
    for path in paths(&changes) {
        assert_eq!(file(&changes, &path).state, FileState::Untracked, "{path}");
    }
}

#[cfg(unix)]
#[test]
fn an_untracked_link_is_left_out_and_a_tracked_one_is_kept() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::with(&[("target.txt", b"1\n")]);
    symlink("target.txt", fixture.root.join("tracked")).unwrap();
    fixture.commit();
    fs::remove_file(fixture.root.join("tracked")).unwrap();
    symlink("elsewhere", fixture.root.join("tracked")).unwrap();
    symlink("/etc/hosts", fixture.root.join("outside")).unwrap();
    let before = untouched(&fixture);

    let taken = snapshot(&fixture);

    assert_eq!(untouched(&fixture), before);
    assert_eq!(taken.omitted.special, 1);
    let held = held(&fixture, &taken.tree);
    assert_eq!(held.keys().collect::<Vec<_>>(), ["target.txt", "tracked"]);
    // The link itself is stored, and never the file that it leads to.
    assert_eq!(held["tracked"], b"elsewhere");
    assert_eq!(paths(&changes_since(&fixture, &taken)), ["outside"]);
}

#[test]
fn too_many_untracked_files_refuse_a_snapshot_and_write_nothing() {
    let fixture = Fixture::with(&[("tracked.txt", b"1\n")]);
    fixture.write("tracked.txt", b"edited\n");
    for index in 0..=MAX_SNAPSHOT_UNTRACKED_FILES {
        fixture.write(&format!("many/{index}.txt"), b"1\n");
    }
    let before = untouched(&fixture);
    let objects = stored_objects(&fixture);

    let refused = try_snapshot(&fixture).unwrap_err();

    assert!(matches!(refused, GitError::Refused { .. }), "{refused:?}");
    assert!(
        refused
            .to_string()
            .contains("more than 2000 untracked files"),
        "{refused}"
    );
    assert_eq!(stored_objects(&fixture), objects);
    assert_eq!(untouched(&fixture), before);

    // One file fewer is a snapshot.
    fs::remove_file(fixture.root.join("many/0.txt")).unwrap();
    let taken = snapshot(&fixture);
    assert_eq!(
        held_paths(&fixture, &taken.tree).len(),
        MAX_SNAPSHOT_UNTRACKED_FILES + 1
    );
}

#[test]
fn too_much_untracked_content_refuses_a_snapshot_and_writes_nothing() {
    let fixture = Fixture::with(&[("tracked.txt", b"1\n")]);
    fixture.write("tracked.txt", b"edited\n");
    // Each file is as large as a snapshot takes, and together they are more.
    let content = vec![b'x'; usize::try_from(MAX_SNAPSHOT_FILE_BYTES).unwrap()];
    for index in 0..17 {
        fixture.write(&format!("large/{index}.bin"), &content);
    }
    let before = fixture.index();
    let objects = stored_objects(&fixture);

    let refused = try_snapshot(&fixture).unwrap_err();

    assert!(matches!(refused, GitError::Refused { .. }), "{refused:?}");
    assert!(
        refused.to_string().contains("68 MiB of content"),
        "{refused}"
    );
    assert_eq!(stored_objects(&fixture), objects);
    assert!(before == fixture.index(), "the index was written");
}

#[test]
fn only_what_changed_after_a_snapshot_is_listed() {
    let fixture = Fixture::with(&[
        ("before.txt", b"1\n2\n3\n"),
        ("after.txt", b"1\n2\n3\n"),
        ("both.txt", b"1\n2\n3\n"),
        ("untouched.txt", b"1\n"),
        ("deleted.txt", b"1\n2\n"),
        ("before.bin", b"a\0b"),
        ("after.bin", b"a\0b"),
        ("same.bin", b"a\0b"),
    ]);
    // What the agent did before the snapshot.
    fixture.write("before.txt", b"1\n2\n3\nbefore\n");
    fixture.write("both.txt", b"1\n2\n3\nbefore\n");
    fixture.write("before.bin", b"a\0before");
    fixture.write("staged.txt", b"staged\n");
    fixture.run(&["add", "staged.txt"]);
    fixture.write("new before.txt", b"new\n");
    let taken = snapshot(&fixture);
    let index = fixture.index();

    // What it did after.
    fixture.write("after.txt", b"1\n2\n3\nafter\n");
    fixture.write("both.txt", b"1\n2\n3\nbefore\nafter\nafter\n");
    fixture.write("after.bin", b"a\0after");
    fs::remove_file(fixture.root.join("deleted.txt")).unwrap();
    fixture.write("new after.txt", b"new 1\nnew 2\n");
    // A file with another time and the content of the snapshot.
    fixture.write("before.bin", b"a\0before");
    fixture.write("before.txt", b"1\n2\n3\nbefore\n");

    let changes = changes_since(&fixture, &taken);

    assert_eq!(
        paths(&changes),
        [
            "after.bin",
            "after.txt",
            "both.txt",
            "deleted.txt",
            "new after.txt"
        ]
    );
    assert_eq!(changes.base, None);
    assert_eq!(changes.new_side, crate::git::NewSide::WorkingTree);
    let state = |path| (file(&changes, path).state, file(&changes, path).size);
    assert_eq!(
        state("after.bin"),
        (FileState::Modified, ChangeSize::Binary)
    );
    assert_eq!(state("after.txt"), (FileState::Modified, lines(1, 0)));
    assert_eq!(state("both.txt"), (FileState::Modified, lines(2, 0)));
    assert_eq!(state("deleted.txt"), (FileState::Deleted, lines(0, 2)));
    assert_eq!(state("new after.txt"), (FileState::Untracked, lines(2, 0)));

    // The old text of a change is the text of the snapshot, and not what
    // the last commit has.
    let old = file(&changes, "both.txt").old_object.clone().unwrap();
    assert_eq!(
        stored(&fixture, "both.txt", ReviewBaseSource::Object(old)),
        text("1\n2\n3\nbefore\n")
    );
    // A file that no longer differs is looked up in the tree.
    let tree = ReviewBaseSource::Tree(taken.tree.clone());
    assert_eq!(
        stored(&fixture, "before.txt", tree.clone()),
        text("1\n2\n3\nbefore\n")
    );
    assert_eq!(
        stored(&fixture, "new before.txt", tree.clone()),
        text("new\n")
    );
    assert_eq!(stored(&fixture, "new after.txt", tree), ReviewBase::Absent);
    assert!(index == fixture.index(), "the index was written");

    // Committing the work changes what `HEAD` is, and not the comparison.
    fixture.commit();
    let committed = changes_since(&fixture, &taken);
    assert_eq!(paths(&committed), paths(&changes));
    assert_eq!(file(&committed, "new after.txt").state, FileState::Added);
}

#[test]
fn a_file_that_was_untracked_then_is_compared_by_its_content() {
    let fixture = Fixture::with(&[(".gitignore", b"*.log\n"), ("tracked.txt", b"1\n")]);
    fixture.run(&["config", "core.autocrlf", "true"]);
    // Each has a text of its own, so Git pairs no two of them as a rename.
    for name in ["same", "edited", "removed", "added", "ignored", "copied"] {
        fixture.write(&format!("{name}.txt"), format!("{name}\n2\n3\n").as_bytes());
    }
    // Git stores it with other line endings than the file has.
    fixture.write("converted.txt", b"1\r\n2\r\n");
    fixture.write("same.bin", b"a\0b");
    fixture.write("edited.bin", b"a\0b");
    let taken = snapshot(&fixture);
    assert_eq!(held(&fixture, &taken.tree)["converted.txt"], b"1\n2\n");
    let index = fixture.index();
    assert_eq!(paths(&changes_since(&fixture, &taken)), [""; 0]);

    fixture.write("edited.txt", b"edited\n2\n3\n4\n");
    fixture.write("edited.bin", b"a\0c");
    fs::remove_file(fixture.root.join("removed.txt")).unwrap();
    // Tracked now, with the content of the snapshot.
    fixture.run(&["add", "added.txt"]);
    // Ignored now, so Git no longer lists it as untracked.
    fixture.write(".gitignore", b"*.log\nignored.txt\n");
    // A copy that Git takes for the file under a new name.
    fs::copy(
        fixture.root.join("copied.txt"),
        fixture.root.join("copy.txt"),
    )
    .unwrap();
    fixture.run(&["add", "copy.txt"]);
    let index_after = fixture.index();
    assert!(index != index_after);

    let changes = changes_since(&fixture, &taken);

    // The copied file is still there and unchanged, so it has no row of its
    // own, and its copy is a new file and no renamed one.
    assert_eq!(
        paths(&changes),
        [
            ".gitignore",
            "copy.txt",
            "edited.bin",
            "edited.txt",
            "removed.txt"
        ]
    );
    let edited = file(&changes, "edited.txt");
    assert_eq!(
        (edited.state, edited.size),
        (FileState::Modified, lines(1, 0))
    );
    let old = edited.old_object.clone().unwrap();
    assert_eq!(
        stored(&fixture, "edited.txt", ReviewBaseSource::Object(old)),
        ReviewBase::ConvertedText("edited\n2\n3\n".to_owned())
    );
    let binary = file(&changes, "edited.bin");
    assert_eq!(
        (binary.state, binary.size),
        (FileState::Modified, ChangeSize::Binary)
    );
    assert_eq!(file(&changes, "removed.txt").state, FileState::Deleted);
    let copy = file(&changes, "copy.txt");
    assert_eq!(
        (copy.state, copy.size, &copy.original_path, &copy.old_object),
        (FileState::Added, lines(3, 0), &None, &None)
    );
    assert!(index_after == fixture.index(), "the index was written");
}

#[test]
fn a_snapshot_before_the_first_commit_has_every_file() {
    for format in ["--object-format=sha1", "--object-format=sha256"] {
        let fixture = Fixture::new(&[format]);
        fixture.write("one.txt", b"1\n");
        fixture.write("dir/two.txt", b"2\n");
        // There is no index yet, and none is made.
        assert!(!fixture.root.join(".git/index").exists());

        let taken = fixture
            .git
            .snapshot_working_tree(&fixture.repository)
            .unwrap();

        assert_eq!(taken.head, None);
        assert!(!fixture.root.join(".git/index").exists());
        assert_eq!(
            held_paths(&fixture, &taken.tree),
            ["dir/two.txt", "one.txt"]
        );

        fixture.run(&["add", "one.txt"]);
        fixture.write("one.txt", b"1\nmore\n");
        fixture.write("three.txt", b"3\n");
        let before = untouched(&fixture);
        let changes = changes_since(&fixture, &taken);
        assert_eq!(paths(&changes), ["one.txt", "three.txt"]);
        assert_eq!(file(&changes, "one.txt").size, lines(1, 0));
        let staged = snapshot(&fixture);
        assert_eq!(staged.head, None);
        assert_eq!(
            held_paths(&fixture, &staged.tree),
            ["dir/two.txt", "one.txt", "three.txt"]
        );
        assert_eq!(untouched(&fixture), before);
    }
}

#[test]
fn a_snapshot_whose_objects_git_removed_is_gone() {
    let fixture = Fixture::with(&[("a.txt", b"1\n")]);
    fixture.write("a.txt", b"2\n");
    fixture.write("new.txt", b"new\n");
    let taken = snapshot(&fixture);
    assert_eq!(paths(&changes_since(&fixture, &taken)), [""; 0]);

    // Nothing names the tree, so Git may remove it.
    fixture.run(&["prune", "--expire=now"]);

    match fixture.try_compared(&since(&taken)) {
        Err(error @ GitError::Refused { .. }) => assert_eq!(
            error.to_string(),
            "snapshot 1 is gone: Git has removed its objects"
        ),
        other => panic!("the comparison was not refused: {other:?}"),
    }
    // The other comparisons are as before.
    assert_eq!(paths(&fixture.changes()), ["a.txt", "new.txt"]);

    // A name that is no object ID never reaches Git.
    for tree in ["--batch", "HEAD", "refs/heads/main"] {
        let comparison = ChangesComparison::SinceSnapshot(ComparedSnapshot {
            number: 2,
            time: "14:40".to_owned(),
            tree: tree.to_owned(),
        });
        assert!(matches!(
            fixture.try_compared(&comparison),
            Err(GitError::Malformed { .. })
        ));
    }
}

#[test]
fn a_path_that_looks_like_an_option_is_a_path() {
    let fixture = Fixture::with(&[("tracked.txt", b"1\n"), ("--cached", b"tracked\n")]);
    fixture.write("--cached", b"tracked and edited\n");
    let mut names = vec!["--stdin", "-z", "--version", "-", "--", "a b"];
    if cfg!(unix) {
        names.extend([":(top)magic", "\"quoted\"", "line\nbreak", "tab\tstop", "*"]);
    }
    for name in &names {
        fixture.write(name, b"1\n2\n");
    }
    let before = untouched(&fixture);

    let taken = snapshot(&fixture);

    assert_eq!(untouched(&fixture), before);
    let held = held(&fixture, &taken.tree);
    assert_eq!(held.len(), names.len() + 2);
    for name in &names {
        assert_eq!(held[*name], b"1\n2\n", "{name:?}");
    }
    assert_eq!(held["--cached"], b"tracked and edited\n");
    // Each of them is named again to tell whether it changed.
    assert_eq!(paths(&changes_since(&fixture, &taken)), [""; 0]);

    for name in &names {
        fixture.write(name, b"1\n2\n3\n");
    }
    let changes = changes_since(&fixture, &taken);
    let mut expected = names
        .iter()
        .map(|name| (*name).to_owned())
        .collect::<Vec<_>>();
    expected.sort();
    assert_eq!(paths(&changes), expected);
    for name in &names {
        let changed = file(&changes, name);
        assert_eq!(
            (changed.state, changed.size),
            (FileState::Modified, lines(1, 0)),
            "{name:?}"
        );
    }
}

#[test]
fn a_linked_worktree_is_snapshotted_through_its_own_index() {
    let fixture = Fixture::with(&[("a.txt", b"1\n")]);
    let linked = Scratch::new();
    let checkout = linked.0.join("checkout");
    fixture.run(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "linked",
        checkout.to_str().unwrap(),
    ]);
    let checkout = checkout.canonicalize().unwrap();
    #[cfg(windows)]
    let checkout = crate::windows_fs::ordinary_working_directory(&checkout).unwrap();
    let repository = fixture.git.discover(&checkout).unwrap().unwrap();
    fs::write(checkout.join("a.txt"), "linked\n").unwrap();
    fs::write(checkout.join("new.txt"), "new\n").unwrap();
    let index = repository.git_dir().join("index");
    let before = (fs::read(&index).unwrap(), untouched(&fixture));

    let scratch = Scratch::new();
    let taken = fixture
        .git
        .take_snapshot_in(&repository, &scratch.0)
        .unwrap();

    assert_eq!(scratch.entries(), 0);
    assert_eq!((fs::read(&index).unwrap(), untouched(&fixture)), before);
    let held = held(&fixture, &taken.tree);
    assert_eq!(held["a.txt"], b"linked\n");
    assert_eq!(held["new.txt"], b"new\n");
    // Git forgets the checkout before its directory goes away.
    fixture.run(&["worktree", "remove", "--force", checkout.to_str().unwrap()]);
}

/// A review of another worktree names it by the path that Git lists and the
/// common directory of the project, without asking Git about that directory.
#[test]
fn another_worktree_is_read_by_the_path_that_git_lists() {
    let fixture = Fixture::with(&[("a.txt", b"1\n"), ("b.txt", b"1\n")]);
    let linked = Scratch::new();
    let checkout = linked.0.join("checkout");
    fixture.run(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "linked",
        checkout.to_str().unwrap(),
    ]);
    let run_linked = |arguments: &[&str]| run(&checkout, arguments);
    // The branch of the worktree has a commit, and the project's branch
    // gets one after the worktree left it.
    fs::write(checkout.join("a.txt"), "1\ncommitted\n").unwrap();
    run_linked(&["commit", "-qam", "linked"]);
    fixture.write("b.txt", b"1\nmain\n");
    fixture.commit();
    fs::write(checkout.join("b.txt"), "1\nunstaged\n").unwrap();
    fs::write(checkout.join("new.txt"), "new\n").unwrap();

    let listed = fixture.git.worktrees(&fixture.repository).unwrap();
    let branch = |name: &str| {
        let reference = format!("refs/heads/{name}");
        let found = listed
            .iter()
            .find(|worktree| worktree.branch.as_deref() == Some(reference.as_str()));
        found.unwrap_or_else(|| panic!("{name} is missing from {listed:#?}"))
    };
    // The project's own worktree is known by its path.
    assert_eq!(branch("main").path, fixture.repository.workdir());
    let other =
        Repository::with_common_dir(&branch("linked").path, fixture.repository.common_dir());
    let compared = |comparison: &ChangesComparison| {
        let status = fixture.git.status(&other).unwrap();
        let head = fixture.git.head_oid(&other).unwrap();
        let sides = fixture
            .git
            .resolve_comparison(&other, comparison, head.as_deref())
            .unwrap();
        fixture.git.change_set(&other, &status, &sides).unwrap()
    };

    // Everything that the worktree adds to the project's branch: its
    // commit, and what isn't committed. The later commit of the project's
    // branch is no change of the worktree.
    let since_main = ChangesComparison::SinceBranch("refs/heads/main".to_owned());
    let changes = compared(&since_main);
    assert_eq!(paths(&changes), ["a.txt", "b.txt", "new.txt"]);
    assert_eq!(changes.base, Some(fixture.rev("main~1")));
    let committed = file(&changes, "a.txt");
    assert_eq!(
        (committed.state, committed.size),
        (FileState::Modified, lines(1, 0))
    );
    assert_eq!(file(&changes, "b.txt").size, lines(1, 0));
    let old = committed.old_object.clone().unwrap();
    let base = fixture
        .git
        .review_base(
            &other,
            Path::new("a.txt"),
            &ReviewBaseSource::Object(old),
            true,
            1000,
        )
        .unwrap();
    assert_eq!(base, text("1\n"));

    // A snapshot is of the worktree's files and index, not the project's.
    let scratch = Scratch::new();
    let taken = fixture.git.take_snapshot_in(&other, &scratch.0).unwrap();
    assert_eq!(scratch.entries(), 0);
    let held = held(&fixture, &taken.tree);
    assert_eq!(held["a.txt"], b"1\ncommitted\n");
    assert_eq!(held["b.txt"], b"1\nunstaged\n");
    assert_eq!(held["new.txt"], b"new\n");
    fs::write(checkout.join("new.txt"), "new\nlater\n").unwrap();
    assert_eq!(paths(&compared(&since(&taken))), ["new.txt"]);
    // Git forgets the checkout before its directory goes away.
    fixture.run(&["worktree", "remove", "--force", checkout.to_str().unwrap()]);
}

/// Keeps Git from reading a file, the way another program can, until the
/// returned value goes away.
#[cfg(unix)]
fn make_unreadable(path: &Path) -> Box<dyn std::any::Any> {
    use std::os::unix::fs::PermissionsExt;
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o644));
        }
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    Box::new(Restore(path.to_path_buf()))
}

#[cfg(windows)]
fn make_unreadable(path: &Path) -> Box<dyn std::any::Any> {
    use std::os::windows::fs::OpenOptionsExt;
    // Open without sharing, so nobody else can open the file.
    let file = fs::OpenOptions::new().read(true).share_mode(0).open(path);
    Box::new(file.unwrap())
}

#[cfg(any(unix, windows))]
#[test]
fn a_snapshot_that_fails_leaves_no_copy_of_the_index() {
    let fixture = Fixture::with(&[("a.txt", b"1\n"), ("b.txt", b"1\n")]);
    fixture.write("a.txt", b"2\n");
    fixture.write("b.txt", b"2\n");
    let before = fixture.index();
    let held = make_unreadable(&fixture.root.join("b.txt"));
    if fs::read(fixture.root.join("b.txt")).is_ok() {
        // An account that reads every file, such as root, can't be kept out.
        return;
    }

    // `try_snapshot` checks that the copy is gone.
    let failed = try_snapshot(&fixture).unwrap_err();

    drop(held);
    assert!(matches!(failed, GitError::Failed { .. }), "{failed:?}");
    assert!(before == fixture.index(), "the index was written");
    // The file can be read again, and the snapshot is taken.
    let taken = snapshot(&fixture);
    assert_eq!(held_paths(&fixture, &taken.tree), ["a.txt", "b.txt"]);
}
