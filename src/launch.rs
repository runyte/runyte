// SPDX-License-Identifier: MPL-2.0

//! Owned command-line launch targets.
//!
//! This module deliberately knows nothing about Crossterm or editor panes. It
//! turns operating-system arguments into file identities and one-based text
//! positions before the terminal is entered.

use std::{
    ffi::OsString,
    num::NonZeroUsize,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LaunchMode {
    #[default]
    Standalone,
    Serve,
    Persistent,
    Wait,
    ListSessions,
    ListContext,
    StopAllSessions,
    CleanSessions,
    RenameSession,
    RestartSession,
    StopSession,
}

/// A one-based source position requested on the command line.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LaunchPosition {
    pub line: NonZeroUsize,
    pub column: Option<NonZeroUsize>,
}

/// A file requested at process launch, optionally with an initial caret.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchTarget {
    pub path: PathBuf,
    pub position: Option<LaunchPosition>,
}

impl LaunchTarget {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            position: None,
        }
    }

    pub fn at(path: impl Into<PathBuf>, position: LaunchPosition) -> Self {
        Self {
            path: path.into(),
            position: Some(position),
        }
    }
}

/// All process-launch arguments after syntactic validation.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LaunchArguments {
    pub targets: Vec<LaunchTarget>,
    pub config: Option<PathBuf>,
    /// A directory the user explicitly wants to make and use as a workspace.
    pub init: Option<PathBuf>,
    pub cwd_file: Option<PathBuf>,
    pub workspace_selector: Option<PathBuf>,
    pub workspace_name: Option<String>,
    /// The workspace this process serves, when the caller has already resolved
    /// it. Discovery and its non-Git prompt are skipped in favour of this.
    pub project_root: Option<PathBuf>,
    /// Editor mode: no workspace, Git, language servers, MCP, plugins or
    /// terminals. Set by `--editor`, or by running the binary as `runed`.
    pub editor: bool,
    /// Experimental native window frontend.
    pub window: bool,
    /// Bundled graphical launcher: configured mode and first-target workspace.
    pub graphical_launch: bool,
    /// Original launcher cwd, before the macOS bundle changes to account home.
    pub graphical_directory: Option<PathBuf>,
    pub help: bool,
    pub version: bool,
    pub json: bool,
    pub mode: LaunchMode,
    /// Whether the command line, rather than configuration, selected a mode.
    pub mode_explicit: bool,
    /// Explicit permission for a lifecycle command to discard protected host
    /// state, including live terminal children.
    pub force: bool,
    /// Include the owner-wide host inventory instead of limiting a lifecycle
    /// operation to the registries selected by this process's environment.
    pub include_hidden: bool,
    /// Marks the `--serve` child created by Runyte itself. Unlike a foreground
    /// host, that child is intentionally independent of its launching process.
    /// This is an internal transport between bundled processes, not a public
    /// session mode.
    pub detached_host: bool,
    /// How many times `-v` was given. Zero leaves the default warning level;
    /// each repetition raises it, and [`crate::log::Level::from_verbosity`]
    /// caps the result at trace.
    pub verbosity: u8,
    /// An explicit diagnostic log destination. Failing to honour it is a
    /// startup error: silently choosing another file would make the requested
    /// capture misleading.
    pub log: Option<PathBuf>,
}

/// What an ide launch hands to the process that replaces it when the editor
/// moves to another workspace. Its paths no longer depend on the launch
/// directory, because the replacement starts in the destination.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RelaunchOptions {
    pub window: bool,
    config: Option<PathBuf>,
    cwd_file: Option<PathBuf>,
    log: Option<PathBuf>,
    verbosity: u8,
}

impl RelaunchOptions {
    /// Arguments that open an explorer on `directory` in the workspace `root`.
    pub fn arguments(&self, root: &Path, directory: &Path) -> Vec<OsString> {
        let mut arguments = vec![OsString::from("--ide")];
        if self.window {
            arguments.push("--window".into());
        }
        arguments.extend(["--project-root".into(), root.into()]);
        for (flag, value) in [
            ("--config", &self.config),
            ("--cwd-file", &self.cwd_file),
            ("--log", &self.log),
        ] {
            if let Some(value) = value {
                arguments.extend([flag.into(), value.into()]);
            }
        }
        arguments.extend((0..self.verbosity).map(|_| OsString::from("--verbose")));
        arguments.push(directory.into());
        arguments
    }
}

impl LaunchArguments {
    pub fn relaunch_options(&self, launch_directory: &Path) -> RelaunchOptions {
        let absolute =
            |path: &Option<PathBuf>| path.as_ref().map(|path| launch_directory.join(path));
        RelaunchOptions {
            window: self.window,
            config: absolute(&self.config),
            cwd_file: absolute(&self.cwd_file),
            log: absolute(&self.log),
            verbosity: self.verbosity,
        }
    }

    /// Whether this invocation asked for logging different from the default.
    ///
    /// An attachment cannot reconfigure a running host's logger, so the
    /// attaching command reports the retention rather than appearing to have
    /// applied these.
    pub const fn requests_logging(&self) -> bool {
        self.verbosity > 0 || self.log.is_some()
    }

    pub fn parse() -> Result<Self> {
        let mut arguments = std::env::args_os();
        arguments.next();
        if started_as_runed() {
            Self::parse_as_runed(arguments)
        } else {
            Self::parse_from(arguments)
        }
    }

