// SPDX-License-Identifier: MPL-2.0

//! Saving into the existing file when a replacement cannot carry its owner,
//! group or ACL.
//!
//! The temporary that would have been the replacement becomes a private
//! recovery copy of the new contents. It is on disk before the destination is
//! touched and is kept whenever the destination may have been left incomplete.

use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, PermissionsExt},
    },
    path::Path,
};

use anyhow::{Context, Result, bail};

use super::{
    AtomicWriteStatus, DiskState, IncompleteWrite, ReplacePolicy, SaveConflict, SaveSteps,
    SaveTemporary, ensure_target_unmoved,
};
use crate::path_safety::{open_regular_file, open_regular_file_read_write};

/// Whether copying failed because this process may not or cannot assign the
/// metadata, rather than for want of a resource.
pub(super) fn replacement_cannot_carry_metadata(error: &io::Error) -> bool {
    // EINVAL and EOVERFLOW: no mapping in the user namespace or the filesystem.
    error.kind() == io::ErrorKind::Unsupported
        || error.raw_os_error().is_some_and(|code| {
            [
                libc::EPERM,
                libc::EACCES,
                libc::EINVAL,
                libc::EOVERFLOW,
                libc::ENOTSUP,
                libc::EOPNOTSUPP,
            ]
            .contains(&code)
        })
}

pub(super) struct InPlaceSave<'a> {
    pub path: &'a Path,
    pub destination: &'a Path,
    pub parent: &'a Path,
    /// The destination as it was when the save started.
    pub metadata: &'a fs::Metadata,
    pub expected_identity: Option<&'a Path>,
    pub policy: ReplacePolicy<'a>,
    pub contents: &'a [u8],
    /// Why a replacement could not carry the destination's metadata.
    pub cause: io::Error,
}

impl InPlaceSave<'_> {
    /// `recovery` already holds the new contents. `recovery_uid` is the owner
    /// it was created with, before any metadata was copied onto it.
    pub(super) fn run(
        self,
        recovery: SaveTemporary,
        recovery_file: File,
        recovery_uid: u32,
        steps: &mut SaveSteps<'_>,
    ) -> Result<AtomicWriteStatus> {
        let path = self.path;
        if matches!(self.policy, ReplacePolicy::NoReplace) {
            return Err(io::Error::from_raw_os_error(libc::EEXIST))
                .with_context(|| format!("failed to replace {}", path.display()));
        }
        make_private(&recovery_file, recovery_uid)
            .and_then(|()| recovery_file.sync_all())
            .and_then(|()| (steps.sync_directory)(self.parent))
            .with_context(|| self.refusal("no recovery copy could be stored"))?;
        drop(recovery_file);
        ensure_target_unmoved(path, self.destination, self.expected_identity)?;
        let mut file = self.open_unchanged()?;

        let written = (steps.write_in_place)(&mut file, self.contents)
            .map_err(anyhow::Error::from)
            .and_then(|()| DiskState::from_contents(&file, &file.metadata()?, self.contents));
        let installed_state = match written {
            Ok(state) => state,
            Err(error) => {
                let retained = recovery.keep();
                return Err(error.context(IncompleteWrite(format!(
                    "failed to write {} in place, so it may be incomplete; recoverable contents were retained at {}",
                    path.display(),
                    retained.display()
                ))));
            }
        };

        let mut status = AtomicWriteStatus::durable(installed_state);
        if let Err(error) = fs::remove_file(recovery.path()) {
            let retained = recovery.keep();
            status.warn(format!(
                "{} was saved, but its recovery copy at {} could not be removed: {error}",
                path.display(),
                retained.display()
            ));
        } else {
            // The name is free again, so the drop guard must not remove it.
            recovery.keep();
        }
        if let Err(error) = (steps.sync_directory)(self.parent) {
            status.warn(format!(
                "{} was saved, but its directory entry could not be synced: {error}",
                path.display()
            ));
        }
        Ok(status)
    }

    fn refusal(&self, problem: &str) -> String {
        format!(
            "failed to preserve access metadata while writing {} ({}), and {problem} to write it in place",
            self.path.display(),
            self.cause
        )
    }

    /// Opens the destination and checks, through the descriptor that will be
    /// written, that it is still the file this save started from.
    fn open_unchanged(&self) -> Result<File> {
        // A forced save compares no contents, so it needs no read permission.
        let opened = match self.policy {
            ReplacePolicy::Expected(_) => open_regular_file_read_write(self.destination),
            ReplacePolicy::Force | ReplacePolicy::NoReplace => {
                open_regular_file(self.destination, true)
            }
        };
        let mut file = opened.with_context(|| self.refusal("the file could not be opened"))?;
        let inspect = || format!("failed to inspect {}", self.path.display());
        let metadata = file.metadata().with_context(inspect)?;
        let same_file =
            metadata.dev() == self.metadata.dev() && metadata.ino() == self.metadata.ino();
        if let ReplacePolicy::Expected(expected) = self.policy {
            let mut current = Vec::new();
            file.read_to_end(&mut current).with_context(inspect)?;
            file.rewind().with_context(inspect)?;
            if !same_file
                || !DiskState::from_contents(&file, &metadata, &current)?
                    .matches_displaced(expected)
            {
                return Err(SaveConflict::changed_on_disk(self.path).into());
            }
        } else if !same_file {
            bail!(
                "{} was replaced by another file while it was being saved; nothing was written",
                self.path.display()
            );
        }
        Ok(file)
    }
}

