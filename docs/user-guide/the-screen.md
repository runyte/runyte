## The screen

This chapter names the parts of the Runyte screen and explains what each one
tells you. It also covers the help system, the mouse, and moving back and
forth between the places you have been.

![Four Runyte panes - a source file, a file explorer, a Git status list, and a terminal running btop - above the status line and the interaction line.](https://runyte.com/images/screenshots/compact-grid.webp)

### Screen layout

```text
 session strip (optional, persistent sessions only)
┌ pane title ───────────────┐┌ pane title ───────────────┐
│ gutter │ buffer viewport  ││ gutter │ buffer viewport  │   editor area
│        │                  ││        │                  │
└───────────────────────────┘└───────────────────────────┘
 global status line
 interaction line
```

| Part | What it is |
| --- | --- |
| Editor area | Most of the screen. It holds one or more panes. |
| Pane | Shows a buffer or a terminal, with a title in its top border. |
| Gutter | The left edge of a pane: line numbers, soft-wrap markers, fold markers, and Git change marks. |
| Status line | Describes the active buffer. |
| Interaction line | Shows prompts and what your last key did. |
| Session strip | In a persistent session, can list your other sessions at the top. |

#### Pane titles

The title tells you what kind of buffer the pane shows:

- `[file]` before an ordinary file path
- `[explorer]` before a directory path
- a bracketed name for everything else, such as `[git status]` or
  `[git branches]`
- `[+]` when there are unsaved changes, and `[RO]` when the buffer is read-only

#### Buffers, lists, and overlays

Most things Runyte shows open as a buffer in a pane, so you can move around,
select, search, and split them like a file. Buffers that Runyte puts together
itself, such as the explorer, the settings page, Git lists, notifications, and
help, are called **special buffers**.

Short-lived questions, such as picking one commit or confirming a file
operation, open in an overlay above the pane, or on the interaction line when
the answer is short.

For example, `Space g l` opens the Git log as a buffer you can browse, while
`Space g f` opens a commit picker that closes after one choice. Picking a
commit in either one opens the same commit-detail buffer.

Runyte keeps the eight most recently used special buffers without unsaved
changes, and closes older ones once no pane shows them. A special buffer with
unsaved changes stays until you save or discard them. A rendered Markdown page
stays as long as its document is open.

### Global status line

```
 NOR │ ide │ Workspace: /home/me/code/runyte [+]   412:17 · 34% │ 3 sel │ main ~1 │ rust-analyzer 0E 2W
```

| Part | Meaning |
| --- | --- |
| `NOR` | The input mode, in the mode's caret colour (see [Mode carets](themes.md#mode-carets)). The rest of the row keeps the theme's ordinary background. |
| `ide` | How Runyte is running: `ide` keeps everything in this process, `mux` keeps it in a persistent session, and `editor` has no workspace at all. See [Workspaces and persistent sessions](workspaces-and-persistent-sessions.md#workspaces-and-persistent-sessions). |
| `Workspace: …` | The workspace directory, followed by `(cd: …)` when `:cd` or the launch directory left the working directory somewhere else. A long path is shortened from the start with `...`. The [`editor` run mode](workspaces-and-persistent-sessions.md#editor-mode) shows `Directory: …` and no Git information. |
| `[+]` / `[STALE]` / `[RO]` | The active buffer has unsaved changes / its file or directory changed on disk since Runyte read it / it is read-only. |
| `412:17 · 34%` | The cursor's line and column, and how far through the buffer it is. |
| `↪ 412:17 · 34%` | The same, with `editor.soft_wrap` on. The arrow matches the soft-wrap marker in the gutter. |
| `3 sel` | The number of selections, when there is more than one. |
| `main ~1` | Git branch and outstanding changes. See [Status line and gutter](git.md#status-line-and-gutter). |
| `rust-analyzer 0E 2W` | The language server and its error and warning counts. |
| `E1 W2 I3` | Unread notifications by severity, in their theme colours. When space is short they shrink to the highest severity plus the total, such as `E4`. |

Fields after the position appear only when they apply. The active theme is not
shown here - `Space o t` shows and changes it.

The percentage follows the cursor, so `Z j` and the other scrolling keys don't
change it until the cursor moves. Only the first line reads `0%` and only the
last reads `100%`, so a cursor very close to either end reads `1%` or `99%`. A
one-line buffer reads `100%`.

### Interaction line

The interaction line teaches each command as you use it. Every key you press
shows up here with what it did:

| Result | Echo |
| --- | --- |
| Nothing more specific to say | The keys and the command: `g l (Move to line end)` |
| A useful result | The result: `Space e (opened /path/to/dir)`, `:c (closed file)` |
| Failed | `binding (action · failed: message)` |
| Unavailable | `binding (action · unavailable: message)` |
| Unbound keys | `No binding: g z` |

When a command waits for another key, the line shows what you typed so far and
what to type next. For example, `m r` asks for the pair to replace, and
`m r (` asks for its replacement. `Esc` cancels.

A long message is cut to fit and ends with `...` - `:not` keeps the full text.
A prompt you are typing is never cut, and notifications never replace it. A
mistyped key (`No binding: g z`) is not kept as a notification, so typos don't
flood your unread count.

#### Pasting into prompts

Single-line prompts, such as the command line, search, and Finder queries,
refuse a paste that contains control characters, including a trailing newline
or tab. Nothing is inserted, and the prompt says
`Control characters are not allowed; nothing was inserted`. Literal sequences
such as `\n` are ordinary text.

Buffers and terminals accept multiline paste, including macOS `Cmd-v` in a
terminal. In a buffer, pasted line breaks take the buffer's
[line ending](files-and-buffers.md#line-endings).

### Notifications

Errors, warnings, and messages from background work are kept as
**notifications**. When there are unread ones, the status line counts them.
`:notifications` (or `:not`) opens `[notifications]`, a read-only buffer you
can search, newest first. Opening it marks everything as read. A notification
that repeats is merged into one entry with a count, and becomes unread again.

Each entry has a local `YYYY-MM-DD HH:MM:SS` timestamp, a severity, a source,
a title, and the full details. The severity tells you what happened:

| Severity | Examples |
| --- | --- |
| `INFO` | Expected refusals, unavailable actions, empty search results |
| `WARNING` | Refusals that protect your data, such as saving a read-only buffer or a file that changed on disk |
| `ERROR` | A failure in Runyte or a program it runs: a failed Git command, host operation, file write, or language-server exchange |

An action can fail and still be `INFO`.

#### How much is kept

Runyte keeps up to `notifications.history_limit` entries, at most 1 MiB per
notification and 8 MiB per workspace. That is enough for thousands of lines of
Git output. A Git hook that prints more gets a visible truncation marker, and
still runs to the end. Output from Git commands that succeeded, and the
`:lsp-status` report, is kept as `INFO`.

### Help, hints, and the tutorial

Runyte has several kinds of help, all inside the editor:

| Command | What it opens |
| --- | --- |
| `Space ?` | Help for the buffer type you are looking at |
| `:help` or `:?` | The general Runyte manual |
| `:help <topic>` | The manual at a section, such as `:help regex`, `search`, `mouse`, `git`, `sessions`, or `lsp` |
| `:help guide` | This user guide |
| `:about` | Logo, version, and a short getting-started list |
| `:tutorial` | A guided, hands-on introduction |
| `:grammar` | The active editing grammar |

#### Key hints

Press a prefix such as `g`, `Space`, or `Ctrl-w`. A popup lists the keys that
can follow, right away.

`Space` groups commands into labelled namespaces, such as `Space g` for Git.
When a command also has a short key, the row shows both, such as
`Space s a, &`. Bindings from plugins or your configuration under a prefix
with no label are folded into one row, such as `Space =`.

The `Space l` (Language), `Space x` (Syntax), and `Space g` (Git) groups are
dimmed with a reason when their service is not ready.
You can still go into them, so each command can explain itself.

In the popup, `Ctrl-n` and `Ctrl-p` scroll. In Normal and Select, `Up` and `Down`
scroll too, unless that arrow completes a binding.

#### Contextual help (`Space ?`)

`Space ?` opens one help document per buffer type: text, the explorer, a
terminal, a Git list, and so on. It explains what the buffer is for, then
lists the keys that work there in each mode. The keys are read from the keymap
when help opens, so they show your own bindings. In a read-only buffer, keys
that would only report a refusal are left out. In a plugin's buffer, help
lists the actions `Tab` offers there.

#### Help buffers

`:help guide` (also `:help reference`) opens this whole user guide. The other
help topics are short introductions, with keys adapted to your keymap.

Help opens in ordinary read-only buffers. They scroll, search, and split, and
close with `q`, `:c`, or `Space b c`. Visible backticks in help are ordinary
text, and nothing in it is clickable.

A read-only buffer is marked `[RO]` in the pane title and the status line, and
its help title says so: `Help · RUNYTE · GIT STATUS · Read-only`.

#### The about page

`:about` shows the logo, the version, and the most useful keys, centred in the
pane. It stays centred when you resize or split, and scrolls like any
read-only buffer when it doesn't fit. The space around it is **content
padding**: it is only drawn, so search, scrolling, and clicks land on the
text.

#### The tutorial

`:tutorial` opens two panes: read-only instructions and scratch text you can
throw away. Each exercise asks you to do something, and the instructions tell
you when you have done it. Then type `:tutorial next`. You can't skip an
exercise you haven't finished. In a terminal, press `Ctrl-\` before typing the
command.

First you choose how keys are spelled: Vim-like, Helix-like, or both. This only
changes the tutorial, never how Runyte behaves. The lessons cover modes,
selecting then acting, search, multiple carets, the `Space` menu, panes,
buffer types, terminals, jump history, and persistent sessions.

| Command | Effect |
| --- | --- |
| `:tutorial` | Resume the current lesson |
| `:tutorial next` | Continue after finishing the current exercise |
| `:tutorial reset` | Start over |
| `:tutorial sessions` | Open the persistent-session lesson directly |

<a id="editing-grammar"></a>

#### The editing grammar

`:grammar` reports the active Runyte grammar. `helix` is accepted as a
configuration and command alias for `runyte`.

### Mouse

The mouse works in any terminal that reports it, as long as `editor.mouse` is
`true` (the default).

| Action | Effect |
| --- | --- |
| Click | Focus a pane and place the caret |
| Shift-click | Extend the selection |
| Ctrl-left-click in the native window (Cmd-left-click on macOS) | Follow the file path or web link under the pointer, like `gf`, including in live terminal output |
| Drag | Select, entering Select mode |
| Drag past the top or bottom row | Scroll and keep extending |
| Wheel | Scroll the pane under the pointer |
| Drag a shared border | Resize the panes on both sides; unequal spans resize their shared split |
| Alt-left-drag inside a pane | Move the pane, showing the [pane drop outline](panes.md#pane-keys) |
| Shift-Alt-left-drag inside a pane | Extend the pane into neighbouring panes |
| Right-click a selection | Copy all selections to the system clipboard, like `Space c y` |
| Double-click a directory tree row | Toggle the directory or open the file, like `Enter` |

The pane move and extend gestures can be changed under
[`keys.pointer`](custom-key-bindings.md#binding-actions). If your terminal
keeps Shift for its own text selection, assign
`pane-extend: [Ctrl-Alt-LeftDrag]` under `keys.pointer`.

#### Selecting with the mouse

A click selects the character under the pointer, and a drag covers the
characters it started and ended on. Dragging past the edge of a
pane scrolls. Move back inside or release the button to stop.

Right-click copies and leaves the selections alone. The interaction line says
`right mouse click (yanked to system clipboard)`. In PDF and image previews, a
right drag pans instead.

#### Terminals and links

A click focuses a live terminal in Insert mode. In a terminal you are
reviewing, a left drag selects text and right-click copies it.

In the native window, Ctrl-left-click (Cmd-left-click on macOS) follows the
file path or link under the pointer, like `gf`, in documents and in terminals.
A URL wrapped over several terminal rows works from any of them, and the click
is never sent to the program. The interaction line names the result, such as
`Ctrl-left-click (opened https://example.com in the default browser)`.

#### Keeping your terminal's text selection

While Runyte uses the mouse, your terminal's own text selection doesn't work.
To keep it, set `editor.mouse: false` and restart.

### Jump history

Runyte remembers where you have been in each pane, so you can go back.

| Key | Moves through |
| --- | --- |
| `Ctrl-o` / `Ctrl-i` | Every recorded position, including terminals and positions within one file |
| `Alt-o` / `Alt-i` | The same history, stopping only on a different buffer or terminal |

`Alt-o` leaves a document in one press, even if you jumped through several
places in it.

Closing a buffer with `:c` or `Space b c` keeps every pane. Each pane goes back
to its own most recently used buffer. If there is none, it gets a new scratch
buffer.

### Contextual actions (`Tab`)

In Normal and Select modes, `Tab` asks what can be done with the thing under
the cursor. In a Git buffer it opens an action menu. In a file with a language
server it opens the code actions, or says there are none. The explorer, lists,
and plugin buffers offer their own actions.

In an action menu:

| Key | Effect |
| --- | --- |
| Arrows or `j` / `k` | Move |
| `Enter` | Run the selected action |
| The action's key | Run that action directly |
| `Esc` | Cancel |

Each row shows the action's key, its name, whether it acts on the row or the
whole buffer, and what it does. These keys belong only to the open menu, so
`s`, `n`, `p`, and the rest keep their normal meaning everywhere else.

<!-- navigation -->
[Contents](README.md) · [Previous: First steps](first-steps.md) · [Next: Key bindings](key-bindings.md)