    /// Parses the arguments of a process started as `runed`, which is always
    /// editor mode. It exists so `EDITOR` and `SUDO_EDITOR` can name editor
    /// mode in one word, whatever the configured default is, so every option
    /// that would select another mode or a workspace is refused rather than
    /// quietly obeyed.
    pub fn parse_as_runed(arguments: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut parsed = Self::parse_from(arguments)?;
        if parsed.help || parsed.version {
            return Ok(parsed);
        }
        ensure!(
            parsed.mode == LaunchMode::Standalone
                && (parsed.editor || !parsed.mode_explicit)
                && parsed.init.is_none()
                && parsed.project_root.is_none(),
            "runed always runs in editor mode; use runyte for other modes and session commands"
        );
        parsed.editor = true;
        parsed.mode_explicit = true;
        Ok(parsed)
    }

    /// Parses `runyte [OPTIONS] [+LINE[:COLUMN] FILE]... [-- FILE...]`.
    ///
    /// A target marker belongs only to the immediately following file. After
    /// `--`, every argument is a literal path, including names beginning with
    /// `-` or `+`.
    pub fn parse_from(arguments: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut parsed = Self::default();
        let mut arguments = arguments.into_iter();
        let mut pending_position = None;
        let mut literal_paths = false;
        let mut mode_explicit = false;

        while let Some(argument) = arguments.next() {
            if literal_paths {
                parsed.targets.push(LaunchTarget {
                    path: PathBuf::from(argument),
                    position: None,
                });
                continue;
            }

            if argument == "--" {
                ensure!(
                    pending_position.is_none(),
                    "a +LINE[:COLUMN] target must be followed immediately by a file before --"
                );
                literal_paths = true;
                continue;
            }

            let display = argument.to_string_lossy();
            let is_option = display.starts_with('-');
            if is_option {
                ensure!(
                    pending_position.is_none(),
                    "a +LINE[:COLUMN] target must be followed immediately by a file, not an option"
                );
            }

            if let Some(path) = argument
                .to_str()
                .and_then(|value| value.strip_prefix("--cwd-file="))
            {
                ensure!(!path.is_empty(), "--cwd-file requires a path");
                parsed.cwd_file = Some(PathBuf::from(path));
                continue;
            }
            match display.as_ref() {
                "-h" | "--help" => parsed.help = true,
                "-V" | "--version" => parsed.version = true,
                // Editor and ide mode are both one standalone process; only
                // the editor flag says that process has no workspace.
                "--window" => parsed.window = true,
                "--graphical-launch" => parsed.graphical_launch = true,
                "--graphical-cwd" => {
                    parsed.graphical_directory = Some(PathBuf::from(
                        arguments
                            .next()
                            .context("--graphical-cwd requires a directory")?,
                    ))
                }
                "--editor" => {
                    set_mode(&mut parsed.mode, &mut mode_explicit, LaunchMode::Standalone)?;
                    parsed.editor = true;
                }
                "--ide" => set_mode(&mut parsed.mode, &mut mode_explicit, LaunchMode::Standalone)?,
                "--serve" => set_mode(&mut parsed.mode, &mut mode_explicit, LaunchMode::Serve)?,
                // A bare `-a` attaches to the workspace found from the
                // current directory. A trailing selector names one outright,
                // in the same grammar `:session-attach` already accepts, so
                // attaching from anywhere is one launch
                // rather than a launch followed by an editor switch.
                "-a" | "--mux" => {
                    set_mode(&mut parsed.mode, &mut mode_explicit, LaunchMode::Persistent)?
                }
                "--context-list" => set_mode(
                    &mut parsed.mode,
                    &mut mode_explicit,
                    LaunchMode::ListContext,
                )?,
                "--json" => {
                    ensure!(!parsed.json, "--json may only be specified once");
                    parsed.json = true;
                }
                "--wait" => set_mode(&mut parsed.mode, &mut mode_explicit, LaunchMode::Wait)?,
                "-l" | "--session-list" => set_mode(
                    &mut parsed.mode,
                    &mut mode_explicit,
                    LaunchMode::ListSessions,
                )?,
                "--session-stop-all" => set_mode(
                    &mut parsed.mode,
                    &mut mode_explicit,
                    LaunchMode::StopAllSessions,
                )?,
                "--session-clean" => set_mode(
                    &mut parsed.mode,
                    &mut mode_explicit,
                    LaunchMode::CleanSessions,
                )?,
                "--session-rename" => {
                    set_mode(
                        &mut parsed.mode,
                        &mut mode_explicit,
                        LaunchMode::RenameSession,
                    )?;
                    parsed.workspace_selector = Some(PathBuf::from(arguments.next().context(
                        "--session-rename requires a workspace ID, name, or directory",
                    )?));
                    parsed.workspace_name = Some(utf8_option_value(
                        arguments.next(),
                        "--session-rename requires a UTF-8 new name",
                    )?);
                }
                "--session-restart" => set_mode(
                    &mut parsed.mode,
                    &mut mode_explicit,
                    LaunchMode::RestartSession,
                )?,
                "-s" | "--session-stop" => set_mode(
                    &mut parsed.mode,
                    &mut mode_explicit,
                    LaunchMode::StopSession,
                )?,
                "-f" | "--force" => parsed.force = true,
                "--include-hidden" => parsed.include_hidden = true,
                "--detached-host" => parsed.detached_host = true,
                // `-vv` and `-vvv` are how repetition is normally written, so
                // the one clustered short option Runyte accepts is this one.
                "--verbose" => parsed.verbosity = parsed.verbosity.saturating_add(1),
                value
                    if value.len() > 1
                        && value.starts_with('-')
                        && value[1..].bytes().all(|byte| byte == b'v') =>
                {
                    parsed.verbosity = parsed
                        .verbosity
                        .saturating_add(u8::try_from(value.len() - 1).unwrap_or(u8::MAX));
                }
                "--log" => {
                    let path = arguments
                        .next()
                        .map(PathBuf::from)
                        .context("--log requires a path")?;
                    ensure!(!path.as_os_str().is_empty(), "--log requires a path");
                    parsed.log = Some(path);
                }
                "-c" | "--config" => {
                    parsed.config = Some(
                        arguments
                            .next()
                            .map(PathBuf::from)
                            .context("--config requires a path")?,
                    );
                }
                "--init" => {
                    let directory = arguments
                        .next()
                        .map(PathBuf::from)
                        .context("--init requires a directory")?;
                    ensure!(
                        !directory.as_os_str().is_empty(),
                        "--init requires a directory"
                    );
                    parsed.init = Some(directory);
                }
                "--cwd-file" => {
                    parsed.cwd_file = Some(
                        arguments
                            .next()
                            .map(PathBuf::from)
                            .context("--cwd-file requires a path")?,
                    );
                }
                "--project-root" => {
                    let root = arguments
                        .next()
                        .map(PathBuf::from)
                        .context("--project-root requires a path")?;
                    ensure!(
                        !root.as_os_str().is_empty(),
                        "--project-root requires a path"
                    );
                    parsed.project_root = Some(root);
                }
                value if value.starts_with("--cwd-file=") => {
                    bail!("--cwd-file=PATH requires a UTF-8 path; use --cwd-file PATH instead")
                }
                "-" => bail!(
                    "stdin input is not supported yet because Crossterm owns stdin; use a file path, or use -- - to open a file literally named '-'"
                ),
                value if value.starts_with('-') => bail!("unknown option: {value}"),
                value if value.starts_with('+') => {
                    ensure!(
                        pending_position.is_none(),
                        "consecutive +LINE[:COLUMN] targets are not allowed; each target must be followed immediately by a file"
                    );
                    pending_position = Some(parse_position(value)?);
                }
                _ => parsed.targets.push(LaunchTarget {
                    path: PathBuf::from(argument),
                    position: pending_position.take(),
                }),
            }
        }

        ensure!(
            pending_position.is_none(),
            "a trailing +LINE[:COLUMN] target requires a file"
        );
        ensure!(
            !parsed.force
                || matches!(
                    parsed.mode,
                    LaunchMode::RestartSession
                        | LaunchMode::StopSession
                        | LaunchMode::StopAllSessions
                ),
            "--force is available only with --session-stop, --session-stop-all, or --session-restart"
        );
        ensure!(
            !parsed.include_hidden
                || matches!(
                    parsed.mode,
                    LaunchMode::ListSessions
                        | LaunchMode::StopAllSessions
                        | LaunchMode::ListContext
                ),
            "--include-hidden is available only with --session-list, --session-stop-all, or --context-list"
        );
        ensure!(
            !parsed.json
                || matches!(
                    parsed.mode,
                    LaunchMode::ListSessions | LaunchMode::ListContext
                ),
            "--json is available only with --session-list or --context-list"
        );
        ensure!(
            parsed.mode != LaunchMode::ListContext || parsed.json || parsed.help,
            "--context-list requires --json"
        );
        ensure!(
            parsed.mode != LaunchMode::ListContext
                || (parsed.init.is_none()
                    && parsed.project_root.is_none()
                    && parsed.config.is_none()
                    && !parsed.requests_logging()),
            "--context-list does not accept configuration, project, initialization, or logging options"
        );
        ensure!(
            !parsed.detached_host || parsed.mode == LaunchMode::Serve,
            "--detached-host is available only with --serve"
        );
        ensure!(
            parsed.init.is_none() || parsed.project_root.is_none(),
            "--init cannot be combined with --project-root"
        );
        ensure!(
            !parsed.editor || (parsed.init.is_none() && parsed.project_root.is_none()),
            "--editor opens no workspace, so it cannot be combined with --init or --project-root"
        );
        ensure!(
            parsed.init.is_none() || parsed.targets.is_empty(),
            "--init does not accept file targets"
        );
        ensure!(
            parsed.init.is_none() || !mode_explicit,
            "--init only creates a workspace and opens nothing, so it takes no mode option"
        );
        ensure!(
            parsed.mode != LaunchMode::Wait || !parsed.targets.is_empty(),
            "--wait requires at least one file"
        );
        ensure!(
            parsed.mode != LaunchMode::Wait
                || parsed
                    .targets
                    .iter()
                    .all(|target| target.position.is_none()),
            "--wait does not accept +LINE[:COLUMN] positions"
        );
        ensure!(
            !parsed.graphical_launch || parsed.window,
            "--graphical-launch requires --window"
        );
        ensure!(
            parsed
                .graphical_directory
                .as_ref()
                .is_none_or(|directory| parsed.graphical_launch
                    && directory.is_absolute()
                    && crate::native_path::encode_path(directory).len()
                        <= crate::protocol::MAX_PATH_BYTES
                    && !directory.as_os_str().as_encoded_bytes().contains(&0)),
            "--graphical-cwd requires an absolute directory and --graphical-launch"
        );
        if matches!(
            parsed.mode,
            LaunchMode::Persistent | LaunchMode::RestartSession | LaunchMode::StopSession
        ) && !(parsed.graphical_launch && parsed.mode == LaunchMode::Persistent)
        {
            ensure!(
                parsed.targets.len() <= 1,
                "this workspace mode accepts at most one workspace ID, name, or directory"
            );
            if let Some(target) = parsed.targets.pop() {
                ensure!(
                    target.position.is_none(),
                    "workspace selectors do not accept a +LINE[:COLUMN] position"
                );
                parsed.workspace_selector = Some(target.path);
            }
        }
        ensure!(
            !matches!(
                parsed.mode,
                LaunchMode::ListSessions
                    | LaunchMode::ListContext
                    | LaunchMode::StopAllSessions
                    | LaunchMode::CleanSessions
                    | LaunchMode::RenameSession
            ) || parsed.targets.is_empty(),
            "this session-management mode does not accept file targets"
        );
        ensure!(
            parsed.workspace_selector.is_none() || parsed.init.is_none(),
            "a workspace selector cannot be combined with --init"
        );
        ensure!(
            parsed.workspace_selector.is_none() || parsed.project_root.is_none(),
            "a workspace selector cannot be combined with --project-root"
        );
        parsed.mode_explicit = mode_explicit;
        Ok(parsed)
    }
}

