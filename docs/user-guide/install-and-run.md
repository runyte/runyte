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
[Windows instructions](../../INSTALLATION.md#windows), or the
[desktop archive's](../../INSTALLATION.md#windows-release-archive) for the
edition with a window. Read
[Windows support](#windows-support) below for what works differently there.

To put `runyte` on `PATH` and make it the editor that Git and AI agents open,
follow the setup steps for
[Linux](../../INSTALLATION.md#linux-setup),
[macOS](../../INSTALLATION.md#macos-setup) or
[Windows](../../INSTALLATION.md#windows-setup).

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
| `runyte --editor /etc/fstab`, `runed /etc/fstab` | That file in the [`editor` run mode](workspaces-and-persistent-sessions.md#editor-mode), with no workspace |
| `runyte --help` | Command-line options |

Runyte starts in `ide` by default. `runyte --mux` starts a persistent
session, and `runed` (or `runyte --editor`) edits a file with no workspace.
See [Workspaces and persistent sessions](workspaces-and-persistent-sessions.md#workspaces-and-persistent-sessions).

<a id="which-workspace-you-get"></a>

The directory you start Runyte in decides your **workspace**: the project you
are in, or the directory itself if it isn't in a project. To work on another
project, start Runyte there, or type `:cd DIRECTORY` once it is open.
[Finding the workspace](workspaces-and-persistent-sessions.md#finding-the-workspace)
has the details.

### Graphical launchers

The macOS app and the Linux application-menu entry start Runyte in your home
directory, in the run mode you configured. From there, `:cd` or the explorer's
`Tab c` takes you to a project. In `mux`, closing the window detaches. Launch
again and you're back in the same persistent session. Only one window or
terminal can be attached to a session at a time.

### Windows support

Runyte runs natively on x86-64 Windows 11 24H2 or later, inside Windows
Terminal. The rest of this guide applies to Windows too. This section lists
what is missing, what is limited, and what works differently.

See [Windows installation](../../INSTALLATION.md#windows) for release ZIPs,
checksums, the Visual C++ runtime, and source-build prerequisites.

#### Not available on Windows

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
| `EDITOR` and `VISUAL` | Set them as persistent user variables, and restart a running persistent session after changing them. `--wait` is not added to a plain `runyte` value. See [Windows setup](../../INSTALLATION.md#windows-setup). |
| `:pipe` | Runs Windows PowerShell, not `/bin/sh`. See [Shell pipes](files-and-buffers.md#shell-pipes). |
| `:quit-here` | Needs the PowerShell 5.1 wrapper [runyte.ps1](../../contrib/runyte.ps1). See [change the shell directory on exit](workspaces-and-persistent-sessions.md#change-the-shell-directory-on-exit). |
| Git | Enabled when `git.exe` or `git.com` is found on an absolute `PATH` entry accepted by `PATHEXT`. Without Git, Git commands are disabled with a reason and editing still works. Restart Runyte after installing Git or changing `PATH`. |
| Paste | Windows Terminal keeps `Ctrl-v` for its own paste. Some versions send an empty paste event for an image, and Runyte recognizes it, even in the middle of a multi-key command. If the terminal sends nothing, use `Alt-v`. Bracketed paste arrives as text in every mode, so pasted lines never run editor commands. |
| Saves | Replace existing files with `ReplaceFileW`, which keeps their metadata. Another program opening the file during a save can briefly get a missing-file or sharing error. If another program is reading the file when you save, Runyte waits up to half a second for it to finish. If the file is still in use after that, the save fails. Your changes stay in the buffer. If a copy of your text was kept on disk, the message says where. The `wrote` message means the whole document is on disk. |
| Two hosts for one project | Can run at the same time. The session manager and the session strip show them as separate rows. Selecting one by path or ID is refused as ambiguous, so use its name or pick the row. The refusal names each session. `--session-stop` without a workspace is refused the same way. `:session-stop` without one stops the editor's own host. |
| `:session-clean` | Available inside the editor. On Linux and macOS use `runyte --session-clean`. |
| A bare `runyte` with `mode: mux` | Attaches only to a project it can discover, including the exact home-directory fallback. Otherwise it refuses and creates nothing, as a bare `-a` does. `-a DIRECTORY` makes that directory a workspace. `--init` only creates one. |
| `--serve` | Stops the host when the process that launched it exits. |
| Plugins | Can request the `processes` capability for managed native helper processes. |
| `workspace.state_anchor` | Chooses where retained state lives. See [Windows state anchor](configuration.md#windows-state-anchor). |
| External programs | Programs for binary files open differently. See [Opening binary files on Windows](files-and-buffers.md#opening-binary-files-on-windows). |
| The window | Available in the desktop edition, from a [release archive](../../INSTALLATION.md#windows-release-archive) after 0.6.0 or [built from source](../../INSTALLATION.md#windows-desktop-build). `Alt-F4` closes the window and cannot be bound. An input method's candidate list opens at the window's corner, and the text being composed is not drawn. See [the window's known limitations](files-and-buffers.md#known-limitations). |
| Drives | In the explorer, `-` at the root of a drive opens a read-only list of the drives, and `Enter` opens one. See [Drives on Windows](files-and-buffers.md#drives-on-windows). |

<!-- navigation -->
[Contents](README.md) · [Previous: Overview](overview.md) · [Next: First steps](first-steps.md)
