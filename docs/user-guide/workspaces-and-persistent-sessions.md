## Workspaces and persistent sessions

When you start Runyte in a directory, that directory becomes your
**workspace**. Every pane, buffer and terminal you open belongs to it.

In `mux`, the workspace lives in a small background process called
the **host**, and you get a **persistent session**. It works like a tmux
session. You can close Runyte (detach) and open it again (attach), and
you're back where you left off. Your unsaved edits are still there, and
every terminal and AI agent kept running while you were away.

A **terminal session** is something else: one integrated terminal and the
program running in it. A persistent session holds any number of terminal
sessions.

<a id="modes"></a>

### Run modes

Runyte runs in one of three run modes. The status line names the one you are in.

| Run mode | Start with | What you get |
| --- | --- | --- |
| `editor` | `runyte --editor`, or `runed` | A text editor and file manager, with no workspace |
| `ide` (default) | `runyte`, or `runyte --ide` | A workspace with Git, language servers, terminals, MCP and plugins |
| `mux` | `runyte --mux`, or `runyte -a` | Everything in `ide`, kept running in a persistent session after you leave |

Pick `editor` for a quick edit of a config or system file. Pick `ide` for a
full editor on a project, when it's fine for everything to end when you quit.
Pick `mux` when you want Runyte to replace tmux. Builds, servers and AI agents
keep running in their terminals, and each project you open is its own session
that you can switch to.

The `mode` setting chooses the mode when you don't give a flag. It is `ide`
unless you change it.