/// Whether this process was started under the name `runed`.
pub fn started_as_runed() -> bool {
    std::env::args_os()
        .next()
        .is_some_and(|program| is_runed(std::path::Path::new(&program)))
}

/// Whether `program` names the `runed` link to this binary. Only the file
/// stem counts, so `runed.exe` and a path to the link both qualify.
fn is_runed(program: &std::path::Path) -> bool {
    program.file_stem().is_some_and(|stem| {
        if cfg!(windows) {
            stem.eq_ignore_ascii_case("runed")
        } else {
            stem == "runed"
        }
    })
}

fn utf8_option_value(value: Option<OsString>, missing: &str) -> Result<String> {
    value
        .ok_or_else(|| anyhow::anyhow!(missing.to_owned()))?
        .into_string()
        .map_err(|_| anyhow::anyhow!(missing.to_owned()))
}

fn set_mode(current: &mut LaunchMode, explicit: &mut bool, requested: LaunchMode) -> Result<()> {
    ensure!(!*explicit, "launch modes are mutually exclusive");
    *current = requested;
    *explicit = true;
    Ok(())
}

fn parse_position(value: &str) -> Result<LaunchPosition> {
    let target = value
        .strip_prefix('+')
        .expect("caller only parses plus-prefixed arguments");
    let mut parts = target.split(':');
    let line = parse_nonzero(parts.next().unwrap_or_default(), "line", value)?;
    let column = parts
        .next()
        .map(|column| parse_nonzero(column, "column", value))
        .transpose()?;
    ensure!(
        parts.next().is_none(),
        "malformed target {value:?}; expected +LINE or +LINE:COLUMN"
    );
    Ok(LaunchPosition { line, column })
}

