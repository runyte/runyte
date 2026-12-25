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
pane no terminal is shown until you choose one with `Space a t`.

It is the same terminal as in your own pane, not a copy. Its size changes when
the review shows it, as it does in zen, and changes back when you leave.
`Space a h` hides it and gives the diff the full height, and the program keeps
running. On a low screen the terminal starts hidden. When the program ends, its
area closes.

### What agents can read

An agent with a [grant](agent-access-to-workspace-context.md) sees the panes
that are visible, so during a review it sees those of the review. A diff is
private in the same cases as its file.

<!-- navigation -->
[Contents](README.md) · [Previous: MCP server](agent-access-to-workspace-context.md) · [Next: Plugins](plugins.md)
