# Frequently asked questions

## Does Runyte run natively on Windows?

Runyte runs natively on x86-64 Windows 11 24H2 or later in Windows Terminal.
It supports editing, file management, clipboard integration, ConPTY terminals,
persistent sessions, language servers, plugins and MCP access. Windows release
builds are available starting with 0.3.2. See the [Windows guide](user-guide/install-and-run.md#windows-support)
for build requirements and the explicit feature limits.

Integrated Git is available when a native Git executable is found on PATH.
Machines without Git keep it disabled. Restart Runyte after installing Git.
The Windows guide lists native path and worktree limitations.

## How do I use PowerShell as the integrated terminal on Windows?

Run `:terminal powershell.exe` in Runyte. This opens Windows PowerShell in the
active pane and is the recommended way to choose it for a terminal session.

If you know what you are doing, you can set `%COMSPEC%`. Runyte uses it to
choose the program for a bare `:terminal` (or `Space t n`) on Windows, or
`cmd.exe` if it is not set. You can change `COMSPEC` in the environment that
starts Runyte, but other programs may also use it and expect `cmd.exe`. See the
[terminal guide](user-guide/terminals.md#terminals) for more about terminal
commands.

## Why does `Ctrl-g` open a second Runyte?

`Ctrl-g` in Claude Code or Codex runs the editor command named by `EDITOR` or
`VISUAL`. In an integrated terminal of a persistent session, only
`runyte --wait` sends the file to the session that terminal belongs to, where
it opens as a buffer. Another Runyte command starts a separate editor inside
the terminal pane instead:

- `runed` always starts a standalone editor in `editor` mode. It never
  connects to a session, and it refuses `--wait`.
- `runyte` without `--wait` is an ordinary launch, not an external-editor
  request to the session. On Linux and macOS, a new terminal in a persistent
  session adds `--wait` to an inherited `EDITOR` or `VISUAL` whose whole value
  is `runyte` or a path to it. On Windows nothing is added.
- An old value can still be in use. A running program keeps the environment it
  started with, and so does a running persistent session. On Windows, each new
  integrated terminal inherits the environment of the session.

To see what the agent receives, print the variable in the integrated terminal
that runs it: `echo "$EDITOR"`, or `echo %EDITOR%` in `cmd.exe`.

Set both variables to `runyte --wait`, following the steps for
[Linux](../INSTALLATION.md#linux-setup), [macOS](../INSTALLATION.md#macos-setup)
or [Windows](../INSTALLATION.md#windows-setup). Then restart what those steps
list. On Windows this includes the persistent session.

`runed` remains the right choice for standalone edits and for `sudoedit`. See
[external editor requests](user-guide/workspaces-and-persistent-sessions.md#external-editor-requests---wait)
for how a request is finished or cancelled.

## Why don't Alt-based keybindings work on macOS?

On macOS, Runyte's `Alt` bindings use the **Option (`⌥`)** key. For example,
`Alt-o` means holding Option while pressing `o`. Your terminal must send
Option as an Alt/Meta modifier. Otherwise, macOS may use it to type special
characters or compose accents instead.

In Apple's **Terminal** app:

1. Open **Terminal → Settings → Profiles**.
2. Select the profile used by your terminal window.
3. Open **Keyboard** and enable **Use Option as Meta key**.
4. Return to Runyte and try **Option-o** or **Option-i** in Normal mode.

This setting applies to the selected Terminal profile and also affects other
programs running in windows that use it. Option combinations in those windows
will act as terminal shortcuts instead of typing their usual special
characters. See [Apple's Terminal keyboard settings guide](https://support.apple.com/guide/terminal/trmlkbrd/mac).

In Runyte's Normal and Select modes, `Alt-o` jumps backward to the previous
buffer or terminal you visited, and `Alt-i` jumps forward. They skip positions
within the current buffer. A message such as `no earlier buffer` or
`no later buffer` means the shortcut was received, but there is no destination
in that direction.

See the [user guide](user-guide/key-bindings.md#key-bindings) for more about keybindings.
