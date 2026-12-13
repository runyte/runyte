## Migrating to 0.5

Runyte 0.5 changes how custom key bindings are written and renames many
actions. The Runyte preset keeps its editing keys and adds new help and repeat
keys. Runyte is still selection-first.
0.5 also adds an optional [Vim-style preset](vim-preset.md). It is Vim-style,
not a promise of Vim compatibility.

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

An old `keys.scopes` section reports `keys.scopes was removed in 0.5; use
keys.bind.<mode> and buffer-types role maps`.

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
types](custom-key-bindings.md#named-modes-and-buffer-types).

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
built-in keys](custom-key-bindings.md#without-the-built-in-keys).

### Action names and programs

112 actions have new, subject-first names. For example `select-register` is
now `register-select`, `record-macro` is `macro-record`, and `list-macros` is
`macro-list`. Viewport actions start with `view-`, actions on existing
selections with `selection-` or `selections-`, and pane actions with `pane-`.
`expand-syntax-selection` and `syntax-expand-selection` both became
`syntax-extend-selection`.

The old names are not aliases. Each one is refused with `<old-name> was
removed in 0.5; use <new-name>`. Use the [full old/new
table](custom-key-bindings.md#action-name-migration) as your checklist. Colon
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
See [Removed bundled mode actions](custom-key-bindings.md#removed-bundled-mode-actions).

In general, selection and editing actions no longer change the mode as a side
effect. If you relied on that, add a `mode-enter` step.

Programs - lists of steps - can now branch on conditions and give each step
its own `count`, `register` and `extend`. A whole binding is one undo step.
See [Action sequences](custom-key-bindings.md#action-sequences).

### Lists and UI owners

In 0.5.0, `keys.bind.list`, `keys.bind.session-manager` and the Git merge
review tables take one plain action, such as `F6: list-next` or
`F6: {action: list-next}`, or `null` to remove a key. Anything else is refused
with `bindings in <owner> take a single action in 0.5`. Later releases [run
programs there](custom-key-bindings.md#programs-in-lists-and-merge-reviews),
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
properties](custom-key-bindings.md#mode-properties).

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
file. See [Configured macros](custom-key-bindings.md#configured-macros).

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
bindings](custom-key-bindings.md#discovering-actions-and-bindings). Existing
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

<!-- navigation -->
[Contents](README.md) · [Previous: Diagnostics and logging](diagnostics-and-logging.md) · [Next: Project layout](project-layout.md)