fn parse_nonzero(value: &str, name: &str, target: &str) -> Result<NonZeroUsize> {
    let number = value.parse::<usize>().with_context(|| {
        format!("malformed target {target:?}; {name} must be a positive integer")
    })?;
    NonZeroUsize::new(number)
        .with_context(|| format!("malformed target {target:?}; {name} must be greater than zero"))
}

/// Account home used by the bundled macOS launcher; inherited HOME is not account evidence.
#[cfg(unix)]
pub fn graphical_home_directory() -> std::io::Result<PathBuf> {
    crate::user_paths::system_home_directory()
        .ok_or_else(|| std::io::Error::other("cannot resolve the account home directory"))
}

#[cfg(test)]
mod tests {
    use super::{LaunchArguments, LaunchMode, LaunchPosition, LaunchTarget, is_runed};
    use std::{
        num::NonZeroUsize,
        path::{Path, PathBuf},
    };

    #[test]
    fn graphical_marker_requires_window_and_preserves_mux_file_positions() {
        assert!(LaunchArguments::parse_from(["--graphical-launch".into()]).is_err());
        let parsed = LaunchArguments::parse_from(
            [
                "--window",
                "--graphical-launch",
                "--mux",
                "+2:3",
                "a.txt",
                "b.txt",
            ]
            .map(Into::into),
        )
        .unwrap();
        for args in [
            vec!["--window", "--graphical-cwd", "/original"],
            vec![
                "--window",
                "--graphical-launch",
                "--graphical-cwd",
                "relative",
            ],
        ] {
            assert!(LaunchArguments::parse_from(args.into_iter().map(Into::into)).is_err());
        }
        let oversized = std::env::temp_dir().join("x".repeat(crate::protocol::MAX_PATH_BYTES + 1));
        assert!(
            LaunchArguments::parse_from([
                "--window".into(),
                "--graphical-launch".into(),
                "--graphical-cwd".into(),
                oversized.into_os_string()
            ])
            .is_err()
        );
        assert!(parsed.graphical_launch);
        assert_eq!(parsed.mode, LaunchMode::Persistent);
        assert!(parsed.workspace_selector.is_none());
        assert_eq!(parsed.targets.len(), 2);
        assert_eq!(parsed.targets[0].position, Some(position(2, Some(3))));
    }

