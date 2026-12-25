## Overview

Runyte is a terminal workspace built around a modal text editor. It lives in
your terminal or in its own native window. It supports multiple panes, and
each pane shows a text file, a terminal, a file manager, or another kind of
buffer such as a Git status list.

You can choose how much of it you use. It can be just a text editor, or it can
replace the tools you normally wire together around one: a terminal
multiplexer like tmux, a file manager, a Git client, and a separate terminal
emulator.

![Runyte with htop running in a terminal pane, a list of Git branches below it, and a file explorer on the right.](https://runyte.com/images/screenshots/terminal-git-explorer.webp)

<a id="modes-and-editions"></a>

### Run modes and editions

Runyte runs in one of three **run modes**:

- `editor` - text editor + file manager
- `ide` - text editor + file manager + language servers + terminals
- `mux` - everything in `ide`, plus persistent sessions

Run modes have nothing to do with the editing modes, such as Normal and
Insert, that you will meet in [Key bindings](key-bindings.md#key-bindings).

`ide` is the default. In `mux`, Runyte works like tmux: you can close
it (detach) and open it again (attach) and you're back where you left off.
Unsaved buffers, terminals, and the AI agents running in them keep going while
you are away. See [Workspaces and persistent sessions](workspaces-and-persistent-sessions.md#workspaces-and-persistent-sessions).

There are also two **editions**:

- terminal edition - run Runyte in your terminal of choice
- desktop edition - run Runyte in its own native window (Linux and macOS;
  on Windows 11 from a source build)

The desktop edition replaces the need for a separate terminal emulator, and it
can show images and PDFs. Both editions share the same editor, configuration,
and persistent sessions. [Install and run](install-and-run.md#install-and-run)
explains how to get either one.

<a id="what-runyte-does"></a>

### What you get

#### Text editing

Runyte is selection-first: you select text, then say what to do with it.
Press `w` and the next word is selected, then `d` deletes it. You can have many
selections at once, so one edit can change every match of a search. If you
know Vim or Helix, most of what your fingers expect is there, from counts to
macros. Word completion works from every open buffer, with no language server
needed. See [Key bindings](key-bindings.md#key-bindings).

#### Files and folders

Press `Space e` and the current directory opens as an ordinary
buffer. Rename a file by editing its name, delete it by deleting the line,
then save - Runyte shows you what it is about to do and asks before it touches
the disk. To find a file, press `Space f`. The **Finder** searches file names
and contents across the whole workspace, and also your open buffers and
terminals. You can also compare any two files side by side. See
[Files and buffers](files-and-buffers.md#files-and-buffers).

#### Splitting the screen

Split the screen as many times as you like, move between panes with
`Ctrl-w h`, `j`, `k` and `l`, or float a pane above the others. `:zen`
gives you a centred writing view. See [Panes](panes.md#panes).

#### Terminals in panes

Type `:terminal` and a shell starts in the current pane. Run
anything in it - `htop`, `vim`, or a coding agent. A terminal keeps running
when you look at something else in that pane. You can freeze a snapshot of its
output and move through it with the usual editing keys, search it, and copy
from it. See [Terminals](terminals.md#terminals).

#### Git, built in

`Space g g` opens the status of your repository. Stage files, hunks,
or single lines, commit, pull and push, switch branches, browse the history,
and read blame without leaving the editor. Changed lines are marked in the
gutter. See [Git](git.md#git).

#### Languages and language servers

Syntax highlighting is built in for more than thirty languages.
Add a language server and you get diagnostics, completion, go to definition,
rename, code actions, and formatting. Markdown files can be read as a
formatted page with `?`. See [Language support](language-support.md#language-support).

#### Sessions and agents

In `mux`, each project keeps its own
persistent session, and `Space Space` switches between them. Runyte also has a
built-in MCP server. With your permission, an AI agent can read and write your
buffers and terminals, and talk to other agents through the agent channel.
See [MCP server](agent-access-to-workspace-context.md).

#### Make it yours

Settings live in one YAML file, and `Space o o` opens them
as a page you can browse and edit. Pick a theme with `Space o t`. You can
rebind any key, write your own key programs, or switch to the
[Vim-style preset](vim-preset.md#the-vim-style-preset). See
[Configuration](configuration.md#configuration).

### Runyte and Helix

Runyte's selection-first model and much of its keymap come from
[Helix](https://helix-editor.com/). If you know Helix, moving around and
editing text will feel familiar, and many keys will just work.

Runyte adds things Helix does not have: integrated terminals, an editable file
manager, persistent sessions you can detach from, rendered Markdown, pasted
images, and plugins.

Some bindings differ on purpose, most of all in search and macros. For example,
`s` searches for literal text here, and macros live under `Space m`. The
`runyte` preset is Helix-style, not Helix-compatible. [Key bindings](key-bindings.md#key-bindings)
describes what every key does in Runyte.

<!-- navigation -->
[Contents](README.md) · [Next: Install and run](install-and-run.md)
