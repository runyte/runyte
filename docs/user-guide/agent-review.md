## Reviewing an agent's changes

The **agent review** is a second set of panes for reading what an agent
changed while it works. It has the changed files in the sidebar, the diff of
one file beside it, and the agent's terminal below. Your own panes stay as they
are, and one key takes you there and back.

You choose what to read. Runyte doesn't rank, summarize or approve changes, and
it doesn't detect which program is an agent.

The review needs a project in a Git repository. It isn't available in `editor`
mode.

#### Try it

1. In the terminal your agent runs in, press `Ctrl-w r`. The review opens with
   that terminal below, and the changed files are focused.
2. Move with `j` and `k`, and press `Enter` on a file. Its diff opens.
3. Read on while the agent works. The diff follows the file.
4. Press `Ctrl-w r` again. You are back in the agent's prompt.

### Review keys

| Key | Action |
| --- | --- |
| `Space a r`, `Ctrl-w r`, `:agent-review` (`:review`) | Go to the review, or back to your panes |
| `Space a d` | Switch the diff between side by side and unified |
| `Space a e` | Open the file itself at this line |
| `Space a t` | Choose the terminal below the diff |
| `Space a h` | Hide or show that terminal |
| `Space a c` | Quote the selected lines as feedback |
| `Space a s` | Paste the feedback into a terminal |

`Ctrl-w r` also works while you type in a terminal.

### The changed files

The tree lists every file that differs from the last commit: staged, unstaged
and untracked. Before the first commit it lists all files. Each row has a letter
for the kind of change and the number of added and removed lines. `[+]` marks a
file with unsaved edits in Runyte, which the diff doesn't have.

| Key | Action |
| --- | --- |
| `j`, `k`, `g g`, `G` | Move |
| `h`, `l` | Close or open a directory |
| `Enter` | Open the diff of the file |
| `/`, then `n` and `N` | Search |
| `g w` | Jump to a row by its label |
| `Esc` | Go to the panes |

The tree is as current as the rest of Runyte's Git information: it follows
[`git.refresh_interval_seconds`](configuration.md), and `:git-refresh` reads it
again at once. When you open the review from a changed file, its row is
selected.

Changes that are only in a submodule's own files are not listed, and neither
are changes in another worktree. That worktree has its own session.

### The diff

The old side is the file in the last commit. The new side is the file on disk,
also when you have it open with unsaved edits. Both are read-only.

The diff opens side by side, or unified if there is little room. `Space a d`
switches, and Runyte keeps the form you chose until the session ends. One diff
is open at a time. Opening another file replaces it, and coming back to a file
returns to the line you were at.

When the file changes, the diff changes with it and the line you are reading
stays where it is. While you have text selected, the diff waits and its title
says `[changed]`.

`Space a e` opens the real file in place of the diff, so you can edit it.
`Ctrl-o` leads back to the diff. `:q` closes the diff, and `:q` in the last pane
of the review goes back to your own panes.

Some changes have no lines to show. A binary file, a file over 4 MiB, a link, a
submodule and a change of only the file mode or the line endings say so in place
of a diff. So does a file that Git stores through a content filter, such as Git
LFS: its old text would be the filter's text and not the file's.

### The terminal below

The terminal you open the review from is shown below the diff. From any other
pane it is the terminal that last received [feedback](#feedback-on-lines), and
before any was sent no terminal is shown until you choose one with `Space a t`.

It is the same terminal as in your own pane, not a copy. Its size changes when
the review shows it, as it does in zen, and changes back when you leave.
`Space a h` hides it and gives the diff the full height, and the program keeps
running. On a low screen the terminal starts hidden. When the program ends, its
area closes.

### Feedback on lines

Select the lines you want to comment on and press `Space a c`. They are quoted
into the **feedback buffer**, with the file and line numbers above them and an
empty line below for your comment:

````text
src/terminal/emulator.rs:642-643 (working tree)
```rust
b"7" => {
    self.save_cursor();
```
The saved position is lost when the screen is resized.
````

This works on either side of a diff, in a unified diff and in an ordinary file.
Without a selection the line under the caret is quoted. The label says which
text the lines are from: `working tree`, `commit` with the commit's short id
for the old side, or `unsaved` for a file with edits that aren't saved. Deleted
lines of a unified diff are quoted from the old file. A selection with lines of
both files is quoted as it stands, as a `diff` block.

There is one feedback buffer. Each `Space a c` adds an entry at its end, and
you can edit all of it. In the review it takes the place of the terminal below
the diff. In your own panes it opens in a split. `:q` puts it away and keeps
its text. Where there are no lines of a file to quote, such as in a terminal,
`Space a c` only goes to the buffer.

`Space a s` pastes the feedback into a terminal, shows that terminal and
focuses it. It does **not** press `Enter`: you read what arrived and submit it
yourself. The title of the buffer names the terminal that will receive it:

| Title | The feedback goes to |
| --- | --- |
| `[feedback] → #2 claude` | The terminal below the diff, while the review is open. Otherwise the terminal that received feedback last. |
| `[feedback] → sending asks which terminal` | A terminal you choose from a list of the running ones, most recently used first. |

After the paste the buffer is empty, and `u` in it brings the text back. If the
paste fails, the text stays.

A program that hasn't turned on bracketed paste takes every line break as
`Enter`, so a shell would run the quoted lines as commands. Runyte doesn't send
feedback of more than one line to such a program, and says why. Agent programs
with a prompt of their own usually turn bracketed paste on.

The terminal that received feedback last is remembered until its program ends
or the session does. When you open the review from a pane that is not a
terminal, that terminal is shown below the diff.

### What agents can read

An agent with a [grant](agent-access-to-workspace-context.md) sees the panes
that are visible, so during a review it sees those of the review. A diff is
private in the same cases as its file, and the feedback buffer is private once
it quotes such a file.

<!-- navigation -->
[Contents](README.md) · [Previous: MCP server](agent-access-to-workspace-context.md) · [Next: Plugins](plugins.md)
