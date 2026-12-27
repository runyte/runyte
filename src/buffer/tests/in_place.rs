// SPDX-License-Identifier: MPL-2.0

use super::super::*;
use crate::test_support::OwnedTempDir;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

const ORIGINAL: &str = "the original contents\n";

struct Fixture {
    directory: OwnedTempDir,
    path: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let directory = OwnedTempDir::new().unwrap();
        let path = directory.path().join("shared.txt");
        fs::write(&path, ORIGINAL).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o664)).unwrap();
        Self { directory, path }
    }

    fn state(&self) -> DiskState {
        DiskState::inspect(&self.path).unwrap().unwrap()
    }

    fn contents(&self) -> String {
        fs::read_to_string(&self.path).unwrap()
    }

    fn recovery_copies(&self) -> Vec<PathBuf> {
        fs::read_dir(self.directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".runyte-save-")
            })
            .collect()
    }

    /// The one retained copy, checked for what recovery depends on.
    fn assert_recoverable(&self, error: &anyhow::Error, contents: &str) {
        let copies = self.recovery_copies();
        let [copy] = copies.as_slice() else {
            panic!("expected one recovery copy, found {copies:?}");
        };
        assert!(
            error.to_string().contains(&copy.display().to_string()),
            "{error:#}"
        );
        assert_eq!(fs::read_to_string(copy).unwrap(), contents);
        assert_eq!(fs::metadata(copy).unwrap().mode() & 0o7777, 0o600);
    }
}

/// An unprivileged process cannot create a file whose group it may not assign,
/// so the refusal is injected.
fn refused_metadata<'a>() -> SaveSteps<'a> {
    SaveSteps {
        preserve_metadata: Box::new(|_, _, _| Err(io::Error::from_raw_os_error(libc::EPERM))),
        ..SaveSteps::native()
    }
}

fn save(
    path: &Path,
    contents: &str,
    policy: ReplacePolicy<'_>,
    steps: SaveSteps<'_>,
) -> Result<AtomicWriteStatus> {
    atomic_write_with_identity(path, contents.as_bytes(), policy, None, steps)
}

#[test]
fn a_file_whose_metadata_cannot_be_copied_is_written_in_place() {
    for force in [false, true] {
        let fixture = Fixture::new();
        let link = fixture.directory.path().join("hard-link.txt");
        fs::hard_link(&fixture.path, &link).unwrap();
        let before = fs::metadata(&fixture.path).unwrap();
        let expected = fixture.state();
        let policy = if force {
            ReplacePolicy::Force
        } else {
            ReplacePolicy::Expected(&expected)
        };
        let new = format!("{ORIGINAL}and a longer tail\n");

        let status = save(&fixture.path, &new, policy, refused_metadata()).unwrap();

        assert_eq!(status.installed_state, fixture.state());
        assert_eq!(status.finish(), SaveOutcome::Durable);
        assert_eq!(fixture.contents(), new);
        assert_eq!(fs::read_to_string(&link).unwrap(), new);
        let after = fs::metadata(&fixture.path).unwrap();
        assert_eq!(after.ino(), before.ino());
        assert_eq!(after.mode(), before.mode());
        assert_eq!((after.uid(), after.gid()), (before.uid(), before.gid()));
        assert!(fixture.recovery_copies().is_empty());
    }
}

#[test]
fn only_metadata_that_cannot_be_assigned_leads_to_an_in_place_write() {
    for assignable in [
        io::Error::from_raw_os_error(libc::EACCES),
        io::Error::from_raw_os_error(libc::EINVAL),
        io::Error::from_raw_os_error(libc::EOVERFLOW),
        io::Error::from_raw_os_error(libc::EOPNOTSUPP),
        io::Error::new(io::ErrorKind::Unsupported, "no ACL support"),
    ] {
        assert!(
            in_place::replacement_cannot_carry_metadata(&assignable),
            "{assignable}"
        );
    }

    for code in [libc::ENOSPC, libc::EDQUOT, libc::EIO, libc::EMFILE] {
        let fixture = Fixture::new();
        let steps = SaveSteps {
            preserve_metadata: Box::new(move |_, _, _| Err(io::Error::from_raw_os_error(code))),
            write_in_place: Box::new(|_, _| panic!("a resource error must not start a write")),
            ..SaveSteps::native()
        };

        let error = save(&fixture.path, "new\n", ReplacePolicy::Force, steps).unwrap_err();

        let message = format!("{error:#}");
        assert!(
            message.contains("failed to preserve access metadata")
                && message.contains(&io::Error::from_raw_os_error(code).to_string()),
            "{message}"
        );
        assert_eq!(fixture.contents(), ORIGINAL);
        assert!(fixture.recovery_copies().is_empty());
    }
}

