// SPDX-License-Identifier: MPL-2.0

//! Starts the editor's window for a launch from the desktop.
//!
//! On macOS this is the application bundle's executable. On Windows it is a
//! program of the graphical subsystem beside the editor, so that a launch
//! from Explorer or a shortcut shows no console window: the editor itself is
//! a console program, because it also runs in a terminal.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(target_os = "macos", windows, test))]
fn arguments(
    args: impl IntoIterator<Item = std::ffi::OsString>,
    directory: std::ffi::OsString,
) -> Vec<std::ffi::OsString> {
    let mut args = args.into_iter().peekable();
    if args
        .peek()
        .is_some_and(|arg| arg.to_str().is_some_and(|arg| arg.starts_with("-psn_")))
    {
        args.next();
    }
    [
        "--window".into(),
        "--graphical-launch".into(),
        "--graphical-cwd".into(),
        directory,
    ]
    .into_iter()
    .chain(args)
    .collect()
}

/// `PATH` with the usual package-manager directories appended when absent,
/// so Poppler and other tools remain discoverable even when no login shell
/// environment could be read.
#[cfg(any(target_os = "macos", all(unix, test)))]
fn search_path(path: Option<&std::ffi::OsStr>) -> std::ffi::OsString {
    let mut path = path
        .filter(|path| !path.is_empty())
        .unwrap_or("/usr/bin:/bin:/usr/sbin:/sbin".as_ref())
        .to_owned();
    for directory in ["/opt/homebrew/bin", "/usr/local/bin"] {
        if !std::env::split_paths(&path).any(|entry| entry == std::path::Path::new(directory)) {
            path.push(":");
            path.push(directory);
        }
    }
    path
}

/// The environment the editor starts with: the account's login shell
/// environment, or the inherited one when it cannot be read, with `PATH`
/// extended as [`search_path`] describes.
#[cfg(any(target_os = "macos", all(unix, test)))]
fn editor_environment(
    mut environment: runyte::login_environment::Variables,
) -> runyte::login_environment::Variables {
    let path = environment
        .iter()
        .rev()
        .find(|(name, _)| name == "PATH")
        .map(|(_, value)| search_path(Some(value)))
        .unwrap_or_else(|| search_path(None));
    environment.retain(|(name, _)| name != "PATH");
    environment.push(("PATH".into(), path));
    environment
}

#[cfg(target_os = "macos")]
fn main() -> std::io::Result<()> {
    use runyte::login_environment::{Outcome, graphical_environment};
    use std::os::unix::process::CommandExt;
    let executable = std::env::current_exe()?;
    let editor = executable
        .parent()
        .ok_or_else(|| std::io::Error::other("launcher has no parent directory"))?
        .join("runyte");
    let home = runyte::launch::graphical_home_directory()?;
    // LaunchServices starts this launcher with launchd's environment, which
    // no login startup file has touched. Everything the editor starts —
    // terminals, a persistent session host, language servers, Git — inherits
    // what is decided here, once, before any thread exists.
    let (environment, outcome) = graphical_environment(std::env::vars_os().collect(), &home);
    if let Outcome::Unavailable(error) = outcome {
        eprintln!("runyte: using the inherited environment: {error}");
    }
    Err(std::process::Command::new(editor)
        .args(arguments(
            std::env::args_os().skip(1),
            std::env::current_dir()?.into_os_string(),
        ))
        .current_dir(home)
        .env_clear()
        .envs(editor_environment(environment))
        .exec())
}

/// The editor's file names beside this launcher: first its name in a build
/// directory, where `runyte.exe` is the terminal edition, then its name in
/// the packaged archive.
#[cfg(any(windows, test))]
const WINDOWS_EDITORS: [&str; 2] = ["runyte-desktop.exe", "runyte.exe"];

/// The editor in the launcher's directory.
#[cfg(any(windows, test))]
fn windows_editor(directory: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    WINDOWS_EDITORS
        .iter()
        .map(|name| directory.join(name))
        .find(|editor| editor.is_file())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "neither {} nor {} is in {}",
                    WINDOWS_EDITORS[0],
                    WINDOWS_EDITORS[1],
                    directory.display()
                ),
            )
        })
}

#[cfg(windows)]
fn main() {
    if let Err(error) = start_editor() {
        // This program has no console to write to.
        show_error(&format!("Runyte could not start.\n\n{error}"));
        std::process::exit(1);
    }
}

