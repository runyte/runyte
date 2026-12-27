## Files and buffers

When you open a file, Runyte reads it into a **buffer** and shows the buffer
in a pane. A buffer stays open when no pane shows it, so you can switch away
and come back without losing unsaved edits or undo history. Buffers without a
file, such as a scratch buffer, work the same way.

To find files, press `Space f`. The **Finder** searches file names and
contents across the whole workspace, and also your open buffers and
terminals.

Runyte also has its own file manager. Press `Space e` and the directory opens
as an ordinary buffer. Rename a file by editing its name, delete it by
deleting the line, then save. Runyte shows you what it is about to do and asks
before it touches the disk. If you prefer a sidebar, `Space d t` shows a
**directory tree** on the left.

![The Runyte Finder searching file contents for "task", with a list of matching lines and a preview of the selected match.](https://runyte.com/images/screenshots/workspace-search.webp)

#### Try it

1. Press `Space f`, type a few letters of a file name, and press `Enter`.
2. Press `Space f` again and press `Tab`. Now you are searching file contents.
   Type a word, move to a match and press `Enter` to jump there.
3. Press `Space e`. The file's directory opens, with the file selected.
4. Add a new line with `o`, type `notes.md` and press `Esc`.
5. Type `:w` and press `Enter`. Runyte lists the change (one new file). Press
   `Enter` again to apply it.
6. Move to `notes.md` and press `Enter` to open it.
7. Press `Space b b` to see your open buffers, and `Enter` to go back to one.

### File and buffer keys

| Key | Action |
| --- | --- |
| `Space f` (`Space / f`) | Open the Finder over files, buffers and terminals |
| `Space / a` | The Finder over every file, ignore files not used |
| `Space / p` | The Finder over every file below a path you type |
| `Space / /` | Search the workspace with a regular expression (see [Search](key-bindings.md#search)) |
| `g f` | Open the file path or web link under the cursor |
| `Space e` | Open the active file's directory, with the file selected |
| `Space E` | Open the working directory (set with `:cd`) |
| `Space d t` / `Space d d` | Toggle the directory tree / show the active file in it |
| `Space b b` | List open buffers |
| `Space b n` | Open a new scratch buffer (`:new`, `:buffer-new`) |
| `Space b c` | Close the buffer, keeping the pane (`:close`, `:c`) |
| `Space b d` | Compare the buffer with the file on disk (`:diff-disk`) |
| `Space r` | Reload the file from disk, or refresh a directory or Git list |
| `Ctrl-s` (`:write`, `:w`) | Save |
| `Space c y` / `Space c p` / `Space c P` | Copy to / paste after / paste before from the system clipboard |
| `?` in Markdown or the scratchpad | Show it as a formatted page, or go back to the source (`:render`) |

Two more commands search below the active file's or directory's location:
`:file-picker-directory` finds a file or directory by name, and
`:fuzzy-grep-directory` searches file contents.

### The Finder

`Space f` opens the Finder: one ranked list of the files below the project
root, your open buffers and your terminal sessions. In the
[`editor` run mode](workspaces-and-persistent-sessions.md#editor-mode) it covers the
active file's directory instead, and its title says which.

| Mode | Matches | `Enter` |
| --- | --- | --- |
| Names (default) | File names and paths, buffer names, terminal names | Opens the file, the directory, the buffer or the terminal |
| Contents (`Tab`) | Lines in files, in buffers (also unsaved ones), and in terminal output | Opens that line; for a terminal, opens review at that row |

`Tab` switches modes and keeps what you typed. `:fuzzy-grep` opens the
Finder straight in content mode.

#### Finder keys

| Key | Action |
| --- | --- |
| `Up` / `Down`, `Ctrl-p` / `Ctrl-n`, `PageUp` / `PageDown`, `Home` / `End` | Move |
| `Tab` | Switch between names and contents |
| `Shift-Tab` | Select the previous row |
| `Ctrl-t` | Show or hide the preview |
| `Enter` | Open the selected result |
| `Ctrl-s` / `Ctrl-v` | Open a file in a horizontal / vertical split |
| `Esc` or `Ctrl-c` | Close |
| `Space` with nothing typed | Close |

Every letter you type is part of the query, `q`, `j` and `k` included. Once
you have typed something, `Space` separates search terms. This is true of
every list you can filter. The Finder only opens things: to save, close or
rename, use `Space b b` or `Space t t`.

In the other pickers (`:file-picker-directory` and `:fuzzy-grep-directory`),
`Tab` and `Shift-Tab` move to the next and previous row.

#### Writing a query

The Finder matches loosely: the letters you type must appear in order, but
not next to each other.

| Query | Finds |
| --- | --- |
| `fpick` | `file_picker.rs` |
| `kmap validate` | `src/keymap/validate.rs` |
| `src picker` | `src/picker.rs` (but `picker src` finds nothing) |
| `docs/` | Directories only, matched without the slash |
| `term build` | Terminals first, then anything else matching `build` |
| `Readme` | Case-sensitive, because of the capital |

- Exact file names, the start of a name, letters in a row, and matches at the
  start of a path part rank highest.
- Spaces split the query into terms that must appear in the order typed. `ab
  cd` finds the same things as `abcd`, but ranks results with the two parts
  apart higher.
- One capital letter anywhere makes the whole query case-sensitive.
- `file`, `terminal`, `term` and `buffer` as a term put that kind of result
  first, without hiding the others.
- A term that matches as one piece is highlighted in the main match colour. A
  term spread out over the name is highlighted in a softer colour.

Files match by their absolute path, their path in the project, their `~/`
path and their name. An open file appears once, as its buffer. Terminals match
by name, title, program, number and directory.

#### Previews

`Ctrl-t` shows or hides the preview. It shows the start of a file (up to 64
KiB), a directory's entries, a buffer's text, or a terminal's live screen. For
a content match, it shows the lines around the match with real line numbers.

#### What is scanned

The Finder walks the project itself. It doesn't use `git`, `find`, `fd` or an
external fuzzy finder.

- `.gitignore` and `.ignore` rules apply, including those in parent
  directories.
- Symbolic links are never followed. `.git`, `.runyte` and the workspace
  state directory are never searched.
- Dotfiles follow `editor.show_hidden_files`.
- Content mode skips files over 4 MiB. Unsaved buffers are searched instead
  of their files on disk.

Results stop at 50,000 matches. The title then says `result limit reached`.
Type a longer query to narrow it down. Typing never waits for the search: the
list catches up as soon as it can.

#### Wider scopes

| Finder | Ignore rules | Searches | Title |
| --- | --- | --- | --- |
| `Space f` | Used | The project | (none) |
| `Space / a` | Not used | The project | `all files` |
| `Space / p` | Not used | A path you type, inside the workspace or not | `all files in <path>` |
| `Tab f` in a directory | Used | That directory | The path, if it isn't the project root |

Without ignore rules you can reach build output, vendored code and generated
files. Every other exclusion still applies. `Space / p` completes the path as
you type: `~` works, a relative path starts at the working directory, and
`Tab` takes the selected suggestion. `Tab` into content mode keeps the scope.

### Opening files and links

`g f` opens what is under the cursor, or exactly what you selected.

| Target | Opens |
| --- | --- |
| `https://…`, `http://…`, `www.…` | Your web browser (`www.` uses HTTPS) |
| A file path | The file. Relative paths are looked up beside the active file and at the project root. Several matches open a picker |
| A Markdown link or image | Its destination, in the source or on a rendered page |
| A link to `#heading` or `file.md#heading` | That heading |

Without a selection, `g f` leaves out Markdown punctuation around the path,
and a full stop or comma at the end of a sentence. It never reads past the end
of the line. To open a path from a terminal, see
[Review mode](terminals.md#review-mode).

`:open <path>` (`:e`, `:edit`) opens a file or directory in the active pane.
See [Commands](commands.md#commands) for path completion.

#### Files on the command line

`runyte FILE…` opens every text file you give it and makes the first one active.

Put `+LINE` or `+LINE:COLUMN` right before a file to place its caret when the
buffer is first shown. Lines and columns start at 1, and columns count Unicode
characters, not bytes: `runyte +12:4 "notes with spaces.md" src/main.rs`. Put
`--` before paths that start with `-` or `+`.

Binary files open the external-program prompt described in
[Opening binary files](#opening-binary-files). Open them one
at a time, so that none is skipped without you noticing.

Reading from standard input (`runyte -`) is not supported yet. Before `--`, a
lone `-` exits with an explanation.

### Saving and closing

| Command | Effect |
| --- | --- |
| `Ctrl-s`, `:write`, `:w`, `:save` | Save |
| `:write <path>` | Save as `<path>` |
| `:write!` (`:w!`, `:save!`) | Save even if the file exists or changed on disk |
| `:close` (`:c`), `Space b c` | Close the buffer, keeping the pane; `:c!` throws away unsaved changes |
| `:write-buffer-close` (`:wbc`) | Save and close the buffer |
| `:window-close` (`:wc`) | Close the pane, but not the last one |
| `:quit` (`:q`) | Close the pane and its buffer if no other pane shows it; in the last pane, quit |
| `:write-quit` (`:wq`) | Save, then close the pane or quit |
| `:quit-all` (`:qa`) | Quit, however many panes are open |
| `:quit-all!!` (`:qa!!`) | Throw away unsaved changes, end this workspace's terminals, and quit |
| `:quit-here` (`:qh`) | Quit, and let the shell wrapper change to the active directory |

Closing a buffer keeps every pane. A pane that showed it goes back to the
buffer it showed before, or to a scratch buffer.

Quitting refuses while there are unsaved changes, and `!` overrides that
(`:q!`, `:qa!`). Quitting also refuses while a terminal is running. Only
`:qa!!` ends terminals (see
[Managing terminal sessions](terminals.md#managing-terminal-sessions)).
Floating panes don't count as panes for `:q`: the last docked pane is the
last pane. In `mux`, quitting stops the persistent session and takes you
back to the one you used before, if any (see
[Quitting and detaching](workspaces-and-persistent-sessions.md#quitting-and-detaching)).

Different spellings of the same path share one buffer. A save-as refuses a
path that another open buffer already owns. Close that buffer first if you
really want to take over the path.

A save normally puts a new file in place of the old one. On Linux and macOS
that new file sometimes can't get the same owner or group, for example when a
colleague owns the file and you may write to it through a shared group. Runyte
then writes into the existing file. Its owner, group and permissions stay as
they are, and `:write!` doesn't change them either.

Such a save doesn't happen all at once, so another program reading the file
at that moment can see only part of it. Runyte first stores a private copy of
your text next to the file and removes it when the save is done. If the save
fails partway, the file may be incomplete. The message then tells you where the
copy is, and your text is still in the buffer.

#### Line endings

Runyte keeps each file's line endings. A file where most lines end in CRLF is
read as a CRLF file. Anything else is read as an LF file. This is decided
when the file is opened or reloaded. A new buffer, or a file with one line,
takes the ending of the first line break typed into it.

- New lines get the file's ending. Other lines are saved with the ending they
  had.
- In an LF file, a stray CR before a line break is an ordinary character. It
  is drawn as `^M`, and you can move onto it and delete it.
- Pasted text, from a register, the clipboard or a terminal, gets the
  buffer's line endings.

### Buffer list

`Space b b` lists open buffers in the Navigator's columns (see
[Session and destination navigation](workspaces-and-persistent-sessions.md#session-and-destination-navigation)).

| Key | Action |
| --- | --- |
| `Enter` | Go to the buffer, in the pane already showing it if there is one |
| `Ctrl-t` | Show or hide a preview |
| `Delete` (`Fn-Delete` on macOS) | Close the buffer, after asking |
| `Tab` | More actions |

The `Tab` actions are:

| Action | Does |
| --- | --- |
| Bring into active pane | Show the buffer here |
| Save / Discard changes | For a modified file; Discard asks you to press `Enter` once more |
| Close | For a buffer without unsaved changes |
| Close hidden buffers | Close every buffer that no pane shows and that has no unsaved changes, even if the list is filtered |

`Delete` on a buffer with unsaved changes offers Save and close or Discard
changes and close, with Cancel selected. Discarding never deletes the file.

Runyte keeps the eight most recent generated buffers (directories, Git lists
and so on) after you leave them, so `Ctrl-o` and `Ctrl-i` can take you back.
Older ones close by themselves. An empty scratch buffer closes as soon as no
pane shows it.

### Directory buffers

Open a directory with `Space e`, `Space E`, `:open <directory>`, or
`runyte <directory>`. It becomes an editable buffer, one entry per line, with
`/` after directories. It works like a file manager such as oil.nvim.

```text
docs/
src/
Cargo.toml
README.md
```

#### Editing entries

Edit the listing like any text, with all the usual keys and multiple
selections:

| Edit | Change on disk |
| --- | --- |
| Change a name | Rename |
| Delete a line | Delete |
| Add a line | Create a file |
| Add a line ending in `/` | Create a directory |
| Add `docs/roadmap.md` | Create a file inside an existing directory |
| Change a path | Move |
| `x` then `y`, go to the destination, `p` | Copy |
| `x` then `d`, go to the destination, `p` | Move (cut) |

Nothing happens on disk until you save with `:w`.

Copy and cut work across directories and across panes. Pasted entries keep
their contents, and directories are copied or moved with everything in them.
After a cut, save the destination directory, not the source. To copy within
one directory, rename the pasted line before you save.

Whitespace at the end of a line, and blank lines, are ignored. A directory
can't be moved inside itself. A directory holding a name the listing can't
show faithfully (ending in a space, with a control character, or not valid
UTF-8) won't open as a listing.

For custom bindings: directory `p` runs `directory-paste`, and `P` runs
`paste-before-or-replace`, both of which paste copied entries.
`paste-after-or-replace` refuses them. Text from the system clipboard is only
text, never entries.

#### Applying changes

`:w` opens a plan that lists every create, rename, move, copy and delete.

| Key | Effect |
| --- | --- |
| `Enter` | Apply, sending deleted files to the trash |
| `P` | Apply, deleting files permanently |
| `Esc` | Cancel |
| Arrows, `PageUp` / `PageDown`, `Home`, `End` | Scroll the plan |

Holding `Enter` or `P` down doesn't apply the plan: press it again. In some
terminals the first repeat [counts as a press](configuration.md#held-key-speed).

The whole plan is refused if the directory, or anything the plan moves,
copies or deletes, changed on disk since you opened it. A move or copy never
overwrites a file that appeared in the meantime.

If an operation fails halfway, an error names it and everything already done.
Note that a plan is not all or nothing: the operations before the failure,
deletions included, stay done.

After applying, other directory buffers and open files follow the renames and
moves. Open files that were deleted are marked `[STALE]`. The directory you
saved keeps your order of lines until you open it again.

#### Recovering from a failed plan

If a failed move can't put an entry back because the original name has been
taken in the meantime, Runyte keeps both. The error gives the original path and
where the entry is now, inside a `.runyte-move-…` directory. A failed copy can
leave a `.runyte-copy-…` directory in the same way. The notification history
keeps these details.

These directories can hold the only copy of a file, so Runyte never deletes
them. Look at both entries, move the kept one to a free name, and refresh the
directory before you make another plan.

#### Explorer keys

| Key | Action |
| --- | --- |
| `Enter` | Open the file or directory (the only key that opens; `e` is still a motion) |
| `-` or `Backspace` | Go to the parent directory, with the one you left selected |
| `r` or `Space r` | Refresh |
| `.` | Show or hide dotfiles |
| `?` | Show or hide details: permissions, owner, group, size, date |
| `x y` / `x d`, then `p` | Copy / cut, then paste |
| `:w` | Review and apply your changes |
| `Tab` | Actions, including the ones below and the display settings |
| `Tab t` | Open a terminal in this directory, in this pane |
| `Tab f` | Open the Finder in this directory (`:directory-open-finder`) |
| `Tab e` | Open this directory in the system file manager (`:directory-open-system`) |
| `Tab c` | Change to this directory's workspace (see [Changing workspace](workspaces-and-persistent-sessions.md#changing-workspace)) |
| `Tab s` | Open a persistent session here (see [Session and destination navigation](workspaces-and-persistent-sessions.md#session-and-destination-navigation)) |

`Tab t`, `Tab f` and `Tab e` use the directory shown, not the line under the
cursor. `Tab t` keeps the directory buffer, with any unsaved edits, behind the
terminal. `Tab e` uses `xdg-open` on Linux and `open` on macOS, and the file
manager sees the directory as it is on disk.

#### Display settings

| Setting | Key | Effect |
| --- | --- | --- |
| `editor.show_hidden_files` | `.` | Show dotfiles |
| `editor.explorer_details` | `?` | Show detail columns before each name |
| `editor.explorer_sort` | (`Tab`) | Sort order |

A change is saved to `config.yaml`, so a directory looks the same next time.
You can also change these in `Space o o`. If the configuration can't be
saved, the change still applies for this session and the status line says so.
A directory with unsaved edits refuses a change to dotfiles or order, because
reading it again would throw the edits away.

The details columns are for reading only: the name is the only text you can
edit. Dates from other years show the year instead of the time.

`editor.explorer_sort` takes these values. Directories always come first.

| Value | Order |
| --- | --- |
| `name` / `name_descending` | A to Z / Z to A |
| `modified` / `modified_descending` | Oldest / newest first |
| `size` / `size_descending` | Smallest / largest first |

When sorting by size, directories stay in name order.

When dotfiles are hidden, a plan leaves them alone: a file you can't see is never deleted for being absent. A new name that
clashes with a hidden one still stops the plan.

Symbolic links show their name, then a muted `→ target`. The target is not
part of the text. `Enter` opens what the link points to. Rename, copy, cut and
delete act on the link itself.

#### Navigating and splitting

Each pane has one directory buffer that follows you as you move around, and a
directory comes back on the line you left. `Space b b` shows it as
`[explorer] dirname`. Moving to another directory with unsaved edits asks
first, because the edits would be lost.

Splitting a directory pane shows the same listing in both. Move one of them
elsewhere and it gets its own buffer, which is how you copy and cut between
two directories side by side.

Closing a directory buffer keeps the pane, which goes back to the buffer it
showed before. `:c` refuses unsaved edits, and `:c!` drops them without
touching the disk.

#### Changes made outside Runyte

When another program adds, removes or renames something in a directory you
have open, the pane shows `[STALE]`. Your lines, unsaved edits and undo stay
as they are. `Space r` or `:reload` reads the directory again and clears the
marker, and so does moving to another directory or applying a plan. A
directory without unsaved edits refreshes by itself when you bring it back
into a pane. Changes to hidden dotfiles go unnoticed.

#### Names on Windows

Windows device names (such as `CON`), alternate data streams, trailing spaces
or dots, and names differing only in case are refused. Changing only the case
of one name works. Moving between drives is refused: copy, check the copy,
then delete the original. In commands, quote paths with spaces:
`:open "C:\work files\note.txt"`.

Some entries can't be opened by any program, such as `System Volume
Information` in the root of a drive, or the page file. The explorer lists them
but refuses to rename, move, copy or delete them.

#### Drives on Windows

At the root of a drive, such as `D:\`, `-` opens the drive list. It has one
line per drive, and the drive you left is selected. `Enter` opens the drive on
the current line. `-` in the list reports the filesystem root. `Space b b`
shows the list as `[drives]`.

The list is read-only: nothing in it can be created, renamed, copied, moved or
deleted, and `:w` is refused. It is read again each time `-` opens it. A drive
that is not ready, such as an empty card reader or a disconnected network
drive, is listed too, and reports its error when you open it.

A network share such as `\\server\share` is not on a drive, so `-` at the root
of a share reports the filesystem root. To go to a drive from there, open it
by name: `:open C:\`.

### Directory tree sidebar

The directory tree is a sidebar on the left of the editor, like the file tree
in most IDEs. It is not a pane or a buffer.

| Key | Action |
| --- | --- |
| `Space d t` | Show or hide the tree |
| `Space d d` | Show the active file in the tree and focus it |
| `Ctrl-w h` / `Ctrl-w l` | Move focus into or out of the tree (`Ctrl-h` / `Ctrl-l` with fast pane keys) |
| `Esc` | Go back to the previous pane, leaving the tree shown |

The tree stays at the workspace root, even after `:cd`. Hiding it keeps what
was expanded and selected, and its width. Fullscreen and Zen cover it for the
moment, and terminals narrower than 36 columns hide it.

#### Moving in the tree

| Key | Action |
| --- | --- |
| `j` / `k`, `Down` / `Up` | Next / previous row |
| `gg` / `ge` or `G`, `Home` / `End` | First / last row |
| `Ctrl-b` / `Ctrl-f`, `PageUp` / `PageDown` | Page up / down |
| `Ctrl-u` / `Ctrl-d` | Half a page |
| `gt` / `gc` / `gb`, `H` / `M` / `L` | Top / middle / bottom of the screen |
| `l` or `Right` | Expand a directory, or go to its first entry |
| `h` or `Left` | Collapse a directory, or go to its parent |
| `Enter` on a directory | Expand or collapse |
| `Space r` | Refresh the selected directory |
| Click / double-click | Select / act as `Enter` |
| Wheel | Move three rows |

#### Tree actions

| Key | Action |
| --- | --- |
| `Enter` | Open the selected file |
| `v` / `s` | Open the file in a vertical / horizontal split |
| `1`–`9` | Open the file in that numbered pane |
| `n` | Create a file; end the name with `/` for a directory |
| `r` | Rename |
| `m` | Move to a path you type (`Tab` completes) |
| `d` | Delete, after `Delete <path>? [y/N]` |
| `.` | Show or hide dotfiles |
| `/` | Search the visible names with a regular expression |
| `Ctrl-n` / `Ctrl-p` | Next / previous search match (`N` also goes back) |
| `gw` | Jump to an entry by its label |
| `Tab` | Show or hide the key legend |

With one pane, `Enter`, `v` and `s` open the file at once. With several, the
pane titles turn into numbers. Type the number of the pane to
open the file there (or to split it), or press `Esc`.

Create, move and rename in the tree happen as soon as you press `Enter`
in the prompt. There is no plan to review. Delete needs `y` and sends the
file to the trash. Open buffers follow the change. The tree never overwrites
an existing file.

Tree search with `/` ignores case unless the pattern has `(?-i)`, and only looks
at expanded directories. An empty search repeats the last one. It is separate
from search in files.

While the tree has focus, `:q`, `:wc` and `:close` hide it.
`:qa` quits as usual.

The `.` setting starts from `editor.show_hidden_files` and is remembered for
the workspace. `Space d d` can show a hidden file you asked for anyway.

#### Width

The tree is `editor.directory_tree_width` columns wide: 33 by default, 12 to
240 allowed. Change it in `Space o o` or the configuration file. To resize it
for this workspace, drag its right border, or use `:resize` (`l` and `h`
move the edge, `Enter` applies). The tree always leaves at least 24 columns for
the panes.

#### Refreshing the tree

Directories are read as you expand them. While the tree is shown, expanded
directories are checked every two seconds, so files created, renamed or
deleted outside Runyte appear by themselves. Directory links are shown as
links and never expanded endlessly.

### Files changed outside Runyte

Runyte watches every open file and directory, even while a persistent session
is detached. When a file changes on disk:

- Every pane showing it, and the status line, show `[STALE]`. With unsaved
  edits of your own you see `[+] [STALE]`.
- Your text, selections, undo and language server state stay as they are.
- A warning appears once for each change.

A buffer that no pane shows, and that has no unsaved edits, reloads
when you bring it back.

| Command | Effect |
| --- | --- |
| `Space b d` or `:diff-disk` | Show the file on disk beside your buffer, compared line by line |
| `Space r` or `:reload` | Reload from disk; with unsaved edits, asks first |
| `:write!` | Save over the changed file |

`:diff-disk` puts the disk version, read-only, on the left and your buffer on
the right. `:reload` on a modified buffer tells you what will be thrown away,
undo history included. If the file changes again before you confirm, Runyte
keeps your buffer and you review the new version. An ordinary save refuses to
overwrite a changed file, and `:write!` is how you do it on purpose.

If your text and the disk become the same, Runyte takes the disk version and
marks the buffer clean. A deleted file stays stale until you save it again.
A binary or unreadable file is never loaded into the buffer.

### Comparing two files

| Command | Effect |
| --- | --- |
| `:diff-this` (`:difft`, `:dt`) | Mark this buffer, or compare it with the one marked before |
| `:diff-this` in the marked buffer | Take the mark back |
| `:diff-off` (`:do`) | End the comparison |
| `:diff-disk`, `Space b d` | Compare with the file on disk |
| `:diff-remote` | Compare a plugin document with the remote version |
| `Space g D` | Compare the active file's Git versions (see [Git](git.md#diffs)) |

For example, open `old.rs` and run `:dt`, then open `new.rs` and run `:dt`
again. `old.rs` appears on the left and `new.rs` on the right, in a new split
if needed.

Matching lines sit level. Where one side has lines the other lacks, the other
side shows a hatched filler row you can't move onto. The two sides scroll
together, following the pane you are in.

Both files stay editable, and the comparison follows what you type. The
gutter shows Added, Removed and Changed lines instead of Git marks. Soft wrap
is off and folds are open while the comparison lasts, so the rows line up.

Closing either pane, or showing another buffer in it, ends the comparison.

### Opening binary files

A file with a NUL byte, or that isn't valid UTF-8, is binary. Opening one asks which program
should open it.

| Key | Effect |
| --- | --- |
| `Up` / `Down` | Choose a program |
| `Enter` | Open the file with it |
| `Tab` on a remembered program | Forget it, or make it the default |
| `Esc` | Leave the file alone |

The first offer is the desktop's own choice: `xdg-open` on Linux, `open` on
macOS, **System default** on Windows. Programs you chose before follow, most
recent first. To use another, type its name or full path. The program starts
on its own, without a terminal, so viewers and desktop applications work but
a terminal program can't take over the screen.

Your choices are kept in `$XDG_CACHE_HOME/runyte`, or else `~/.cache/runyte`
on Linux or `~/Library/Caches/runyte` on macOS.

In the [desktop edition](#desktop-edition), images and PDFs open in the pane
instead.

#### Opening binary files on Windows

- The application opens in the background, and a program you typed is
  remembered once Windows accepts it.
- If Windows hasn't answered after five seconds, Runyte says it isn't sure
  and doesn't retry.
- Quote paths with spaces: `"C:\Program Files\Viewer\viewer.exe" --fit`. The
  file is added as the last argument.
- The system default needs a path shorter than 260 characters. Network shares
  are not tested.

### Desktop edition

The desktop edition runs Runyte in its own window. Everything works as in the
terminal, with the same keys and your own key bindings. In addition, it shows
images and PDFs, and it needs no clipboard helper. It runs on Linux and macOS,
and on Windows 11 when [built from source](../../INSTALLATION.md#windows-desktop-build).

To build and run it from source:

```sh
cargo build -p runyte-desktop
target/debug/runyte-desktop --window
```

Add `--editor` to work outside a workspace, or use `--window --mux` (see
below). The [packaging guide](../../contrib/packaging/README.md) has the
macOS `.app` helper. On Wayland, register the desktop entry for the
application icon with
`python3 contrib/packaging/package.py linux --binary target/debug/runyte-desktop`.

Closing the window runs `:qa`, so unsaved buffers and running terminals stop
it as usual. With `--mux`, closing the window detaches instead.

#### Fonts and clipboard

The window has JetBrainsMono Nerd Font built in. Set `editor.font_size` in
`Space o o` (8 to 48, default 15) and reopen the window. Ctrl-plus (or
Ctrl-equals) and Ctrl-minus change the size of the current window by one
pixel without saving it.

| Key | Action |
| --- | --- |
| `Ctrl-Shift-c` | Copy the selection, terminal selection or selected media |
| `Ctrl-Shift-v` | Paste clipboard text as typed text into Insert mode, a prompt or a terminal |
| `Cmd-c` / `Cmd-v` | The same on macOS |

These window keys can't be remapped. Normal mode keeps its usual paste keys,
and `Ctrl-c` still goes to a terminal program. On macOS the Command key shows
as `Cmd` in help. In the configuration, `Cmd-c` and `Super-c` mean the same
key on every platform.

#### Images and PDFs

PNG, JPEG, GIF, WebP, BMP and PDF files open in the pane, read-only, from
`:open`, the explorer, the tree or the command line. Their titles show
`[image]` or `[pdf]`. They start fitted to the pane. Zoom, scroll position
and selection belong to each pane, so two panes can show the same file
differently. Animated GIF and WebP images play while visible.

| Key in a media pane | Action |
| --- | --- |
| `+` / `=` / `-` | Zoom in / out |
| `z f` / `z 1` | Fit the pane / actual pixels |
| `h` / `l`, `z h` / `z l` | Pan left / right |
| `j` / `k`, `z j` / `z k` | Pan down / up; on a fitted PDF, change page |
| `Ctrl-f` / `Ctrl-b` (also `Ctrl-d` / `Ctrl-u`, `Ctrl-n` / `Ctrl-p`, `PageDown` / `PageUp`) | Next / previous PDF page |
| `42gg` / `gg` / `ge` or `G` | PDF page 42 / first / last page |
| `z z` | Centre |
| `v`, then `h/j/k/l` | Select PDF text, or a region of an image |
| `%` | Select all text on the page, or the whole image |
| `y` / `Ctrl-c` | Copy the selected text or image region |
| `Esc` or `q` | Fit, then clear the selection, then leave |
| `Space e` | Go to the file's directory, with the file selected |

With the mouse: the wheel pans (and changes PDF pages when fitted), Ctrl-wheel
(Cmd-wheel on macOS) zooms, and a middle or right drag pans. A left drag
selects PDF text or pans an image, and a double-click toggles fit and twice
the fit. Shift-drag selects a region. Alt-drag and Shift-Alt-drag move and
extend the pane as usual. Keys that edit or move through text are refused,
and `Space ?` lists the keys that work.

A PDF also has a **page buffer**. On a fitted PDF without a selection,
`Esc` opens this read-only buffer, with one row per page. Move with the usual motions or search,
and press `Enter` to show a page. `Esc` or `q` there goes to the PDF's
directory. Images have no page buffer, so `Esc` takes you straight to the
directory.

Selecting a region of an animated image pauses the animation on that frame, so you
can copy it. Clearing the selection plays it again. Hidden panes and minimized
windows don't play. There are no pause or step keys.

Copying from a PDF uses the text in it. Scanned PDFs have none, and
Runyte doesn't do OCR, so select a region and copy it as an image. If the
built-in PDF engine (Hayro) can't read a page or its text, Runyte tries
Poppler (`pdftotext` and friends), if installed. Hayro uses the fonts inside
the PDF and standard replacements, never system fonts, so a few PDFs look
better through Poppler. PDFs protected by a password can't be opened, unless
the password is empty. There is no search inside a PDF.

A media file can be up to 128 MiB. Images can be up to 8192 pixels on a side,
and PDFs up to 10,000 pages. Animations stop with an error past 1024 frames or 32 MiB of
frames. Zooming into a PDF renders it again at the sharper size, up to a
limit, and very dense displays can reach it.

#### With persistent sessions

`runyte --window --mux` creates or attaches to the same persistent sessions
as `runyte --mux`, so you can move between the window and a terminal. Only one
can be attached at a time. Session keys (`Space Space`, `Space 1` to
`Space 9`, `Shift-Left` / `Shift-Right`, `Ctrl-w a`) work the same in both.
`:detach` closes the window and keeps the session. Quitting the last session
in the window reuses it for the session you visited before, if there is one.

In a terminal, an image or PDF pane shows
`Media viewing needs the Runyte window: use the desktop edition with --window`.
`Esc` and `Space e` still work. Every client and host must be the same Runyte
version.

#### Known limitations

Touchpad pinch zoom is not supported, but Ctrl-wheel is. macOS, Wayland,
Windows and input methods (IME) have had less hands-on testing. Images and
PDFs are not watched for changes, so a change on disk shows the next time the
pane is drawn. If the editor falls behind with input, the window shows "Some
input was lost. Click to dismiss."

On Windows the window comes from a desktop edition built from source. It shows
images, PDFs and document previews in every mode, including a window attached
to a persistent session. `Alt-F4` always closes the window. Characters
typed with AltGr or with a dead key work, and a composed character such as `é`
also works as a key, for example after `f`. Input methods (IME) work, with two
rough edges: the candidate list opens in the corner of the window, and the
text being composed shows only in the input method's own window. While an
input method is on, it receives the keys first, in every mode, as in a
terminal. Switch it off outside text entry.

### Shell pipes

`:pipe <command>` (or `:| <command>`) sends each selection through a shell
command and replaces it with the output, as `!` does in Vim.

```text
:pipe sort
:pipe tr a-z A-Z
:pipe jq .
```

On Unix the command runs with `/bin/sh -c`, so quotes and pipelines work. On
Windows it runs in Windows PowerShell, without a profile:

```text
:pipe [Console]::Write([Console]::In.ReadToEnd().ToUpperInvariant())
```

- Each selection goes to the command's input, and its output replaces the
  selection exactly, trailing newline included. Empty output deletes the
  selection.
- The command starts in the workspace root. The selected text is never put
  into the command line.
- All replacements are one undo step. If any run fails, nothing is replaced
  and you see the error. Note that undo can't reverse what the command itself
  did.
- You can keep editing while it runs. The result goes back to the buffer it
  came from, and is refused if that buffer changed in the meantime.
  `:pipe-cancel` stops it. Detaching from a persistent session doesn't stop
  it.
- On Windows, use `[Console]::In.ReadToEnd()` and `[Console]::Write(...)` when
  exact newlines matter.

| Limit | Value |
| --- | --- |
| Pipes running at once, per workspace | 1 |
| Selections | 256 |
| Input and output | 8 MiB each |
| Time | 30 seconds |

There is no default key. The bare `|` key is reserved.

### System clipboard

`Space c y`, `Space c p`, `Space c P`, `Ctrl-v` and `Alt-v` use the system
clipboard through:

| Platform | Helper |
| --- | --- |
| macOS | `pbcopy` / `pbpaste` |
| Windows | Built in |
| Linux and other Unix | The first of `wl-clipboard`, `xclip` or `xsel` that is installed |

If none is installed, Runyte says so, and its own registers keep working. The
desktop edition needs no helper. Pasted line breaks follow the buffer's
[line endings](#line-endings).

<!-- navigation -->
[Contents](README.md) · [Previous: The Vim-style preset](vim-preset.md) · [Next: Panes](panes.md)