    fn position(line: usize, column: Option<usize>) -> LaunchPosition {
        LaunchPosition {
            line: NonZeroUsize::new(line).unwrap(),
            column: column.map(|column| NonZeroUsize::new(column).unwrap()),
        }
    }

    #[test]
    fn context_discovery_requires_json_and_explicit_environment_expansion() {
        let parsed = LaunchArguments::parse_from([
            "--context-list".into(),
            "--json".into(),
            "--include-hidden".into(),
        ])
        .unwrap();
        assert_eq!(parsed.mode, LaunchMode::ListContext);
        assert!(parsed.json && parsed.include_hidden && parsed.mode_explicit);
        for args in [
            vec!["--context-list"],
            vec!["--json"],
            vec!["--context-list", "--json", "file"],
            vec!["--context-list", "--json", "--ide"],
            vec!["--context-list", "--json", "--json"],
            vec!["--context-list", "--json", "--config", "unused.yaml"],
            vec!["--context-list", "--json", "--project-root", "/tmp"],
            vec!["--context-list", "--json", "--log", "/tmp/unused.log"],
        ] {
            assert!(LaunchArguments::parse_from(args.into_iter().map(Into::into)).is_err());
        }
        assert!(
            LaunchArguments::parse_from(["--context-list".into(), "--help".into()])
                .unwrap()
                .help
        );
        let literal = LaunchArguments::parse_from(["--".into(), "--context-list".into()]).unwrap();
        assert_eq!(literal.mode, LaunchMode::Standalone);
        assert_eq!(literal.targets[0].path, PathBuf::from("--context-list"));
    }

    #[test]
    fn parses_multiple_files_positions_and_spaces() {
        let arguments = LaunchArguments::parse_from([
            "+2:3".into(),
            "a file.rs".into(),
            "plain.md".into(),
            "+8".into(),
            "last.py".into(),
        ])
        .unwrap();

        assert_eq!(
            arguments.targets,
            vec![
                LaunchTarget::at("a file.rs", position(2, Some(3))),
                LaunchTarget::new("plain.md"),
                LaunchTarget::at("last.py", position(8, None)),
            ]
        );
    }

    #[test]
    fn double_dash_makes_plus_dash_and_stdin_names_literal() {
        let arguments = LaunchArguments::parse_from([
            "ordinary".into(),
            "--".into(),
            "+12".into(),
            "-option".into(),
            "-".into(),
        ])
        .unwrap();

        assert_eq!(
            arguments
                .targets
                .into_iter()
                .map(|target| target.path)
                .collect::<Vec<_>>(),
            ["ordinary", "+12", "-option", "-"]
                .map(PathBuf::from)
                .to_vec()
        );
    }

    #[test]
    fn rejects_malformed_consecutive_and_trailing_targets() {
        for arguments in [
            vec!["+0"],
            vec!["+1:0"],
            vec!["+x"],
            vec!["+1:2:3"],
            vec!["+1", "+2", "file"],
            vec!["+1"],
            vec!["+1", "--", "file"],
        ] {
            assert!(
                LaunchArguments::parse_from(arguments.into_iter().map(OsString::from)).is_err()
            );
        }
    }

    #[test]
    fn lone_dash_explains_the_stdin_boundary() {
        let error = LaunchArguments::parse_from(["-".into()]).unwrap_err();
        assert!(error.to_string().contains("Crossterm owns stdin"));
        assert!(error.to_string().contains("-- -"));
    }

    #[test]
    fn workspace_modes_are_explicit_and_mutually_exclusive() {
        assert_eq!(
            LaunchArguments::parse_from(["--serve".into()])
                .unwrap()
                .mode,
            LaunchMode::Serve
        );
        for spelling in ["--mux", "-a"] {
            assert_eq!(
                LaunchArguments::parse_from([spelling.into()]).unwrap().mode,
                LaunchMode::Persistent
            );
        }
        assert_eq!(
            LaunchArguments::parse_from(["--wait".into(), "note.txt".into()])
                .unwrap()
                .mode,
            LaunchMode::Wait
        );
        assert!(LaunchArguments::parse_from(["--wait".into()]).is_err());
        assert!(LaunchArguments::parse_from(["--serve".into(), "--mux".into()]).is_err());
        // Attachment is spelled as the mode it selects. The colon command's
        // name is not a second spelling of it on the command line.
        assert!(LaunchArguments::parse_from(["--session-attach".into()]).is_err());
    }

    #[test]
    fn persistent_mode_takes_a_workspace_selector() {
        for spelling in ["--mux", "-a"] {
            let selected = LaunchArguments::parse_from([spelling.into(), "a1b2c3".into()]).unwrap();
            assert_eq!(selected.mode, LaunchMode::Persistent);
            assert_eq!(selected.workspace_selector, Some(PathBuf::from("a1b2c3")));
            assert!(selected.targets.is_empty());

            let bare = LaunchArguments::parse_from([spelling.into()]).unwrap();
            assert_eq!(bare.mode, LaunchMode::Persistent);
            assert_eq!(bare.workspace_selector, None);
        }

        let by_directory = LaunchArguments::parse_from(["-a".into(), "/work/api".into()]).unwrap();
        assert_eq!(
            by_directory.workspace_selector,
            Some(PathBuf::from("/work/api"))
        );

        // A selector is a workspace, not a file, so it carries no caret and
        // never appears beside a second one.
        assert!(LaunchArguments::parse_from(["-a".into(), "one".into(), "two".into()]).is_err());
        assert!(LaunchArguments::parse_from(["-a".into(), "+3".into(), "api".into()]).is_err());
    }

