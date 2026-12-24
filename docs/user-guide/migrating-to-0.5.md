## Migrating to 0.5

Runyte 0.5 changes how custom key bindings are written and renames many
actions. The Runyte preset keeps its editing keys and adds new help and repeat
keys. Runyte is still selection-first.
0.5 also adds an optional [Vim-style preset](vim-preset.md). It is Vim-style,
not a promise of Vim compatibility.

The examples on this page are in the 0.5 format, with `keys.bind` and `modes`. Runyte
0.6 doesn't read that format: once your file works with 0.5, go on to [Migrating to
0.6](migrating-to-0.6.md).

If you never changed `keys`, your configuration needs no changes. Otherwise:

1. Back up your configuration.
2. Go through the sections below and change what applies to you.
3. Run `:config-reload`.
4. Read the `Key bindings` notification, and check the keys you care about
   with `Space h k` (`:describe-key`).

Note that a clean start does not prove your keys loaded. A problem in `keys`
never stops Runyte from starting - the rule is dropped, the built-in key stays,
and the notification says why. Only a YAML syntax error stops startup.

### Buffer types and named modes

`keys.scopes` is gone. Before 0.5 it held a second table for each buffer type.
Now every buffer type has named modes, and you bind keys in
`keys.bind.<mode>`. For example, the directory buffer type already uses the
built-in `directory` mode:

```yaml
# 0.4
keys:
  scopes:
    directory:
      normal:
        F6: save
```

```yaml
# 0.5: override the preset's directory mode
keys:
  bind:
    directory:
      F6: save
```

For an old `keys.scopes` section, 0.5 reported `keys.scopes was removed in
0.5; use keys.bind.<mode> and buffer-types role maps`.

To use a mode of your own for a buffer type, declare it and map the buffer
type's roles to it:

```yaml
modes:
  my-directory:
    inherits: directory
buffer-types:
  directory:
    normal: my-directory
    select: directory-select
    insert: insert
    replace: replace
keys:
  bind:
    my-directory:
      F6: save
```

