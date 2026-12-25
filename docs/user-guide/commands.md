## Commands

### The command palette

Press `:` to open the command palette. Type part of a command's name, alias
or description, and press `Enter` to run the selected one. Exact names and
aliases come first, so `:t` and `:term` select `:terminal`, and `:tu` selects
`:tutorial`.

| Key | Action |
| --- | --- |
| Type | Filter by name, alias, description, or category |
| `Up` / `Down` | Select a result |
| `Tab` | Complete it |
| `Enter` | Run it |
| `Esc` | Close the palette |

The palette only lists commands that can run where you are. Explorer commands
appear in an explorer, `:terminal-rename` in a pane showing a terminal,
`:diff-off` while a comparison is open, `:pipe-cancel` while a pipe runs.

You can still type any command or alias. If it can't run here, `Enter` closes
the palette and the interaction line says why, for example
`… · unavailable: the active pane is not showing a directory buffer`. Nothing else
happens, and Runyte never runs a different command instead. A pane showing a
terminal has no document, so `:write` there answers
`the active pane is showing a terminal`. Leave the terminal with `Space t q`
first.

Commands for checking and fixing things stay listed even when there is
nothing for them to show: `:service-health`, `:lsp-trust`, `:plugins`,
`:git-refresh` (once Git has been looked for), and the `:help` family.

