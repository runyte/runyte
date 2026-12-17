## Terminals

A **terminal session** runs a program in a pane: a shell, `htop`, `vim`, or a
coding agent. It works like a terminal emulator inside the editor, so you no
longer need a separate terminal window, or tmux, next to Runyte.

A terminal keeps running when the pane showing it goes away, and you can
bring it back to any pane. Terminals need the `ide` or `mux` run mode.
The [`editor` run mode](workspaces-and-persistent-sessions.md#editor-mode) has none.

#### Try it

1. Press `Space t n`. A shell starts in the current pane, and keys go to it.
2. Run something with a lot of output, for example `ls -la /usr/bin`.
3. Press `Ctrl-\` twice. The output freezes and turns gray: this is
   **review**. Move around with the usual motions, search with `/`, select
   with `v` and copy with `y`.
4. Press `i` to type in the shell again.
5. Press `Ctrl-\`, then `Space t q`. The file you had in the pane comes back, and the shell
   keeps running.
6. Press `Space t t` to list your terminals, and `Enter` to go back to one.
7. Press `Ctrl-w t` for a floating terminal above everything. Press it again
   to hide it.

### Terminal keys

| Key | Action |
| --- | --- |
| `Space t n` | Start a shell in this pane (`:terminal`, `:term`, `:t`) |
| `Space t f` or `Ctrl-w t` | Show or hide the floating terminal |
| `Space t N` | Open another floating terminal |
| `Space t c` | Cycle floating terminals, hidden ones included |
| `Space t t` | List terminals and visit one (`:terminals`) |
| `Space t q` | Show this pane's buffer again; the program keeps running |
| `Space t r` | Rename this terminal (`:terminal-rename <name>`) |
| `Space t y` | Copy the output into a read-only buffer (`:terminal-output`) |
| `Space t s` | Send the selection, or the whole buffer, to a terminal (`:terminal-send [number\|name]`) |
| `Ctrl-\` | Leave Insert for live Normal; press again for review |
| `i` / `a` | Type into the program again |

In review:

| Key | Action |
| --- | --- |
| `h/j/k/l`, word, line, paragraph and find motions | Move the review caret; after `v`, extend the selection |
| `Ctrl-u` / `Ctrl-d`, `Ctrl-b` / `Ctrl-f` | Half / full page |
| `gg` / `ge` | Oldest / newest rows |
| `%` | Select all |
| `x` / `X` | Select the line, then grow down / up on each press |
| `C` / `Alt-C` | Add a caret below / above in the same column |
| `s` / `/`, then `n` / `N` | Search as plain text (ignoring case) / regular expression, then next / previous match |
| `)` / `(` | Next / previous match, like `n` / `N` |
| `f` / `F` / `t` / `T` | Find a character |
| `gw` | Label visible words and jump to one |
| `gf` | Open the file path or web link under the caret or selected |
| `y` / `Space c y` | Copy to the register / system clipboard |
| `p` / `P` | Paste the register into the program |
| `Space c p` / `Space c P` | Paste the system clipboard into the program |
| `u` | Take back the last paste |
| `Alt-u` / `Alt-U` | Undo / redo selection changes |

### Starting a terminal

| Command | Runs |
| --- | --- |
| `:terminal`, `Space t n` | Your shell: `$SHELL` on Unix, `%COMSPEC%` (else `cmd.exe`) on Windows, in the editor's working directory |
| `:terminal htop` | That command line |
| `:terminal-file-directory [command]` | In the active file's directory |
| `:terminal-directory-root [command]` | In the directory the active explorer shows |
| `:terminal-selected-directory [command]` | In the directory entry under the cursor |
| `:terminal-session-directory <number\|name>` | A shell in another terminal's last known directory |
| `Tab t` in an explorer | In the directory the explorer shows |

The pane's buffer stays behind the terminal, and you see it again when you
leave. On Unix a command line is split as a shell would split it. Windows uses
its own double-quote and backslash rules.

Shells can tell Runyte their current directory with OSC 7. Runyte accepts only
local, existing, absolute directories, and uses the last one for
`:terminal-session-directory` and for opening relative paths with `gf`.

#### Floating terminals

`Ctrl-w t` or `Space t f` shows the last floating terminal, or hides it if you
are in it. If there is none, it starts one. The program keeps running while
the pane is hidden. `Space t N` starts another floating terminal, and
`Space t c` cycles through them in the order they were made, hidden ones
included. `Space t q` in a floating terminal hides it and returns focus.

To float a terminal you already have, select it in `Space t t` and choose
**Float** from the `Tab` menu. A terminal is only ever shown in one pane. If you
replace a floating terminal with a buffer, the toggle brings the terminal back
in a new floating pane of the same size. Docking a terminal takes it out of the
floating cycle. Otherwise it behaves like any
[floating pane](panes.md#floating-panes).

`Space t n` and `:terminal` still open a terminal in the current pane. If you
would rather have `Ctrl-w t` do that too, bind it:

```yaml
key-tables:
  text-normal:
    bind:
      Ctrl-w t: terminal-open
```

This works from Normal mode. `terminal-open` is not available in Terminal
Insert, so it can't be bound in `terminal-insert`.

#### Terminal environment

A terminal inherits the editor's environment. `:terminal` starts `$SHELL` as
an interactive shell, not a login shell, because the editor normally has the
login environment already: from the shell you started it in, or, for
`Runyte.app` opened from Finder, the Dock or `open`, from your login shell,
which the [application launcher](../../contrib/packaging/README.md#login-shell-environment)
asks once at launch.

A persistent session host keeps the environment it started with. After you
change your shell startup files, stop it with `:session-stop` (or run
`runyte --session-restart`) to pick up the changes.

#### Windows terminals

Windows terminals use ConPTY and need no Bash.

- Programs are found on absolute `PATH` entries using `PATHEXT`. The
  workspace is not searched.
- Quote paths with spaces:
  `:terminal "C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo`.
- Operators and batch files need an explicit shell:
  `:terminal cmd.exe /d /c "echo hello"`.
- For `cmd.exe /c` or `/k`, give exactly one command string. Runyte adds `/s`
  and keeps the string as shell text, nested quotes included.
  `:terminal cmd.exe /d /c "echo \"a b\""` prints `"a b"`, and
  `:terminal cmd.exe /d /c "\"C:\scripts\my task.cmd\""` runs a batch file
  whose path has spaces.
- Each terminal has its own process tree. Closing the terminal or quitting the
  editor ends it.
- The working directory must be an ordinary path shorter than 260 UTF-16
  units. `cmd.exe` also refuses UNC working directories, so use a shell that
  supports them. Neither limit affects which files the editor can open.

### Terminal modes

A terminal has three states:

| Mode | Keys go to | Shown as |
| --- | --- | --- |
| Insert | The program, apart from a few keys | `[insert]` in the pane title |
| Live Normal | Runyte; the screen keeps updating | No marker |
| Review | Runyte; a frozen copy you can move around and copy from | Review marker in the title, gray text |

```text
 INSERT ──Ctrl-\──▶ live NORMAL ──Ctrl-\ or a review command──▶ NORMAL/review
   ▲                    │                                           │
   └──────── i, a, o, or another terminal insert key ◀──────────────┘
```

The title tells you at a glance whether typing reaches the program.

#### Terminal Insert mode

Every key goes to the program, except these:

| Key | Effect |
| --- | --- |
| `Ctrl-\` (`Ctrl-4` in some terminals) | Leave to live Normal |
| `Ctrl-w` | Start a pane command |
| `Ctrl-w Ctrl-w` | Send `Ctrl-w` itself to the program |
| `Ctrl-C` (Ctrl-Shift-c), `Cmd-c` on macOS | Copy the selection to the system clipboard |
| `Ctrl-h/j/k/l` | Move between panes, only with `editor.fast_pane_keys` on |
| `Shift-Left` / `Shift-Right` | Previous / next running persistent session, in `mux` |

`Esc`, `Ctrl-c`, `Ctrl-o`, `Space` and everything else reach the program
unchanged.

The rule behind this table is the same for every key: a key that the terminal's
typing tables bind goes to Runyte, and every other key goes to the program. Those
tables are `terminal-insert`, `terminal-typing` and `typing`. Bind a key in one of
them and the program doesn't get it. Give a key `null` in `terminal-insert`, and the
program gets it back. A key that starts longer keys, such as `Ctrl-w`, stays with
Runyte while any of them is bound. Give every `Window` key `null` too, or move
`Window` to another key. See [Keys while you type in a
terminal](key-binding-advanced.md#keys-while-you-type-in-a-terminal).

From a terminal, `Ctrl-w h/j/k/l` (or `Ctrl-w Ctrl-h/j/k/l`) moves to another
pane at once. `Ctrl-w v/s` splits, leaving the program running in its pane,
and the new pane shows the working directory, as `Space E` does. `Ctrl-w f/z`
toggles fullscreen or Zen without changing the mode. None of these starts or
drops a review.

Whenever you arrive at a live terminal (by key, by cycling, or with a click),
it is in Insert mode. A terminal you left in review stays in review until you
press `i`, `a`, `o` or another insert key. A file you reach from a terminal
starts in Normal mode.

A terminal without the enhanced keyboard protocol, such as tmux with its defaults,
GNOME Terminal or Terminal.app, sends `Ctrl-\` as `Ctrl-4`. Runyte reads a `Ctrl-4`
that isn't bound itself as `Ctrl-\`, with any preset and without one, so both work.

#### Review mode

Review is for reading and copying. It does not edit, because the screen is
only a picture of the program's text and the program owns its own input.

The second `Ctrl-\`, or the first review command from live Normal, freezes
the output. New output keeps arriving behind it, and the title tells you there
is more. Motions move a visible caret. `v` starts a selection, which includes
both ends and can grow in either direction. `Esc` cancels it. Moving to
another pane keeps the frozen copy, and coming back shows it again.

`gf` opens a path or a web link, as in a file (see
[Opening files and links](files-and-buffers.md#opening-files-and-links)).
Relative paths are looked up from the terminal's directory and the project
root. A web link broken across rows by the terminal, or by an agent's indented
output, is followed whole. Opening something leaves the program running.

To paste back into the program:

| Key | Sends | Afterwards |
| --- | --- | --- |
| `p` / `P` | Runyte's selected register | Insert mode, so your next key (usually `Enter`) reaches the program |
| `Space c p` / `Space c P` | The system clipboard | Stays in Normal mode |
| `u` | One delete per character of the last paste | The paste is gone |

Both leave review first and type at the program's real cursor. `u` works only
while the paste is still the last thing the program received, and not after it
ran a line. At a shell prompt it erases exactly the paste.

### Moving text in and out

To get text out of a terminal, press `Space t y` (`:terminal-output`). It
copies the output into an ordinary read-only buffer. There it is real text, so search, multiple
selections and yank all work. `Ctrl-o` or `Alt-o` returns to the terminal, and
`Ctrl-i` or `Alt-i` goes back to the copy.

To put text into a terminal, write it in a buffer with all the editing you're
used to. Then `Space t s` (`:terminal-send [number|name]`) sends the selection
to a terminal as one bracketed paste. With nothing selected, it sends the
whole buffer.

This is how you use modal editing with a program that owns its input line. It
is very handy for writing long prompts for coding agents.

#### Try it

To write a prompt for an agent running in terminal 2:

1. Press `Space b n` to open a scratch buffer, then `i`, and write the prompt.
2. Press `Esc`, so nothing is selected.
3. Type `:terminal-send 2` and press `Enter`. The whole buffer is pasted into
   terminal 2.
4. Go to the terminal and press `Enter` there.

### Managing terminal sessions

A terminal session outlives the pane showing it. `Space t q`, opening a file
in the pane, or closing the pane all leave the program running.

When the program exits, the pane shows its most recent buffer again (or a
scratch buffer). By default the session and its output are then forgotten. To
keep exited sessions around for reading and searching, set
`editor.auto_close_terminal` to `false` in `Space o o`.

Runyte never ends a program unless you tell it to. You can:

- type `exit` in it
- choose Close or Force kill in `Space t t`
- use `:quit-all!!` (`:qa!!`) to end this workspace's terminal programs,
  discard unsaved buffers and quit

Ordinary quit commands, `:qa!` included, refuse while a terminal runs. So do
pending plugin writes. `:detach` in `mux` leaves terminals running.

#### The terminal list

`Space t t` (`:terminals`) lists terminals in the Navigator's columns (see
[Session and destination navigation](workspaces-and-persistent-sessions.md#session-and-destination-navigation)).
Running terminals come first, then kept exited ones (dimmed), each group most
recently used first. The STATE column says `exited`, `unread` or `bell`.

The preview shows the live screen in colour as you move through the list, or
the final screen of an exited terminal. It never resizes the terminal.
`Ctrl-t` toggles it.

| Key or action | Effect |
| --- | --- |
| `Enter` | Go to the pane showing it, or show it here. An exited terminal opens in review |
| **Show** (`Tab`) | Show it in the active pane |
| **Bring into active pane** (`Tab`) | Move it here from another pane, which shows its buffer again |
| **Float** (`Tab`) | Show it in a floating pane |
| **Rename** (`Tab`) | Name it |
| **Close** (`Tab`), or `Delete` (`Fn-Delete` on macOS) | End the program and forget the terminal |
| **Force kill** (`Tab`) | Kill a hung program's process group and discard its output |
| **Create** (`Tab`) | Start a new terminal |

Close asks first, with Cancel selected, unless Runyte can be sure the
terminal is an idle shell. Exited terminals close at once. An untouched new
shell closes at once only on Linux, and only when the shell reports its
prompt (OSC 133) and has no child processes. Once you have typed anything
into a terminal, closing it always asks. Force kill always asks, naming the
terminal. Unsaved work in the program is lost. `Delete` is bound to the
`list-close-target` action, so you can move it.

`:terminal-show <number|name>` shows a terminal by number or name. Duplicate
names are refused as ambiguous.

#### Numbers and titles

A pane title reads `[terminal #<number>] <name>`.

- The number is what `:terminal-send`, `:terminal-show` and
  `:terminal-session-directory` accept.
- Only running terminals have numbers. A new terminal takes the lowest free
  number and gives it up when it exits or closes, so numbers stay small and
  get reused. Don't record one in a macro and expect the same terminal later.
- An exited terminal you kept has no number. Its title is `[terminal] <name>`,
  and you reach it by name.
- The name is the one you gave it, or else what the program calls itself:
  the title a shell sets, or the program's name.
- Scrolled back into history, the title adds `↑` and how far. The active pane
  adds `[insert]` while keys go to the program.

#### Lifetime

Terminal sessions live as long as the workspace host process that owns them:

| Survives | Does not survive |
| --- | --- |
| Detaching | Force-stop |
| A client failure | Host replacement or crash |
| Switching workspaces | Logout or reboot |
| Reattaching | Machine failure |

### Emulation and limits

Runyte has its own terminal emulator. It supports colour (256 colours and
true colour), the usual text attributes, scroll regions, the alternate screen,
bracketed paste, application cursor keys, cursor position reports and window
titles.

#### Scrollback

`terminal.scrollback_lines` keeps 2,000 rows of history per
terminal by default, not counting the visible screen. Set it from 0 to 100,000
in the configuration or on the settings page. With 0 there is no history, but
you can still review the visible screen. A new value applies to every
terminal at once. Lowering it drops the oldest rows, and raising it can't
bring them back.

Programs on the alternate screen, such as `htop` or `vim`, have no history at
all. Inline programs such as Codex can keep an input area fixed at the bottom
while finished output scrolls above it. That output is ordinary history.

Each terminal keeps at most one frozen review. New output
and history changes don't touch it, and going back to Insert releases it. A
Finder result outside the frozen copy can't replace it, so go back to Insert
before opening newer output in review.

There is no shared memory limit for terminals. Memory grows with
the number and width of terminals, their history and their review copies.
Terminal output is never written to disk.

#### Mouse and colours

When a program asks for the mouse, clicks and the wheel inside the
pane go to it. Borders stay with Runyte. Otherwise the wheel scrolls through
history. In the desktop window, Ctrl-click (Cmd-click on macOS) follows links
even when the program has the mouse.

Programs that ask for the default foreground and background
(`OSC 10;?` and `OSC 11;?`) get the theme's colours, so they can pick a light
or dark look. A theme colour set to `reset` gets no reply.

#### Known limitations

- Programs can't change the palette (`OSC 4` is ignored) or write to your
  clipboard (`OSC 52` is ignored).
- A cell keeps up to three combining marks. More are dropped.
- Inline images (kitty graphics, sixel) are not shown.
- Resizing does not reflow wrapped lines. Emulators disagree about what a
  resized wrapped line should become, and a wrong guess corrupts a running
  full-screen program.

### Composable terminal actions

When you write your own [key bindings](custom-key-bindings.md), these are the
terminal actions behind the default keys:

| Action | Default keys | Does |
| --- | --- | --- |
| `terminal-search`, `terminal-search-regex` | `s`, `/` | Search the review, separately from search in files |
| `terminal-search-next`, `terminal-search-previous` | `n`, `N`, `)`, `(` | Move between review matches |
| `terminal-paste` | `p`, `P` | Send the selected register; the default keys then enter Insert |
| `terminal-clipboard-paste-text` | `Space c p`, `Space c P` | Send clipboard text and stay in Normal |
| `terminal-enter-input` | `i`, `a`, `I`, `A`, `o`, `O` | Go back to live output in Insert |
| `terminal-undo-paste` | `u` | Take back the last paste |

All of these keep the current mode unless a binding changes it. If nothing can
be sent, for example an empty or oversized paste, the binding stops there.
Terminal `y` copies the review selection and enters Normal, keeping the
selection. Terminal `Y` copies every row the selection touches, with line
breaks, and collapses the selection. Document `undo`, insert, append,
open-line and Replace actions have no meaning in a terminal and can't be bound
there.

<!-- navigation -->
[Contents](README.md) · [Previous: Panes](panes.md) · [Next: Git](git.md)