    #[test]
    fn a_workspace_selector_rejects_the_options_that_resolve_a_project() {
        // Both options answer the question the selector already answered, and
        // --project-root additionally requires the launch directory to sit
        // inside the root it names, which an attachment from elsewhere never
        // does.
        assert!(
            LaunchArguments::parse_from([
                "-a".into(),
                "api".into(),
                "--project-root".into(),
                "/work/api".into(),
            ])
            .is_err()
        );
        assert!(
            LaunchArguments::parse_from([
                "-a".into(),
                "api".into(),
                "--init".into(),
                "/work/new".into(),
            ])
            .is_err()
        );
        assert!(
            LaunchArguments::parse_from([
                "--session-stop".into(),
                "api".into(),
                "--project-root".into(),
                "/work/api".into(),
            ])
            .is_err()
        );
    }

    #[test]
    fn editor_ide_and_mux_select_the_launch_mode() {
        let parse = |arguments: &[&str]| {
            LaunchArguments::parse_from(arguments.iter().map(|argument| (*argument).into()))
        };
        let editor = parse(&["--editor", "/etc/fstab"]).unwrap();
        assert!(editor.editor);
        assert!(editor.mode_explicit);
        assert_eq!(editor.mode, LaunchMode::Standalone);
        assert_eq!(editor.targets, [LaunchTarget::new("/etc/fstab")]);

        let ide = parse(&["--ide", "note.txt"]).unwrap();
        assert!(!ide.editor);
        assert!(ide.mode_explicit);
        assert_eq!(ide.mode, LaunchMode::Standalone);

        for spelling in ["--mux", "-a"] {
            let mux = parse(&[spelling]).unwrap();
            assert!(!mux.editor);
            assert_eq!(mux.mode, LaunchMode::Persistent);
        }

        let default = parse(&["note.txt"]).unwrap();
        assert!(!default.editor);
        assert!(!default.mode_explicit);

        for pair in [
            ["--editor", "--ide"],
            ["--editor", "--mux"],
            ["--ide", "--mux"],
            ["--editor", "--wait"],
            ["--editor", "--serve"],
            ["--editor", "--session-list"],
        ] {
            assert!(parse(&pair).is_err(), "{pair:?}");
        }
        assert!(parse(&["--editor", "--init", "/work/new"]).is_err());
        assert!(parse(&["--editor", "--project-root", "/work"]).is_err());
        for removed in ["--plain", "--standalone", "--persistent"] {
            let error = parse(&[removed]).unwrap_err();
            assert!(error.to_string().contains("unknown option"), "{removed}");
        }
    }