The [command list](#command-list) below has every command, and `:help`
describes each one. `::` opens a palette with only plugin commands. See
[Plugins](plugins.md#plugins).

#### Pasting into prompts

Single-line prompts, such as the command line, search, and Finder queries,
refuse a paste that contains control characters, including a trailing newline
or tab. Nothing is inserted, and the prompt says
`Control characters are not allowed; nothing was inserted`. Literal sequences
such as `\n` are ordinary text.

Buffers and terminals accept multiline paste, including macOS `Cmd-v` in a
terminal. In a buffer, pasted line breaks take the buffer's
[line ending](files-and-buffers.md#line-endings).

#### Path arguments

When a command takes a path, the palette lists files and directories as you
type, starting from the working directory or from the absolute path you are
typing.

- Directories come first, ending in a separator. Completing one keeps the
  palette open, so you can go on into it. `:open` on a directory opens the
  explorer.
- `~` is your home directory, so `:open ~/.bashrc` works without a shell.
- Hidden files are offered when the name starts with `.`, or when hidden
  files are turned on.

`Enter` in a path prompt works the same in the palette, the `Space / p`
finder and plugin forms:

| Typed path | `Enter` |
| --- | --- |
| Does not name an existing file or directory, with hints showing | Accepts the selected hint, like `Tab` |
| Names an existing file or directory | Submits |

So `:cd sr` `Enter` `Enter` completes to `src/`, then changes into it. A new name
that is the start of an existing one is completed too: `:w notes` next to
`notes.md` becomes `:w notes.md`. To save as `notes`, press `Left`, then `Enter` -
hints only show with the cursor at the end of the line.

Completion inside a buffer is different: there only `Tab` accepts, and `Enter`
inserts a newline.

#### The working directory

The working directory starts where you launched Runyte.

- `:cd <path>` changes it. Relative paths start from the current working
  directory. In an explorer, `:cd` also moves the explorer. In a file, the
  file stays open.
- If the new directory belongs to another workspace, `:cd` moves there too.
  See [Changing workspace](workspaces-and-persistent-sessions.md#changing-workspace).
- A bare `:cd` uses the directory the active explorer or terminal shows.
- `Space E` opens the working directory. `Space e` opens the active buffer's
  directory with its file selected, so `Enter` takes you back. On a rendered
  Markdown page it uses the source document, and a buffer with no path uses
  the working directory.
- `Space f` (or `Space / f`) always opens the Finder for the whole project,
  and `:fuzzy-grep` searches its contents.
- `:file-picker-directory` and `:fuzzy-grep-directory` search below the active
  file's directory, the active explorer's directory, or the working directory
  for a buffer with no path.

### Command list

#### File and buffer commands

| Command | Aliases | Effect |
| --- | --- | --- |
| `:open <path>` | `e`, `edit` | Open a file or directory in the active pane |
| `:write [path]` | `w`, `save` | Save, optionally choosing a path |
| `:write! [path]` | `w!`, `save!` | Save, replacing an existing file or one that changed on disk |
| `:write-buffer-close` | `wbc` | Save and close the buffer in place |
| `:close` | `c`, `buffer-close`, `bc`, `close-buffer`, `cb` | Close the active buffer in place |
| `:close!` | `c!`, `buffer-close!`, `bc!` | Discard unsaved text and close the active buffer |
| `:buffer-new` | `new` | Open a new scratch buffer in the current pane |
| `:reload` | | Reload the active file (local or remote), or refresh the explorer or Git list |
| `:path` | | Show the active buffer's absolute path. `Tab` offers to copy it to the system clipboard (`s`) or Runyte's unnamed register (`r`) |
| `:cd [path]` | | Change directory, moving to its workspace when it belongs to another. In an explorer, the explorer moves too |
| `:init [directory]` | | Make the directory a workspace and move to it |
| `:explorer [path]` | `files` | Open an editable directory explorer |
| `:preview` | | Preview the selection or the whole buffer as a formatted document, up to 1 MiB (desktop window only) |
| `:render` | `markdown` | Render a Markdown document, or return to its source |
| `:diff-disk` | | Compare the active file with its copy on disk |
| `:diff-remote` | | Compare a fresh copy from the server with the active remote document |
| `:diff-this` | `difft`, `dt` | Mark this buffer, or compare it with the one marked before it |
| `:diff-off` | `do` | Close the comparison this buffer is part of |
| `:pipe <shell-command>` | `\|` | Replace each selection with the command's stdout |
| `:pipe-cancel` | | Cancel the workspace's running pipe job |

#### Finder commands

| Command | Effect |
| --- | --- |
| `:file-picker` | Open the Finder over files, buffers, and terminals |
| `:file-picker-all` | Open the Finder over the whole project, including files Git ignores |
| `:file-picker-path` | Open the Finder in a path you choose, including files Git ignores |
| `:file-picker-directory` | Fuzzy-find below the active file/explorer directory |
| `:directory-open-finder` | Open the Finder at the active explorer's directory |
| `:directory-open-system` | Open the explorer's directory in the system file manager |
| `:directory-open-workspace` | Change to the explorer directory's workspace, making one if needed |
| `:fuzzy-grep` | Open the Finder in content mode |
| `:fuzzy-grep-directory` | Fuzzy-search contents below the active file/explorer directory |
| `:navigator` | Open the Navigator over open buffers and terminals |
| `:outline` (`syntax-document-outline`) | Open the outline of the document's headings, functions and other structure |

#### Pane and view commands

| Command | Aliases | Effect |
| --- | --- | --- |
| `:vsplit [path]` | | Create a side-by-side split |
| `:hsplit [path]` | `split` | Create a stacked split |
| `:window-close` | `wc` | Close the active pane, but not the last one |
| `:move` | | Preview moving a docked or floating pane. `Enter` applies, `Esc` cancels |
| `:floating-toggle-all` | | Hide every visible floating pane, or show the ones last hidden together |
| `:floating` / `:floating-new` | | Toggle the last floating pane / create a floating scratch pane |
| `:floating-open` | | Open the active buffer in a new floating pane |
| `:float` / `:dock` | | Convert the active pane placement |
| `:floating-hide` / `:floating-hide-all` | | Hide one or all floating panes |
| `:terminal-floating` | | Toggle the last floating terminal, creating one if needed |
| `:terminal-floating-new` / `:terminal-floating-next` | | Create another floating terminal / cycle floating terminals |
| `:resize` | | Preview pane resizing and extension. `Enter` applies, `Esc` cancels |
| `:merge` | | Preview merging docked neighbours into the active pane. `Enter` applies, `Esc` cancels |
| `:focus` | | Toggle cursor focus fading in all buffer and terminal panes |
| `:zen` | | Toggle a centred, full-screen writing mode |
| `:zen-left` / `:zen-right` | | Toggle the same writing mode with the text against the left / right side |
| `:agent-review` (`:review`) | | Go to the [agent review](agent-review.md#reviewing-an-agents-changes), a second set of panes, or back to your own panes |
| `:fullscreen` | | Toggle the active pane across the whole editor area, at its ordinary width |

#### Quit and session commands

| Command | Aliases | Effect |
| --- | --- | --- |
| `:quit` | `q` | Close the pane and its unique buffer, or stop safely from the last one |
| `:quit!` | `q!` | Discard its unique buffer, or force quit from the last pane |
| `:quit-all` | `qa` | Quit safely regardless of pane count, without ending terminals |
| `:quit-all!` | `qa!` | Discard buffer changes and quit, without ending terminals |
| `:quit-all!!` | `qa!!` | Discard buffer changes, end this workspace's terminals, and quit |
| `:quit-here` | `qh` | Quit and return the shell to the active directory |
| `:quit-here!` | `qh!` | Discard changes, quit, and return there |
| `:write-quit` | `wq` | Save, then close the pane or quit from the last one |
| `:detach` | | Leave the persistent session, keeping everything running |
| `:session-list` | `sl` | Open the session manager (`mux` on Unix, and also `ide` on Windows) |
| `:session-attach WORKSPACE` | `attach` | Attach to another workspace's persistent session |
| `:session-open-directory` | | Choose a directory to open as a persistent session |
| `:session-open-explorer` | | Open a persistent session in the explorer's directory |
| `:session-stop [WORKSPACE]` | | Stop a clean persistent session |
| `:session-rename WORKSPACE NAME` | | Rename a persistent session |
| `:session-clean` | | Clean verified stopped session history (Windows) |

#### Terminal commands

| Command | Aliases | Effect |
| --- | --- | --- |
| `:terminal [command]` | `t`, `term` | Run a program in this pane, or `$SHELL` |
| `:terminal-file-directory [command]` | | Run from the active file's parent |
| `:terminal-directory-root [command]` | | Run in the directory the active explorer shows |
| `:terminal-selected-directory [command]` | | Run from the selected directory entry |
| `:terminal-session-directory <number\|name>` | | Run a shell in another terminal's directory |
| `:terminals` | | List the running terminals and show one here |
| `:terminal-show <number\|name>` | | Show a terminal in this pane |
| `:terminal-rename <name>` | | Name this pane's terminal |
| `:terminal-output` | | Copy this terminal's output into a read-only buffer |
| `:terminal-send [number\|name]` | | Send the selection, or the whole buffer, to a terminal |

#### Git commands

| Command | Effect |
| --- | --- |
| `:git-status` | Open the changed-file list |
| `:git-diff` | Show the active file's unstaged diff |
| `:git-diff-side-by-side` | Compare the active file's complete Git versions |
| `:git-index` | Review everything staged for the next commit |
| `:git-stage` | Stage the active file, or every file selected in the list |
| `:git-unstage` | Unstage the active file, or every file selected in the list |
| `:git-stage-hunk` | Stage the exact hunk under the cursor |
| `:git-unstage-hunk` | Unstage the exact staged hunk under the cursor |
| `:git-stage-lines` | Stage the selected lines of a saved file |
| `:git-discard` | Throw away a file's uncommitted changes, after a confirmation |
| `:git-commit` | Write a message and commit what is staged |
| `:git-branches` | Open the local and cached remote branch list |
| `:git-fetch-branch` | Fetch the selected remote branch, or a local branch's upstream |
| `:git-merge-branch` | Review merging the selected branch into Current |
| `:git-conflicts` | Open the list of unresolved conflicts |
| `:git-conflict-list` | Return to the unresolved conflict list |
| `:git-conflict-next` / `:git-conflict-previous` | Go to the next / previous unresolved region or file |
| `:git-conflict-keep-current` / `:git-conflict-take-other` | Keep Current / take Other in this region, as an edit you can undo |
| `:git-conflict-file-current` / `:git-conflict-file-other` | Review replacing the whole file with Current / Other |
| `:git-conflict-sides` | Inspect the Base, Current and Other versions |
| `:git-conflict-resolve` | Review marking this saved file, or its deletion, as resolved |
| `:git-conflict-resolve-literal-markers` | Review marking the file as resolved with its conflict marker text kept as it is |
| `:git-merge-continue` | Review the resolved merge and write its commit message |
| `:git-merge-abort` | Review aborting the active merge |
| `:git-worktrees` | Open the repository worktree list |
| `:git-compare` | Compare committed tips with the selected branch or worktree |
| `:git-log` | Open the Git log, or refresh it from its first page |
| `:git-network` | Open or refresh the cached commit network |
| `:git-network-head` / `:git-network-all` | Restrict the network to HEAD / all cached refs |
| `:git-network-choose-ref` | Choose a ref to show in the network |
| `:git-network-ref <full-ref>` | Restrict the network to an exact full ref |
| `:git-network-next-page` / `:git-network-previous-page` | Show the next / previous page of the network |
| `:git-search-commits` | Fuzzy-search commits by message, ID, author, or date with a full-message preview |
| `:git-blame` | Show who last changed the current line |
| `:git-blame-file` | Show who last changed each line of the file |
| `:git-stashes` | Open or refresh the stash list |
| `:git-stash-tracked <name>` | Stash changes to tracked files, leaving what is staged in place |
| `:git-stash-all <name>` | Stash tracked worktree and index changes, after a confirmation |
| `:git-stash-untracked <name>` | Stash tracked changes and untracked files together |
| `:git-stash-apply` | Apply the selected stash without dropping it, after a confirmation |
| `:git-stash-drop` | Drop the selected stash, after a confirmation |
| `:git-refresh` | Look for the repository again, then refresh Git state |
| `:git-cancel` | Stop the running Git operation |

#### Language server commands

| Command | Aliases | Effect |
| --- | --- | --- |
| `:format` | `fmt` | Format the active buffer |
| `:lsp-trust` | | Choose workspace permission to run language servers |
| `:lsp-restart [language]` | | Restart stopped language servers |
| `:lsp-status` | | Report language server state |

#### Configuration, help, and diagnostic commands

| Command | Aliases | Effect |
| --- | --- | --- |
| `:config` | `settings` | Open the settings menu |
| `:config-reload` | | Re-read the loaded configuration file into this session |
| `:copy-macro [name \| @register [name]]` | | Copy a configured macro or recorded register as a `keys.macros` entry. With no arguments, it copies the last recording |
| `:macro-save <name> [@register]` | | Save the last completed or specified recorded macro to a new `macros.d/<name>.yaml`. Reload the configuration to use it |
| `:describe-key` | | Inspect the next key sequence and its effective binding |
| `:browse-actions` | | Browse every action |
| `:describe-mode` | | Inspect the current mode, properties and inheritance |
| `:copy-key-binding` | | Copy the inspected binding as YAML |
| `:keymap-export [path]` | | Write effective key bindings as a new YAML file, by default `keymap.yaml` beside the per-user configuration |
| `:write-config [path]` | | Write the effective configuration to a new file, by default the per-user configuration file |
| `:write-config! [path]` | | Write the effective configuration, replacing any existing file |
| `:theme [name]` | | Choose a theme in the settings menu, or switch straight to the named one |
| `:help [topic]` | `?` | Open the general manual, optionally at a named section |
| `:about` | | Show Runyte's logo, version, and getting-started guide |
| `:tutorial [reset\|sessions\|next]` | | Open or resume the tutorial. `reset` starts over, `sessions` opens its persistent-session lesson, and `next` continues a completed exercise |
| `:grammar [runyte]` | | Report the active Runyte editing grammar |
| `:notifications` | `not` | Open retained notification history |
| `:service-health` | `health` | Show the state of syntax parsing, language servers, plugins and helpers |
| `:log-open` | | Open the diagnostic log of this workspace |
| `:mcp [identity]` | `context-access` | Grant, check or revoke an AI agent's access to this workspace |
| `:agent-channel` | | Show this workspace's [agent channel](agent-access-to-workspace-context.md#agent-channel) |

#### Plugin commands

| Command | Effect |
| --- | --- |
| `:plugins` | Open the configured plugin manager |
| `:plugin-stop <id>` | Stop a configured plugin or cancel its pending restart |
| `:plugin-restart <id>` | Restart a configured plugin after its cleanup finishes |

<!-- navigation -->
[Contents](README.md) · [Previous: Themes](themes.md) · [Next: Diagnostics and logging](diagnostics-and-logging.md)
