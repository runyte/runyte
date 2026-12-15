## Configuration

Runyte reads its settings from one YAML file. Every field is optional - with
no file at all you get the defaults listed below.

You don't have to edit YAML to change a setting. Press `Space o o` and Runyte
opens a settings page, where you pick a value and Runyte writes it to the file
for you. Key bindings are the exception - you write those in the file.
[Custom key bindings](custom-key-bindings.md#custom-key-bindings) and
[Themes](themes.md#themes) have chapters of their own.

### Where the configuration lives

Runyte uses the first of these that applies:

| Condition | Path |
| --- | --- |
| `XDG_CONFIG_HOME` is set (any platform) | `$XDG_CONFIG_HOME/runyte/config.yaml` |
| Otherwise, on Linux and macOS | `~/.config/runyte/config.yaml` |
| Otherwise, on Windows | `%APPDATA%\runyte\config.yaml` |

To load a different file, start Runyte with `runyte --config <path>`. A
relative path is read from the directory you launched Runyte in.

[config.example.yaml](../../config.example.yaml) is a complete, commented
file to start from.

An empty environment variable counts as unset. If Runyte cannot work out any
of these paths, it starts without a configuration file.

### What the file looks like

The file is a set of top-level sections. A small configuration:

```yaml
editor:
  tab_width: 2
  soft_wrap: true

mode: mux

theme: mocha
```

| Section | What it configures | Reference |
| --- | --- | --- |
| `editor` | Editing, display, explorer, and completion behavior | [Editor settings](configuration.md#editor-settings) |
| `mode` | Whether a bare `runyte` starts as `editor`, `ide` or `mux` | [Workspace settings](configuration.md#workspace-settings) |
| `workspace` | Workspace state and persistent sessions | [Workspace settings](configuration.md#workspace-settings) |
| `terminal` | Terminal scrollback | [Terminal settings](configuration.md#terminal-settings) |
| `git` | Automatic Git refresh | [Other settings](configuration.md#other-settings) |
| `notifications` | Notification history | [Other settings](configuration.md#other-settings) |
| `lsp` | Language servers | [Language servers](language-support.md#language-servers) |
| `keys` | Prefixes, remapped keys, and action bindings | [Custom key bindings](custom-key-bindings.md#custom-key-bindings) |
| `focus` | Cursor focus fading | [Focus mode](#focus-mode) |
| `theme` | The active theme | [Themes](themes.md#themes) |
| `themes` | Custom theme definitions | [Writing a custom theme](themes.md#writing-a-custom-theme) |
| `plugins` | Process plugins | [Plugin guide](../plugins.md) |

### Changing settings in the editor

#### Try it

1. Press `Space o o` (or run `:config` or `:settings`). The `[config]` page
   opens, one setting per line: name, saved value, description.
2. Move to `editor.relative_line_numbers` and press `Enter`.
3. Move between `true` and `false`. The line numbers change as you go.
4. Press `Enter` to save, or `Esc` to put things back as they were.

The page is an ordinary read-only buffer, so search, selections, splits and
your own key bindings all work on it. `Enter` works anywhere on a setting's
line. For a list of values, moving through it previews each one live. For a
number, you type it, and the popup shows the allowed range and refuses
anything outside it.

Saving changes only that one value in your file. Comments, key order and
fields Runyte doesn't know stay as they were. If your YAML can't be changed
without losing something - for example, the setting sits inside a `{ ... }`
mapping - Runyte refuses, leaves the file alone, undoes the preview and keeps
the popup open so you can try again.

Most changes apply at once. These take effect after a restart, and the page
says so when you save them:

| Setting | Why it needs a restart |
| --- | --- |
| `editor.mouse` | Mouse capture is set up when the terminal is opened. |
| `editor.font_size` | The native window reads its font size when it opens. |
| `lsp.enable` | Language servers are started or suppressed at startup. |
| `mode` | The run mode is chosen before the editor starts. The saved value applies to future launches. |

Restart settings are not previewed, and the key preset applies when you save
it. The page never writes the `keys` section.

### Editing the file and reloading

After you edit the file by hand, run `:config-reload`. It re-reads the file
this editor loaded, including one given with `--config`. Nothing is watched -
the reload happens when you run the command, and only in the workspace you run
it in. Run it again in another running persistent session to update that one.

A failed reload changes nothing. Invalid YAML, an out-of-range value or a
deleted file is reported, and the running configuration stays as it was. If
your editor writes the file in place, a reload can catch it half-written and
fail as invalid YAML - just reload again.

Almost everything applies immediately, including the theme,
`notifications.history_limit` and the `keys` section. These keep their
startup value until you restart: `editor.mouse`, `editor.font_size`,
`lsp.enable`, `mcp.default_grants`, `mode`, `workspace.state` and
`workspace.state_anchor`. The status line names them, and the `[config]` page
shows the value in the file while the editor keeps using the old one.

#### What a reload does

Key bindings, help and key hints all update, and plugin keys stay. If your
`keys` section clashes with a running plugin's key, only `keys` is refused and
the rest of the file still applies. A theme that can't be built is reported,
and the current theme stays on screen.

Language servers keep running when their `command`, `args`,
`initialization_options` and `roots` are unchanged, with their open documents
and diagnostics. A server you changed starts again the next time it's needed,
and one you removed stops. A server that failed to start is tried again once
you change its definition.

Plugins are matched by `id`, so moving an entry around in the file changes
nothing. An unchanged plugin keeps running, a changed one restarts, a removed
or disabled one stops, and a new entry starts. You can also fix an entry that
was refused at startup and reload to start it. A plugin that is busy, for
example in the middle of a job or a prompt, finishes first. `:plugins` shows
it as pending, and `:plugin-restart <id>` (or `:plugin-stop <id>`) applies the
change sooner.

A reload also reads `themes.d`, `keybinds.d` and `macros.d`, even if the
configuration file itself doesn't exist. If you create the configuration file
while Runyte is running, a reload starts using it.

### Themes and key bindings in their own files

Four directories beside the configuration file add to it:

| Directory | Each `.yaml` file holds |
| --- | --- |
| `themes.d/` | One theme, named after the file: `themes.d/mine.yaml` defines the theme `mine`. The file is what would go under `themes: mine:`. |
| `keybinds.d/` | Part of the `keys` section, written as it would be under `keys:`. |
| `presets.d/` | One keymap preset, named after the file. Only the one that `keys.preset` names is read. See [Presets of your own](key-binding-advanced.md#presets-of-your-own). |
| `macros.d/` | One named macro per file, with `keys` and optional `description`. See [configured macros](key-binding-basics.md#configured-macros). |

```yaml
# keybinds.d/normal.yaml
bind:
  normal:
    F5: save
```

Apart from `presets.d/`, they are read after the configuration file, in file-name
order, and a later file wins. A preset goes under your own keys instead. A theme file replaces a theme of the same name, built-in or inline.
Key files merge one binding at a time, so a later file can change one key in
`bind` or `rebind` without repeating the rest. `leader` and `window` are
replaced whole. Inline `themes:` and `keys:` keep working alongside these
files.

The directories are found beside whichever file was loaded, including one
given with `--config`, even when that file doesn't exist. Only `.yaml` files
are read, hidden files (such as an editor's swap files) are skipped, and at
most 256 files are read from each directory. A theme file that isn't valid
YAML stops Runyte from starting, as the configuration file does. A key file in
the wrong shape is reported like any other `keys` problem and never stops it.

### Indentation overrides

You can give a language or a group of files its own tab width or indent
style. In `Space o o`, move to `editor.tab_width` or `editor.indent` and press
`Tab`:

1. Choose **Override for language…** and pick a language, or choose
   **Override for file pattern…** and type a pattern.
2. Type the width (1-16), or choose spaces or tabs.

Saved overrides are listed under the setting. `Enter` edits one, and `Tab`
offers **Remove override**. The value popup shows the inherited value and
where it comes from. A file pattern can cover several languages, so if the
file you opened settings from matches it, you see that file's value, and
otherwise the global default.

The same rules in YAML:

```yaml
editor:
  tab_width: 4
  indent: spaces
indentation:
  languages:
    python:
      tab_width: 4
    yaml:
      tab_width: 2
  files:
    '**/generated/*.yaml':
      tab_width: 4
    'Makefile':
      indent: tabs
```

Each field is worked out on its own: the global default, then the language
override, then matching file patterns in the order they appear. The last rule
that sets a field wins. Editing a rule keeps its place, and a new rule goes at
the end. An override equal to the global default stays an override, so it
won't follow later changes to the default. Removing one writes `null` for that
field. There are no built-in language overrides, and Runyte does not guess
indentation from the file's content.

Patterns match paths relative to the workspace root (which `:cd` does not
change). A pattern without `/` matches a file name at any depth. `*` matches
within a directory, `?` matches one character, and `**` spans directories -
`**/` also matches no directory at all. Use `/` on every platform. Absolute
paths, `..`, backslashes, character classes and `{a,b}` are not supported. A
pattern is at most 256 bytes, and each of `languages` and `files` holds at most
128 entries. Files outside the workspace, and documents without a local path,
never match a file pattern, though they still get their language's override.

Overrides apply to open buffers immediately. They change how indentation is
shown and how new indentation is typed - existing text is not rewritten.

### Configuration recipes

Each recipe is a complete file. Combine the parts you need.

#### Indent with tabs, shown eight columns wide

```yaml
editor:
  indent: tabs
  tab_width: 8
```

#### Write prose comfortably

```yaml
editor:
  soft_wrap: true
  hard_wrap_width: 72 # Space p w and Space p r wrap here
  zen_width: 80 # :zen centres text at this width
  auto_close: false
```

#### Show hidden files and list the newest first, with details

```yaml
editor:
  show_hidden_files: true
  explorer_sort: modified_descending
  explorer_details: true
```

#### Keep the terminal's native mouse selection

```yaml
editor:
  mouse: false # restart required
```

#### Move between panes with `Ctrl-h/j/k/l`

```yaml
editor:
  fast_pane_keys: true
```

Note that this takes `Ctrl-j` and `Ctrl-k` from Insert mode, and all four keys
from programs in terminals, where `Ctrl-h` is backspace and `Ctrl-l` clears
the screen.

#### Plain carets instead of Helix-style selecting motions

```yaml
editor:
  selecting_motions: false
```

#### Use persistent sessions and retire idle hosts after two hours

```yaml
mode: mux # restart required
workspace:
  session_strip: always
  idle_retirement_minutes: 120
```

#### Refresh Git less often, or never automatically

```yaml
git:
  refresh_interval_seconds: 300 # or 0 to rely on :git-refresh
```

#### Add a language server

```yaml
lsp:
  markdown:
    command: marksman
    args: ["server"]
```

#### Turn language servers off entirely

```yaml
lsp:
  enable: false # restart required
```

### Settings reference

<a id="editing-grammar"></a>

Every setting below is also on the `[config]` page, except `editor.grammar`,
`workspace.state`, `workspace.state_anchor`, `mcp.default_grants` and the
language-server definitions, which you set in the file. Of the `focus`
section, only `focus.enabled` and `focus.inactive_theme` are on the page.

#### Editor settings

| Setting | Default | Values | What it does |
| --- | --- | --- | --- |
| `editor.grammar` | `runyte` | `runyte` (`helix` is an alias) | Editing grammar. The alias is for compatibility, not a promise of full Helix behavior. Key layouts are chosen with `keys.preset`. |
| `editor.pane_style` | `framed` | `framed`, `compact` | Full pane frames, or title strips with one shared vertical separator and no outer/bottom borders. Applies immediately. |
| `editor.line_numbers` | `true` | boolean | Show line numbers beside editable buffers. |
| `editor.relative_line_numbers` | `false` | boolean | Show document-line distances from each pane's cursor, keeping the cursor line absolute. Requires `editor.line_numbers`. Wrapped continuations keep their arrows, and folded lines still count in distances. |
| `editor.tab_width` | `4` | 1–16 | Display and indentation width of a tab. |
| `editor.indent` | `spaces` | `spaces`, `tabs` | Style of new indentation. `Tab` inserts this style, `Shift-Tab` the other. `>` and `<` rewrite a row's whole indentation in this style. |
| `editor.smart_newline` | `true` | boolean | Add syntax indentation and continue Markdown lists on a new line. `false` keeps only the leading indent. |
| `editor.auto_close` | `false` | boolean | Pair typed brackets and quotes in Insert mode. |
| `editor.scroll_offset` | `3` | 0–100 | Rows kept visible above and below the cursor. |
| `editor.motion_repeat_multiplier` | `2` | 1–10 | Motions per held-key repeat. `1` keeps terminal speed. See [Held-key speed](configuration.md#held-key-speed). |
| `editor.directory_tree_width` | `33` | 12–240 | Preferred directory tree width in columns. |
| `editor.show_hidden_files` | `false` | boolean | Show dotfiles in the explorer, finder, and workspace search. `.` toggles it in an explorer. |
| `editor.explorer_sort` | `name` | `name`, `modified`, `size`, each also `_descending` | Explorer order. Directories always come first. |
| `editor.explorer_details` | `false` | boolean | Show `ls -l` style mode, owner, size, and time columns. `?` toggles it in an explorer. |
| `editor.soft_wrap` | `true` | boolean | Wrap long lines visually without changing the text. |
| `editor.always_wrap_rendered_markdown` | `true` | boolean | Always wrap rendered Markdown pages, including rendered scratchpads. When false, follow `editor.soft_wrap`. Does not affect Markdown source. |
| `editor.render_whitespace` | `false` | boolean | Show `·` for spaces, `→` for tabs, and `¬` for line endings. |
| `editor.zen_width` | `100` | 1–1000 | Maximum text width while `:zen` is active. |
| `editor.hard_wrap_width` | `80` | 1–1000 | Width used by `Space p w` (hard wrap) and `Space p r` (reflow). |
| `editor.scratch_markdown` | `true` | boolean | Treat the pathless scratch buffer as Markdown for `Space p r` and `?`. |
| `editor.trim_trailing_whitespace` | `true` | boolean | Remove spaces and tabs at line ends when saving. |
| `editor.font_size` | `15` | `8`–`48` | Native window font size in logical pixels. Read when a window opens. `Ctrl-+`/`Ctrl--` change only the current window. |
| `editor.mouse` | `true` | boolean | Capture the mouse for selection, scrolling, and pane resizing. `false` keeps the terminal's own text selection. Restart required. |
| `editor.word_completion` | `true` | boolean | Suggest words already open elsewhere in the workspace. |
| `editor.word_completion_minimum` | `3` | 1–32 | Prefix length before word suggestions appear. |
| `editor.fast_pane_keys` | `false` | boolean | `Ctrl-h/j/k/l` move between panes without the `Ctrl-w` prefix. |
| `editor.selecting_motions` | `true` | boolean | Shorthand for preset selecting motion properties: `true` selects crossed word/find spans, `false` moves carets. Explicit `modes.<name>.motions` wins. See [Mode properties](key-binding-reference.md#mode-properties). |
| `editor.auto_close_terminal` | `true` | boolean | Forget terminal sessions and their output when the program exits. `false` retains future exited sessions for review in the Finder and `Space t t`. |
| `editor.terminal_theme_colors` | `true` | boolean | Use the active theme for terminal ANSI colours 0–15. Applies immediately, including existing output. |
| `editor.native_cursor` | `false` | boolean | Let the terminal you run Runyte in draw the main cursor, with its own shape, colour, and blinking. See [The cursor](the-screen.md#the-cursor). Applies immediately. The desktop edition ignores it. |
| `editor.preview_theme_colors` | `true` | boolean | Paint `:preview` Markdown, data and source pages in the active theme's colours. `false` keeps the light page. Applies immediately to open previews. |
| `editor.command_mode_dim` | `true` | boolean | Gray out pane text while a command prompt is open. |

#### Terminal settings

| Setting | Default | Values | What it does |
| --- | --- | --- | --- |
| `terminal.scrollback_lines` | `2000` | 0–100000 | History rows per terminal, excluding the visible screen. `0` disables history. Saving or reloading applies immediately to existing and future terminals. Reductions discard oldest live history but preserve frozen review snapshots. |

Review snapshots do not count toward the history limit. See
[Terminals](terminals.md) for retention
and memory behavior.

#### Workspace settings

| Setting | Default | Values | What it does |
| --- | --- | --- | --- |
| `mode` | `ide` | `editor`, `ide`, `mux` | The mode of a launch with no `--editor`, `--ide`, or `--mux`. `editor` needs no workspace. `mux` makes a bare `runyte` or `runyte --window` start or reuse the project's host. The deprecated `workspace.mode` (`standalone`, `persistent`) is still read, with a notification naming its replacement. Restart required. |
| `workspace.session_strip` | `auto` | `auto`, `always`, `hidden` | When to show the row of running persistent sessions. `auto` shows it when more than one is running. |
| `workspace.idle_retirement_minutes` | `0` | 0–43200 | Minutes a clean, unattached host stays alive. `0` keeps hosts running. Applies without restarting the host. |
| `workspace.state` | `.runyte` | path | Where the workspace keeps runtime state. `workspace.root` is an accepted alias. See [Where workspace state lives](configuration.md#where-workspace-state-lives). |
| `workspace.state_anchor` | unset | `profile`, `local-app-data` | Windows only. See [Windows state anchor](configuration.md#windows-state-anchor). |

`:session-stop` stops a host explicitly, whatever the retirement interval.

#### Other settings

| Setting | Default | Values | What it does |
| --- | --- | --- | --- |
| `keys.preset` | `runyte` | `runyte`, `vim`, `null`, or a name in `presets.d/` | The keys to start from: Runyte's, or the [Vim-style preset](vim-preset.md) layered under your own bindings. `null` starts [without a preset](key-binding-advanced.md#without-the-built-in-keys). The settings page offers it only while it is set. Saving from the settings page applies it immediately. The first start with a new key configuration verifies it once. See [Keymap verification cache](#keymap-verification-cache). |
| `git.refresh_interval_seconds` | `60` | 0–3600 | Bounds automatic Git refresh. `0` turns it off. See [Automatic Git refresh](configuration.md#automatic-git-refresh). |
| `notifications.history_limit` | `50` | 1–1000 | Newest notifications kept in memory for the workspace, at most 1 MiB each and 8 MiB in all. Longer Git output is cut with a visible marker, and the Git command still runs to the end. |
| `focus.enabled` | `false` | boolean | Start with focus fading on. Saving from the settings page applies immediately. `:focus` toggles it for this session only. The opacity and distance keys are file-only. See [Focus mode](#focus-mode). |
| `focus.inactive_theme` | `null` | theme name or `null` | Complete theme for inactive panes while focus is enabled. “Same as main theme” disables the alternate palette. |
| `lsp.enable` | `true` | boolean | Allow configured language servers to start. Restart required. |
| `mcp.default_grants` | none | identity: list of permissions | Identities that may read in every workspace that has no grant or revocation of its own. The only permission is `read`. `write` is granted per workspace with `:mcp`. Earlier capability names are accepted. A list with both `terminal_read` and `editor_context_read` means `read`, and any other grants nothing and is reported at start. Read when a workspace starts. See [Default grants](agent-access-to-workspace-context.md#default-grants). |
| `lsp.<language>` | `rust` only | `command`, `args`, `initialization_options`, `roots` | A language server definition. See [Language servers](language-support.md#language-servers). |
| `theme` | `base16` | theme name | The active theme. See [Themes](themes.md#themes). |

### Setting details

#### Held-key speed

`editor.motion_repeat_multiplier` makes a held movement key go faster. It
applies to single-key movements the terminal repeats while you hold the key,
such as the arrows and `h`, `j`, `k` and `l`. A single press still moves once.

To tell a held key from repeated presses, Runyte asks the terminal for
enhanced key reporting where it is supported. Where it isn't, Runyte goes by
timing - the long delay before a key starts repeating, then the steady
repeat. On macOS Runyte always goes by timing, because some terminals there
have reported ordinary keys as repeats.

Where only timing tells them apart, which includes the terminal edition on
macOS and Windows, the first repeat counts as a press, so holding a key can
still accept a confirmation. A quick third press of a key can be taken for a
repeat.

#### Automatic Git refresh

Git buffers and the Git marks in the gutter refresh by themselves when files
change, as long as they are visible. `git.refresh_interval_seconds` limits
this both ways:

| Limit | What it means |
| --- | --- |
| At most this often | A refresh triggered by a file change never starts sooner than the interval after the last one. |
| At least this often | After the interval, Runyte checks anyway, in case a change was missed. |

A change that happens while no Git buffer is visible waits until one is
shown. Switching to another Git buffer also waits for the interval before
fetching more by itself. `:git-refresh` and Runyte's own Git operations are
never held back.

In a project that is not yet a Git repository, Runyte watches the project
root for `.git` to appear, for example after `git init`, and then finds the
repository. This watch does not follow the interval.

`0` turns off all automatic refresh, including the watch for `.git`.
`:git-refresh`, and the refresh after Runyte's own Git operations, still work.

#### Keymap verification cache

When Runyte starts with a new key configuration, it walks through every
binding to check that each step can run in the modes it can reach. It
remembers a clean result in `keymaps/verified` under its per-user cache
directory, so later starts with the same build and configuration skip that
check:

| Platform | Cache directory |
| --- | --- |
| Linux and other Unix | `$XDG_CACHE_HOME/runyte`, or `~/.cache/runyte` |
| macOS | `~/Library/Caches/runyte` |
| Windows | `%LOCALAPPDATA%\runyte\cache` |

An absolute `XDG_CACHE_HOME` overrides these on every platform. The file holds
only hashes, and deleting it just means the check runs again on the next
start. See [Remembered verification](key-binding-reference.md#remembered-verification).

#### Where workspace state lives

A workspace keeps its runtime state - logs, pasted images, persistent session
files - in a state directory, `.runyte/` by default. `workspace.state` changes
it, as a path relative to the workspace directory or an absolute one. How
Runyte finds the workspace directory is described in [Finding the
workspace](workspaces-and-persistent-sessions.md#starting-a-workspace).

When there is no working copy and no state directory to find, an `ide` launch
creates the state directory where you launched. It refuses when
`workspace.state` is absolute, because a later launch could not find that
directory again, and `mux` always refuses. Both suggest
`runyte --init DIRECTORY`, which creates the state directory so later launches
find the same workspace. [Editor
mode](workspaces-and-persistent-sessions.md#editor-mode) needs no workspace.

Your home directory never gets a new `.runyte/`. The home workspace (even when `workspace.state` is absolute) and a
version-control checkout rooted at home keep new state in a per-user
directory instead:

| Platform | Per-user state directory |
| --- | --- |
| Linux and other Unix | `$XDG_STATE_HOME/runyte`, or `~/.local/state/runyte` |
| macOS | `~/Library/Application Support/runyte` |
| Windows | `%LOCALAPPDATA%\runyte` |

Each workspace gets its own private `workspaces/<workspace-id>/` directory
there, with the same contents as `.runyte/`. A `.runyte/` that already exists
in home is still used, and existing state directories are never moved. On
Unix, sockets go in a private `XDG_RUNTIME_DIR` if there is one, and otherwise
in a short private directory under `/tmp`. Runyte refuses a state directory
that would overlap the configuration, cache or per-user state directories.

#### Windows state anchor

On Windows, `workspace.state_anchor` names the folder that durable plugin
state must stay inside:

```yaml
workspace:
  state_anchor: profile # or local-app-data
```

The folder comes from the current account's known folders, and
`workspace.state` must be strictly inside it. Existing parent directories are
used as they are, and only the final state directory is created, as private
storage. Other anchors, moving existing state, and falling back to another
parent are not supported.

Left unset, Runyte creates every folder on the way to `workspace.state`
itself. Set it when `workspace.state` is inside your profile or local app
data folder, so Runyte uses the folders Windows already made.

Unix accepts the setting, so one file can be shared, but ignores it.

### Writing configuration

`:write-config [path]` writes your whole effective configuration: every
setting at its current value, the theme in use, configured plugins, and every
language server, including the built-in ones. It's a good way to see
everything you could set. Themes and keys go into [files of their
own](configuration.md#themes-and-key-bindings-in-their-own-files) beside it:

| File | What it holds |
| --- | --- |
| `themes.d/<name>.yaml` | Each theme that is not exactly a built-in one. Built-in themes are not written. |
| `presets.d/<name>.yaml` | The preset that `keys.preset` names, if it is one of your own. Copied as it was loaded, and left alone if it is there already. |
| `keybinds.d/00-prefixes.yaml` | `preset`, `leader`, `window` and `rebind`, when any are set. |
| `keybinds.d/normal.yaml`, `select.yaml`, `insert.yaml`, `replace.yaml` | Explicit bindings under `bind`, with built-in defaults as commented examples. With `keys.preset: null`, only the explicit bindings. |

The built-in keys appear as comments, so they keep following Runyte's
defaults. To change one, uncomment it. In a mode file with no keys of your own
yet, uncomment the `bind:` and mode lines too:

```yaml
# bind:
#   normal:
#     w: move-word-forward
```

Your own bindings, `null` removals and lists of actions are written as they
are. Keys `bind` can't express, such as the count keys, are left out, and so
are `Ctrl-h`/`j`/`k`/`l`, so that `editor.fast_pane_keys` keeps choosing those.
A theme whose name isn't a portable file name stays inline under `themes:`.

Without a path, `:write-config` writes the per-user configuration file from
[Where the configuration lives](#where-the-configuration-lives), even when
this editor loaded another file with `--config`. A relative path is read from
the working directory, `~` is your home directory, and missing directories
are created.

Nothing is written if any of these files already exists - the message names
it. `:write-config! [path]` replaces them. Other files in `themes.d/`, `presets.d/` and
`keybinds.d/` are left alone and still read. Runyte checks that the new files
load, together with the ones it keeps, before writing anything. The files are
written one by one, with the configuration file last, so a disk error halfway
can leave some updated.

What is written is the saved configuration. A setting read at startup and
changed since, such as `editor.mouse`, is written with its new value, while
the running editor keeps the old one. Comments from your original files are
not kept, and maps are written in name order.

### Checking service health

`Space o s` or `:service-health` opens a report on Runyte's optional services:

- syntax highlighting problems,
- the active document's language server configuration and whether it is
  attached,
- Git repository discovery, including a remembered failure or a pending
  retry,
- the diagnostic log: which process writes it, its level, path, and any
  failure.

The report only looks at paths, so it works even when every optional service
is missing. In `mux`, the log row describes the host that owns the
workspace, not the client that opened the report. Arrows and paging scroll the
report, and `Esc` closes it. Typing and `Enter` do nothing there, so you
can't turn it into a filtered list by accident.

### Focus mode

Focus mode fades everything but the lines around your cursor, so the eye
stays on what you're editing. `:focus` turns it on and off for all panes in
the workspace.

In the active pane, rows near the primary cursor keep their colours, and rows
further away fade smoothly toward the background. Inactive panes fade evenly.
An active terminal pane never fades, even for programs without a cursor such
as `htop`. Text, background, underline, selection and syntax colours all
fade. Pane titles, borders, popups and the status line don't, and neither do
images and PDFs in the native window.

`:focus` lasts for this session and is not saved, like `Space p s` for soft
wrap. To start every workspace with focus on, set `focus.enabled: true`. All
settings, with their defaults:

```yaml
focus:
  enabled: false
  radius: 2
  fade_distance: 50
  minimum_opacity: 70
  inactive_opacity: 70
  inactive_theme: null
```

| Setting | Range | What it does |
| --- | --- | --- |
| `enabled` | boolean | Fading is on when the editor starts. |
| `radius` | 0-65535 | Display rows on each side of the cursor that keep full colour. Wrapped rows count separately. |
| `fade_distance` | 1-65535 | Further rows over which colours fade to the minimum. |
| `minimum_opacity` | 0-100 percent | How visible distant rows in the active pane are. |
| `inactive_opacity` | 0-100 percent | How visible every row in an inactive pane is. |
| `inactive_theme` | theme name or `null` | A whole theme for inactive panes, including syntax, selections, gutters, titles and borders. `null` keeps the main theme everywhere. |

`0` blends a row completely into the background, and `100` keeps its
colours. With an `inactive_theme`, fading blends toward that theme's
background - use `inactive_opacity: 100` to get only the theme difference.

`Space o o` has **Focus mode** and **Inactive pane theme** rows. The theme
picker previews each theme, has the usual dark/light filter, saves on `Enter`
and puts the old choice back on `Esc`. **Same as main theme** saves `null`.
You can pick a theme while focus is off. It is used once focus is on. The
active pane and shared UI keep the main theme, and terminal colours still
follow `editor.terminal_theme_colors`.

To tune the other values, edit the file and run `:config-reload`. A reload
takes every value from the file, `enabled` included, so it replaces a `:focus`
toggle. Set `enabled: true` while you tune, to keep the effect visible.

#### Focus mode limits

- If the cursor is scrolled out of view, the whole active pane uses the
  minimum opacity.
- A terminal's cursor never affects fading.
- True colour gives the smoothest fade. With fewer colours, the blended
  colours are rounded to what the terminal has.
- A pane whose theme background is `reset` doesn't fade, because the outer
  terminal owns that colour.
- Colour emoji stay vivid in the native window, and some terminals keep emoji
  colours too. Their cell backgrounds still fade.
- Fading only changes how things are drawn. No text or terminal output is
  modified.

<!-- navigation -->
[Contents](README.md) · [Previous: Plugins](plugins.md) · [Next: Custom key bindings](custom-key-bindings.md)
