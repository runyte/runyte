## Git

Runyte covers the Git work you do every day without leaving the editor: see
what changed, stage, commit, switch branches, open worktrees, read history and
blame, stash, pull and push. For anything more advanced, keep a tool such as Lazygit at hand in a [terminal](terminals.md#terminals).

Git support needs `git` on your `PATH` and a project inside a Git working
tree. Without them there is no gutter and no branch in the status line,
and the `Space g` keys are dimmed.

![Runyte comparing the index and working-tree versions of a Rust file side by side, with added and changed lines highlighted.](https://runyte.com/images/screenshots/side-by-side-diff.webp)

#### Try it

A typical commit:

1. Press `Space g g`. The **changed-file list** opens: one file per line,
   grouped into Staged, Not staged and Untracked.
2. Select a few rows (for example with `x`) and press `Tab s` to stage them.
   They move to the Staged group.
3. Press `Tab c`. A commit message buffer opens. Write the message.
4. Save it with `:w`. That is the commit.
5. Press `Tab P` to push.

`Enter` on any row of the list shows that file's diff. To read changes while an
agent makes them, use the [agent review](agent-review.md#reviewing-an-agents-changes).

Everything in Runyte's Git lists is a buffer, so the usual motions, search and
selections work in them. Their actions sit behind `Tab` (see
[Contextual actions](the-screen.md#contextual-actions-tab)).

### Git keys

| Key | Action |
| --- | --- |
| `Space g g` | Open the changed-file list |
| `Space g d` | Show the active file's unstaged diff |
| `Space g D` | Compare the active file's Git versions side by side |
| `Space g b` | Open the branch list |
| `Space g w` | Open the worktree list |
| `Space g l` | Open the commit history |
| `Space g n` | Open the commit network graph |
| `Space g f` | Search commits |
| `Space g B` | Blame the whole file |
| `Space g t` | Open the stash list |
| `Space g c` | Open the conflict list |
| `Space g r` | Look for the repository again and re-read everything from Git |

To add a key that works in all the Git lists, bind it in
[`git-lists`](key-binding-basics.md#keys-for-all-the-git-lists).

The `:git-…` commands are listed under [Commands](commands.md#commands).

### Status line and gutter

In the status line, `main ↑1 +2 ~3 -1 ?4 !1` reads as: branch `main`, one commit
ahead of upstream, two added, three modified, one deleted, four untracked and
one conflicted file. Each file is counted once, under the most important thing
that happened to it.

In the gutter, lines in tracked files get a change mark next to the line
number:

| Mark | Meaning |
| --- | --- |
| `+` | Added line |
| `~` | Modified line |
| `-` | Lines were removed here |

- Marks compare your buffer with the index, not `HEAD`, so staging a change
  removes its marks.
- Marks follow your typing, including unsaved changes.
- Untracked files, files in the middle of a merge, and binary files have no
  marks.
- On a soft-wrapped line the mark is on the first row only. When a folded line
  is itself changed, the gutter gets one more cell so both the fold `▸` and
  the mark show.

### Changed files, staging, and committing

`Space g g` opens the changed-file list. Files are grouped by whether a commit
would take them. A selection over several rows is a selection of files, and
one key acts on all of them.

```text
# main ↑1 · 2 staged · 1 not staged · 1 untracked · +105 -28

Staged
  M  +82  -12  src/app.rs
  A  +20   -0  src/git/stats.rs

Not staged
  M   +3  -16  README.md

Untracked
  ?    ·    ·  logo.png
```

| Key | Action in the list |
| --- | --- |
| `Tab s` / `Tab u` | Stage / unstage every selected file |
| `Tab S` | Stage everything unstaged and untracked |
| `Enter` | Show this row's diff |
| `Tab d` | Compare this row's versions side by side |
| `Tab o` | Open the file |
| `Tab D` | Discard the selected files' changes |
| `Tab c` | Commit what is staged |
| `Tab i` | Review everything staged for the next commit |
| `Tab p` / `Tab P` | Pull / push the current branch |
| `Tab C` / `Tab A` | Continue / abort a merge in progress |

#### Reading the changed-file list

The first row names the branch, how far it is from its upstream, how many
files are in each section, and the total lines added and removed.

Each row shows Git's own counts of lines added and removed, in the theme's
`change_added` and `change_removed` colours (green and red in the built-in
themes). An untracked file counts every line as added. A binary file, an
untracked symlink, a file over a megabyte, or an untracked directory shown as
one row can't be counted. These show `·` and are left out of the total.

A file can be in two sections at once, when you staged it and then edited it
again. Those are two separate changes. `Enter` on the staged row shows what a
commit would include, and on the unstaged row what it would leave out. After
you stage a file, the cursor follows it into its new section, so `Tab u`
undoes what you just did.

The list reads files on disk, not your buffers. A file with unsaved changes
shows its last saved state here, and its diff header says so.

#### Staging

`Tab s` stages each file as it is on disk. If a buffer has unsaved
changes, Runyte tells you. Staging a rename stages both paths, so a move is
never split.

To stage part of a file, open its diff. There `Tab s` stages the hunk under the cursor
and `Tab u` unstages it. If the file, the index or the buffer changed since
the diff was made, nothing is staged.

`:git-stage-lines` stages the selected lines from a saved file. The
selection must be one block that covers every added or changed line of one
hunk. Unsaved buffers, deletions only, several hunks, binary files, conflicts,
renames and untracked files are refused. A refused partial stage never turns
into staging the whole file.

#### Committing

`Tab c` opens a commit message buffer with the usual Git template: an empty
first line, then comments with instructions and the files to be committed.

| To | Do |
| --- | --- |
| Commit | Save the buffer: `:w` or `:wq` (`:wq` does not quit Runyte here) |
| Cancel an unchanged message | `:c` |
| Cancel an edited message | `:c!` |

The commit takes exactly what is in the index, including staging done outside
the editor. Comment lines are not part of the message, so a message line can't
start with `#`. If Git refuses the commit (no identity set, a hook says no),
the message stays in the buffer so you can fix the problem and save again.
Afterwards the pane goes back to where you started. If something else is using
your keys by then, such as Insert or Select mode in the message, a prompt or the
finder over it, or a half-typed key sequence, the message stays open and the
message line says so. `:c` closes it and goes back; use `:c!` if you have edited
it since. Saving it again commits only if you have changed the message.

Hooks run in the background, so a slow `pre-commit` doesn't freeze the editor.
A signing key that needs a password prompt fails, because there is no
terminal to ask in.

#### Discarding

`Tab D` restores the selected files to `HEAD`, throwing away both staged and
unstaged changes. It asks first and names what it will throw away.

Note that this is the one Git action here that can't be undone: the changes
were never committed, so no reflog brings them back. A file with unsaved edits
in a buffer is refused, so Git never overwrites text that exists only in the
editor. Untracked files are refused too. To delete one, use the
[explorer](files-and-buffers.md#directory-buffers), where deletions go to the
trash.

### Diffs

| Key | Opens |
| --- | --- |
| `Space g d` | The active file's unstaged diff |
| `Space g D` | The whole file twice, aligned: index on the left, working tree on the right |
| `Tab i` | Everything staged for the next commit |

In the changed-file list, `Space g d` and `Space g D` follow the selected row,
so on a staged row they compare `HEAD` with the index. Diffs are coloured by
line, with added and removed lines in the gutter colours.

The side-by-side pair is temporary, and works like
[comparing two files](files-and-buffers.md#comparing-two-files). Closing
either pane, or `:diff-off` (`:do`), removes the split and gives the pane back
to the buffer you had before.

### Branches

`Space g b` opens the **branch list**: local branches first, then the remote
branches Git already knows about.

```text
Local
  feature [↑1] [worktree: /home/me/project-feature]
* main    [↑2 ↓1] [worktree: /home/me/project]
  spike

Remote
  origin/feature   [tracked by: feature]
  origin/main      [tracked by: main]
  origin/review/42 [not tracked locally]
```

| Key | Action in the list |
| --- | --- |
| `Enter` | Check out this branch |
| `Tab n` | Create a new branch here and switch to it |
| `Tab w` | Create a worktree for this branch |
| `Tab d` | Compare this branch's tip with yours |
| `Tab D` | Delete this local branch |
| `Tab f` | Fetch this remote branch, or this local branch's upstream |
| `Tab m` | Review merging this branch into the current one |
| `Tab p` | Pull into the current branch |
| `Tab P` | Push this branch |

#### Reading the branch list

- `*` marks the current branch.
- `[worktree: ...]` names each worktree that has the branch checked out.
- `↑N` is how many commits the branch has that its upstream lacks, and `↓N`
  the other way round. `[=]` means in step, and `[gone]` means the upstream
  no longer exists. A branch that tracks nothing shows no marker.
- Remote rows are what Git has already fetched. Opening the list and
  `Space g r` don't fetch.
- `[tracked by: ...]` names every local branch whose upstream is exactly that
  remote branch.

#### Checking out

`Enter` on a local branch checks it out. On a remote branch it checks out the
local branch that tracks it. If several do, a picker opens. If none does,
Runyte creates one named after the part after the remote, so
`origin/feature/auth` gives `feature/auth`. If that name is taken, it asks for
another.

A checkout is refused while the working tree has any changes, staged,
unstaged or untracked, or while a file from the repository has unsaved edits
in a buffer. Afterwards, open files are reloaded from the new branch.

If the workspace has a running terminal, even a hidden one, Runyte asks you to
type the branch name first. The program in that terminal keeps its directory
while Git swaps the files under it, and typing the name says you know.

Opening another worktree with `Space g w` is not a checkout and doesn't ask.

#### Creating and deleting branches

`Tab n` asks for a name, creates the branch at the selected one, and switches
to it. The same refusals as for a checkout apply.

`Tab D` deletes a local branch after showing you its tip. If the branch's
commits are safe in its upstream or another local branch, `Enter` confirms. If
not, you type the branch name. The upstream check uses what was last fetched,
so fetch first if that matters.

If the branch is checked out in a worktree, deleting it offers to remove the
worktree and its persistent session too, because they mean nothing without
the branch. You always type the name for this:

```text
Delete branch enh/render-space.
This also:
  · stops and forgets session 5 (runyte-enh-render-space)
  · removes worktree /home/me/code/runyte-enh-render-space
Type enh/render-space exactly to continue.
Escape keeps it.
```

It runs from the bottom up: the session stops, the worktree goes, then the
branch. A failure at any step stops there. A dirty worktree, a lock, or a
session with unsaved buffers is reported before you are asked anything. A
branch checked out in more than one worktree, or in the worktree you are in,
can't be deleted here.

#### Creating a worktree from a branch

`Tab w` asks where to put a new worktree for the selected branch. A branch
already checked out somewhere is refused, and the message names the path. On
an untracked remote branch, Runyte creates the local tracking branch directly
in the new worktree. In `mux`, you switch to the new worktree when Git has
created it. If you have started something else by then, such as a prompt or
another file, you stay where you are, and a message says to open it from the
worktree list. In `ide`, you always stay where you are.

### Worktrees

`Space g w` (`:git-worktrees`) opens the **worktree list**: every checkout of
the repository, with `*` on the one you are in. Locked, missing and other
unusable worktrees say so on their row.

| Key | Action in the list |
| --- | --- |
| `Enter` | Switch to this worktree's persistent session, starting it if needed |
| `Tab n` | Name a new branch at this worktree's tip and create a worktree for it |
| `Tab d` | Compare this worktree's tip with yours |
| `Tab r` | Show this worktree's changes in the [agent review](agent-review.md#reviewing-another-worktree) |
| `Tab D` | Remove this worktree and its session, keeping the branch |

Switching needs the [`mux` run mode](workspaces-and-persistent-sessions.md#workspaces-and-persistent-sessions):
the editor detaches and attaches to the other worktree's persistent session.
The session you left keeps its buffers and terminals. In `ide`, `Enter`
explains this, and `Tab n` creates the worktree but leaves you where you are.

#### Removing a worktree

`Tab D` removes one worktree and never deletes its branch. It is refused if
the worktree has any changes, if a session on it has unsaved buffers, or if it
is the worktree you are in, or is locked, bare or missing.

How you confirm depends on what is at stake:

| Situation | Confirm with |
| --- | --- |
| A persistent session runs on it | The branch name (or the path, for a detached checkout) |
| Its branch has commits not in its upstream, or the upstream is gone | The branch name |
| A detached checkout | Its path |
| Otherwise | `Enter` |

```text
Remove worktree /home/me/code/runyte-enh-render-space.
This also stops and forgets session 5 (runyte-enh-render-space).
Branch enh/render-space will remain.
Type enh/render-space exactly to continue.
Escape keeps it.
```

Runyte checks everything again, stops the session, lets Git remove the
directory, and forgets the workspace's history record. This works in `ide`
too: the editor can't attach to the session, but it can still stop it.

### Committed comparisons

`Tab d` in the branch or worktree list compares the two committed tips:
yours on the left, the selected branch or worktree on the right. Uncommitted
and unsaved changes are left out, and nothing is fetched or checked out.

| Key | Action in the comparison |
| --- | --- |
| `Enter` | Show this file's diff |
| `Tab d` | Compare this file side by side |
| `Space g r` | Read the tips again |

The heading names both sides and their commits. Each row shows the path on
each side and the lines added and removed. Renames show both names, `—` marks a
missing side, and binary changes are labelled. Identical tips show
`No committed differences.`

The comparison stays on the commits it started with, even if a branch moves
while you look. Closing a diff brings you back to the same row.

### History, search, and blame

#### Commit history

`Space g l` opens the history, newest first, in pages of up to 10,000
commits.

| Key | Action |
| --- | --- |
| `Enter` | Show the commit and its diff |
| `Ctrl-n` / `Ctrl-p` | Next / previous page |
| `Space g r` | Read it again |

Each row shows the short commit ID, the author date and time in the commit's
time zone, the author and the subject. Branches and tags follow as a muted
hint. Paging is on Ctrl keys, so `l` and all other motions keep working. Only
the first page refreshes by itself.

#### Commit network

`Space g n` opens `[git network]`, a graph of the commits reachable from your
branches, the fetched remote branches, tags and `HEAD`. Each row shows a short
hash, the author's initials, the graph, a branch label, refs and the title.
Opening it never fetches.

In the graph, `*` is a commit, `+` joins a parent, and `-` and `|` draw the
lines. A `-|-` crossing passes over a line without joining it. Each line keeps
its colour, from four theme colours that repeat, so colour alone doesn't name
a branch.

Git doesn't record which branch a commit was made on, so the labels are a best
reading. A label follows a branch tip down its first parents. Where no branch
name reaches, `[in dev]` means the commit is in exactly one local branch, and
`[in dev, ...]` that it is in several. The branch named is the current one if
it has the commit, otherwise the one with the newest tip. `[?]` means Runyte
doesn't know.

| Action | Key | Command |
| --- | --- | --- |
| All refs and `HEAD` | `Tab a` | `:git-network-all` |
| `HEAD` only | `Tab h` | `:git-network-head` |
| Choose one ref | `Tab r` | `:git-network-choose-ref` |
| Next / previous page | `Ctrl-n` / `Ctrl-p` | `:git-network-next-page` / `:git-network-previous-page` |

`:git-network-ref refs/heads/main` shows one ref directly. `Space r` reads the
refs again. `Enter` on a commit shows its full detail, including every parent.

Pages hold 200 commits. The graph has at most 16 lanes, 256 refs and 10,000
commits. When a limit is reached, the first line or a note says so. Narrow the
graph to fewer refs if you hit one.

#### Searching commits

`Space g f` opens a fuzzy picker over the commits reachable from `HEAD`,
newest first. It matches the subject, the message body, the commit ID (a
prefix is enough), the author and the date. The preview shows the full
message, and `Enter` shows the commit. It covers the newest 5,000 commits and
says when it reaches that limit.

#### Blame

| Command | Shows |
| --- | --- |
| `:git-blame` | Who last changed the line under the cursor |
| `Space g B` (`:git-blame-file`) | Blame for the whole file, row by row; `Enter` shows the commit |

Both blame the text in your buffer, so an unsaved line says `uncommitted`.
Files over 4 MiB, and whole-file blame over 20,000 lines, are refused.

### Stashes

`Space g t` opens the **stash list**.

| Key | Action |
| --- | --- |
| `Tab a` | Apply the selected stash and keep it |
| `Tab D` | Drop it |
| `Space g r` | Read it again |

To create a stash, pick the command that says what goes in:

| Command | Effect |
| --- | --- |
| `:git-stash-tracked <name>` | Stash tracked changes and the index, but leave staged changes in place |
| `:git-stash-all <name>` | Stash the same and clear both the working tree and the index |
| `:git-stash-untracked <name>` | Also stash untracked files |

Every create, apply and drop asks first. Creating and applying are refused
while the repository has unsaved buffers. If applying conflicts, the stash is
kept, and `Space g c` shows the conflicts.

### Reviewed merges and conflicts

`Tab m` in the branch list reviews merging the selected branch into the
current branch. Before anything changes, Runyte shows you the outcome:
already up to date, a fast-forward, a clean merge, or conflicts, with the files
that would change. Remote branches are used as last fetched.

In the review, Cancel is selected first. `Up` and `Down` move through the files
and buttons. `Enter` opens a file's details (the diff, or the Base, Current,
Other and Result of a conflict) or presses the selected button. `a` approves
and `c` cancels. If a terminal is running, you type the branch name to
approve.

Approving merges without stashing anything and without committing. A
fast-forward is done at once. Any other merge stays in progress, even a clean
one, until you continue it and save the commit message.

#### Resolving conflicts

`Space g c` (`:git-conflicts`) lists the files in conflict, whether the merge
started in Runyte or on the command line. `Enter` opens the file at its first
conflict. It is an ordinary file: edit it, undo, save and search as usual.

| Action | Key |
| --- | --- |
| Next / previous conflict, then file | `Tab n` / `Tab p` |
| Keep Current / take Other for this conflict | `Tab o` / `Tab t` |
| Take the whole Current / Other side | `Tab O` / `Tab T` |
| Look at each side | `Tab d` |
| Stage the saved file as resolved | `Tab r` |
| Stage it even though it still has conflict markers | `Tab R` |
| Back to the conflict list | `Tab l` |

Choosing a side for one conflict is one undo step and leaves the rest of the
file alone. Saving does not mark the file resolved: `Tab r` does, after showing
you what it will stage. Undo after staging changes the file again but not the
index.

In the conflict list, `Tab c` continues the merge and `Tab A` aborts it. In the
changed-file list they are `Tab C` and `Tab A`, and an ordinary commit also
continues a merge. Continuing needs every conflict resolved, then opens the
merge message, and saving it creates the commit. Abort asks first, because it
throws away your resolutions. Closing a conflict file or the list never aborts
a merge.

For a rebase or cherry-pick, Runyte can stage resolved files, but you continue
or abort with Git. Some conflicts (submodules, structural changes) need an
external Git tool.

### Fetch, pull, and push

`Tab f` in the branch list fetches one branch. Pull and push are `Tab p` and
`Tab P`, in both the branch list and the changed-file list.

#### Fetch (`Tab f`)

On a remote branch, `Tab f` fetches that branch. On a local branch, it fetches
its upstream. Only that one remote branch is updated: no other branches, no
tags, no pruning. Your local branches and files are not touched, so unsaved
buffers don't get in the way. A local branch with no remote upstream has
nothing to fetch.

To find branches Runyte doesn't know about yet, fetch with Git itself. There
is no fetch-everything action.

#### Pull (`Tab p`)

| Situation | What happens |
| --- | --- |
| A fast-forward is possible | It just happens |
| Both sides have new commits | It shows how far apart they are and offers to replay your commits on top |
| Unsaved buffers from the repository | Refused, since pulled files are reloaded |
| Changes in the working tree | Refused |

The offer reads like
`main and origin/main have both moved on. Press Enter to replay 2 local commits on top of the 1 on origin/main`.
`Esc` leaves the branch as it was. If you press any key before the offer
opens, it doesn't open, and a message asks you to pull again.

The replay is a rebase, so there is no merge commit. It rewrites your
commits, which is why it asks. The old ones stay in the reflog. If the rebase
conflicts, Runyte aborts it, so the working tree is as it was, and says so.
Finish such a pull in your usual Git tool. Pull never stashes your changes, even
with `merge.autoStash` or `rebase.autoStash` set. If a buffer from the
repository has unsaved changes when you accept, the replay is refused. Save it
and pull again.

#### Push (`Tab P`)

`Tab P` pushes to the branch's upstream. The first time, it sets the upstream:
`origin` if it exists, or the only remote if there is just one. Push never
forces. If the remote has commits you don't, it says so and points you to
`Tab p`.

### Automatic refresh

Runyte notices changes to the working tree and the repository (the index,
`HEAD`, branches, stashes, worktrees) and refreshes in the background.
`git.refresh_interval_seconds` limits how often (see
[Automatic Git refresh](configuration.md#automatic-git-refresh)).
`Space g r` (`:git-refresh`) refreshes at once.

A refresh rewrites the Git lists and could move your cursor, so it waits
while you type, while a prompt is open, and while you have a selection in a
Git list. It runs as soon as you stop. Afterwards the cursor is on the same
commit, file, branch or hunk as before, or the nearest one if it is gone.

### Background operation and failures

Every Git operation runs in the background, so you can keep editing while it
works. A long one replaces the status line with what it is doing, how long it
has taken, and a spinner. `:git-cancel` stops it. Cancelling doesn't undo
anything, so Runyte checks the repository right after.

If you start something else before Git answers, such as a prompt, the finder
or another file, the page you asked for doesn't open over it. A message says
so, and you can ask for the page again. Moving the cursor doesn't stop a page,
except in a mode that types text, such as Insert.

The questions to delete a branch, to remove a worktree and to replay your
commits after a pull are stricter. If you press any key before one opens, it
doesn't open and nothing is deleted or replayed. A message tells you to ask
again.

Git never asks for anything. Network operations give up after two minutes,
and a login that needs a password fails with a message instead of waiting
behind a prompt you can't see. `ssh` runs in batch mode unless you set
`GIT_SSH_COMMAND`.

Runyte removes variables such as `GIT_DIR` and `GIT_INDEX_FILE` before running
Git, so starting it from inside another Git command can't point it at the
wrong repository. File names are always taken literally.

#### When Git fails

If Runyte can't read the repository, the status line shows
the error with a `:git-refresh` hint. Nothing retries by itself. Run
`:git-refresh` after fixing the problem. `:service-health` shows the last
error too.

#### A project outside Git

Git commands report
`this project is not in a Git repository; use :git-refresh to look again`.
After `git init` or a clone in the project, Runyte notices the new `.git` by
itself, and the branch appears in the status line. If the repository is above
the project root, or automatic refresh is off, run `:git-refresh`.

#### A repository that changes

Runyte uses the nearest repository that
contains the project root. Once it has one, only `:git-refresh` looks again.
After `rm -rf .git` the project is treated as outside Git. After `git init` in
a project inside a bigger repository, the new, nearer one is used. Lists of the
old repository close, but a commit message you are writing stays open.

<!-- navigation -->
[Contents](README.md) · [Previous: Terminals](terminals.md) · [Next: Language support](language-support.md)