A role mapping replaces the buffer type's whole map, so list every role you
need. See [Named modes and buffer
types](key-binding-advanced.md#named-modes-and-buffer-types).

#### `keys.bind.normal` now reaches less

In 0.4 it applied in Normal mode
everywhere. In 0.5 it belongs to the `normal` mode and the modes that inherit
it - text, Select and Markdown - not directory listings, Git pages and so on.
There is no warning for this. To bind a key in every modal buffer type, as 0.4
did, use `modal-keys`:

```yaml
keys:
  bind:
    modal-keys:
      F6: save
```

`Space h m` (`:describe-mode`) shows the active mode and its parents.
Terminal, media and list modes have their own bindings.

In 0.5.0, `keys.defaults: false` still removes the built-in keys. Later versions
have no `keys.defaults`: write `keys.preset: null` in place of
`keys.defaults: false`, and delete `keys.defaults: true`. The check for a way
out now follows the roles the text buffer type declares. See [Without the
built-in keys](key-binding-advanced.md#without-the-built-in-keys).

### Action names and programs

112 actions have new, subject-first names. For example `select-register` is
now `register-select`, `record-macro` is `macro-record`, and `list-macros` is
`macro-list`. Viewport actions start with `view-`, actions on existing
selections with `selection-` or `selections-`, and pane actions with `pane-`.
`expand-syntax-selection` and `syntax-expand-selection` both became
`syntax-extend-selection`.

The old names are not aliases. Each one is refused with `<old-name> was
removed in 0.5; use <new-name>`. Use the [full old/new
table](#action-name-migration) as your checklist. Colon
commands with the same spelling changed too. Shorter colon commands such as
`:terminal` stay. `Ctrl-w`, `keys.window`, mouse actions and the `keys.ui`
action names did not change.

Actions with an argument are now written `{action: pipe, arg: sort}` instead
of `{command: pipe, argument: sort}`. The old form reports:

```text
use an action name or { action: <name>, arg: <argument> }; { command:, argument: } and { name: arg } are not supported
```

The four `enter-*-mode` actions are removed. Replace each one with its
program, also inside an existing list:

| Old action | New program |
| --- | --- |
| `enter-normal-mode` | `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]` |
| `enter-insert-mode` | `[{action: mode-enter, arg: insert}, selection-collapse-start]` |
| `enter-replace-mode` | `[{action: mode-enter, arg: replace}, selection-collapse-head]` |
| `enter-select-mode` | `[{action: mode-enter, arg: select}]` |

The error message prints the same program. `mode-enter` on its own only
changes the mode - it does not fit or collapse the selection. A few other
combined actions were split the same way, such as yank-and-collapse, change,
and directory-tree navigation. Their errors print a working replacement too.
See [Removed bundled mode actions](#removed-bundled-mode-actions).

In general, selection and editing actions no longer change the mode as a side
effect. If you relied on that, add a `mode-enter` step.

Programs - lists of steps - can now branch on conditions and give each step
its own `count`, `register` and `extend`. A whole binding is one undo step.
See [Action sequences](key-binding-advanced.md#action-sequences).

### Lists and UI owners

In 0.5.0, `keys.bind.list`, `keys.bind.session-manager` and the Git merge
review tables take one plain action, such as `F6: list-next` or
`F6: {action: list-next}`, or `null` to remove a key. Anything else is refused
with `bindings in <owner> take a single action in 0.5`. Later releases [run
programs there](key-binding-reference.md#programs-in-lists-and-merge-reviews),
and a configuration 0.5.0 accepts keeps its meaning.

`keys.ui.<owner>.<action>` is different: it still takes **a list of keys**,
such as `accept: [Enter]`, and `[]` unbinds the action. Do not turn those
lists into programs. Anything other than a list reports `expected a list of
keys; use [] to unbind`.

### Selecting motions

`editor.selecting_motions` still works, as a shorthand for the `motions`
property of the preset's Normal text modes: `true` means `motions: select`,
`false` means `motions: move`. It doesn't affect terminals or modes you
declare. A `motions` value you set on a mode wins, and Runyte warns only if
you set both and they disagree. See [Mode
properties](key-binding-reference.md#mode-properties).

### Macros, export and discovery

You can now define macros in the configuration. Bind keys inline with
`F6: {macro-keys: "wd"}`, or give the macro a name:

```yaml
keys:
  macros:
    delete-word: "wd"
  bind:
    normal:
      F6: {macro: delete-word}
```

Named macros can also live in `macros.d/*.yaml` beside the configuration
file. See [Configured macros](key-binding-basics.md#configured-macros).

New commands:

| Command or key | What it does |
| --- | --- |
| `:macro-save <name> [@register]` | Save a recording as a new macro file. It never overwrites one. |
| `:copy-macro [name]`, `:copy-macro @register [name]` | Copy a `keys.macros` entry you can paste into the configuration. |
| `Space m l` | List recorded and configured macros together. |
| `Space h k`, `Space h a`, `Space h m` | Inspect a key, an action, or the current mode. |
| `:copy-key-binding` | Copy the binding you just inspected, as YAML. |
| `:keymap-export [path]` | Write your effective key bindings, modes, role maps and macros to a new YAML file. |

See [Discovering actions and
bindings](key-binding-basics.md#finding-the-name-of-an-action). Existing
macro recordings need no conversion.

### Repeating a change

`.` now runs `repeat-last-change`. It replays the keys of your last change,
from Normal mode back to Normal mode, including Select and submode steps and
a whole Insert or Replace session. A count replaces the recorded one, and a
register prefix replaces the recorded register. The replay uses your current
keys at the current selections, and undoes as one step. In a directory listing or
tree, `.` still toggles hidden files.

This is not Helix's repeat-last-insert. See [Repeating a
change](key-bindings.md#repeating-a-change) for what it skips.

### Other intentional behavior changes

These change behavior without any warning:

- A counted paste inserts N copies in one step, instead of pasting N times
  over a changing selection.
- Pasting from the system clipboard in Insert or Replace keeps you in that
  mode.
- `Y` in a terminal now yanks whole rows, as it already did in documents.
- A count or register prefix belongs to its binding and expires when that
  binding ends, even if nothing used it. `keep-count` and `keep-register` on
  `mode-enter` carry it on to the next binding in a submode.

### Plugin compatibility

The `runyte-1` plugin protocol is unchanged. Linewise selections report
whole-row spans through the existing selection response, and plugins should
use those spans rather than work them out from caret positions.

A plugin's declared version range still decides whether it loads, so a range
ending at `<0.5.0` keeps it out of 0.5. The bundled examples and the MCP
adapter declare `>=0.3.0, <0.6.0`. Authors of other plugins should test and
then update their range. The [compatibility evidence and release
prerequisites](../../context/reference/plugin-compatibility.md#05-keymap-boundary)
record what has been checked.

### Upgrading to 0.5

`keys.scopes` was removed. Move each buffer-type table to its mode under
`keys.bind`. `scopes.markdown.normal` becomes `bind.markdown`,
`scopes.terminal.insert` becomes `bind.terminal-insert`, `scopes.global.list`
becomes `bind.list`, and `scopes.session-manager.list` becomes
`bind.session-manager`.

`keys.bind.normal` still works, but no longer reaches every buffer type. Move
keys that should to `keys.bind.modal-keys`, and check your Select keys, since
Select inherits Normal. [Migrating to 0.5](migrating-to-0.5.md) has the full
list of changes.

### Removed bundled mode actions

The four `enter-*-mode` actions were removed in 0.5. A configuration that uses
one is rejected, and the error shows its replacement:

| Removed action | Replacement program |
| --- | --- |
| `enter-normal-mode` | `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]` |
| `enter-insert-mode` | `[{action: mode-enter, arg: insert}, selection-collapse-start]` |
| `enter-replace-mode` | `[{action: mode-enter, arg: replace}, selection-collapse-head]` |
| `enter-select-mode` | `[{action: mode-enter, arg: select}]` |

The mode changes first for Insert and Replace, so a read-only buffer refuses
before its selection changes. `selection-collapse-start` and
`selection-collapse-head` collapse to the exact start and head. Plain
`selection-collapse` first converts a mouse or syntax selection to inclusive
ends, so its caret can differ from the head Replace uses.

Other combined actions were split the same way. Their old names report the
replacement:

| Removed action | What to use |
| --- | --- |
| `yank-delete-selection`, `yank-change-selection` | `cut-selection` or `cut-selection-for-change`, then a step into Normal or Insert |
| `change-selection` | `delete-selection-for-change`, then a step into Insert |
| `yank-collapse-normal-mode`, `yank-line-collapse-normal-mode` | Programs around `yank` |
| `set-search-from-selection` | `search-set-from-selection` |
| `search-selection` | `search-set-from-selection`, `search-select-all-matches`, then `{action: mode-enter, arg: select}` |
| `directory-tree-left`, `directory-tree-right` | The error names the replacement |

`delete-selection` and `delete-selection-for-change` keep the mode and don't
write a register. The first keeps the caret inside the text and respects
whole-row selections. The second keeps the point where typing will go.

### Action name migration

In 0.5, actions that belong to a family have names that start with the family,
such as `register-select`, `macro-record` and `pane-split-vertical`. Replace
old names in key bindings, lists and `{ action: ... }` entries using this
table. An old name is not an alias. It is refused, and the error names its
replacement. Colon commands with the same spelling changed too. Other colon
commands, such as `:terminal` and `:terminal-file-directory`, stay.

Default keys and what actions do haven't changed. Core text operations and
syntax text objects keep their names. `Ctrl-w`, `keys.window`, `keys.ui`
actions and mouse actions keep theirs. The four `enter-*-mode` actions are
removed. Use the [replacement programs](#removed-bundled-mode-actions)
instead.

| Old action | Replacement |
| --- | --- |
| `select-register` | `register-select` |
| `record-macro` | `macro-record` |
| `record-default-macro` | `macro-record-default` |
| `stop-macro-recording` | `macro-stop-recording` |
| `replay-macro` | `macro-replay` |
| `replay-default-macro` | `macro-replay-default` |
| `list-macros` | `macro-list` |
| `global-search` | `search-workspace` |
| `global-search-regex` | `search-workspace-regex` |
| `open-workspace-search-result` | `search-open-workspace-result` |
| `open-fuzzy-grep` | `search-open-fuzzy-grep` |
| `expand-syntax-selection` | `syntax-extend-selection` |
| `shrink-syntax-selection` | `syntax-shrink-selection` |
| `document-outline` | `syntax-document-outline` |
| `toggle-syntax-fold` | `syntax-toggle-fold` |
| `fold-all-syntax` | `syntax-fold-all` |
| `unfold-all-syntax` | `syntax-unfold-all` |
| `open-explorer` | `directory-open` |
| `open-working-directory-explorer` | `directory-open-working-directory` |
| `open-directory-file-picker` | `directory-open-file-picker` |
| `open-directory-fuzzy-grep` | `directory-open-fuzzy-grep` |
| `open-directory-entry` | `directory-open-entry` |
| `open-parent-directory` | `directory-open-parent` |
| `refresh-directory` | `directory-refresh` |
| `toggle-hidden-files` | `directory-toggle-hidden-files` |
| `toggle-directory-details` | `directory-toggle-details` |
| `choose-explorer-order` | `directory-choose-order` |
| `open-explorer-system` | `directory-open-system` |
| `open-explorer-finder` | `directory-open-finder` |
| `open-explorer-workspace` | `directory-open-workspace` |
| `toggle-directory-tree` | `directory-tree-toggle` |
| `focus-directory-tree` | `directory-tree-focus` |
| `open-changed-file` | `git-open-changed-file` |
| `stage-all-changed-files` | `git-stage-all-changed-files` |
| `checkout-branch` | `git-checkout-branch` |
| `create-branch` | `git-create-branch` |
| `delete-branch` | `git-delete-branch` |
| `open-git-conflict` | `git-open-conflict` |
| `pull-branch` | `git-pull-branch` |
| `push-branch` | `git-push-branch` |
| `open-worktree` | `git-open-worktree` |
| `create-worktree` | `git-create-worktree` |
| `create-new-worktree` | `git-create-new-worktree` |
| `remove-worktree` | `git-remove-worktree` |
| `next-git-network-page` | `git-network-next-page` |
| `previous-git-network-page` | `git-network-previous-page` |
| `next-git-log-page` | `git-log-next-page` |
| `previous-git-log-page` | `git-log-previous-page` |
| `open-git-commit` | `git-open-commit` |
| `open-terminal` | `terminal-open` |
| `open-terminal-file-directory` | `terminal-open-file-directory` |
| `open-terminal-directory-root` | `terminal-open-directory-root` |
| `open-terminal-selected-directory` | `terminal-open-selected-directory` |
| `open-terminal-session-directory` | `terminal-open-session-directory` |
| `open-terminal-list` | `terminal-open-list` |
| `show-terminal` | `terminal-show` |
| `rename-terminal` | `terminal-rename` |
| `leave-terminal` | `terminal-leave` |
| `copy-terminal-output` | `terminal-copy-output` |
| `send-to-terminal` | `terminal-send` |
| `previous-session` | `session-previous` |
| `next-running-session` | `session-next-running` |
| `previous-running-session` | `session-previous-running` |
| `open-session-directory` | `session-open-directory` |
| `open-explorer-session` | `session-open-explorer` |
| `open-session-destinations` | `session-open-destinations` |
| `page-up` | `view-page-up` |
| `half-page-up` | `view-page-up-half` |
| `scroll-view-up` | `view-scroll-up` |
| `page-down` | `view-page-down` |
| `half-page-down` | `view-page-down-half` |
| `scroll-view-down` | `view-scroll-down` |
| `align-view-center` | `view-align-center` |
| `align-view-top` | `view-align-top` |
| `align-view-bottom` | `view-align-bottom` |
| `align-view-middle` | `view-align-middle` |
| `collapse-selection` | `selection-collapse` |
| `flip-selection` | `selection-flip` |
| `keep-primary-selection` | `selection-keep-primary` |
| `remove-primary-selection` | `selection-remove-primary` |
| `collapse-selection-start` | `selection-collapse-start` |
| `collapse-selection-head` | `selection-collapse-head` |
| `split-selection-at-line-ends` | `selection-split-at-line-ends` |
| `split-selection-at-line-starts` | `selection-split-at-line-starts` |
| `copy-selection-down` | `selection-copy-down` |
| `copy-selection-down-padded` | `selection-copy-down-padded` |
| `copy-selection-up` | `selection-copy-up` |
| `copy-selection-up-padded` | `selection-copy-up-padded` |
| `rotate-selection-forward` | `selection-rotate-forward` |
| `rotate-selection-contents-forward` | `selection-rotate-contents-forward` |
| `rotate-selection-backward` | `selection-rotate-backward` |
| `rotate-selection-contents-backward` | `selection-rotate-contents-backward` |
| `keep-matching-selections` | `selections-keep-matching` |
| `remove-matching-selections` | `selections-remove-matching` |
| `align-selections` | `selections-align` |
| `trim-selections` | `selections-trim` |
| `split-vertical` | `pane-split-vertical` |
| `split-horizontal` | `pane-split-horizontal` |
| `focus-window-left` | `pane-focus-left` |
| `move-window-left` | `pane-move-left` |
| `focus-window-down` | `pane-focus-down` |
| `move-window-down` | `pane-move-down` |
| `focus-window-up` | `pane-focus-up` |
| `move-window-up` | `pane-move-up` |
| `focus-window-right` | `pane-focus-right` |
| `move-window-right` | `pane-move-right` |
| `next-window` | `pane-next` |
| `swap-window` | `pane-swap` |
| `close-window` | `pane-close` |
| `only-window` | `pane-only` |
| `equalize-windows` | `pane-equalize` |
| `syntax-expand-selection` | `syntax-extend-selection` |

<!-- navigation -->
[Contents](README.md) · [Previous: Diagnostics and logging](diagnostics-and-logging.md) · [Next: Migrating to 0.6](migrating-to-0.6.md)