/// The second save injects nothing: on Linux the ACL of a file that cannot be
/// read cannot be copied. It is skipped for root, who can read the file anyway.
#[test]
fn a_forced_save_needs_no_read_permission() {
    let fixture = Fixture::new();
    fs::set_permissions(&fixture.path, fs::Permissions::from_mode(0o200)).unwrap();
    let before = fs::metadata(&fixture.path).unwrap();
    let readable = File::open(&fixture.path).is_ok();

    let status = save(
        &fixture.path,
        "new\n",
        ReplacePolicy::Force,
        refused_metadata(),
    )
    .unwrap();

    assert_eq!(status.finish(), SaveOutcome::Durable);
    assert_eq!(fs::metadata(&fixture.path).unwrap().ino(), before.ino());
    if !readable {
        save(
            &fixture.path,
            "native\n",
            ReplacePolicy::Force,
            SaveSteps::native(),
        )
        .unwrap();
    }
    let after = fs::metadata(&fixture.path).unwrap();
    assert_eq!(after.mode(), before.mode());
    fs::set_permissions(&fixture.path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        fixture.contents(),
        if readable { "new\n" } else { "native\n" }
    );
}

#[cfg(any(target_os = "linux", target_os = "android"))]
#[test]
fn a_recovery_copy_carries_no_acl_from_a_partly_copied_destination() {
    let fixture = Fixture::new();
    let mut supported = false;
    let steps = SaveSteps {
        preserve_metadata: Box::new(|temporary, _, _| {
            supported = crate::buffer::tests::set_posix_access_acl(temporary).is_some();
            Err(io::Error::from_raw_os_error(libc::EPERM))
        }),
        write_in_place: Box::new(|_, _| Err(io::Error::other("injected write failure"))),
        ..SaveSteps::native()
    };

    let error = save(&fixture.path, "new\n", ReplacePolicy::Force, steps).unwrap_err();

    if !supported {
        return;
    }
    fixture.assert_recoverable(&error, "new\n");
    let copy = File::open(&fixture.recovery_copies()[0]).unwrap();
    assert_eq!(file_acl_digest(&copy).unwrap(), None);
}

#[test]
fn shorter_contents_leave_no_old_tail() {
    let fixture = Fixture::new();
    save(
        &fixture.path,
        "new\n",
        ReplacePolicy::Force,
        refused_metadata(),
    )
    .unwrap();
    assert_eq!(fixture.contents(), "new\n");
}

#[test]
fn an_unexpected_existing_file_is_refused() {
    let fixture = Fixture::new();
    let error = save(
        &fixture.path,
        "new\n",
        ReplacePolicy::NoReplace,
        refused_metadata(),
    )
    .unwrap_err();

    assert!(error.to_string().contains("failed to replace"), "{error:#}");
    assert_eq!(
        error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fixture.contents(), ORIGINAL);
    assert!(fixture.recovery_copies().is_empty());
}

#[test]
fn another_writers_contents_survive_as_a_conflict() {
    let fixture = Fixture::new();
    let expected = fixture.state();
    let steps = SaveSteps {
        preserve_metadata: Box::new(|_, path, _| {
            fs::write(path, "external\n")?;
            Err(io::Error::from_raw_os_error(libc::EPERM))
        }),
        ..SaveSteps::native()
    };

    let error = save(
        &fixture.path,
        "new\n",
        ReplacePolicy::Expected(&expected),
        steps,
    )
    .unwrap_err();

    assert!(is_save_conflict(&error), "{error:#}");
    assert!(!is_incomplete_write(&error));
    assert_eq!(fixture.contents(), "external\n");
    assert!(fixture.recovery_copies().is_empty());
}

