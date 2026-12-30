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
   `l` on a file lists its hunks first, and `Enter` on one opens the diff
   there.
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
| `Space a f` | Show or hide the feedback |
| `Space a s` | Paste the feedback into a terminal |
| `Space a p` | Take a [snapshot](#snapshots) of the working tree |
| `Space a w` | Choose the [worktree](#reviewing-another-worktree) to review |

`Ctrl-w r` also works while you type in a terminal.

### The changed files

The tree starts with every file that differs from the last commit: staged,
unstaged and untracked. Before the first commit it lists all files. Each row has
a letter for the kind of change and the number of added and removed lines. `[+]`
marks a file with unsaved edits in Runyte, which the diff doesn't have.

| Key | Action |
| --- | --- |
| `j`, `k`, `g g`, `G` | Move |
| `h`, `l` | Close or open a directory, or the hunks of a file |
| `Enter` | Open the diff of the file, at the selected hunk if one is |
| `c` | [Choose what is compared](#what-the-review-compares) |
| `/`, then `n` and `N` | Search |
| `g w` | Jump to a row by its label |
| `Esc` | Go to the panes |

The tree is as current as the rest of Runyte's Git information: it follows
[`git.refresh_interval_seconds`](configuration.md), and `:git-refresh` reads it
again at once. When you open the review from a changed file, its row is
selected.

Changes that are only in a submodule's own files are not listed. The changes
of another worktree are listed when you
[review that worktree](#reviewing-another-worktree).

#### Reviewing another worktree

The review reads the worktree your session is in. It can read another
**worktree** of the same repository in its place, for example the one an agent
works in. Your session, its Git information and your own panes stay as they
are.

| Key | Action |
| --- | --- |
| `Space a w` | List the worktrees and choose the one to review |
| `c` in the tree, then `Another worktree…` | Open the same list |
| `Tab r` in the [worktree list](git.md#worktrees) | Review the worktree on the selected row |

`Space a w` opens the list from anywhere. When you choose a row, the review
reads that worktree, and it opens if it isn't open. `Tab r` does the same for
the selected row of the worktree list, without a list in between.

The list names each worktree by its directory and its branch, and marks the
one you review as `current`. Your own worktree is in the list, marked
`this project`. Choose it to go back. A bare worktree and one whose directory
is missing are left out.

The title of the tree names the worktree by the last part of its directory,
for example `[changes: diff-trailing · since main]`. The title has no name
while you review your own worktree.

Everything in the review is then about that worktree: the changed files and
their hunks, the diff, the file that `Space a e` opens, the `[+]` mark, the
choices under `c` and the snapshots. The terminal below the diff stays.

| You choose | The review starts with |
| --- | --- |
| Another worktree | Everything since the branch your session has checked out, for example `since main` |
| Another worktree, while your session has no branch checked out | Uncommitted |
| Another worktree that has the same branch checked out as your session | Uncommitted |
| Your own worktree | Uncommitted |

Runyte says why when another worktree starts with uncommitted changes. `c`
chooses another comparison. Runyte doesn't keep that choice for the worktree:
when you choose the worktree again, it starts as the table says.

The tree is read as often as it is for your own worktree, and `:git-refresh`
reads it at once. The open diff follows the file on disk in that worktree.

If the worktree can't be read, for example because its directory was removed,
the tree says why. Press `Space a w` and choose another one.

When you [remove the worktree](git.md#removing-a-worktree) that you review,
the review reads your own worktree again before Git removes the directory, and
Runyte says so. The review stays with your own worktree if the removal fails.

#### What the review compares

`c` in the tree lists what to compare. The title of the tree names the current
choice, for example `[changes: since main]`. The comparisons are of the
worktree you review: its last commit, its index, its branch and its files on
disk.

| Choice | Old side | New side |
| --- | --- | --- |
| Uncommitted | The last commit | The files on disk |
| Staged | The last commit | The index |
| Since a branch | The commit where your branch left that branch | The files on disk |
| One commit | The parent of the commit | The commit |
| Since a snapshot | The files as they were when you took the [snapshot](#snapshots) | The files on disk |

**Uncommitted** is what the review starts with. **Staged** is what `git commit`
would record now. **Since a branch** is everything the current branch adds to
another one: its commits, and what is staged, unstaged and untracked on top of
them. **One commit** is what that commit changed. A merge is compared with its
first parent, and the first commit of a repository with no files at all.

When Git knows the default branch of `origin`, the list offers it by name, for
example `Since origin/main`. The row below it, `Since another branch…`, lists
every local and remote branch. Without a default branch that row is
`Since a branch…`. `One commit…` lists the commits of the current branch,
newest first, up to 5,000. Type in either list to narrow it. The last row,
`Another worktree…`, lists the [worktrees](#reviewing-another-worktree).

The choice stays until the session ends or you review another worktree, also
while you are in your own panes. The tree shows what it has until the changes
of the new choice are read.

Some comparisons can't be made. Two branches without a common commit have no
place where one left the other, and two branches that were merged both ways can
have several. Runyte then says why, and the tree keeps the comparison it has.
The place where your branch left the other one is looked up at every refresh,
so it follows a rebase or a merge of that branch into yours.

Untracked files are listed only where the new side is the files on disk. For
staged changes, a file with merge conflicts has the letter `U` and no staged
text.

#### Snapshots

A **snapshot** records the files of the working tree as they are at one moment,
so that you can see later what changed after it. Take one before you give an
agent its next task. When the task is done, the comparison with the snapshot
shows that task alone, without the earlier work that isn't committed yet.

`Space a p` takes a snapshot of the worktree you review, while the review is
open. Runyte says which one it is, for example `took snapshot 3 (14:32)`, and
the tree keeps the comparison it has. `c` then offers the snapshot as
`Since snapshot 3 (14:32)`. Runyte never takes a snapshot by itself.

Each worktree has its own snapshots. `c` offers the ones of the worktree you
review, and Runyte keeps the others while you review elsewhere. The numbers
count every snapshot of the session, so a number names one snapshot.

A snapshot holds every tracked file as it is on disk, and the untracked files
that Git doesn't ignore. Whether a change was staged makes no difference. Some
untracked files are left out, and the notice says how many and why:

- a directory that is a Git repository of its own
- a file over 4 MiB
- a file that Git would store through a content filter, such as Git LFS
- everything under `.runyte/`
- a link or another special file

A file that was left out is listed as new when you compare with the snapshot,
also if it didn't change. Runyte refuses a snapshot of more than 2,000
untracked files, or of untracked files with more than 64 MiB together, and
writes nothing then. Ignore or remove the files that are no part of the work,
such as build output, and take it again.

In the comparison, a file that was untracked when you took the snapshot is
listed only if its content changed since, as a modified file. Committing the
work doesn't change the comparison.

##### Where a snapshot is stored

Taking a snapshot writes into the object database of the repository, under
`.git`. Git stores the content of every changed tracked file and of every
untracked file that it doesn't ignore, and one list of all files, as objects.
A changed tracked file that Git stores through a content filter goes through
that filter, as it does for `git add`.

Nothing refers to these objects: no branch, no tag, no stash and no other
reference. So they are never pushed, and no Git command lists them among your
work. They stay on your disk until Git's garbage collection removes them. By
default `git gc` removes objects that nothing refers to once they are two
weeks old. Git has no schedule for it: it runs by itself only when a
repository has gathered enough loose objects, so in a quiet repository they
can stay much longer.

This includes a secret in a file that Git doesn't ignore, such as a `.env`
file that is missing from `.gitignore`: its content is stored in the
repository until the garbage collection removes it. To remove such objects at
once, run `git prune --expire=now`. It removes every object that nothing
refers to, also those of work you might want to recover, such as a dropped
stash.

Nothing is written unless you take a snapshot. Taking one changes neither
your files, the index, your branches nor the stash.

Runyte itself only remembers which snapshots you took, and only in memory:

- the five newest of each worktree, so a sixth forgets the oldest of that
  worktree
- for a week at most
- until the session ends, or the project has another repository

A snapshot that Runyte has forgotten is no longer offered. If the tree compares
with it at that moment, it goes on doing so until you choose something else.
When Git has removed the objects of a snapshot, Runyte says that the snapshot
is gone, and the tree compares uncommitted changes again.

Comparing with a snapshot reads the content of the files that were untracked
when it was taken, to tell whether they changed. It does so for up to 4,096
files. Beyond that, and for such a file that is over 4 MiB now or has a
content filter now, the file is listed as modified without line counts.

#### The hunks of a file

`l` on a file lists its hunks below it, and `l` again goes to the first one.
`h` on a hunk goes back to the file, and `h` on the file puts the hunks away.

```text
M emulator.rs                 +9 -3
    118 save_cursor           +2 -1
    642 resize                +7 -2
```

A row has the number of the first changed line in the file as it is now, and
the lines the hunk adds and removes. Where Runyte knows the language, the
function, type or heading around that line follows the number. `Enter` opens
the diff at that line. If the first change of the hunk only removes lines, the
caret is on the old side, at the first removed line.

The hunks are the ones the diff shows: changes with fewer than seven unchanged
lines between them are one hunk. New, deleted and renamed files have them too.
A file without lines to compare says why in their place, for example
`binary file`, and a file that no longer differs says `no changed lines`.

Nothing is read for a file until you open its hunks. They are made from the
same two texts as the diff, whatever the review compares. After that the list
follows the file at the pace of the tree, and the file in the open diff
follows the diff. The selection stays on its hunk when lines above it come and
go. If the hunk is gone, the nearest one is selected. `/` also finds the text
of a hunk's row.

### The diff

The old side is the file in the last commit. The new side is the file on disk,
also when you have it open with unsaved edits. Both are read-only.

With [another comparison](#what-the-review-compares) the two sides are the ones
it names, and so are the titles:

| Comparison | Old side | New side |
| --- | --- | --- |
| Uncommitted, Since a branch | `[1a2b3c4 path]` | `[on disk path]` |
| Staged | `[1a2b3c4 path]` | `[staged path]` |
| One commit | `[1a2b3c4 path]`, the parent | `[9f8e7d6 path]`, the commit |
| Since a snapshot | `[snapshot 3 path]` | `[on disk path]` |

Only the files on disk are watched. A staged text follows the Git refresh, and
the text of a commit doesn't change. Two texts that are both in Git are
compared as Git stores them, so a content filter doesn't prevent the diff and
line endings are not converted.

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
text the lines are from: `working tree`, `staged`, `commit` with the commit's
short id, `snapshot` with its number, or `unsaved` for a file with edits that
aren't saved. Deleted
lines of a unified diff are quoted from the old file. A selection with lines of
both files is quoted as it stands, as a `diff` block.

The path above the lines is one that the agent in your session can open:

| The file is | The path |
| --- | --- |
| Inside the directory of your project | Relative to that directory, for example `src/x.rs`. A worktree inside your project is named this way too: `.agents/worktrees/diff-trailing/src/x.rs`. |
| In a worktree that you review, outside the directory of your project | The full path, with `/` between its parts |

There is one feedback buffer. Each `Space a c` adds an entry at its end, and
you can edit all of it. In the review it takes the place of the terminal below
the diff. In your own panes it opens in a split. `:q` puts it away and keeps
its text. Where there are no lines of a file to quote, such as in a terminal,
`Space a c` only goes to the buffer.

`Space a f` shows the feedback buffer without quoting anything, in the same
place, with the caret on its last line. Before the first quote the buffer is
empty. `Space a f` in the buffer puts it away again and keeps its text:

- The terminal that it covered comes back and has the focus.
- A split that was opened for the buffer closes, and so does the area below
  the diff if the review had no terminal there. The pane you came from has the
  focus again.
- Any other pane goes back to what it showed before, at the place you left.
  This is the case in a maximized pane, which isn't split, and in a pane where
  you chose the buffer from the list of buffers.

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
it quotes such a file. This is the same for a file of another worktree.

<!-- navigation -->
[Contents](README.md) · [Previous: MCP server](agent-access-to-workspace-context.md) · [Next: Plugins](plugins.md)
