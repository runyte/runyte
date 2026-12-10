## Migrating to 0.5

0.5 changes custom key configuration and action names. The built-in Runyte
preset keeps its editing keys, with new discovery and repeat commands. Runyte
is still selection-first. 0.5 also ships an optional [Vim-style
preset](vim-preset.md), which is not a Vim compatibility promise.

Back up your configuration, update the affected sections below, then run
`:config-reload`. Key-binding errors are non-fatal: rejected rules retain the
reported fallback. A successful startup alone does not prove your custom keys
loaded. Read the `Key bindings` notification and inspect important bindings
with `Space h k` (`:describe-key`). YAML syntax errors still prevent loading.

### Buffer types and named modes

Before 0.5, `keys.scopes` supplied a second table keyed by buffer type. Replace
it with named modes and `keys.bind.<mode>`; `buffer-types` assigns their editing
roles. The built-in directory mode, for example, is already assigned to the
directory buffer type:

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

The diagnostic is `keys.scopes was removed in 0.5; use keys.bind.<mode> and
buffer-types role maps`. For a new mode, declare its parent and role explicitly:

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

A role mapping replaces the whole map, so retain each role your inherited
bindings need. There is one inheritance chain, not a global binding followed by a buffer-type
lookup. A child can replace a parent's exact key or remove it with `null`.
See [modes and buffer types](custom-key-bindings.md#named-modes-and-buffer-types).

A 0.4 `keys.bind.normal` assignment used to apply globally in Normal mode.
In 0.5 it belongs to the named `normal` mode and its descendants. To share a
binding across the preset's modal text families, put it in `modal-keys`:

```yaml
keys:
  bind:
    modal-keys:
      F6: save
```

There is **no migration diagnostic** for `keys.bind.normal`: it remains valid,
but its reach has changed. Use `Space h m` (`:describe-mode`) to see the active
mode and ancestry. Terminal, media and list modes have their own bindings.

`keys.defaults: false` still removes assignable built-in defaults. Safety checks
now follow the text buffer type's declared roles rather than requiring modes
literally named Normal, Select, Insert and Replace. The Normal role must reach
the command palette; every declared editing role needs an exit ending in Normal
on every reachable branch. A preset may omit Select after removing bindings
that require that role. See [starting without defaults](custom-key-bindings.md#without-the-built-in-keys).

### Action names and programs

Subject-first names replace 112 family spellings, for example `select-register`
→ `register-select`, `record-macro` → `macro-record`, and `list-macros` →
`macro-list`. Viewport actions use `view-*`, existing-selection operations use
`selection-*`/`selections-*`, and pane actions use `pane-*`. Both
`expand-syntax-selection` and `syntax-expand-selection` now point directly to
`syntax-extend-selection`. `Ctrl-w`, `keys.window`, pointer actions and the
separate UI action names stay unchanged. The [complete old/new table](custom-key-bindings.md#action-name-migration)
is the migration checklist. These are removals, not aliases: the diagnostic is
`<old-name> was removed in 0.5; use <new-name>`. Matching colon command spellings
also change; unrelated shorter colon commands, such as `:terminal`, remain.

Argument mappings change from `{command: pipe, argument: sort}` to
`{action: pipe, arg: sort}`. The parser reports:

```text
use an action name or { action: <name>, arg: <argument> }; { command:, argument: } and { name: arg } are not supported
```

The four bundled mode-entry actions are removed. Replace each action with the
following program, including inside an existing sequence:

| Old action | New program |
| --- | --- |
| `enter-normal-mode` | `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]` |
| `enter-insert-mode` | `[{action: mode-enter, arg: insert}, selection-collapse-start]` |
| `enter-replace-mode` | `[{action: mode-enter, arg: replace}, selection-collapse-head]` |
| `enter-select-mode` | `[{action: mode-enter, arg: select}]` |

Each diagnostic starts `<old-name> was removed in 0.5; use` and prints the
replacement program. `mode-enter` alone changes mode; it does not fit or collapse
the selection. Role aliases resolve for the current buffer type. The
[other removed bundled actions](custom-key-bindings.md#removed-bundled-mode-actions)
include yank-and-collapse, change and directory-tree navigation; their diagnostics
also print compiling replacements. Atomic selection/edit actions preserve mode;
append the intended mode step rather than relying on a former side effect.

Programs support conditionals and per-step `count`, `register` and `extend`.
Prompts, background work and plugin commands remain last-only. A supported
argument can remove a prompt requirement, but never a background or plugin
last-only requirement. Character-operand steps can pause and resume.
A binding shares one undo group, including typing when it ends in Insert or
Replace. See [action sequences](custom-key-bindings.md#action-sequences).

### Lists and UI owners

0.5.0 does not run programs in `keys.bind.list`, `keys.bind.session-manager` or
the Git merge-review tables. It takes a plain action, such as `F6: list-next` or
`F6: {action: list-next}`, or `null` to remove a binding, and rejects anything
else with `bindings in <owner> take a single action in 0.5`. Later releases
[run programs there](custom-key-bindings.md#programs-in-lists-and-merge-reviews);
a configuration that 0.5.0 accepts keeps its meaning.

The separate `keys.ui.<owner>.<action>` surface still takes **a list of key
spellings**, for example `accept: [Enter]`; `[]` unbinds it. Do not convert those
lists to action programs. A non-list value reports
`expected a list of keys; use [] to unbind` in that owner's rejection message.

### Selecting motions

`editor.selecting_motions` remains supported as the settings-buffer shorthand.
`true` means `motions: select`; `false` means `motions: move`. It affects preset
Normal text modes whose original motion policy is `select`, including Help and
Git pages, but not terminals or user-defined modes. An explicit per-mode value
wins. The full mode property also supports `extend`:

```yaml
modes:
  normal:
    motions: move
```

Only an explicitly authored conflicting shorthand produces a warning, for
example `modes.normal.motions (move) overrides the conflicting
editor.selecting_motions shorthand (select)`. The default shorthand does not
conflict with an exported keymap. See [mode properties](custom-key-bindings.md).

### Macros, export and discovery

Configured macros are new in 0.5. Use `F6: {macro-keys: "wd"}` for inline
key replay, or `{macro: name}` to reference a named definition:

```yaml
keys:
  macros:
    delete-word: "wd"
  bind:
    normal:
      F6: {macro: delete-word}
```

An undefined name reports `unknown macro "name"`. A mapping containing both
forms or extra fields reports `macro binding takes exactly one of macro or
macro-keys, and cannot be a program step`. Named macros can also be loaded from
`macros.d/*.yaml` beside the loaded configuration; reload to activate saved files.
See [macros](custom-key-bindings.md#configured-macros) for compact key notation and limits.

- `:macro-save <name> [@register]` writes a new macro file without overwriting one.
- `:copy-macro [name | @register [name]]` copies a reusable `keys.macros` entry.
- `Space m l` lists recorded and configured macros together.
- `Space h k`, `Space h a`, and `Space h m` inspect keys, actions, and modes.
- `:copy-key-binding` copies the inspected effective binding.
- `:keymap-export [path]` writes a new effective YAML configuration fragment, including
  mode declarations, role maps and configured macros. It preserves effective
  behavior on reload rather than the layout of your source files. Existing files
  are not overwritten. See [exporting](custom-key-bindings.md#discovering-actions-and-bindings)
  for the boundary around list/UI configuration. Reload against the same preset,
  platform and fast-pane-key setting; plugin registrations remain external.

These commands are additions; existing recordings need no automatic conversion.

### Repeating a change

The preset binds `.` to `repeat-last-change`. It replays the last text-changing
key gesture from Normal back to Normal, including Select/submode steps and a
whole Insert or Replace session. The supplied count replaces the recorded count;
the recorded register is reused unless a new prefix overrides it. Replay uses
the current keymap at the current selections and is one undo step. Directory
buffer/tree `.` still toggles hidden files. No configuration warning is emitted.
This intentionally differs from Helix's repeat-last-insert. See
[repeating a change](key-bindings.md#repeating-a-change) for exclusions.

### Other intentional behavior changes

- Counted paste inserts N copies in one transaction rather than replaying a
  paste against successively changed selections.
- Native clipboard text paste keeps Insert or Replace mode when invoked there.
- Terminal `Y` now yanks whole rows; document `Y` retains its whole-row meaning.
- A count or register prefix belongs to its binding and expires when that binding
  finishes, even if no step consumes it. Explicit `keep-count`/`keep-register`
  on `mode-enter` carry a prefix to the next submode binding.

These are behavior changes, not invalid configuration, and produce no migration
warning.

### Plugin compatibility

The configuration break does not itself change the `runyte-1` wire protocol.
Linewise selections expose whole-row operative spans through the existing
selection response; private extent and mode state are not new wire fields.
Plugins should use those spans, not infer them from caret endpoints.

A plugin's declared Runyte version range still controls admission. A range ending
at `<0.5.0` excludes 0.5 even if its protocol operations are unchanged. Bundled examples and the MCP adapter now acknowledge `>=0.3.0, <0.6.0`.
External plugins must update their own declarations after testing. Exact 0.5
acceptance must still be checked for the release; pre-release checks do not
waive that gate. The
[compatibility evidence and release prerequisites](../../context/reference/plugin-compatibility.md#05-keymap-boundary)
record what has been verified.

<!-- navigation -->
[Contents](README.md) · [Previous: Bindable action reference](actions-reference.md) · [Next: Themes](themes.md)
