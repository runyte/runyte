## Install and run

Runyte comes in two editions:

- terminal edition - runs in your terminal of choice
- desktop edition - runs in its own native window, and can also run in a
  terminal (Linux and macOS)

Both have the same editor, configuration, plugins, and persistent sessions,
and both install a program called `runyte`. The desktop edition adds the
window, which `runyte --window` opens, and can show images and PDFs. If you are
not sure, start with the terminal edition - you can switch later.

<a id="install-and-update-with-curl"></a>

### Install

On Linux or macOS, install or update the terminal edition with one command:

```sh
curl -fsSL https://raw.githubusercontent.com/runyte/runyte/main/install.sh | sh
```

For the desktop edition, add `--desktop`:

```sh
curl -fsSL https://raw.githubusercontent.com/runyte/runyte/main/install.sh | sh -s -- --desktop
```

The script verifies the release checksum and installs `runyte` and `runed` in
`~/.local/bin` without sudo. Add that directory to your `PATH` if it is not
there already. To update, run the same command again. The script keeps the
edition it finds installed.

On Windows, download the x86-64 ZIP from
[GitHub Releases](https://github.com/runyte/runyte/releases) and follow the
[Windows instructions](../../INSTALLATION.md#windows). Read
[Windows support](#windows-support) below for what works differently there.

Then go to a project and start it:

```sh
cd path/to/your/project
runyte
```

[First steps](first-steps.md#first-steps) walks you through the rest.

After an update, save your work and restart Runyte and any persistent
sessions that are still running. A client and a host must be the same Runyte
version to work together.

<a id="manual-download-and-source-installation"></a>
<a id="building-from-a-clone"></a>

#### Other ways to install

The [installation guide](../../INSTALLATION.md) covers every method: the
[install script options](../../INSTALLATION.md#install-script-linux-and-macos),
[release archives](../../INSTALLATION.md#release-archives),
[Cargo](../../INSTALLATION.md#install-with-cargo) (`cargo install runyte --locked`),
the [desktop edition](../../INSTALLATION.md#desktop-edition) including the
macOS disk image, and
[building from source](../../INSTALLATION.md#build-from-source). It also
explains shell setup, updates, and uninstalling.

### Starting Runyte

| Command | What opens |
| --- | --- |
| `runyte` | The read-only about page |
| `runyte .` | The current directory in the explorer |
| `runyte file.txt` | That file |
| `runyte a.md src/main.rs` | Both files; the first is active |
| `runyte +12:4 notes.md` | `notes.md` with the caret on line 12, column 4 |
| `runyte -- +draft.md -notes.md` | Files whose names start with `+` or `-` |
| `runyte --editor /etc/fstab`, `runed /etc/fstab` | That file in the [`editor` run mode](workspaces-and-persistent-sessions.md#editor-mode), with no workspace |
| `runyte --help` | Command-line options |

Runyte starts in `ide` by default. `runyte --mux` starts a persistent
session, and `runed` (or `runyte --editor`) edits a file with no workspace. See [Workspaces and persistent sessions](workspaces-and-persistent-sessions.md#workspaces-and-persistent-sessions).

You can start editing from the first frame, and syntax highlighting appears
when the file has been parsed. A new persistent session starts on the about
page too.

#### Which workspace you get

Where you start Runyte decides the workspace in the `ide` and `mux` run modes:

| Where you start it | What happens |
| --- | --- |
| Inside a project | The project is the workspace. `runyte FILE` opens the file there. |
| A directory that is not in any project | It becomes the workspace, if the file you open is inside it. |
| Your home directory exactly | A home workspace, with its state kept in the per-user state area. |
| A temporary or shared directory, the filesystem root, or with a file elsewhere | `ide` refuses and suggests `runyte --init DIRECTORY`. Use `runed FILE` to edit without a workspace. |

A directory argument to `ide` opens an explorer. To choose a different
workspace, use `cd DIRECTORY && runyte`, or `:cd DIRECTORY` once Runyte is
open. `runyte --mux DIRECTORY` chooses one directly. Quote paths that contain
spaces or shell characters. See
[Finding the workspace](workspaces-and-persistent-sessions.md#starting-a-workspace).

#### Files on the command line

Runyte opens every text file you give it and makes the first one active.

Put `+LINE` or `+LINE:COLUMN` right before a file to place its caret when the
buffer is first shown. Lines and columns start at 1, and columns count Unicode
characters, not bytes: `runyte +12:4 "notes with spaces.md" src/main.rs`. Put
`--` before paths that start with `-` or `+`.

Different spellings of the same path share one buffer. A save-as refuses a
path that another open buffer already owns. Close that buffer first if you
really want to take over the path.

Binary files open the external-program prompt described in
[Opening binary files](files-and-buffers.md#opening-binary-files). Open them one
at a time, so that none is skipped without you noticing.

Reading from standard input (`runyte -`) is not supported yet. Before `--`, a
lone `-` exits with an explanation.

### Graphical launchers

The macOS app and the Linux application-menu entry start Runyte in your home
directory, in the run mode you configured. From there, `:cd` or the explorer's
`Tab c` takes you to a project. In `mux`, closing the window detaches. Launch
again and you're back in the same persistent session. Only one window or
terminal can be attached to a session at a time.

If the launcher receives files in `ide` or `mux`, the first file's directory
chooses the workspace. A directory argument chooses that directory. Editor
mode opens files without a workspace, including new files whose parent
directory doesn't exist yet. Relative paths start from the directory the
launcher was started in. Opening files from the macOS Finder is not supported
yet.

### When startup is refused

When a workspace launch refuses, the message tells you:

- the mode, and whether a flag or the `mode` setting selected it
- the directory it searched
- for `ide`, why that directory was not made a workspace
- commands to open a project, create a workspace, or (in `ide`) edit without
  one

In the native window, a refusal stays on screen until you close the window.
Invalid configuration shows its error with the default appearance settings.
The requested mode does not change, and workspace services do not start. If
the system can't create a window at all, the error can only go to stderr.

### Windows support

Runyte runs natively on x86-64 Windows 11 24H2 or later, inside Windows
Terminal. The rest of this guide applies to Windows too. This section lists
what is missing, what is limited, and what works differently.

See [Windows installation](../../INSTALLATION.md#windows) for release ZIPs,
checksums, the Visual C++ runtime, and source-build prerequisites.

#### Not available on Windows

- The recent-root and worktree shortcuts in the session manager's `Ctrl-o`
  directory chooser. The chooser itself accepts drive paths and backslashes.
- `:session-stop` and `--session-stop` without a workspace. Name the workspace
  by ID, name, or path.
- Git and language servers installed as `.cmd`, `.bat`, or `.ps1` wrappers.
  Only native `.exe` and `.com` executables are used. To run a script-based
  language server, configure its interpreter as the executable and pass the
  script in `args`.
- Working directories whose ordinary Windows spelling is 260 UTF-16 units or
  longer. The workspace, terminals, Git, language servers, `:pipe`, and the
  `:quit-here` destination all refuse them. Opening files at such paths is not
  affected.
- UNC working directories for `cmd.exe` terminals. Use a shell that supports
  them.
- Language-server file URIs for network shares, device paths, and alternate
  data streams.
- Private runtime storage (logs, language-server approvals, the MCP adapter,
  the `:quit-here` handoff) anywhere other than local NTFS.
- Keeping unsaved editor state when the outer console window is closed.
  `Ctrl+C` and `Ctrl+Break` in the outer console ask for an orderly shutdown.
  After a close, Windows may end the process before cleanup finishes.
- Starting a detached persistent host from a job that forbids breakaway.
  `-a` and `--session-restart` report the refusal and leave no new host
  running. A restart checks this before stopping the old host. You can still
  attach to a host that is already running.

#### Not validated

- ARM64 Windows
- MinGW builds
- Windows versions older than 11 24H2
- Outer terminals other than Windows Terminal
- Network shares and long-path filesystem operations
- PowerShell 7 for the `:quit-here` wrapper
- Keyboard layouts or IMEs beyond the automated input cases

When one of these fails, recoverable edits are preserved.

#### Differences from Linux and macOS

| Area | On Windows |
| --- | --- |
| Configuration | Defaults to `%APPDATA%\runyte\config.yaml`. A nonempty `XDG_CONFIG_HOME` takes precedence, and `--config` selects an explicit file. |
| Terminals | Use ConPTY and start `%COMSPEC%`, falling back to `cmd.exe`. Command lines use native Windows quoting. See [Windows terminals](terminals.md#windows-terminals). |
| `:pipe` | Runs Windows PowerShell, not `/bin/sh`. See [Shell pipes](files-and-buffers.md#shell-pipes). |
| `:quit-here` | Needs the PowerShell 5.1 wrapper [runyte.ps1](../../contrib/runyte.ps1). See [change the shell directory on exit](workspaces-and-persistent-sessions.md#change-the-shell-directory-on-exit). |
| Git | Enabled when `git.exe` or `git.com` is found on an absolute `PATH` entry accepted by `PATHEXT`. Without Git, Git commands are disabled with a reason and editing still works. Restart Runyte after installing Git or changing `PATH`. |
| Paste | Windows Terminal keeps `Ctrl-v` for its own paste. Some versions send an empty paste event for an image, and Runyte recognizes it, even in the middle of a multi-key command. If the terminal sends nothing, use `Alt-v`. Bracketed paste arrives as text in every mode, so pasted lines never run editor commands. |
| Saves | Replace existing files with `ReplaceFileW`, which keeps their metadata. Another program opening the file during a save can briefly get a missing-file or sharing error. The `wrote` message means the whole document is on disk. |
| Two hosts for one project | Can run at the same time. The session manager and the session strip show them as separate rows. Selecting one by path or ID is refused as ambiguous, so use its name or pick the row. |
| `:session-clean` | Available inside the editor. On Linux and macOS use `runyte --session-clean`. |
| A bare `runyte` with `mode: mux` | Attaches only to a project it can discover, including the exact home-directory fallback. Otherwise it refuses and creates nothing, as a bare `-a` does. `-a DIRECTORY` makes that directory a workspace. `--init` only creates one. |
| `--serve` | Stops the host when the process that launched it exits. |
| Plugins | Can request the `processes` capability for managed native helper processes. |
| `workspace.state_anchor` | Chooses where retained state lives. See [Windows state anchor](configuration.md#windows-state-anchor). |
| External programs | Programs for binary files open differently. See [Opening binary files on Windows](files-and-buffers.md#opening-binary-files-on-windows). |

<!-- navigation -->
[Contents](README.md) · [Previous: Overview](overview.md) · [Next: First steps](first-steps.md)