#[test]
fn a_file_swapped_in_during_the_save_is_not_overwritten() {
    for force in [false, true] {
        let fixture = Fixture::new();
        let expected = fixture.state();
        let other = fixture.directory.path().join("other.txt");
        fs::write(&other, "swapped\n").unwrap();
        let steps = SaveSteps {
            preserve_metadata: Box::new(|_, path, _| {
                fs::rename(&other, path)?;
                Err(io::Error::from_raw_os_error(libc::EPERM))
            }),
            ..SaveSteps::native()
        };
        let policy = if force {
            ReplacePolicy::Force
        } else {
            ReplacePolicy::Expected(&expected)
        };

        let error = save(&fixture.path, "new\n", policy, steps).unwrap_err();

        assert_eq!(is_save_conflict(&error), !force, "{error:#}");
        if force {
            assert!(error.to_string().contains("nothing was written"));
        }
        assert_eq!(fixture.contents(), "swapped\n");
        assert!(fixture.recovery_copies().is_empty());
    }
}

#[test]
fn a_retargeted_link_is_not_followed() {
    let fixture = Fixture::new();
    let second = fixture.directory.path().join("second.txt");
    let link = fixture.directory.path().join("link.txt");
    fs::write(&second, "second\n").unwrap();
    std::os::unix::fs::symlink(&fixture.path, &link).unwrap();
    let steps = SaveSteps {
        preserve_metadata: Box::new(|_, _, _| {
            fs::remove_file(&link)?;
            std::os::unix::fs::symlink(&second, &link)?;
            Err(io::Error::from_raw_os_error(libc::EPERM))
        }),
        ..SaveSteps::native()
    };

    let error = save(&link, "new\n", ReplacePolicy::Force, steps).unwrap_err();

    assert!(
        error.to_string().contains("symbolic-link target"),
        "{error:#}"
    );
    assert_eq!(fixture.contents(), ORIGINAL);
    assert_eq!(fs::read_to_string(&second).unwrap(), "second\n");
    assert!(fixture.recovery_copies().is_empty());
}

#[test]
fn a_failed_write_keeps_a_private_copy_of_the_new_contents() {
    let fixture = Fixture::new();
    let steps = SaveSteps {
        // Fails after the destination's wider mode reached the temporary.
        preserve_metadata: Box::new(|temporary, _, metadata| {
            temporary.set_permissions(metadata.permissions())?;
            Err(io::Error::from_raw_os_error(libc::EPERM))
        }),
        write_in_place: Box::new(|file, contents| {
            file.write_all(&contents[..4])?;
            Err(io::Error::from_raw_os_error(libc::ENOSPC))
        }),
        ..SaveSteps::native()
    };

    let error = save(
        &fixture.path,
        "NEW! contents\n",
        ReplacePolicy::Force,
        steps,
    )
    .unwrap_err();

    assert!(is_incomplete_write(&error));
    assert!(!is_save_conflict(&error));
    assert!(error.to_string().contains("may be incomplete"), "{error:#}");
    assert!(
        format!("{error:#}").contains(&io::Error::from_raw_os_error(libc::ENOSPC).to_string()),
        "{error:#}"
    );
    assert_eq!(fixture.contents(), "NEW!original contents\n");
    fixture.assert_recoverable(&error, "NEW! contents\n");
}

#[test]
fn nothing_is_written_without_a_durable_recovery_copy() {
    let fixture = Fixture::new();
    let steps = SaveSteps {
        sync_directory: Box::new(|_| Err(io::Error::other("injected sync failure"))),
        ..refused_metadata()
    };

    let error = save(&fixture.path, "new\n", ReplacePolicy::Force, steps).unwrap_err();

    let message = format!("{error:#}");
    assert!(message.contains("injected sync failure"), "{message}");
    let cause = io::Error::from_raw_os_error(libc::EPERM).to_string();
    assert_eq!(message.matches(&cause).count(), 1, "{message}");
    assert!(!is_incomplete_write(&error));
    assert_eq!(fixture.contents(), ORIGINAL);
    assert!(fixture.recovery_copies().is_empty());
}