    #[test]
    fn runed_is_always_editor_mode() {
        let parse = |arguments: &[&str]| {
            LaunchArguments::parse_as_runed(arguments.iter().map(|argument| (*argument).into()))
        };
        for arguments in [&["/etc/fstab"][..], &[][..], &["--editor", "note.txt"][..]] {
            let parsed = parse(arguments).unwrap();
            assert!(parsed.editor, "{arguments:?}");
            assert!(
                parsed.mode_explicit,
                "the configured mode cannot override runed"
            );
            assert_eq!(parsed.mode, LaunchMode::Standalone);
        }
        assert!(parse(&["--log", "/tmp/editor.log", "x"]).unwrap().editor);
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["--version"]).unwrap().version);
        for arguments in [
            &["--ide", "note.txt"][..],
            &["--mux"][..],
            &["-a", "project"][..],
            &["--wait", "note.txt"][..],
            &["--serve"][..],
            &["--session-list"][..],
            &["--init", "/work/new"][..],
            &["--project-root", "/work", "note.txt"][..],
        ] {
            let error = parse(arguments).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("runed always runs in editor mode"),
                "{arguments:?}: {error}"
            );
        }
    }

    #[test]
    fn runed_is_recognized_by_its_file_stem() {
        assert!(is_runed(Path::new("runed")));
        assert!(is_runed(Path::new("/usr/local/bin/runed")));
        assert!(is_runed(Path::new("runed.exe")));
        assert!(!is_runed(Path::new("runyte")));
        assert!(!is_runed(Path::new("/opt/runed/runyte")));
        assert!(!is_runed(Path::new("runed-old")));
    }

    #[test]
    fn init_is_long_only_and_rejects_ambiguous_launches() {
        let parsed = LaunchArguments::parse_from(["--init".into(), "/work/new".into()]).unwrap();
        assert_eq!(parsed.init, Some(PathBuf::from("/work/new")));
        assert_eq!(parsed.mode, LaunchMode::Standalone);
        assert!(LaunchArguments::parse_from(["-i".into(), "/work/new".into()]).is_err());

        assert!(LaunchArguments::parse_from(["--init".into()]).is_err());
        assert!(LaunchArguments::parse_from(["--init".into(), "".into()]).is_err());
        for mode in ["--mux", "--serve", "--ide", "--editor", "--wait"] {
            assert!(
                LaunchArguments::parse_from([mode.into(), "--init".into(), "/work/new".into(),])
                    .is_err(),
                "{mode}"
            );
        }
        assert!(
            LaunchArguments::parse_from(["--init".into(), "/work/new".into(), "note.txt".into(),])
                .is_err()
        );
        assert!(
            LaunchArguments::parse_from([
                "--session-list".into(),
                "--init".into(),
                "/work/new".into(),
            ])
            .is_err()
        );
        assert!(
            LaunchArguments::parse_from([
                "--init".into(),
                "/work/new".into(),
                "--project-root".into(),
                "/work/new".into(),
            ])
            .is_err()
        );
    }

    #[test]
    fn session_listing_takes_json_alone_among_session_modes() {
        for spelling in ["--session-list", "-l"] {
            let parse = |extra: &[&str]| {
                LaunchArguments::parse_from(
                    std::iter::once(spelling)
                        .chain(extra.iter().copied())
                        .map(Into::into),
                )
            };
            assert!(!parse(&[]).unwrap().json);
            let parsed = parse(&["--json", "--include-hidden", "--config", "some.yaml"]).unwrap();
            assert_eq!(parsed.mode, LaunchMode::ListSessions);
            assert!(parsed.json && parsed.include_hidden);
            assert!(parse(&["--json", "--json"]).is_err());
            assert!(parse(&["--json", "file"]).is_err());
        }
        for mode in ["--session-stop-all", "--session-clean", "--mux", "--ide"] {
            let error = LaunchArguments::parse_from([mode.into(), "--json".into()]).unwrap_err();
            assert!(error.to_string().contains("--session-list"), "{error}");
        }
    }

    #[test]
    fn session_modes_accept_their_canonical_and_short_spellings() {
        for spelling in ["--session-list", "-l"] {
            assert_eq!(
                LaunchArguments::parse_from([spelling.into()]).unwrap().mode,
                LaunchMode::ListSessions
            );
        }

        assert_eq!(
            LaunchArguments::parse_from(["--session-stop-all".into()])
                .unwrap()
                .mode,
            LaunchMode::StopAllSessions
        );
        assert_eq!(
            LaunchArguments::parse_from(["--session-clean".into()])
                .unwrap()
                .mode,
            LaunchMode::CleanSessions
        );

        for spelling in ["--session-stop", "-s"] {
            assert_eq!(
                LaunchArguments::parse_from([spelling.into()]).unwrap().mode,
                LaunchMode::StopSession
            );
        }

        assert_eq!(
            LaunchArguments::parse_from(["--session-restart".into()])
                .unwrap()
                .mode,
            LaunchMode::RestartSession
        );

        let renamed =
            LaunchArguments::parse_from(["--session-rename".into(), "a1b2c3".into(), "API".into()])
                .unwrap();
        assert_eq!(renamed.mode, LaunchMode::RenameSession);
        assert_eq!(renamed.workspace_selector, Some(PathBuf::from("a1b2c3")));
        assert_eq!(renamed.workspace_name.as_deref(), Some("API"));

        for spelling in ["--force", "-f"] {
            let forced =
                LaunchArguments::parse_from(["--session-stop".into(), spelling.into()]).unwrap();
            assert!(forced.force);
        }
    }

    #[test]
    fn superseded_workspace_and_host_spellings_are_unknown_options() {
        for spelling in [
            "-i",
            "--session-start",
            "--session-clear-all",
            "--all-namespaces",
            "--attach",
            "--workspace-list",
            "--wls",
            "--workspace-stop",
            "--wst",
            "--workspace-stop-all",
            "--workspace-clear-all",
            "--workspace-restart",
            "--workspace-name",
            "--workspace-rename",
            "--workspace-attach",
            "--list-workspaces",
            "--shutdown-workspace",
            "--restart-workspace",
            "--name-workspace",
            "--rename-workspace",
            "--list-hosts",
            "--shutdown-host",
            "--restart-host",
            "--name-host",
            "--rename-host",
        ] {
            let error = LaunchArguments::parse_from([spelling.into()]).unwrap_err();
            assert_eq!(error.to_string(), format!("unknown option: {spelling}"));
        }
    }

    #[test]
    fn a_trailing_workspace_selector_is_not_a_file_target() {
        assert!(
            !LaunchArguments::parse_from(Vec::<OsString>::new())
                .unwrap()
                .mode_explicit
        );
        assert!(
            LaunchArguments::parse_from(["--ide".into()])
                .unwrap()
                .mode_explicit
        );

        for mode in ["--session-restart", "--session-stop", "-s", "--mux", "-a"] {
            let selected = LaunchArguments::parse_from([mode.into(), "/work/api".into()]).unwrap();
            assert_eq!(
                selected.workspace_selector,
                Some(PathBuf::from("/work/api"))
            );
            assert!(selected.targets.is_empty());
        }
    }

    #[test]
    fn rejects_malformed_session_management_arguments() {
        assert!(
            LaunchArguments::parse_from(["--session-rename".into(), "workspace".into()]).is_err()
        );
        assert!(
            LaunchArguments::parse_from(["--session-stop".into(), "one".into(), "two".into(),])
                .is_err()
        );
        assert!(LaunchArguments::parse_from(["--mux".into(), "one".into(), "two".into()]).is_err());
        assert!(LaunchArguments::parse_from(["--session-list".into(), "file".into()]).is_err());
        assert!(
            LaunchArguments::parse_from(["--session-stop-all".into(), "workspace".into()]).is_err()
        );
        assert!(
            LaunchArguments::parse_from(["--session-clean".into(), "workspace".into()]).is_err()
        );
        assert!(LaunchArguments::parse_from(["--force".into()]).is_err());
        assert!(LaunchArguments::parse_from(["--mux".into(), "--force".into()]).is_err());
    }

    #[test]
    fn logging_options_are_repeatable_and_require_a_destination() {
        assert_eq!(
            LaunchArguments::parse_from(Vec::<OsString>::new())
                .unwrap()
                .verbosity,
            0
        );
        for spelling in ["-v", "--verbose"] {
            let once = LaunchArguments::parse_from([spelling.into()]).unwrap();
            assert_eq!(once.verbosity, 1);
            assert!(once.requests_logging());
        }
        assert_eq!(
            LaunchArguments::parse_from(["-v".into(), "-v".into(), "--verbose".into()])
                .unwrap()
                .verbosity,
            3
        );
        // The clustered spelling is how repetition is normally written.
        for (spelling, expected) in [("-vv", 2), ("-vvv", 3), ("-vvvvv", 5)] {
            assert_eq!(
                LaunchArguments::parse_from([spelling.into()])
                    .unwrap()
                    .verbosity,
                expected
            );
        }
        assert_eq!(
            LaunchArguments::parse_from(["-vv".into(), "-v".into()])
                .unwrap()
                .verbosity,
            3
        );
        // Clustering is limited to this one option; nothing else groups.
        assert!(LaunchArguments::parse_from(["-vf".into()]).is_err());

        let destination =
            LaunchArguments::parse_from(["--log".into(), "/tmp/runyte.log".into()]).unwrap();
        assert_eq!(destination.log, Some(PathBuf::from("/tmp/runyte.log")));
        assert!(destination.requests_logging());
        assert!(
            !LaunchArguments::parse_from(Vec::<OsString>::new())
                .unwrap()
                .requests_logging()
        );

        assert!(LaunchArguments::parse_from(["--log".into()]).is_err());
        assert!(LaunchArguments::parse_from(["--log".into(), "".into()]).is_err());
        // Verbosity is lower case; -V remains the version flag.
        assert!(LaunchArguments::parse_from(["-V".into()]).unwrap().version);
    }

    #[test]
    fn force_is_explicit_and_limited_to_stop_or_restart() {
        for mode in ["--session-stop", "--session-stop-all", "--session-restart"] {
            let parsed = LaunchArguments::parse_from([mode.into(), "--force".into()]).unwrap();
            assert!(parsed.force);
        }
    }

    #[test]
    fn include_hidden_is_explicit_and_limited_to_list_or_stop_all() {
        for mode in ["--session-list", "--session-stop-all"] {
            let parsed =
                LaunchArguments::parse_from([mode.into(), "--include-hidden".into()]).unwrap();
            assert!(parsed.include_hidden);
        }
        for mode in ["--ide", "--serve", "--session-stop"] {
            assert!(LaunchArguments::parse_from([mode.into(), "--include-hidden".into()]).is_err());
        }
    }

    #[test]
    fn detached_host_marker_is_internal_to_serve_mode() {
        let parsed =
            LaunchArguments::parse_from(["--serve".into(), "--detached-host".into()]).unwrap();
        assert!(parsed.detached_host);
        assert!(LaunchArguments::parse_from(["--ide".into(), "--detached-host".into()]).is_err());
    }

    use std::ffi::OsString;

    #[test]
    fn a_workspace_relaunch_keeps_the_launch_options_and_names_the_destination() {
        let original = LaunchArguments::parse_from(
            [
                "--ide",
                "--window",
                "--config",
                "conf/runyte.yaml",
                "--cwd-file",
                "/run/cwd",
                "--log",
                "trace.log",
                "-v",
                "-v",
            ]
            .map(OsString::from),
        )
        .unwrap();
        let options = original.relaunch_options(Path::new("/launch"));

        let replaced = LaunchArguments::parse_from(
            options.arguments(Path::new("/work/other"), Path::new("/work/other/src")),
        )
        .unwrap();

        assert_eq!(replaced.mode, LaunchMode::Standalone);
        assert!(replaced.mode_explicit && replaced.window && !replaced.graphical_launch);
        assert_eq!(
            replaced.project_root.as_deref(),
            Some(Path::new("/work/other"))
        );
        assert_eq!(
            replaced.config.as_deref(),
            Some(Path::new("/launch/conf/runyte.yaml"))
        );
        assert_eq!(replaced.cwd_file.as_deref(), Some(Path::new("/run/cwd")));
        assert_eq!(
            replaced.log.as_deref(),
            Some(Path::new("/launch/trace.log"))
        );
        assert_eq!(replaced.verbosity, 2);
        assert_eq!(replaced.targets.len(), 1);
        assert_eq!(replaced.targets[0].path, Path::new("/work/other/src"));
    }

    #[test]
    fn a_workspace_relaunch_of_a_bare_launch_adds_no_options() {
        let options = LaunchArguments::parse_from(Vec::<OsString>::new())
            .unwrap()
            .relaunch_options(Path::new("/launch"));
        assert_eq!(
            options.arguments(Path::new("/work"), Path::new("/work")),
            ["--ide", "--project-root", "/work", "/work"].map(OsString::from)
        );
    }
}
