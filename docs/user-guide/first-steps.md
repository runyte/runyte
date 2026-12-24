## First steps

This chapter is a short walk through Runyte for someone who has just installed
it. Keep Runyte open next to it and try each step as you read. It takes about
ten minutes.

### Start Runyte in a project

1. Go to a project directory, such as a Git repository, and start Runyte:

   ```sh
   cd path/to/your/project
   runyte
   ```

2. Runyte opens on its about page, a short list of keys for getting around.
   The directory you started in is now your **workspace**.
3. Look at the bottom of the screen. The status line starts with the mode
   you are in, such as `NOR` for Normal. Below it, the **interaction line**
   names every key you press and what it did. Watch it while you try the
   steps below. It is the quickest way to learn.

If you prefer to learn by doing exercises, type `:tutorial` and press `Enter`
at any time.

### Open a file

There are three ways to open a file. Try each of them.

#### With the Finder

1. Press `Space f` to open the **Finder**.
2. Type part of a file name. The letters don't need to be next to each other.
3. Move with `Up` and `Down` and press `Enter` to open the file.

`Tab` switches the Finder to search file contents instead of names.

#### From the explorer

1. Press `Space e`. The directory of the current file opens in the
   **explorer**, one file or directory per line.
2. Move to a directory with `j` and `k` and press `Enter` to go into it.
3. Move to a file and press `Enter` to open it.

#### By its path

1. Press `:` to open the command palette.
2. Type `open` and the start of the path, such as `open src/ma`.
3. Press `Tab` to complete the path, and `Enter` to open the file.

To go back to the buffer you came from, press `Alt-o`, and `Alt-i` goes
forward again. `Space n` opens the **Navigator**, a list of everything you
have open.

### Select, then act

Runyte is a **modal** editor. In Normal mode, keys move around and run
commands. In Insert mode, keys type text.

Runyte is also **selection-first**: you select some text, then say what to do
with it. Every edit works this way. Try it in the file you just opened.
Nothing is written to disk until you save, and `u` undoes every change.

Watch the status line while you try this. Some keys switch to Select mode,
shown as `SEL`, so that the next keys add to the selection.

#### A word

1. Move the caret to the start of a word with `h`, `j`, `k` and `l`, or the
   arrow keys.
2. Press `w`. The word and the space after it are selected.
3. Press `d`. The selection is deleted.
4. Press `u` to undo, and `U` to redo.

#### Whole lines

1. Press `x`. The whole line is selected.
2. Press `x` again to add the next line.
3. Press `y` to copy (yank) both lines, and `p` to paste them below.

#### Every match

1. Press `s`, type a word, and press `Enter`. Every match in the buffer is
   selected at once, so the next edit changes all of them.
2. Press `,` to keep just one selection.
3. Press `Esc` to go back to Normal mode.

`%` selects the whole buffer, and `Space c y` copies the selection to the
system clipboard.

### Type some text

1. Press `i` to enter Insert mode and type something.
2. Press `Esc` to go back to Normal mode.
3. Press `Ctrl-s` to save, or type `:w` and press `Enter`.

`a` starts typing after the caret, and `o` opens a new line below. To quit,
type `:q`. If there are unsaved changes, Runyte refuses to quit and tells you
so. `:wq` saves and quits, and `:q!` quits and throws the changes away.

### Browse the files

1. Press `Space e` to open the explorer.
2. Press `-` to go up to the parent directory.
3. Move to a directory with `j` and `k` and press `Enter` to go into it.
4. Press `Enter` on a file to open it.

The explorer is an ordinary buffer you can edit. Change a name and save with
`:w`, and Runyte shows you the rename it is about to make and asks before it
touches the disk. [Directory buffers](files-and-buffers.md#directory-buffers)
explains the rest.

### Split the screen

1. Press `Ctrl-w v` to split the pane side by side, or `Ctrl-w s` to split it
   top and bottom. Both panes show the same buffer until you open something
   else in one of them.
2. Press `Ctrl-w h` and `Ctrl-w l` to move between the two panes (`Ctrl-w j`
   and `Ctrl-w k` for panes above and below).
3. Press `Ctrl-w c` to close the active pane.

The same commands are under `Space w`. You can also drag the border between
two panes with the mouse.

### Open a terminal

1. Type `:terminal` and press `Enter`. A shell starts in the current pane, and
   everything you type goes to it. Run a command, such as `ls`.
2. Press `Ctrl-\` to give the keys back to Runyte. The shell keeps running.
3. Press `Ctrl-\` again to freeze a snapshot of the output. Move through it,
   search it with `s`, and copy from it with `y`.
4. Press `Space t q` to show what the pane had before. The terminal keeps
   running in the background.

`Space t n` also opens a terminal, and `Space t t` lists all of them.
Terminals are not available when Runyte runs with `runed` (the `editor`
run mode).

### Ask for help

You don't need to remember every key. Runyte tells you:

- Press `Space`. A popup lists every key that can follow, grouped by topic:
  `Space f` for files, `Space g` for Git, `Space w` for panes, and so on. The
  same works for `g`, `Ctrl-w` and other prefixes. Press `Esc` to close it.
- `Space ?` opens help for whatever you are looking at - a file, the explorer,
  a terminal, a Git list - with every key that works there.
- `:help` opens the manual. `:help guide` opens this whole guide inside
  Runyte.
- `:` opens the command palette. Start typing and it suggests commands.

### Where to go next

- `:tutorial` takes you through the same ground with hands-on exercises, and
  tells you when you have done each one.
- [The screen](the-screen.md#the-screen) explains the status line, messages,
  the mouse, and the help system.
- [Key bindings](key-bindings.md#key-bindings) lists every editing key, with
  search, text objects, and macros.
- [Files and buffers](files-and-buffers.md#files-and-buffers),
  [Panes](panes.md#panes), [Terminals](terminals.md#terminals) and
  [Git](git.md#git) cover each of those in depth.
- [Workspaces and persistent sessions](workspaces-and-persistent-sessions.md#workspaces-and-persistent-sessions)
  shows how `runyte --mux` keeps your work running after you close it.
- If your hands know Vim, try the [Vim-style preset](vim-preset.md#the-vim-style-preset).

<!-- navigation -->
[Contents](README.md) · [Previous: Install and run](install-and-run.md) · [Next: The screen](the-screen.md)