Persistent sessions work on Unix and Windows. See
[Windows support](install-and-run.md#windows-support) for the differences.

### Try a persistent session

1. `cd` into a Git repository and run `runyte --mux`. The status line reads
   `mux`.
2. Type `:terminal` and press `Enter`. A shell starts in the pane. Run
   something that keeps going, such as `top`.
3. Press `Ctrl-\` to give the keys back to Runyte, then type `:detach`. You're
   back in your shell.
4. Run `runyte -a`. Runyte comes back exactly as you left it, with `top` still
   running.
5. Press `Space Space` to open the session manager. `Esc` closes it.

To open a second project as its own session, press `Space e`, go to another
directory and press `Tab s`. Switch between the two with `Shift-Left` and
`Shift-Right`.

### Session keys and commands

| Key or command | Action |
| --- | --- |
| `Space Space`, `:session-list` (`:sl`) | Open the session manager |
| `Space 1`–`Space 9` | Attach to the session with that number |
| `Shift-Left` / `Shift-Right` | Go to the previous / next running session |
| `Ctrl-w a` | Go back to the session you were in before |
| `:session-attach WORKSPACE` (`:attach`) | Attach, starting the session if it is stopped. Any existing directory becomes a workspace if needed. |
| `:session-stop [WORKSPACE]` | Stop a session without switching to it |
| `:session-rename WORKSPACE NAME` | Rename a session |
| `:session-clean` | Clean verified stopped history (Windows) |
| `:detach` | Leave, and keep the session running |

`Space 1`–`Space 9` work in Normal and Select modes and follow the
[leader](key-binding-basics.md#leaders).
You can rebind them as `session-1` through `session-9`.

Stopping a session refuses while it has unsaved buffers, waiting `--wait`
requests, or programs running in its terminals. Switching away is always safe,
because the session you leave keeps all of them.

In `ide` on Unix there is no persistent session. The session keys are
greyed out, and the commands answer `needs mux mode`. Use
[`:cd`](#changing-workspace) to change workspace instead.

### The session manager

`Space Space` or `:session-list` (`:sl`) lists running sessions and the ones
you visited recently. Type to filter it.

```text
  No. Name                    Branch            Path                             Last active  Status
  1   main                    main              ~/code/runyte                   3h ago
  2 * runyte-dev              dev               ~/code/runyte-dev               0min ago
  3   Brain                   -                 ~/Brain                         12days ago
  4   runyte.github.io        main              ~/code/runyte.github.io         5days ago     QUIET
  5   runyte-enh-render-space enh/render-space  ~/code/runyte-enh-render-space  1min ago
```

Press `Enter` to attach to the selected session, or a digit to attach to the
session with that number. `Space Space 1` takes you to the first session right
away. A dimmed legend at the bottom lists the keys that work right now.

#### Manager keys

| Key | Action |
| --- | --- |
| `Enter` | Attach to the selected session, starting it if needed |
| `1`–`9` (empty filter) | Attach to that numbered session |
| `Tab` | The action menu |
| `Space` (empty filter), `Esc`, `Ctrl-c` | Close |
| `Ctrl-o` | **Open directory…** |
| `Ctrl-e` | **Open destinations** of the selected running session |
| `Ctrl-g` | **Git worktrees** |
| `Ctrl-n` / `Ctrl-p`, `Ctrl-d` / `Ctrl-u`, `Home` / `End` | Move and page |
| `Ctrl-t` | Toggle the preview |
| `Delete` (`Fn-Delete` on macOS) | Stop the selected running session, after asking |

Once the filter has text, `Space` and digits are part of it, and only
`Esc` or `Ctrl-c` closes. Press `Backspace` until the filter is empty to
use digits as shortcuts again.

`Delete` asks first, with **Cancel** selected. It has the same protections
as `:session-stop` and never forces anything. You can remap it as
`list-close-target`.

The `Tab` menu lists actions for the selected row, then the manager's own
actions:

| Row | Actions |
| --- | --- |
| Running | Open, Rename, Renumber, Close, Force close |
| Stopped | Open, Rename, Forget |
| Manager | Open directory… (`Ctrl-o`), Open destinations (`Ctrl-e`, running row only), Git worktrees (`Ctrl-g`) |

Close stops the session and keeps it in the list as stopped. Force close stops
a session that Close cannot, for example one with unsaved buffers. It asks
first and names what will be lost. Forget removes a stopped row from the
history, and opening the directory again brings it back. None of them touch
your project files.

#### Columns

| Column | Shows |
| --- | --- |
| `No.` | The digit that attaches to the row. `*` marks the session you are in |
| `Name` | The session name |
| `Branch` | The checked-out branch, or `-` outside a Git working tree |
| `Path` | The workspace directory, with `~` for your home |
| `Last active` | How long since you were last in it: `5min ago`, `3h ago`, `5days ago`, or `-` if never |
| `Status` | Plugin work or terminal output state |

The status shows plugin work first, and otherwise terminal output:

| Value | Meaning |
| --- | --- |
| `CANCELLING` | Plugin activity waiting for cleanup |
| `ACTIVE` | A plugin activity that keeps running, such as media playback |
| `WORKING` | A plugin job that will finish |
| `QUIET` | The session has running terminals, and none has printed a new line for two minutes |

`QUIET` is a hint that an agent or a build may be waiting for you. It doesn't
mean a program has finished or is stuck. Spinners, full-screen redraws and
other output that doesn't complete a line don't reset the clock.

A row can also say `missing directory` when the project directory is gone but
the session still runs, or `health unavailable` when the session didn't
answer. Its counts then show `-`. That means unknown, so don't read it as safe
to stop.

#### Preview

`Ctrl-t` toggles the preview of the selected session:

```text
Active: 0min ago
Status      running
Panes       2
Terminals   2 (1 exited)
Buffers     9
Unsaved     0
Waiting     0
Attached    yes
Branch      enh/render-space
Directory   /home/me/code/runyte-enh-render-space
Worktree    yes
Repo        git@github.com:me/runyte.git
```

Every row shows the same fields in the same order, so sessions are easy to
compare. `-` means unknown. `Worktree` is `yes` only for a linked Git
worktree. Buffer and terminal contents are never shown.

#### Numbers and order

Running sessions get a number from `1` to `9`. It is the key that reaches
them. Numbered sessions come first, in digit order, and the rest follow, least
recently visited first. That way the top of the list stays put as you switch.

A new session takes the lowest free digit. Stopped sessions have no number and
are drawn dimmed at the bottom. Only nine sessions are numbered at a time, so
you reach a tenth by name or path. Number shortcuts never start a stopped
session or take over one that is attached elsewhere.

To choose a number yourself, pick Renumber in the `Tab` menu of a running row
and type a digit. If another session has it, the two swap. An empty answer
removes the number.

### Session and destination navigation

#### The Navigator

`Space n` (or `Ctrl-w n`) opens the **Navigator**, a fuzzy list of everything
open in this workspace: buffers and terminals. It doesn't search the disk. For
that, use the Finder (`Space f`). `Ctrl-w n` also works while you type into a
terminal.

The buffer list (`Space b b`) and the terminal list (`Space t t`) are the same
list, showing only buffers or only terminals.

```text
    TYPE        NAME                           STATE
  * [scratch]   scratch                        [+]
  * [file]      README.md                      [+]
    [about]     about                          [RO]
    [file]      /tmp/prompt-8e155cfe…90d4.md   [STALE]
    [explorer]  .
  * [terminal]  ✳ Article usage in mode descriptions
  f [terminal]  user@host:~/code/runyte         unread
    [terminal]  user@host:~/code/runyte-dev    exited
```

| Column | Shows |
| --- | --- |
| `*` / `f` | `*`: a pane shows it. `f`: only a floating pane holds it, and `Enter` brings that pane back |
| TYPE | The kind, as in a pane title. A rendered Markdown page is `[rendered]` |
| NAME | A path, or a terminal's name |
| STATE | `[+]` unsaved, `[STALE]` changed on disk, `[RO]` read-only. For terminals, `exited`, `unread` or `bell` |

| Key | Action |
| --- | --- |
| `Enter` | Visit |
| `Tab` | Actions for the selected row |
| `Ctrl-n` / `Ctrl-p`, `Ctrl-d` / `Ctrl-u`, `Home` / `End` | Move and page |
| `Ctrl-t` | Toggle the preview of buffer contents or the live terminal screen |
| `Delete` (`Fn-Delete` on macOS) | Confirm stopping the selected running persistent session |
| `Esc`, `Ctrl-c`, or the leader with an empty query | Cancel |

The most recently used come first. Names, paths, terminal titles and terminal
numbers (`3` or `#3`) all match what you type. If what you pick is already in
another pane, Runyte focuses that pane. **Bring into active pane** in the
`Tab` menu moves it here instead.

With `editor.auto_close_terminal: false`, exited terminals stay in
`Space t t`, and its `Tab` menu offers **Close all exited terminals**.

The rebindable `previous-destination` action returns this pane to what it
showed before.

#### Switching sessions

`Shift-Left` and `Shift-Right` go to the previous and next running session in
manager order, wrapping at the ends. They also work in Insert mode and while
you type into a terminal. They never start a stopped session. If an outer tmux
uses these keys, change its bindings.

`Ctrl-w a` (`session-previous`) flips between the last two sessions you
attached to.

#### The session strip

The session strip is a row of running sessions above the editor. Click an
entry to switch to it.

| `workspace.session_strip` | Shown |
| --- | --- |
| `auto` (default) | When more than one session is running |
| `always` | Always |
| `hidden` | Never |

Each entry has one marker: `?` unknown health, `!` a terminal rang the bell,
`+` unread terminal output, or `·` quiet.

#### Opening another directory

Each of these starts a persistent session for a directory, or attaches to the
one already running there. The session you came from keeps running.

- `Ctrl-o` in the session manager opens a directory chooser with recent
  directories, sibling Git worktrees, typed paths and browsing. On Windows, a
  recent directory opens the exact session the manager lists. Worktrees need
  Git and are left out without it.
- `Tab s` in an explorer offers **Open persistent session here**.
- A terminal's `Tab` menu can open the directory its shell last reported.
- `Ctrl-e` in the manager shows what the selected session has open, and takes
  you straight to the one you choose.

You can also do it from a shell inside an integrated terminal. `cd` somewhere
and run `runyte -a`. Runyte switches to that directory's session, for example
a Git worktree next to your project. The command returns to the shell without
starting a second editor. Outside any workspace it refuses, and
`runyte -a DIRECTORY` makes one.

### Quitting and detaching

| Command | ide | mux |
| --- | --- | --- |
| `:quit` from the last pane | Exits | Stops the session if it is clean, and takes you to the session you visited before |
| `:quit-all` | Exits | The same, whatever the pane count |
| `:quit-here` | Exits and moves your shell to the current directory | The same. Both need the shell function in [Change the shell directory on exit](#change-the-shell-directory-on-exit). |
| `:detach` | - | Leaves at once. Every pane, buffer, unsaved edit and terminal stays in the session. |

Quitting refuses while there are unsaved buffers or programs running in
terminals. The `!` forms discard unsaved buffers, but never end a terminal.
If there is no other session to go to, you're back in your shell.

### Starting a workspace

| Command | Effect |
| --- | --- |
| `runyte` | Open the workspace of the current directory, in the mode set by `mode` |
| `runyte --mux`, `runyte -a` | Attach to this project's persistent session, starting it if needed |
| `runyte -a WORKSPACE` | Attach to a session from any directory, starting it if needed |
| `runyte --ide` | Use `ide`, whatever `mode` says |
| `runyte DIRECTORY` | Open that directory in the workspace of the current directory |
| `runyte --init /path/to/project` | Make that exact directory a workspace and exit |
| `runyte --serve` | Run the session host in the foreground |

#### Finding the workspace

Runyte walks up from the current directory to the nearest Git, Jujutsu or
Subversion root. If there is none, it looks for a `.runyte/` directory, where
Runyte keeps a workspace's state. A repository wins over a nearer `.runyte/`.

If neither exists, ide makes the current directory the workspace, the way
Helix uses its working directory. It creates `.runyte/` there and tells you.
mux refuses instead, and so do `--wait` and the session commands. Run
`runyte` or `runyte --init` there first, or name the directory with
`runyte -a DIRECTORY`.

The interaction line tells you which workspace was chosen and how it was
found. In `mux`, it also says whether the session was already running.

Started exactly in your home directory, ide and mux use the home workspace.
Its state lives in the
[per-user state directory](configuration.md#where-workspace-state-lives), so
there is no `~/.runyte/`. This applies to home itself, not to directories
below it. Searches in the home workspace stay on one filesystem and stop after
20,000 entries. On macOS they skip `~/Library`.

ide refuses to make a workspace in the filesystem root, the temporary
directory, or (on Unix) a directory that other accounts can write to or own.
A `.runyte/` there would quietly become the workspace of everything below it.
The same goes for a launch naming a file outside the current directory, such
as `runyte /etc/hosts` from `~/Downloads`. The message tells you what to do
instead.

A graphical launcher, such as the macOS app or the Linux application-menu
entry, starts in your home directory. If it receives files in `ide` or `mux`,
the first file's directory chooses the workspace, and a directory argument
chooses that directory. The `editor` run mode opens files without a
workspace, including new files whose parent directory doesn't exist yet.
Relative paths start from the directory the launcher was started in. Opening
files from the macOS Finder is not supported yet.

#### Making a workspace yourself

`runyte --init DIRECTORY` creates `.runyte/` in exactly that directory, even
inside another workspace, and tells you how to open it:

```
initialized a workspace in /path/to/project
open it with: cd '/path/to/project' && runyte   or   runyte --mux '/path/to/project'
```

An existing state directory is used as it is and never reset.

`runyte -a WORKSPACE` takes the same names as the
[session commands](#selecting-a-session). Given a directory Runyte doesn't
know yet, it makes that directory a workspace and starts its session.

With `mode: mux`, a bare `runyte` attaches like `runyte -a`. A launch naming a
file or a directory, `runyte .` included, still runs in `ide`.

Only one editor can be attached to a session at a time.

#### A session that is slow to answer

On Linux and macOS, Runyte tells you after 2 seconds that it is waiting for
the session host. `Ctrl-C` ends the wait. While switching sessions, `Esc`
or `Ctrl-C` takes you back to the session you came from.

After about 15 seconds, Runyte gives up starting a host and shows what that
wrote to standard error. It also gives up switching to a session and takes
you back. It doesn't give up when you launch it for a session that is already
running, as with `runyte -a` or `--wait`: a busy host may answer yet.

In an integrated terminal, `--wait` waits for the session that the terminal is
in. What you type there, including `Ctrl-C`, reaches the command only once that
session answers. `runyte -a` gives up there if the session doesn't answer
within 2 seconds.

A host that Runyte was starting is stopped if it isn't ready yet. A host that
was already running is left alone, so you can attach later. The message names
its process, so you can end it yourself if it never recovers. `--session-stop`
can't stop a host that doesn't answer.

### Changing workspace

`:cd DIRECTORY` moves to a directory and follows it to its workspace:

| DIRECTORY's workspace | ide | mux |
| --- | --- | --- |
| The one already open | The working directory moves | The same |
| A different one | Runyte restarts there, on an explorer of DIRECTORY | Attaches to its session, starting it if needed. The session you left keeps running |
| None | The working directory moves, and nothing is created | The same |

A bare `:cd` uses the directory the active explorer or terminal shows. The
explorer's `Tab c` goes where `:cd` would, and makes a workspace if there is
none. `:init [DIRECTORY]` makes exactly that directory a workspace and moves
there.

In `ide`, leaving a workspace ends its panes and undo history. So it
refuses while there are unsaved changes, running plugin work, or terminals
with a running program. An idle shell counts as a running program.

In `editor`, there is no workspace, so `:cd` only changes the working
directory.

<a id="editor-mode"></a>

### The editor run mode

The **`editor`** run mode is Runyte as a plain editor, for a config file or a system
directory. Start it with `runyte --editor [FILE or DIRECTORY]`, or with
`runed`. `runed` is the same program, always in `editor`. The installer
puts it next to `runyte`. After `cargo install`, add it yourself, for example
with `ln -s runyte ~/.cargo/bin/runed`.

You keep editing, your keys, configuration and theme, highlighting, splits,
help and the file manager. You don't get a workspace or `.runyte/`, a log
(unless you pass `--log PATH`), persistent sessions, Git, language servers,
MCP, plugins or terminals. Their commands answer
`not available in editor mode`.

Searches such as `Space f` and `Space / s` cover the directory of the active
file or explorer. They stay on one filesystem, stop after 20,000 entries, and
refuse to start at `/` or inside `/proc`, `/sys` or `/dev`.

As root, Runyte only runs in `editor`. `--ide`, `--mux`, `--wait`,
`--serve` and `--init` refuse and point you to `runed` and `sudoedit`. That
way no root-owned files end up in a workspace that belongs to someone else.

#### Editing system files with sudo

1. Set `SUDO_EDITOR` to `runed` in your shell profile:

   ```sh
   export SUDO_EDITOR=runed
   ```

2. Edit a file with `sudoedit /etc/fstab`. sudo copies the file to a
   temporary path and runs Runyte as you, with your own configuration. When
   you quit, it copies the result back. Quitting without saving leaves the
   file unchanged.
3. Use `sudo runed /etc` only for what `sudoedit` can't do: renaming, moving
   or deleting files in system directories. Runyte then runs as root, and the
   confirmation title says `as root`. Deleted files go to root's trash. With
   the usual sudoers settings, Runyte reads root's configuration.

### Managing sessions from the command line

```sh
runyte --mux [WORKSPACE]                # or runyte -a [WORKSPACE]
runyte --session-stop [WORKSPACE]       # or runyte -s [WORKSPACE]
runyte --session-restart [WORKSPACE]
runyte --session-rename WORKSPACE NAME
runyte --session-list                   # or runyte -l
runyte --session-list --include-hidden
runyte --session-list --json
runyte --session-stop-all
runyte --session-stop-all --include-hidden
runyte --session-clean
```

Without `WORKSPACE`, attach, stop and restart use the project of the current
directory.

#### Selecting a session

`WORKSPACE` can be the short ID a listing shows (or any unambiguous start of
it), the session name, or the project directory.

A session is named after its directory. If that name is taken, it gets a
suffix, so three directories called `runyte` become `runyte`, `runyte-2` and
`runyte-3`. Rename a session with `runyte --session-rename WORKSPACE NAME` or
`:session-rename`. Spaces in a name become `-`.

#### Listing sessions

`runyte --session-list` prints running and recently visited sessions, in the
session manager's order. For each one it shows unsaved buffers, terminals,
waiting requests, plugin work and whether an editor is attached. `STATE`
reads `running (protocol N)` for a session started by another Runyte version.
Nothing can attach to such a session.

`--include-hidden` adds sessions from other isolated Runyte environments,
such as one started with different cache or runtime directories.

For scripts, `runyte --session-list --json` prints the same list as one line
of JSON. It is safe to run often.

```json
{"version":1,"sessions":[{"id":"f8ebe5589671474b66b68b4bc67ba659","name":"notes","directory":"/home/me/notes","state":"running","attachment":{"id":3,"window":true,"drawn":true}}]}
```

| Field | Value |
| --- | --- |
| `version` | `1`. Later releases may add fields and `state` values to version 1, so ignore ones you don't know. Anything else that changes gets a new version |
| `id` | The full session ID |
| `name` | The session name, or `null` |
| `directory` | The project directory. Bytes that aren't Unicode become `\ufffd` |
| `state` | `running`, `stopped`, `incompatible` for a running host that uses a different private session protocol, or `unresponsive` for a running host that gave no usable answer in time |
| `attachment` | The attached terminal or window, or `null` when nothing is attached. Always `null` unless `state` is `running` |
| `attachment.id` | An opaque number. Compare it only for equality, and only while the same session host runs: numbering restarts with the host |
| `attachment.window` | `true` for a desktop window, `false` for a terminal |
| `attachment.drawn` | For a window, `false` until it has drawn this session, then `true`: the window shows this session and sends its input here while this attachment remains. For a terminal, `null` |

The history of sessions is kept in `workspaces.json` in Runyte's cache
directory. That is `~/.cache/runyte` on Linux and `~/Library/Caches/runyte` on
macOS, or `$XDG_CACHE_HOME/runyte` when that is set.

#### Stopping and restarting

Stop and restart refuse while the session has unsaved buffers, waiting
`--wait` requests, programs running in terminals, or running plugin work. The
message counts each one. Add `--force` to stop anyway and lose them. The
scratch buffer doesn't count.

A normal stop also refuses a session from another Runyte version, because it
may hold work you can't see. `runyte --session-stop --force` stops it anyway.

On Unix, `--session-stop` waits until the host has really exited. It reports
an error if the host is still there after 15 seconds.

A restart replaces the running host with a new one, without attaching. It
doesn't keep anything that was only in memory, such as clean buffers. If the
host was started with `--config PATH`, pass it again.

`--session-stop-all` stops every running session, and skips the ones that
refuse. Add `--include-hidden` to include other environments.
`--session-clean` forgets every stopped session in the history. Neither
touches project files.

#### Idle hosts

A session and its language servers keep running after you detach, until you
stop it. To stop clean sessions automatically, set
`workspace.idle_retirement_minutes`. A session then stops after that many
minutes with no editor attached, no waiting `--wait` request and no program
running in a terminal. The default `0` keeps sessions running.

### External editor requests (`--wait`)

Some programs, such as Git, start an editor and wait until you are done with
the file. Use `runyte --wait` for them:

```sh
git config core.editor 'runyte --wait'
```

The file opens in the project's persistent session, and the command returns
once you finish with it:

| Command | Result |
| --- | --- |
| `:wbc` | Save and close the file without changing the layout. The session keeps running |
| `:wq` | Save, then `:q`, which from the last pane stops a clean persistent session |
| `:q` on a clean buffer | Finish without writing |

#### On Unix

If the session is open in another terminal or window, the file appears there.
If no session is running, Runyte starts one in the calling terminal, so you
always see the request.

A buffer already open for that file is reused, and unsaved text in it is never
replaced. The file opens in Normal mode, so `:` commands work right away. If
the pane was showing a terminal, the file covers it, and the terminal comes
back when you finish.

Detaching or losing the calling terminal cancels the request, and the command
exits nonzero.

#### On Windows

`runyte --wait` from an ordinary shell works the same way. It opens the files
in the current project's session, starting it if needed, and returns when each
one is finished. Discarding the changes, detaching, or losing the terminal or
the process that asked cancels the request.

#### From an integrated terminal

Set `EDITOR='runyte --wait'` and `VISUAL='runyte --wait'` for programs in an
integrated terminal, such as an AI agent or `git commit`. Their files open as
buffers in the session the terminal belongs to. The file covers that terminal
until you finish. The installation guide has the steps to set both variables,
what to restart afterwards and how to check the result, for
[Linux](../../INSTALLATION.md#linux-setup),
[macOS](../../INSTALLATION.md#macos-setup) and
[Windows](../../INSTALLATION.md#windows-setup).

| Command | Result |
| --- | --- |
| `:wq`, `:wbc`, or `:w` then `:q` | Save and finish, keeping the pane and the terminal |
| `:w` alone | Save. The request keeps waiting |
| `:q` on a clean buffer | Finish without writing |
| `:q` on a dirty buffer | Refused, protecting the edits |
| `:q!` | Cancel with a nonzero result, discarding unsaved changes unless another waiting request shares them. An earlier explicit save stays on disk. |

Finishing never presses `Enter` or answers a prompt in the terminal. On Unix,
switching sessions or detaching keeps the request waiting, so you can attach
again and carry on.

This works only in the terminals of a persistent session. From a terminal in
`ide`, `--wait` is refused.

On Linux and macOS, new terminals in a persistent session add `--wait` to an
inherited `EDITOR` or `VISUAL` whose whole value is `runyte` or a path to it.
On Windows nothing is added, so set both to `runyte --wait` yourself. On every
system, any other value is left unchanged, including `runed` and a `runyte`
command with options. Programs that were already running keep their old
environment.

`runed` never connects to a session and refuses `--wait`. With `EDITOR=runed`,
a program in an integrated terminal starts a second, standalone Runyte inside
the terminal pane. See
[Why does `Ctrl-g` open a second Runyte?](../faq.md#why-does-ctrl-g-open-a-second-runyte)

### Change the shell directory on exit

Like Yazi, Runyte can't change the directory of the shell that started it by
itself. Start it through a shell function that passes `--cwd-file`. Then
`:quit-here` (`:qh`) quits and moves your shell to the directory of the active
explorer or file. `:quit-here!` also discards unsaved changes. Plain `:quit`
leaves the shell where it was.

#### Bash or Zsh

Add this to your shell configuration:

```bash
function runyte() {
    local runyte_tmp runyte_cwd runyte_exit
    runyte_tmp="$(mktemp -t 'runyte-cwd.XXXXXX')" || return
    command runyte --cwd-file "$runyte_tmp" "$@"
    runyte_exit=$?
    if [ "$runyte_exit" -eq 0 ] && IFS= read -r -d '' runyte_cwd < "$runyte_tmp"; then
        [ -n "$runyte_cwd" ] && [ "$runyte_cwd" != "$PWD" ] && [ -d "$runyte_cwd" ] && builtin cd -- "$runyte_cwd"
    fi
    command rm -f -- "$runyte_tmp"
    return "$runyte_exit"
}
```

#### Windows PowerShell 5.1

Save [runyte.ps1](../../contrib/runyte.ps1) somewhere it will stay, and
dot-source it from your PowerShell profile:

```powershell
. 'C:\Tools\Runyte\runyte.ps1'
```

It needs local NTFS temporary storage, and a destination path shorter than
260 characters. PowerShell 7 has not been tested with it.

#### How it behaves

Without the function, `:quit-here` refuses and explains how to set it up. It
works in persistent sessions too, and the directory follows you when you
switch sessions. Each editor that attaches needs the function.

In `mux`, `:quit-here` stops the session after the same checks as `:quit`.
Use `:detach` to keep it running.

### Runtime files and discovery

You only need this to run a session host under a service manager.

`runyte --serve` runs a session host in the foreground. It exits when the
process that started it exits. A service manager should therefore keep and
stop the Runyte process directly.

A host announces itself in `$XDG_RUNTIME_DIR` when that is private to you,
and otherwise in the workspace's state directory. For `--include-hidden`, it
also records itself in `~/.local/state/runyte/all-hosts/` on Linux or
`~/Library/Application Support/Runyte/all-hosts/` on macOS, in a directory per
boot. If Runyte can't find your home directory or the boot identity, starting
a new host fails with an error.

<!-- navigation -->
[Contents](README.md) · [Previous: Language support](language-support.md) · [Next: MCP server](agent-access-to-workspace-context.md)