/// Rewrites an open file from its start. The old tail is cut off only after
/// the new contents are written, so a failed write loses as little as it can.
pub(super) fn overwrite(file: &mut File, contents: &[u8]) -> io::Result<()> {
    file.write_all(contents)?;
    file.set_len(contents.len() as u64)?;
    file.sync_all()
}

/// Undoes whatever part of the destination's metadata was already copied, so
/// that the recovery copy is readable by its creator alone.
fn make_private(file: &File, uid: u32) -> io::Result<()> {
    if file.metadata()?.uid() != uid {
        // SAFETY: the descriptor is live for the call, and an all-ones group
        // leaves the group unchanged.
        if unsafe { libc::fchown(file.as_raw_fd(), uid, libc::gid_t::MAX) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    // Applied even when the mode already reads 0600: on some platforms chmod
    // also resets inherited ACL entries.
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    clear_acl(file)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn clear_acl(file: &File) -> io::Result<()> {
    super::remove_access_acl(file)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn clear_acl(file: &File) -> io::Result<()> {
    type Acl = *mut core::ffi::c_void;
    unsafe extern "C" {
        fn acl_init(count: libc::c_int) -> Acl;
        fn acl_set_fd(fd: libc::c_int, acl: Acl) -> libc::c_int;
        fn acl_free(object: *mut core::ffi::c_void) -> libc::c_int;
    }
    // Darwin's extended ACL grants access independently of the mode bits.
    // SAFETY: acl_init has no preconditions and returns an owned empty ACL.
    let acl = unsafe { acl_init(1) };
    if acl.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor and the ACL are live.
    let applied = unsafe { acl_set_fd(file.as_raw_fd(), acl) };
    let error = (applied != 0).then(io::Error::last_os_error);
    // SAFETY: acl_init transferred ownership of the ACL.
    unsafe {
        acl_free(acl);
    }
    match error {
        Some(error)
            if !matches!(
                error.raw_os_error(),
                Some(libc::ENOTSUP) | Some(libc::EOPNOTSUPP)
            ) =>
        {
            Err(error)
        }
        _ => Ok(()),
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios"
)))]
fn clear_acl(_file: &File) -> io::Result<()> {
    // Mode 0600 masks the entries of a POSIX.1e access ACL. Other ACL kinds
    // are left as chmod leaves them.
    Ok(())
}

#[cfg(test)]
#[path = "tests/in_place.rs"]
mod tests;
