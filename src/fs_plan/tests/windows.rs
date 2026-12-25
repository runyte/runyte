// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn short_name_alias_cannot_copy_a_directory_inside_itself() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let root = TempDir::new();
    let source = root.join("long directory name");
    fs::create_dir(&source).unwrap();
    let wide: Vec<_> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut short = vec![0; 32768];
    let count = unsafe { GetShortPathNameW(wide.as_ptr(), short.as_mut_ptr(), short.len() as u32) };
    assert!(count > 0 && count < short.len() as u32);
    let alias = PathBuf::from(std::ffi::OsString::from_wide(&short[..count as usize]));
    // Filesystems with 8.3 names disabled return the original spelling; the
    // same containment invariant still applies without changing volume policy.
    let target = PathBuf::from(alias.file_name().unwrap()).join("child");
    let snapshot = DirectorySnapshot::read(&root.0).unwrap();
    let entry = &snapshot.entries()[0];
    let desired = vec![
        DesiredEntry::existing(entry, "long directory name"),
        DesiredEntry::existing(entry, target),
    ];
    assert!(FsPlan::build(root.0.clone(), snapshot, desired).is_err());
    assert_eq!(fs::read_dir(source).unwrap().count(), 0);
}

#[test]
fn directory_case_alias_cannot_be_copied_or_moved_inside_itself() {
    let root = TempDir::new();
    fs::create_dir(root.join("source")).unwrap();
    for copy in [false, true] {
        let snapshot = DirectorySnapshot::read(&root.0).unwrap();
        let entry = &snapshot.entries()[0];
        let mut desired = vec![DesiredEntry::existing(entry, "SOURCE/child")];
        if copy {
            desired.push(DesiredEntry::existing(entry, "source"));
        }
        assert!(FsPlan::build(root.0.clone(), snapshot, desired).is_err());
        assert_eq!(fs::read_dir(root.join("source")).unwrap().count(), 0);
    }
}

#[test]
fn occupied_hardlink_refuses_whole_plan_before_unrelated_delete() {
    let root = TempDir::new();
    fs::write(root.join("source"), "keep").unwrap();
    fs::write(root.join("delete-me"), "also keep").unwrap();
    fs::create_dir(root.join("occupied")).unwrap();
    fs::hard_link(root.join("source"), root.join("occupied/alias")).unwrap();
    let snapshot = DirectorySnapshot::read(&root.0).unwrap();
    let desired = snapshot
        .entries()
        .iter()
        .filter(|entry| entry.path != Path::new("delete-me"))
        .map(|entry| {
            DesiredEntry::existing(
                entry,
                if entry.path == Path::new("source") {
                    PathBuf::from("occupied/alias")
                } else {
                    entry.path.clone()
                },
            )
        })
        .collect();
    let plan = FsPlan::build(root.0.clone(), snapshot, desired).unwrap();
    let error = apply(&plan, |_, _, _| Ok(())).unwrap_err();
    assert!(
        error.to_string().contains("target already exists"),
        "{error}"
    );
    assert_eq!(
        fs::read_to_string(root.join("delete-me")).unwrap(),
        "also keep"
    );
    assert_eq!(fs::read_to_string(root.join("source")).unwrap(), "keep");
    assert_eq!(
        fs::read_to_string(root.join("occupied/alias")).unwrap(),
        "keep"
    );
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 3);
}

#[test]
fn native_exclusive_rename_preserves_files_and_directories() {
    for directory in [false, true] {
        let root = TempDir::new();
        fs::write(root.join("source"), "source bytes").unwrap();
        if directory {
            fs::create_dir(root.join("target")).unwrap();
        } else {
            fs::write(root.join("target"), "target bytes").unwrap();
        }
        assert!(platform::rename_noreplace(&root.join("source"), &root.join("target")).is_err());
        assert_eq!(
            fs::read_to_string(root.join("source")).unwrap(),
            "source bytes"
        );
        if directory {
            assert!(root.join("target").is_dir());
        } else {
            assert_eq!(
                fs::read_to_string(root.join("target")).unwrap(),
                "target bytes"
            );
        }
    }
}

#[test]
fn case_only_rename_keeps_entry_and_contents() {
    let root = TempDir::new();
    fs::write(root.join("notes.txt"), "café\r\n").unwrap();
    let identity = crate::windows_fs::Identity::read(&root.join("notes.txt")).unwrap();
    let snapshot = DirectorySnapshot::read(&root.0).unwrap();
    let desired = vec![DesiredEntry::existing(&snapshot.entries()[0], "NOTES.txt")];
    let plan = FsPlan::build(root.0.clone(), snapshot, desired).unwrap();
    apply(&plan, |_, _, _| Ok(())).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("NOTES.txt")).unwrap(),
        "café\r\n"
    );
    assert_eq!(
        crate::windows_fs::Identity::read(&root.join("NOTES.txt")).unwrap(),
        identity
    );
    assert_eq!(
        fs::read_dir(&root.0)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .file_name(),
        "NOTES.txt"
    );
}