#[test]
fn trouble_after_a_complete_write_is_a_warning() {
    let fixture = Fixture::new();
    let directory = fixture.directory.path().to_owned();
    let mut syncs = 0;
    let steps = SaveSteps {
        // Taking the copy away first makes its removal fail.
        write_in_place: Box::new(|file, contents| {
            for copy in fixture.recovery_copies() {
                fs::remove_file(copy)?;
            }
            in_place::overwrite(file, contents)
        }),
        sync_directory: Box::new(move |parent| {
            assert_eq!(parent, directory);
            syncs += 1;
            if syncs == 1 {
                Ok(())
            } else {
                Err(io::Error::other("injected sync failure"))
            }
        }),
        ..refused_metadata()
    };

    let outcome = save(&fixture.path, "new\n", ReplacePolicy::Force, steps)
        .unwrap()
        .finish();

    assert!(
        matches!(
            &outcome,
            SaveOutcome::CommittedWithWarning(warning)
                if warning.contains("recovery copy") && warning.contains("injected sync failure")
        ),
        "{outcome:?}"
    );
    assert_eq!(fixture.contents(), "new\n");
}

#[test]
fn a_buffer_saved_in_place_is_clean() {
    let fixture = Fixture::new();
    let mut buffer = Buffer::open(&fixture.path).unwrap();
    assert!(buffer.apply(&Transaction::insert(0, "edited ")));

    let outcome = buffer
        .save_with(false, |path, contents, policy| {
            atomic_write_with_identity(path, contents, policy, None, refused_metadata())
        })
        .unwrap();

    assert_eq!(outcome, SaveOutcome::Durable);
    assert_eq!(fixture.contents(), format!("edited {ORIGINAL}"));
    assert!(!buffer.dirty);
    assert_eq!(buffer.disk_state, Some(fixture.state()));
}

/// A write whose sync failed reads back as the buffer's text. Observing that
/// must not call the buffer saved.
#[test]
fn a_buffer_stays_modified_after_an_incomplete_write_until_a_save_succeeds() {
    fn unsynced<'a>() -> SaveSteps<'a> {
        SaveSteps {
            write_in_place: Box::new(|file, contents| {
                in_place::overwrite(file, contents)?;
                Err(io::Error::other("injected sync failure"))
            }),
            ..refused_metadata()
        }
    }

    for save_as in [false, true] {
        let fixture = Fixture::new();
        let mut buffer = Buffer::open(&fixture.path).unwrap();
        assert!(buffer.apply(&Transaction::insert(0, "edited ")));

        let error = if save_as {
            buffer.save_as_with(fixture.path.clone(), true, |path, contents| {
                atomic_write_with_identity(path, contents, ReplacePolicy::Force, None, unsynced())
            })
        } else {
            buffer.save_with(false, |path, contents, policy| {
                atomic_write_with_identity(path, contents, policy, None, unsynced())
            })
        }
        .unwrap_err();

        fixture.assert_recoverable(&error, &format!("edited {ORIGINAL}"));
        assert!(buffer.dirty);
        let observation = buffer.observe_now(0).unwrap();
        buffer.apply_file_observation(&observation);
        assert!(buffer.dirty);
        assert!(buffer.external_file_status().is_stale());

        assert_eq!(buffer.save(true).unwrap(), SaveOutcome::Durable);
        assert!(!buffer.dirty);
    }
}

#[test]
fn an_incomplete_save_to_another_path_leaves_the_buffer_as_it_was() {
    let fixture = Fixture::new();
    let own = fixture.directory.path().join("own.txt");
    fs::write(&own, "own\n").unwrap();
    let mut buffer = Buffer::open(&own).unwrap();

    buffer
        .save_as_with(fixture.path.clone(), true, |path, contents| {
            let steps = SaveSteps {
                write_in_place: Box::new(|_, _| Err(io::Error::other("injected write failure"))),
                ..refused_metadata()
            };
            atomic_write_with_identity(path, contents, ReplacePolicy::Force, None, steps)
        })
        .unwrap_err();

    assert_eq!(buffer.path.as_deref(), Some(own.as_path()));
    assert!(!buffer.dirty);
}