/// Starts the editor without a console window and does not wait for it.
#[cfg(windows)]
fn start_editor() -> std::io::Result<()> {
    use std::{os::windows::process::CommandExt, process::Stdio};
    /// A console program started with this flag gets no console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let executable = std::env::current_exe()?;
    let editor = windows_editor(
        executable
            .parent()
            .ok_or_else(|| std::io::Error::other("launcher has no parent directory"))?,
    )?;
    let mut command = std::process::Command::new(&editor);
    command
        .args(arguments(
            std::env::args_os().skip(1),
            std::env::current_dir()?.into_os_string(),
        ))
        // Explorer starts a program in its own directory; the editor opens in
        // the person's home and resolves named files against the original one.
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(home) = runyte::app::user_home_directory() {
        command.current_dir(home);
    }
    command.spawn().map(drop).map_err(|error| {
        std::io::Error::new(
            error.kind(),
            format!("{} could not be started: {error}", editor.display()),
        )
    })
}

/// Shows a message box, the only place this program can report a failure.
#[cfg(windows)]
fn show_error(message: &str) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            owner: *mut core::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }
    const MB_ICONERROR: u32 = 0x10;
    let wide = |text: &str| {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let (text, caption) = (wide(message), wide("Runyte"));
    // SAFETY: both strings are NUL-terminated and outlive the call, and a
    // null owner is a message box without an owner window.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_ICONERROR,
        );
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn main() {
    eprintln!("runyte-app-launcher is only available on macOS and Windows");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn finder_argument_is_removed_only_at_the_start() {
        let input = ["-psn_0_123", "file with spaces", "-psn_keep"];
        assert_eq!(
            arguments(input.map(OsString::from), "/original cwd".into()),
            [
                "--window",
                "--graphical-launch",
                "--graphical-cwd",
                "/original cwd",
                "file with spaces",
                "-psn_keep"
            ]
            .map(OsString::from)
        );
        assert_eq!(
            arguments(["notes.txt".into()], "/original cwd".into()),
            [
                "--window",
                "--graphical-launch",
                "--graphical-cwd",
                "/original cwd",
                "notes.txt"
            ]
            .map(OsString::from)
        );
    }

    #[test]
    fn original_directory_and_literal_arguments_keep_native_bytes() {
        let original = std::env::temp_dir().join("outside home");
        let parsed = runyte::launch::LaunchArguments::parse_from(arguments(
            ["-psn_0_1", "--", "relative.txt", "-literal", "+literal"].map(Into::into),
            original.clone().into_os_string(),
        ))
        .unwrap();
        assert_eq!(parsed.graphical_directory, Some(original));
        assert_eq!(
            parsed
                .targets
                .iter()
                .map(|target| target.path.as_os_str())
                .collect::<Vec<_>>(),
            ["relative.txt", "-literal", "+literal"].map(std::ffi::OsStr::new)
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let file = OsString::from_vec(b"raw-\xff.txt".to_vec());
            let args = arguments([file.clone()], "/original".into());
            assert_eq!(args.last(), Some(&file));
        }
    }

    #[test]
    fn windows_launcher_prefers_the_build_name_and_accepts_the_packaged_name() {
        let directory = tempfile::tempdir().unwrap();
        let error = windows_editor(directory.path()).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        assert!(error.to_string().contains("runyte-desktop.exe"), "{error}");
        let packaged = directory.path().join("runyte.exe");
        std::fs::write(&packaged, b"").unwrap();
        assert_eq!(windows_editor(directory.path()).unwrap(), packaged);
        // In a build directory `runyte.exe` is the terminal edition.
        let built = directory.path().join("runyte-desktop.exe");
        std::fs::write(&built, b"").unwrap();
        assert_eq!(windows_editor(directory.path()).unwrap(), built);
    }

    // A colon-separated search path is a Unix one.
    #[cfg(unix)]
    #[test]
    fn path_preserves_user_priority_and_adds_missing_package_managers() {
        assert_eq!(
            search_path(Some("/custom/bin:/usr/bin".as_ref())),
            "/custom/bin:/usr/bin:/opt/homebrew/bin:/usr/local/bin"
        );
        assert_eq!(
            search_path(Some(
                "/opt/homebrew/bin:/usr/bin:/bin:/usr/local/bin".as_ref()
            )),
            "/opt/homebrew/bin:/usr/bin:/bin:/usr/local/bin"
        );
        for missing in [None, Some("".as_ref())] {
            assert_eq!(
                search_path(missing),
                "/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin"
            );
        }
    }

    // The login environment is read on Unix only.
    #[cfg(unix)]
    #[test]
    fn editor_environment_keeps_every_variable_and_one_path() {
        let environment = editor_environment(vec![
            ("HOME".into(), "/home".into()),
            ("PATH".into(), "/profile/bin:/usr/bin".into()),
            ("EMPTY".into(), OsString::new()),
        ]);
        assert_eq!(
            environment,
            [
                ("HOME", "/home"),
                ("EMPTY", ""),
                (
                    "PATH",
                    "/profile/bin:/usr/bin:/opt/homebrew/bin:/usr/local/bin"
                ),
            ]
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        );
        assert_eq!(
            editor_environment(Vec::new()),
            [(
                OsString::from("PATH"),
                OsString::from("/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin")
            )]
        );
    }
}