#[test]
fn aliases_and_invalid_names_are_refused_before_mutation() {
    let root = TempDir::new();
    fs::write(root.join("source"), "keep").unwrap();
    for name in [
        "NUL",
        "con.txt",
        "COM¹.txt",
        "folder/LPT9",
        "trailing.",
        "trailing ",
        "ads:stream",
        "C:relative",
        "\\rooted",
        "bad?name",
    ] {
        let snapshot = DirectorySnapshot::read(&root.0).unwrap();
        let desired = vec![DesiredEntry::existing(&snapshot.entries()[0], name)];
        assert!(
            FsPlan::build(root.0.clone(), snapshot, desired).is_err(),
            "{name}"
        );
        assert_eq!(fs::read_to_string(root.join("source")).unwrap(), "keep");
    }
    let snapshot = DirectorySnapshot::read(&root.0).unwrap();
    let desired = vec![
        DesiredEntry::existing(&snapshot.entries()[0], "Name"),
        DesiredEntry::existing(&snapshot.entries()[0], "name"),
    ];
    assert!(FsPlan::build(root.0.clone(), snapshot, desired).is_err());
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn replaced_staging_directory_is_never_cleaned_as_owned() {
    let root = TempDir::new();
    let mut io = ApplyIo::default();
    let tree = OwnedTree::allocate(&root.0, "identity-test", &mut io).unwrap();
    let retained = root.join("retained");
    fs::rename(&tree.root, &retained).unwrap();
    fs::create_dir(&tree.root).unwrap();
    fs::write(tree.root.join("foreign"), "keep").unwrap();
    assert!(tree.cleanup(&mut io).is_err());
    assert_eq!(
        fs::read_to_string(tree.root.join("foreign")).unwrap(),
        "keep"
    );
    assert!(retained.is_dir());
}

#[test]
fn same_size_and_timestamp_replacement_changes_source_fingerprint() {
    let root = TempDir::new();
    let path = root.join("source");
    fs::write(&path, "first").unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let first = SourceFingerprint::capture(&path).unwrap();
    fs::rename(&path, root.join("retained")).unwrap();
    fs::write(&path, "other").unwrap();
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    assert_ne!(SourceFingerprint::capture(&path).unwrap(), first);
}

use crate::windows_fs::test_support::Unopenable;

#[test]
fn an_entry_that_cannot_be_opened_is_listed_and_refuses_changes() {
    let root = TempDir::new();
    fs::create_dir(root.join("guarded")).unwrap();
    fs::write(root.join("guarded.txt"), "kept").unwrap();
    fs::write(root.join("plain.txt"), "plain").unwrap();
    let _directory = Unopenable::new(root.join("guarded"));
    let _file = Unopenable::new(root.join("guarded.txt"));

    let snapshot = DirectorySnapshot::read(&root.0).unwrap();
    let names = snapshot
        .entries()
        .iter()
        .map(|entry| entry.display_name().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["guarded/", "guarded.txt", "plain.txt"]);
    assert_eq!(snapshot.entries()[1].detail_fields().len, 4);

    let keep = |entry: &SnapshotEntry| DesiredEntry::existing(entry, entry.path.clone());
    for guarded in ["guarded", "guarded.txt"] {
        let deleted = snapshot
            .entries()
            .iter()
            .filter(|entry| entry.path != Path::new(guarded))
            .map(keep)
            .collect();
        let renamed = snapshot
            .entries()
            .iter()
            .map(|entry| {
                if entry.path == Path::new(guarded) {
                    DesiredEntry::existing(entry, "renamed")
                } else {
                    keep(entry)
                }
            })
            .collect();
        let copied = snapshot
            .entries()
            .iter()
            .map(keep)
            .chain(
                snapshot
                    .entries()
                    .iter()
                    .filter(|entry| entry.path == Path::new(guarded))
                    .map(|entry| DesiredEntry::existing(entry, "copy")),
            )
            .collect();
        for desired in [deleted, renamed, copied] {
            let error = FsPlan::build(root.0.clone(), snapshot.clone(), desired).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("cannot change {guarded}: the system does not allow it to be opened")
            );
        }
    }

    let desired = snapshot
        .entries()
        .iter()
        .map(|entry| {
            if entry.path == Path::new("plain.txt") {
                DesiredEntry::existing(entry, "renamed.txt")
            } else {
                keep(entry)
            }
        })
        .collect();
    let plan = FsPlan::build(root.0.clone(), snapshot, desired).unwrap();
    apply(&plan, |_, _, _| Ok(())).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("renamed.txt")).unwrap(),
        "plain"
    );
    assert!(root.join("guarded").is_dir());
    assert!(root.join("guarded.txt").is_file());
}
