# Agent review

Status: active. Tracking issue:
[#373](https://github.com/runyte/runyte/issues/373). Steps 1 to 8 are
implemented. Step 9, reviewing another worktree
([#404](https://github.com/runyte/runyte/issues/404)), is built in its first
round.

`:agent-review`, with the alias `:review`, switches to a second pane
arrangement for the same workspace. It has room for a tree of changes, the diff
the person chooses, and the agent's terminal. The same command goes back.

```text
┌ Changes: uncommitted ────┬ emulator.rs ────────┬ emulator.rs ─────────┐
│ ▾ src/terminal/          │ HEAD                │ working tree         │
│     M emulator.rs +38 -4 │                     │                      │
│     M mod.rs      +22 -9 │   (the diff chosen in the tree)            │
│ ▸ docs/                  ├ [terminal #2] claude ──────────────────────┤
│   A notes.md      +22 -0 │ > Working on the parser tests…             │
└──────────────────────────┴────────────────────────────────────────────┘
```

## Principles

- **The person decides what to look at.** Runyte lists every change. It doesn't
  open a diff, move to the next change, rank, group by importance or hide
  anything by itself, and it doesn't require a "reviewed" state.
- **No agent detection.** Runyte doesn't know whether a terminal runs an agent,
  which one, or whether it is waiting. Rules use only what the person did.
- **The review follows the disk.** Agents write files, so the tree and the diff
  show files as they are on disk, not unsaved text in Runyte.
- **Going back restores the panes.** Splits, sizes, floating panes, zen or
  fullscreen, focus and mode are as the person left them. The contents go on:
  files may have changed and programs may have printed more.

## Work items

| Step | Issue | Result |
| --- | --- | --- |
| 1 | [#374](https://github.com/runyte/runyte/issues/374) | A second pane arrangement and the command |
| 2 | [#375](https://github.com/runyte/runyte/issues/375) | The changes tree, `HEAD` against the working tree |
| 3 | [#376](https://github.com/runyte/runyte/issues/376) | The live diff |
| 4 | [#377](https://github.com/runyte/runyte/issues/377) | The terminal below the diff |
| 5 | [#378](https://github.com/runyte/runyte/issues/378) | Feedback on selected lines |
| 6 | [#379](https://github.com/runyte/runyte/issues/379) | Hunks in the tree |
| 7 | [#380](https://github.com/runyte/runyte/issues/380) | Other comparisons |
| 8 | [#381](https://github.com/runyte/runyte/issues/381) | Snapshots |
| 9 | [#404](https://github.com/runyte/runyte/issues/404) | Another worktree of the repository as what the review reads |

Steps 1 to 4 are the first usable version. They are built on one integration
branch, `feat/agent-review`, and proposed for `main` together, because a command
that opens an empty arrangement is of no use by itself. Steps 5 to 8 are
separate pull requests to `main`.

Steps 1 to 8 are implemented. [Changes made while building](#changes-made-while-building)
lists where the result differs from the sections below.

## Terms

"Review" already names terminal review and the Git merge review. New text and
identifiers use these terms, and step 1 adds them to
`context/reference/ui-vocabulary.md`:

- **Agent review**: the feature. Never "review mode", which is the terminal's.
- **Arrangement**: the panes, splits, floating panes, maximized view and focus
  that belong together. The **main arrangement** and the **review
  arrangement** are the two that exist.
- **Review screen**: the review arrangement as the user guide and the issues
  call it.
- **Changes tree**: the sidebar of the review arrangement.
- **Feedback buffer**: the editable text that is sent to a terminal.

## Starting point (2026-12-25)

- `App` in `src/app.rs` owns one `layout`, one `floating`, one `maximized`, an
  `active_pane`, and one `panes` map. `visible_pane_ids` in
  `src/app/floating.rs` is the one answer to which panes are shown.
- Hidden floating panes are already in `panes` without being visible. Some
  loops still go over every pane. `send_target_terminal` in
  `src/app/terminal_workflows.rs`, for example, calls each of them visible.
- `move_terminal_to_pane` removes a terminal from every other pane, so a terminal has
  one presentation. Preparing a frame resizes only the terminals it shows.
- The directory tree in `src/directory_tree.rs` reads directories lazily and
  can't represent a deleted file. Its snapshot carries a path, an entry kind and
  a label for each row.
- `DiffSession` in `src/diff_view.rs` compares two live buffers. Comparisons of
  larger files run in the background through `src/app/diff_work.rs`. Lines are
  compared without their line endings.
- `src/file_monitor.rs` watches the files and directories of open buffers, and
  only those. Virtual buffers have no observation.
- Automatic Git refresh starts at most once per `git.refresh_interval_seconds`
  (60 by default; 0 turns it off) and only while `has_visible_git_state` finds
  a visible pane with a file or a Git list.
- `src/git/patch.rs` parses hunks for partial staging. It refuses new, deleted,
  renamed and binary files on purpose.
- The existing revision comparison compares two commits. It has no merge base
  and no working tree.

## 1. Two arrangements

### Model

A new `Arrangement` holds everything that belongs to one set of panes:

- `layout`, `floating`, `maximized`, `active_pane` and
  `previously_focused_pane`;
- the editing mode and the binding mode;
- the sidebar's visibility, focus, and the mode to return to from it.

`App` keeps the fields of the visible arrangement where they are and stores the
other one in `parked: Option<Parked>`, with which of the two it is. Switching
exchanges them. The roughly 40 uses of `self.layout` keep working on the visible
arrangement without a change.

A switch also cancels what belongs to the moment and not to an arrangement:
pane moves, resize drafts, drags, prompts, a pending operator or key sequence,
jump labels, completion, hover and search previews.

Both arrangements' panes stay in the one `panes` map. This is needed: edits
move the selections of every pane that shows a buffer, and pane numbers must
not be reused. The cost is that code using `panes` also sees parked panes.
Step 1 therefore reviews every such use (about 80 places) and puts it in one
of three groups:

| Group | Uses | Examples |
| --- | --- | --- |
| Keep a pane's state valid | All panes | Mapping selections through an edit, replacing a closed buffer, dropping an exited terminal |
| Decide what the person sees or means | Panes of the visible arrangement | Which terminal to send to, focus movement, pane numbers, Git refresh, a deliberate selection that delays a refresh, the panes agents can list |
| Count or remove panes | Panes of the visible arrangement | `only_window`, which keeps one pane and removes all others, and every "is this the last pane" test on `panes.len()` |

Helpers name the groups, so later code has to choose: `arranged_pane_ids()` for
the visible arrangement, with its hidden floating panes, and plain `panes` for
state.

### Terminals

A terminal has at most one presentation **in each arrangement**, so at most one
is visible. `reveal_terminal_buffers` clears the other panes of the visible
arrangement only. A parked pane keeps its terminal, also in a floating pane.

`remove_pane` works on the arrangement that the pane belongs to. Today it changes
only the visible layout and floating state, so removing a parked pane would leave
a layout that names a missing pane. When a terminal closes, its floating pane and
the review's terminal area are removed from whichever arrangement has them,
together with the parked floating state's own records of that terminal.

Code that looks for "the pane of this terminal" can now find two.
`begin_parent_wait`, `covered_terminal` and `send_target_terminal` do this
today. They change to a helper, `pane_of_terminal`, that looks in the visible
arrangement first. A file that a program opens with `$EDITOR` or `runyte
--wait` during a review therefore covers the terminal in the review
arrangement, and finishing it returns to the terminal there. If the terminal is
only in the parked arrangement, the file covers its pane there, and a notice says
which terminal waits for a file. The visible panes don't change.

The one terminal has one size, one scrollback and one terminal review state,
whichever arrangement shows it. Consequences:

- A switch that shows it in another size resizes the program, as zen does.
  Narrowing cuts retained lines that are longer than the new width. That is the
  present behavior of every resize, and a review doesn't avoid it.
- It must be resized once, to its real size. `move_terminal_to_pane` uses 80×24
  for a pane that has no area yet, so the switch computes the new geometry
  first.
- A terminal that isn't shown by the visible arrangement keeps its size.

### Command and keys

- `:agent-review`, alias `:review`. The action is `agent-review`.
- `Ctrl-w r` in every mode that has pane keys, including Insert in a terminal,
  because the person usually starts in the agent's terminal.
- `Space a` opens an **Agent** menu: `r` toggles the review. Later steps add
  their actions to it.

Both keys are free in the Runyte preset and in the Vim-style preset. The
keymap register gets their rows.

The command is refused, with the reason and without changing anything, in
`editor` mode and when there is no Git repository. Repository discovery may
still be running just after start; the refusal then says so.

### Rules

- The review arrangement is created on first use and kept until the session
  ends. It isn't saved to disk, like the main arrangement.
- Its first form is a diff area with a short read-only page that says to choose
  a change, and the terminal area below when there is a terminal. Its panes are
  ordinary panes. The person can resize, split, move, maximize and close them.
- The first time, focus is in the changes tree. Later it is where the person
  left it in the review.
- The review remembers which panes are its diff area (one, or two side by side)
  and its terminal area (one or none). When the person closes them, the next
  action that needs one creates it again at its default place.
- `:q` in the last pane of the review arrangement goes back instead of leaving
  Runyte. `:qa` keeps its meaning and its checks cover buffers of both
  arrangements.
- Actions that open a file or a terminal work in the visible arrangement.
- A persistent session keeps both arrangements in the host. Attaching shows the
  one that was visible, and the session preview describes that one.

## 2. Changes tree

### Reading the changes

A new read-only Git request returns a **change set**: the comparison it
describes, the commit it used, and one entry for each file with its path, the
old path of a rename, the kind of change, the old object, line counts or
"binary", and the file mode. It covers the whole repository, also when the
workspace is a directory inside it. One refresh reads:

1. The changes and their line counts in **one** command, so that a file written
   in between can't make them disagree:

   ```text
   git -c diff.autoRefreshIndex=false --literal-pathspecs diff
       --no-ext-diff --no-textconv --no-color --find-renames -l1000
       --ignore-submodules=dirty --raw --numstat --no-abbrev -z HEAD --
   ```

2. `git ls-files --others --exclude-standard -z` for untracked files. `git
   status` is not used for these, because it shows a new directory as one row
   and can be configured to show none.
3. The status, which every refresh reads already, for unmerged files. A
   comparison with `HEAD` reports them as ordinary modifications.

**The request must not write the index.** `git diff` refreshes the index by
default, even with `--no-optional-locks`, and would then compete for
`index.lock` with the agent's own `git add` or commit. The option above
prevents that. In return, a file whose time changed but whose content didn't is
listed as modified:

- A text file then has no line count record at all. Such an entry is dropped.
- A binary file has the same `-`, `-` record as one that really changed. An
  entry for a binary file with an unchanged mode is therefore dropped when the
  status of the same refresh doesn't list the file.

The comparison runs configured content filters on changed files, as every status
read already does. It adds no other way to run a program.

Special cases:

- **No commit yet.** The empty tree of the repository's hash format takes the
  place of `HEAD`.
- **A file removed from the index but still on disk** is reported both as
  deleted and as untracked. It becomes one modified row, with counts that Runyte
  computes, or no row when the texts are the same.
- **A file renamed without telling Git** is a deleted and an untracked file, and
  has two rows.
- **Untracked files** are counted under the limits the changed-file list has.
  Past them a row has no counts. At most 10,000 are listed. A last row, which has
  no path and can't be opened, gives the number left out.
- **A symbolic link, a submodule or an untracked repository** has a row and its
  own short text in place of a diff. A submodule is listed when its commit
  changed. Changes inside it are not read.
- **Unmerged files** have the conflict letter. `Enter` opens the diff against the
  file with its conflict markers.
- **A staged change undone in the working tree** has no row, because the file
  equals `HEAD`. The changed-file list still shows it.

All reads happen in the Git service, off the interface thread, under its
existing output limit. If the limit is reached, the tree says that there are too
many changes to list rather than show a part of them as if it were all.

### Updating

The tree is read when the review opens and then follows Runyte's automatic Git
refresh. The change set becomes one more part of `RefreshSpec`, including its
`covers`, `merge` and request key, and a visible changes tree counts in
`has_visible_git_state`. Without the latter, a review with only virtual buffers
and a terminal would never refresh. Then the existing rules hold:

- `git.refresh_interval_seconds` limits how often it updates.
- `:git-refresh` updates it at once.
- With the interval at 0, it updates only when the review opens and on
  `:git-refresh`.

A new change set replaces the old one as a whole. The selection stays on the
same path. If that path is gone, it moves to the nearest following row, then the
nearest preceding one. Expanded directories are remembered by path. The scroll
position keeps the selected row where it is on the screen. New directories
start expanded, because the tree contains only changes.

Before the first change set the tree says that it is reading changes. If the
read fails, it keeps the old rows and shows the reason. Without changes it says
`No uncommitted changes since 1a2b3c4`, with the commit, because an agent that
commits its work leaves this comparison empty until step 7 adds others.

### Model and presentation

`ChangesTree` is a separate model in `src/changes_tree.rs`. It is built from a
change set and never reads the filesystem. Both trees produce rows for one
presentation:

- `DirectoryTreeSnapshot` becomes a **sidebar tree** snapshot. A row gains an
  optional status letter, line counts, and an unsaved marker, and its path becomes
  optional. The terminal and
  the desktop window draw both trees with the same code. The wire values change,
  so the private protocol version increases.
- Movement, page movement, expanding, search, `gw` labels, pointer input and
  border resizing move from the directory tree to code that both use.
- The changes tree has its own key table with the directory tree's keys for
  movement, expanding, search and `Enter`. The filesystem keys (`n`, `d`, `m`,
  `r`) and the keys for splits and numbered panes are not bound.
- The sidebar shows one tree. In the review arrangement that is the changes
  tree, and the actions that show or focus the sidebar apply to it. The
  directory tree keeps its state and returns with the main arrangement.
- Status letters and counts carry the meaning; color only supports them.
- The sidebar's width is remembered for each tree. As today, the sidebar is
  hidden on a narrow screen and in a maximized view.

`[+]` marks a file that has unsaved edits in Runyte. `:agent-review` from a
changed file selects its row and doesn't open it.

## 3. Live diff

### Sides

Each side is a read-only virtual buffer with its own identity, so it can't be
mistaken for the file and is never saved.

- **Left**: the old object from the change set, read by its object ID. It is
  empty for a new file. Its title has the short commit ID and not only `HEAD`,
  because the branch can move before the next Git refresh.
- **Right**: a **disk projection** of the file. It is empty for a deleted file.

The right side isn't the ordinary buffer because Runyte keeps the text of an
open file that changes on disk and marks it `[STALE]`. That protects edits, but
it is the opposite of a live view.

When a change set brings a different old object, for example after a commit, the
left side is replaced as well. If the file no longer differs, the diff stays open
and says so. It isn't closed under the reader.

### Following the disk

The file monitor gets a new kind of target for disk projections, because the one
for open files doesn't fit:

- It refuses a symbolic link and any path that leads out of the repository,
  checked on every read. A file can be replaced by a link at any time.
- It checks the size before reading and stops at the comparison limit. The
  target for open files reads files of any size.
- A file that has just shrunk is read once more after the debounce time. Many
  programs empty a file and then write it, and showing the short text would lose
  the reader's place.

The open diff therefore follows a write within a moment, while the tree keeps the
pace of the Git refresh. The counts in the tree can be older than the diff until
that refresh.

### Replacing text in place

A new observation is compared with the text on screen in the background worker,
which returns the new text, the alignment of the two sides, and a map from old
rows to new ones. The interface applies all three together. Each caret and the
first visible row move by that map, so the text being read stays where it is. A
result for a projection that has changed again, or for a file no longer open in
the diff, is dropped.

The update waits while a pane shows a deliberate selection in the diff, and the
title shows `[changed]`. The newest observation is applied when the selection
ends.

### The diff area

The first version shows one diff at a time. A `ReviewDiff` owns it: the path, the
form, one or two panes, and its buffers. It has at most three buffers (left,
right, unified), whose contents and identity are replaced when another file is
opened, because buffer slots are never freed. When a buffer gets another file,
every pane drops its jumps, saved positions and selection history for that buffer,
as closing a buffer does. Otherwise a jump could land in the wrong file.

- **Side by side** uses two panes and a `DiffSession`.
- **Unified** uses one pane. The text is generated from the same two texts and
  the same alignment, with the usual three lines of context. It isn't a patch
  from Git. This gives new, deleted and untracked files the same path, and a table
  from each row to its side and line number that step 5 needs.
- Switching between the forms keeps the position. The review starts side by
  side, or unified when the area is too narrow for two readable panes. After the
  person switches, their choice is kept for the session.
- Positions are kept in the review by path and side, not in the panes, which
  forget them when a buffer is closed. Returning to a file returns to its place.
- `:q` on either side closes the whole diff. The area goes back to one pane with
  the page that says to choose a change.
- When the person opens something else in one of its panes, the diff ends, as a
  comparison does today, and the other pane of the pair closes. The remaining
  pane is the diff area, and the next `Enter` in the tree replaces what it shows.

### Opening

- `Enter` in the tree shows the selected file's diff in the diff area and focuses
  it.
- One key opens the real file at the same line. The file takes the whole diff
  area. The jump back is a destination of its own kind that opens the diff
  again at its position, because the comparison itself has ended.
- These show a short text in place of a diff: binary, special and unreadable
  files; files over the existing 4 MiB limit; a change of only the file mode; and
  a change of only the line endings, which the line comparison doesn't see but
  the counts in the tree include.
- The old text comes from the Git object as stored. Runyte doesn't run content
  filters for it. `git check-attr -z filter`, which runs none either, is read when
  a file is opened. A file with a filter, such as Git LFS, shows a text that it
  can't be compared, instead of a misleading diff.

Diff buffers are private in the same cases as their file, decided again each time
a buffer gets another file. An agent connected through MCP can't read through the
review what it couldn't read otherwise.

## 4. The terminal below the diff

| `:agent-review` is run from | Terminal shown |
| --- | --- |
| Any terminal | That terminal |
| Anything else | The terminal that last received feedback, if its program runs (from step 5) |
| Anything else, and no feedback was sent yet | None. The diff area gets the full height |

- The terminal area appears below the diff area, about a third of the height.
- Running the command from another terminal later shows that one. This doesn't
  change which terminal feedback goes to.
- `Space a t` chooses another running terminal.
- `Space a h` hides or shows the area. Hiding closes its pane and remembers its
  share of the height; the program keeps running. It stays hidden until the
  person shows it or opens the review from a terminal.
- If the program exits, the area closes. No other terminal takes its place.
- On a screen too short for both areas, the terminal area starts hidden.
- Going back restores the main arrangement's focus and mode, so a person who
  started in the agent's prompt is in it again.

## 5. Feedback

`agent-feedback` (`Space a c`) quotes the selection into the feedback buffer:

````text
src/terminal/emulator.rs:642-646 (working tree)
```rust
b"7" => {
```
````

- It works in both sides and forms of a review diff and in an ordinary file. The
  path is relative to the workspace, with `..` when it lies outside. The label says which side is quoted.
  Deleted lines are quoted from the old side with its line numbers. A selection
  that covers both sides of a unified diff is quoted as a `diff` block.
- The code fence is longer than any run of backticks in the quoted text.
- There is one feedback buffer for a workspace. Quoting again adds an entry and
  puts the caret below it. In the review it opens in the terminal area's place;
  elsewhere, in a split.
- `Space a s` sends it. The recipient is the terminal shown in the review, or
  else the one that last received feedback, or else one the person picks from
  the running terminals, most recently used first. The title always names the
  recipient, or says that sending will ask.
- Sending pastes the text and does **not** press `Enter`. Then the terminal
  returns, focused, so the person can check the text and submit it.
- A successful send empties the buffer. One undo brings the text back. After a
  failure the text stays.

**Line breaks.** A program that hasn't turned on bracketed paste receives every
line break as `Enter`. A shell would run quoted lines as commands. Feedback with
more than one line is therefore refused for such a program, with the reason.
`:terminal-send` keeps its present behavior.

The remembered recipient belongs to the session and is forgotten when its
program exits.

## 6. Hunks in the tree

Expanding a file lists its hunks. They come from the same two texts and the same
alignment as the diff, not from `parse_hunks`, so every kind of text file has
them. They are read in the background when a file is expanded. Expanded files
are read again after a Git refresh that changed their entry; the file in the open
diff follows the diff.

A row shows the first new line, the counts, and the enclosing symbol when the
file's syntax tree is available. `Enter` opens the diff there. A hunk is
recognized after an update by its changed lines, then by the nearest position.

`Enter` on a file still opens its diff. The expand key, `l`, shows its hunks.

## 7. Comparisons

A key in the changes tree opens a list of what to compare:

| Choice | Old side | New side |
| --- | --- | --- |
| Uncommitted (default) | `HEAD` | Working tree |
| Staged | `HEAD` | Index |
| Since a branch | Merge base of `HEAD` and that branch | Working tree |
| One commit | Its first parent | The commit |

- The change set request takes the two sides as typed values that Runyte has
  resolved to object IDs. A branch name is never passed on as a bare argument.
- "Since a branch" suggests the branch that `refs/remotes/origin/HEAD` names,
  and otherwise asks. With several merge bases it refuses and says why, instead
  of choosing one.
- The merge base is resolved again on each refresh, because either branch can
  move.
- A side that isn't the working tree doesn't change, so its buffer isn't
  observed. A staged side follows the Git refresh.
- The changes tree's title names the comparison, and it is kept for the session.

"Since a branch" matters most for agents that commit their work: the default
comparison is empty after a commit.

## 8. Snapshots

A snapshot records the working tree so that a later review can show what
changed since. It is taken only when the person asks, with
`agent-review-snapshot` on `Space a p`, while the review is open.

- **Storage.** A snapshot is a tree object in the object database of the
  repository. No reference names it, so nothing in the repository needs an
  owner or removal: Git's garbage collection removes the objects later, by
  default once they are two weeks old, and they are never pushed. Until then
  the content of every changed tracked file and of every untracked file that
  isn't ignored is in the repository, a secret in such a file included. The
  user guide says so. Nothing is written unless the person takes a snapshot.
- **Method.** The Git service copies the index to a file in a new private
  directory under the temporary directory, with the time of the index, and
  gives that copy to
  `git add --update`, `git update-index --add --remove --replace -z --stdin`
  and `git write-tree` as their index. The index of the repository, the
  working tree, the references and the stash don't change, also while another
  program holds `index.lock`. The directory is removed on every path.
- **Content.** Tracked files as they are on disk, whatever their size, and
  untracked files that Git doesn't ignore. Left out and counted: an embedded
  repository, an untracked file over 4 MiB, one whose path has a `filter`
  attribute, one under `.runyte/`, and one that is no regular file. Above
  2,000 untracked files or 64 MiB of their content the snapshot is refused
  before anything is written.
- **Lifetime.** The session remembers the number, the time, the tree, the
  commit that `HEAD` named and how many files were left out. It remembers five
  snapshots of a repository, for a week at most, and none of another
  repository. Nothing about a snapshot is written by Runyte itself.
- **Comparison.** Each remembered snapshot is one more row in the list of
  comparisons, `Since snapshot 3 (14:32)`. The old side is the tree and the
  new side is the working tree. Before each read Git is asked whether it still
  has the tree. If not, the snapshot is gone: Runyte says so, forgets it and
  compares uncommitted changes again.
- **Untracked files.** Git reports a file that the snapshot has and the index
  doesn't as deleted. The content of such a file on disk is named with one
  `git hash-object --stdin-paths`, which writes nothing, and compared with the
  object of the snapshot: equal is no change, different is a modified file.

## 9. Another worktree

A person often works in one worktree while agents work in others of the same
repository, for example below `.agents/worktrees/`. The review can read one of
those from the session the person is in, so that the work is read before it is
merged, without a session for each worktree.

- **Reviewed worktree.** The review has a target: the worktree of the project,
  which is the default, or another worktree of the same repository, with the
  same common directory. One accessor, `reviewed_repository`, names the
  repository that the review reads, and the tree, the hunks, the diff, the
  lists of branches and commits, the unsaved mark and the snapshot use it. The
  project's repository, its Git buffers and its panes are unchanged. Choosing
  a target drops what belongs to the worktree before: the tree, the hunks that
  were read, the comparison, the open diff and the lines remembered for each
  file. When the project has another repository, the target is the project's
  worktree again.
- **Reading.** The refresh of the project reads the changes of the project's
  own worktree, as before. For another worktree the Git service has an
  operation of its own, `GitOperation::ReviewChanges`, with the worktree and
  the comparison. It is asked for whenever the changes of the review would be
  read: with every refresh of the project, manual or automatic, and when the
  person chooses a worktree or a comparison. The refresh of the project then
  asks for no changes. An answer is shown only if it is for the worktree and
  the comparison that the review has at that moment, and it never becomes
  state of the project.
- **Following.** The tree is as current as that of the project's worktree:
  the automatic refresh, which is due at least every
  `git.refresh_interval_seconds` while a review is visible, reads the reviewed
  worktree too, and `:git-refresh` reads it at once. The open diff follows the
  file on disk through the review's own watcher, which watches the directory
  of that one file wherever it is.
- **Entry.** `agent-review-worktree` on `Space a w` lists the worktrees that
  have files, by path and branch, marks the reviewed one and opens the review
  if it is closed. The project's own worktree is in the list and is the way
  back. The last row of the list of comparisons, `Another worktree…`, opens
  the same list. In the worktree list, `git-review-worktree` on `Tab r`
  reviews the worktree on the selected row.
- **First comparison.** Another worktree starts with everything since the
  branch that the project has checked out, by its full reference name. It
  starts with uncommitted changes when the project has no branch checked out
  or the worktree has that same branch checked out, and the status line says
  why. The project's own worktree starts with uncommitted changes. The choice
  is not remembered for a worktree.
- **Title.** `[changes: diff-trailing · since main]`, with the last part of
  the worktree's path. The project's own worktree has the title it had.
- **Feedback.** A quoted file is named relative to the project where the
  file is inside the project's directory, as before this step. A file of the
  reviewed worktree outside that directory is named by its whole path, with
  `/` between the parts. The agent in the project's session can open either.
- **Snapshots.** `Space a p` takes a snapshot of the reviewed worktree. The
  session remembers the five newest of each worktree, offers those of the
  reviewed one, and keeps the others. The numbers count across the worktrees.
- **Terminal.** The terminal below the diff stays when the target changes.
- **Privacy.** A diff is private when its file is, and the file is now the
  one in the reviewed worktree. No file is private for being outside the
  project, before or after this step. `Space a e` opens the file as any file
  is opened, so a file outside the workspace is not tracked in Git and gets no
  language server, as before.

Not in the first round: change counts for each worktree in the list, a
comparison of two branches without a worktree, and MCP tools.

## Verification

Each step has tests in the same change. The important ones:

- **Arrangements**: a round trip restores splits, focus, mode, zen, fullscreen,
  and visible and hidden floating panes. Closing buffers, terminals and panes in
  one arrangement keeps the other valid, and "only this pane" and "last pane"
  ignore the parked one. `$EDITOR` from the shared terminal opens and finishes in
  the visible arrangement. A property test applies random pane
  operations and switches, and checks that every pane belongs to exactly one
  arrangement and that no terminal is visible twice.
- **Terminals**: a switch resizes only the terminals it shows, each once and
  never to a default size; the size returns after going back; an exit while
  parked is handled.
- **Change sets**: real repositories with new, deleted, renamed, binary,
  untracked, unmerged, executable-bit, symbolic link, submodule and embedded
  repository changes; no commits; SHA-256 objects; unusual names; CRLF files; a
  text file and a binary file with a new time and the same content; limits reached. The index file stays
  the same byte for byte, and a held `index.lock` doesn't make the read fail. The
  Git configuration of the test must not matter.
- **Updating**: the tree follows the refresh interval, `:git-refresh` and an
  interval of 0. Selection, expansion and scroll position survive. The diff keeps
  its place, waits for a selection, survives a file that is emptied and
  rewritten, and refuses a file replaced by a link out of the repository. A
  visible review refreshes although no pane shows a file or a Git list.
- **Snapshots**: real repositories in which the index, also a split one and
  one whose lock is held, the references, the stash and the files are the same
  byte for byte after a snapshot, and no copy of the index is left, also after
  a failure. Edited, deleted, staged, untracked, ignored and unmerged files;
  what is left out; both refusals, which write no object; a round trip with
  later changes and their old text; files that were untracked then; no commit
  yet; a pruned snapshot; names that look like options. In the editor: the
  action, the notice, the list, the limits with an injected clock, another
  repository, a snapshot that is gone, and the labels.
- **Feedback**: quoting from both sides and forms, fences, no `Enter`, refusal
  without bracketed paste, the choice of recipient, and an exited recipient.
- **Another worktree**: the first comparison and the title; the refresh of
  the project without the review's changes, and the operation that reads them
  beside it; an answer for a worktree or a comparison that the review has
  left; the way back; the diff, the opened file, the unsaved mark and the
  privacy of a file in the other worktree, on disk; the quoted path inside and
  outside the project; snapshots of two worktrees; the terminal; a project
  without a branch; a worktree whose directory is gone.
- **Interface**: both editions draw the sidebar and all states, at narrow, short
  and wide sizes. Protocol round trips and limits cover the new values.
- **By hand**: a real agent in a small pane changes files during a review, on
  Linux, macOS and Windows.

A benchmark measures opening the review and one refresh with 10 and 5,000
changed files, before and after. A frame must not read a file or wait for Git.

## Documentation

With step 4, before the first version reaches `main`: a user guide page for agent
review, linked from the guide's index and from the page about agent access; the
command reference; the sidebar section; the keymap register; the interface
vocabulary; the process boundary note about what the monitor observes; and the
changelog. Later steps update the same pages.

## Not included

- Judging, ranking or summarizing changes, or moving through them automatically.
- Comments that are tracked, answered or resolved, and hosting-service reviews.
- Several review diffs at once, in splits or numbered panes. This can follow the
  first version if one diff turns out to be too few.
- Staging or discarding from the changes tree. The changed-file list does this.
- Several worktrees at once. Step 9 reads one worktree at a time, the
  project's or another one.
- General named arrangements or tabs.

## Decisions

- 2026-12-25: The person navigates; Runyte never chooses what to review.
- 2026-12-25: A second arrangement, not a fullscreen view or a pane. Agents
  usually run in small panes, which can't hold a review, and a fullscreen view
  would hide the agent.
- 2026-12-25: The command is `:agent-review` with the alias `:review`, beside the
  existing `:agent-channel`.
- 2026-12-25: The changes tree follows `git.refresh_interval_seconds` instead of
  having a pace of its own.
- 2026-12-25: The terminal the review is opened from comes along. Otherwise it is
  the one that last received feedback.
- 2026-12-25: One diff at a time in the first version. Two panes that belong
  together have no obvious meaning for "open in pane 3", and one diff keeps
  ownership and buffer use simple.
- 2026-12-25: Reading changes must never write the index, since agents use Git at
  the same time.

- 2026-12-27: The review can read another worktree of the same repository
  from the session of the project, one at a time (step 9). The project's Git
  state stays that of its own worktree, and the reviewed worktree is read by an
  operation of its own.
- 2026-12-27: Another worktree starts with everything since the branch of the
  project, because the work of an agent is reviewed as a whole before it is
  merged, committed or not.
- 2026-12-27: Feedback names a file of another worktree by a path that the
  agent in the project's session can open.

### Changes made while building

- 2026-12-25: The file under review has a watcher of its own,
  `src/review_file.rs`, instead of a new kind of target in the file monitor. Its
  rules are stricter in every respect, so little would have been shared.
- 2026-12-25: Switching arrangements ends Insert in a document. Coming back to a
  terminal returns to typing in it.
- 2026-12-25: `n` in the changes tree is the next search result, as in the
  directory tree.
- 2026-12-25: The jump back from the real file has no destination kind of its own.
  It leads to the diff's buffer, and arriving there opens the diff again.
- 2026-12-25: Opening another file keeps the panes of the open diff, so they don't
  close and open again for each file.
- 2026-12-25: Diffs have no syntax highlighting, like the existing Git
  comparisons.
- 2026-12-25: The actions that only mean something in the review have keys and
  no colon command: `Space a d`, `Space a e`, `Space a t` and `Space a h`.
- 2026-12-25: A diff in a floating pane is always unified.
- 2026-12-25: The action that sends feedback is `agent-feedback-send`. Like the
  other review actions, it and `agent-feedback` have keys and no colon command.
- 2026-12-25: Whole lines are quoted. Each selection is an entry of its own, and
  selections on touching lines are one entry. Without a selection it is the
  line under the caret.
- 2026-12-25: The labels are `working tree`, `commit <short id>` for the old
  side, `commit <short id> → working tree` for a `diff` block, whose line
  numbers are those of the new file, and `unsaved` for an ordinary file with
  edits that aren't on disk. Paths are written with `/` on every system.
- 2026-12-25: Where there are no lines of a file to quote (a terminal, the
  changes tree, a page, a text shown in place of a diff, the header of a hunk),
  `Space a c` only goes to the feedback buffer.
- 2026-12-25: The feedback buffer is a buffer kind of its own next to scratch:
  editable, never saved, never unsaved work for the session host, and kept out
  of the retirement of unused pages, so that the undo after a send still has
  its buffer. `:q` in it keeps the text and shows what was there before. Quitting
  the editor with unsent feedback asks for `:q!`, as with a scratch buffer.
- 2026-12-25: In the review the feedback buffer covers the terminal in the
  terminal area, and that terminal stays the recipient. The area counts as the
  terminal area while it shows the buffer, so a terminal shown later uses it.
  `Space a h` hides the area only when a terminal is in it.
- 2026-12-25: The title is `[feedback] → #2 claude` or `[feedback] → sending
  asks which terminal`. The terminal shown in the review is the recipient only
  while the review is visible. Without a recipient the list is shown even when
  one terminal runs, so that nothing is pasted into a terminal nobody named.
- 2026-12-25: What is pasted has no empty lines around it, line feeds between
  its lines, and no control characters other than line feeds and tabs. A quoted
  escape character could otherwise end the bracketed paste, and the rest would
  reach the program as keys.
- 2026-12-25: `:agent-review` from something that is not a terminal shows the
  remembered recipient only if the review shows no terminal and the person has
  not hidden one.
- 2026-12-25: The feedback buffer is private for context readers from the first
  quote of a private file or its diff until the session ends, because an undo
  can bring a sent quote back.
- 2026-12-26: Hunks have no action of their own. In the changes tree `l` and
  `Right` expand the selected row or, if it is expanded, select the first row
  below it, for a file as for a directory. `h` on a hunk selects its file and
  `h` on the file puts the hunks away. `Enter` is as before, and
  `directory-tree-open` opens the diff at the selected hunk.
- 2026-12-26: The row of a hunk is the number of its first changed line in the
  new text and the name around it, with the counts at the right edge like
  those of a file. A hunk that only removes lines has the number of the line
  that stands in their place.
- 2026-12-26: `Enter` on a hunk puts the caret on its first changed line: an
  added one, or on the old side the first removed one where the first change
  adds nothing. The window starts four rows above it, one more than the
  unchanged lines before a change. In the unified form that row is the hunk's
  header, unless removed lines come before the first added one. This place
  replaces the remembered one of the file.
- 2026-12-26: The name around a hunk doesn't depend on an open buffer. The new
  text is parsed where the hunks are listed, and the name is the innermost
  item of the outline around the first changed line. A language without an
  outline gives rows without names.
- 2026-12-26: Hunks are listed by a worker thread of their own,
  `src/review_hunks.rs`, not by the one that computes gutter diffs, so a slow
  parse holds up nothing else. It reads the file through `read_review_file`
  under the rules of the reviewed file and wakes the interface the way the
  watcher of the reviewed file does. The old text is asked from Git as for
  the diff, and a file without an old object is compared with an empty text.
- 2026-12-26: A hunk is recognized by a digest of its removed and added lines.
  Among several with the same digest, and without any, the one nearest to the
  old first line is taken.
- 2026-12-26: An expanded file always has a row below it. In place of hunks it
  says `reading…`, `no changed lines`, or why there are no lines to compare:
  `binary file`, `too large to compare`, `not a text file` for a link or a
  submodule, `stored through a content filter`, `not a regular file`, or that
  it can't be read. `Enter` on that row opens the diff of the file.
- 2026-12-26: While an expanded file is read again its old rows stay, so
  nothing moves until the new list is there. A file stays expanded while it
  is in the change set and is closed when it leaves it.
- 2026-12-26: The file in the open diff gives its hunks from the texts of each
  comparison the diff shows, without reading anything. While the diff shows a
  text in place of a comparison, such as for a file that became binary, its
  hunks are read like those of any other file, after the next Git refresh
  that changed its entry.
- 2026-12-26: An answer is used only if it is the newest request for its file.
  Another repository drops the list and what was asked for it.
- 2026-12-26: The protocol and the snapshot types are unchanged. A hunk is an
  ordinary sidebar row with the path of its file. Inside the editor, the code
  that tells sidebar rows apart by path (jump labels, the pointer, the kept
  selection) gets a token for these rows: the path with one more part that
  starts with a NUL character, which is never looked up on disk and never
  leaves the process.
- 2026-12-26: The tree search also matches the text of a hunk's row.
- 2026-12-26: The key for the comparisons is `c` in the changes tree. The
  action is `agent-review-compare`, with no colon command, like the other
  actions of the review. The Vim preset keeps the key.
- 2026-12-26: The refresh request carries what the person chose
  (`ChangesComparison`), and the Git service turns it into two sides of object
  IDs (`ChangeSides`) before every read. The change set says which commit is
  its old side and what its new side is. Nothing in the editor keeps a
  resolved merge base.
- 2026-12-26: A new choice becomes the comparison when its changes have been
  read. Until then the tree and its title stay. If Git can't make the
  comparison, the reason is reported and the comparison stays. Another
  repository starts with Uncommitted again.
- 2026-12-26: The title is `[changes: uncommitted]`, `[changes: staged]`,
  `[changes: since main]` or `[changes: commit 1a2b3c4]`. A name longer than
  60 characters is cut. An empty tree names the comparison as well, for
  example `No changes since main (1a2b3c4)` with the commit where the branch
  was left.
- 2026-12-26: A branch is chosen from Git's own list of local and remote
  branches and kept as a full reference name. Any other name is refused. It is
  resolved with `rev-parse --verify --end-of-options`, and only object IDs
  reach `merge-base` and `diff`. A symbolic reference such as
  `refs/remotes/origin/HEAD` is not listed as a branch.
- 2026-12-26: The first list has Uncommitted, Staged, `Since <branch>` when
  `refs/remotes/origin/HEAD` names a branch, a row that leads to the list of
  all branches, and a row that leads to a list of commits. The branches are
  read from Git when the key is pressed.
- 2026-12-26: "One commit" is chosen from the commits reachable from `HEAD`,
  newest first, with the reader of the commit search and its limit of 5,000.
  A commit is not typed as an expression.
- 2026-12-26: A comparison is refused, with a reason of its own kind
  (`GitError::Refused`), when the two branches have no common commit or
  several merge bases, when the branch is gone, when there is no commit yet,
  and when the chosen object is missing or not a commit.
- 2026-12-26: A merge commit is compared with its first parent. A commit
  without a parent is compared with the empty tree, and the old side of its
  files is titled `[no parent]`.
- 2026-12-26: Untracked files, and files that left the index but are on disk,
  are listed only where the new side is the working tree.
- 2026-12-26: The rule for a binary file that the status doesn't list depends
  on the old side. Against `HEAD` the status decides, as in section 2. Against
  another commit, a record with an object ID for the new side is a change. A
  record without one whose file the status doesn't list has the content of the
  index, so the object in the index is compared with the old one, with one
  `ls-files --stage` for at most 64 such files. Beyond that they stay listed.
  With the index or a commit as the new side nothing is dropped, because Git
  compares stored objects.
- 2026-12-26: For Staged, an unmerged file has the letter `U` and no staged
  text: the diff says why in its place. One commit ignores the conflicts of
  the working tree.
- 2026-12-26: Staged and One commit ask Git for the new text as well, by the
  object ID of the change set. Two texts from Git are compared as stored: a
  content filter doesn't prevent the diff, and line endings aren't converted.
  The file watcher runs only where the new side is the working tree.
- 2026-12-26: The new side of a diff is titled `[on disk path]`,
  `[staged path]` or `[<short id> path]`, an absent one `[deleted path]`,
  `[deleted in the index path]` or `[deleted in <short id> path]`, and the
  unified form `[<old> → on disk|staged|<short id> path]`. The feedback labels
  are `working tree`, `staged` and `commit <short id>`, and a `diff` block
  names both.
- 2026-12-26: When the comparison changes while a diff is open, the diff shows
  a line of text until both texts of the new comparison are there. The texts
  of the comparison before are not kept below the new titles. An answer from
  Git that was asked for under the other kind of new side is dropped.
- 2026-12-26: The hunks of an expanded file wait for both texts from Git where
  the new side isn't the working tree, and are listed again when the file's
  entry changes with the comparison.
- 2026-12-26: A list that is open while the changes tree or the directory tree
  has the focus takes the list actions, such as the next row and closing.
  Before, the focused tree refused them as actions that don't apply to a tree,
  so the rows of a list opened from a tree could not be reached with the
  keys.
- 2026-12-26: A file that the old side doesn't have, in a repository or a
  comparison without a commit to name, has the old side `[no commit]` or
  `[no parent]`.
- 2026-12-26: The protocol and the snapshot types are unchanged. The title of
  the sidebar is the existing field.
- 2026-12-26: `agent-feedback-show` on `Space a f` shows the feedback buffer
  without quoting anything, where `Space a c` shows it, and makes an empty one
  if there is none
  ([#400](https://github.com/runyte/runyte/issues/400)). In the buffer the
  same key puts it away and keeps the text. A covered terminal comes back
  through the return that `:q` uses and has the focus, as after a send. A pane
  that was made for the buffer closes, and the pane the person came from has
  the focus again: this is the split outside the review, which the session
  remembers by its pane, and the terminal area of a review that has no
  terminal to show there. Any other pane, such as a maximized one or one where
  the buffer was chosen from the list of buffers, jumps back across buffers
  through its jump list. The layout stays as it is while a pane is maximized.
  The action has no colon command, like the other actions of the review.
- 2026-12-26: A snapshot is stored as a tree object that no reference names,
  written through a temporary index. Its objects stay in the object database
  until Git's garbage collection removes them, which is after two weeks by
  default, and are never pushed. A private reference was not chosen: it would
  keep the content for good and need an owner and a removal in a database
  that all worktrees share. The cost is that the content of files that aren't
  ignored, a secret among them, is in the repository until then, and that a
  snapshot can be gone early in a repository that prunes sooner. The user
  guide states both. The maintainer confirms or rejects this storage decision
  when the pull request is reviewed.
- 2026-12-26: The provider's command builder gets one explicit way to name an
  index file (`with_index_file`), which sets `GIT_INDEX_FILE` after the
  inherited environment is removed. Only the three writing commands of a
  snapshot use it. The copy of the index is in a private directory of its
  own, so the lock file that Git writes beside an index is outside the
  repository as well.
- 2026-12-26: The copy of the index gets the modification time of the index.
  Git reads a file whose size and times match its entry only if the entry is
  as new as the index. A copy with the time of now is newer than every entry,
  so a file that was edited without a change of its size, in the second it
  was added in, was missing from the snapshot. A test builds that case with
  set times. If the time can't be kept, the snapshot fails.
- 2026-12-26: Everything is read and checked before anything is written: the
  list of untracked files, their sizes and their `filter` attributes. The
  section above planned `git add --update` first. A snapshot that is refused
  therefore leaves no object behind.
- 2026-12-26: `update-index` also gets `--remove` and `--replace`, so a file
  that went away since it was listed is passed over, and a file where a
  tracked directory was takes its place. It has no time limit, like the other
  commands that write: it finishes or is cancelled. A snapshot that is
  cancelled can leave objects that nothing names.
- 2026-12-26: The writing commands get `core.safecrlf=false`,
  `core.splitIndex=false` and `core.fsmonitor=false`. Paths reach Git through
  standard input, ended by a zero byte, or as quoted lines for `hash-object`.
- 2026-12-26: Tracked files have no size limit in a snapshot. Git stores them
  as `git add` would, and runs their content filter. The limits apply to
  untracked files, which Git has never stored.
- 2026-12-26: An untracked symbolic link or other special file is left out and
  counted as "not a regular file". `.runyte` is matched as a directory at any
  depth, in any letter case. A file that goes away while the snapshot is taken
  is neither stored nor counted.
- 2026-12-26: The comparison names the content of at most 4,096 files with
  `hash-object`. Past that, and for a file outside the index that is over
  4 MiB now or whose path has a filter now, nothing says whether the file
  changed, so it keeps a row: modified, without line counts. A file that is
  ignored now and was in the snapshot is settled the same way.
- 2026-12-26: Against a snapshot Git reports a binary file with the same
  record whether it changed or not, also one that the status lists, because
  it was already modified when the snapshot was taken. Every such file is
  settled by its content in the same `hash-object` command. The rule of
  section 7 for another old side, which asks the index, would list them all.
- 2026-12-26: Git can pair a file that only the snapshot has with a file added
  since and report a rename. While the old file is still on disk, the added
  one is listed as new, and the old one as modified or not at all.
- 2026-12-26: The old side is titled `[snapshot 3 path]`, an absent one
  `[not in snapshot 3]`, and the unified form `[snapshot 3 → on disk path]`.
  The feedback label is `snapshot 3`. The title of the tree is
  `[changes: since snapshot 3 (14:32)]`, and an empty tree says
  `No changes since snapshot 3 (14:32)`.
- 2026-12-26: The change set of a comparison with a snapshot names the
  snapshot and no commit. A file that the changes don't list is looked up in
  the tree of the snapshot (`ReviewBaseSource::Tree`).
- 2026-12-26: Git refuses a comparison with a snapshot only when the tree is
  gone. For a snapshot that was chosen and not yet compared, the comparison
  stays as it is. For the one that is compared, the tree goes back to
  Uncommitted and reads again. Other objects of a snapshot can be gone while
  its tree is not: the read then fails with Git's message, and the comparison
  stays.
- 2026-12-26: A snapshot that the session forgets, by the limit of five or by
  its age, stays compared if the tree compares with it, until the person
  chooses something else or Git removes it. Forgetting only takes it from the
  list. The age is checked when a snapshot is taken and when the list opens.
- 2026-12-26: The number of a snapshot counts up for a repository in a
  session and is not used again. The time is the local time when the answer
  of Git arrives. The rows of the snapshots are the last of the list, newest
  first, and name the day, the commit that `HEAD` named and the files left
  out.
- 2026-12-26: Taking a snapshot doesn't change what the tree compares. The
  notice is `took snapshot 3 (14:32)`, followed by how many files were left
  out and why. The action has no colon command and no key in the changes
  tree, and works there through `Space a p`.
- 2026-12-26: The Git service takes the snapshot as an operation of its own
  (`GitOperation::ReviewSnapshot`). It is no mutation in the service's sense:
  it changes nothing that a read reports, so no refresh follows it. It is
  never shared between two callers. A snapshot that is refused because it
  would hold too much is reported like any action that can't run now, and not
  as a failure of Git. A snapshot of a repository that the project has left
  is dropped.
- 2026-12-26: The protocol, the desktop crates and the snapshot types of the
  sidebar are unchanged.
- 2026-12-27: Step 9 starts no file system monitor for the reviewed worktree.
  The dirty signal of a monitor and the fallback refresh are limited by the
  same `git.refresh_interval_seconds`, and the fallback is due at every
  interval while a review is visible. A monitor of the other worktree would
  therefore not make its tree more current. The read of the reviewed worktree
  is asked for with every refresh of the project instead. The cost is one more
  Git read (status, `HEAD` and the comparison) for each refresh while another
  worktree is reviewed, and the project's refresh reads no changes for the
  review then.
- 2026-12-27: A read of the reviewed worktree that fails is an answer, not a
  failed request: its reason is shown in the tree, as for the project's own
  worktree, and no error notice is raised at every refresh.
- 2026-12-27: Results of the review's reads (changes, old texts, lists of
  branches and commits) are accepted for the reviewed worktree, although it is
  not the repository of the project. A snapshot is accepted for every worktree
  of the project's repository: one that arrives after the review has gone to
  another worktree is remembered for its own worktree, and the notice names
  that worktree.
- 2026-12-27: The key in the worktree list is the row action `Tab r`
  (`git-review-worktree`), not a plain `r`. The other actions of a row in that
  list are under `Tab` as well, they are declared once for every preset, and a
  plain `r` is the Vim preset's replace key there.
- 2026-12-27: There are two actions. `agent-review-worktree` opens the list
  from anywhere, and `git-review-worktree` reviews the row of the worktree
  list. Neither has a colon command.
- 2026-12-27: The list names a worktree by its path, with the branch,
  `detached` or `unknown head` beside it. The project's worktree is marked
  `this project`, and the reviewed one `current`. Choosing the reviewed one
  again changes nothing and says so.
- 2026-12-27: A diff that was open for another worktree is closed when the
  target changes, and the review remembers which worktree its diff buffers
  were about, so that a file of the same name in another worktree doesn't
  resume them.
- 2026-12-27: A file of the reviewed worktree is quoted by the step's path
  rule also when it was opened with `Space a e`, while that worktree is
  reviewed. Every other file is named from the root of the project, as before.
- 2026-12-27: The path rule looks at the project's directory and not at the
  repository. A first version named a nested worktree from the root of the
  repository, which a session in a subdirectory of the repository can't
  resolve, and named the project's own files by whole paths when the reviewed
  worktree enclosed the project. Now a path inside the project's directory is
  always relative to it, and only a file of the reviewed worktree outside it
  is absolute.
- 2026-12-27: Removing the reviewed worktree, with the row action of the
  worktree list or with a branch whose checkout goes with it, makes the
  review read the project's own worktree again. This happens after the
  confirmation, where the removal is handed to Git, and the status line says
  so. The file of an open diff is no longer followed from then on, and the
  review's file watch confirms that its worker stopped watching the directory
  before Git is asked: on Windows a handle inside the directory can keep Git
  from removing it. The watcher closes its handle on its own thread, a moment
  after it is stopped. A list of comparisons or of worktrees that is open for
  the review closes, because it offers what is about to go. The review stays
  with the project's own worktree if the removal is refused or fails. The
  panes of a review that isn't shown at that moment are put right when it is
  shown again.
- 2026-12-27: A read of another worktree that is cancelled leaves the
  project's Git state as it is: nothing is marked stale and no refresh
  follows. The commits and comparison choices of a worktree that the review
  no longer waits for are dropped, and never open the project's own lists.
  The read of the reviewed worktree is only asked for when the refresh of
  the project was queued.
- 2026-12-27: The name of a worktree's directory is shown with its control
  characters written out, in the title, the notices and the lists alike.
- 2026-12-27: The whole path of a file outside the project's directory is
  written in the usual form of the system. A Windows path in its long form
  (`\\?\C:\…`) is quoted as `C:/…`, which other programs take.
- 2026-12-27: Step 9 changes neither the protocol nor the desktop crates.
