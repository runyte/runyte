## Custom key bindings

Upgrading an existing configuration? See [Migrating to 0.5](migrating-to-0.5.md).

The `keys` section configures keyboard actions and pane gestures:

| Key | What it does |
| --- | --- |
| `keys.preset` | Selects an embedded semantic preset: `runyte` (the default) or `vim`, the [Vim-style preset](vim-preset.md). |
| `keys.leader` | Replaces `Space` as the leader prefix. |
| `keys.window` | Replaces `Ctrl-w` as the window prefix. |
| `keys.rebind` | Moves bindings Runyte already ships to other keys. |
| `keys.bind` | Assigns named actions to keys, per mode. Also removes bindings. |
| `keys.defaults` | `false` starts `bind` from an empty keyboard instead of Runyte's. See [Without the built-in keys](custom-key-bindings.md#without-the-built-in-keys). |
| `keys.pointer` | Replaces editor, pane, media, and preview pointer gestures. |
| `keys.ui` | Replaces actions in prompts, menus, overlays, confirmations, and native controls. |
| `modes` | Declares inheritance, input and motion properties, and status labels. |
| `buffer-types` | Maps each buffer type to its starting mode and editing roles. |

- `keys` is read from the configuration file and from
  [`keybinds.d/`](configuration.md#themes-and-key-bindings-in-their-own-files) beside it. The
  `[config]` page never writes it. Run `:config-reload` after editing.
- Plugin commands are bound separately, with `plugins[].bindings` in the
  [plugin guide](../plugins.md).
- `:help key-actions` lists every bindable action inside the editor. The same
  list is in [Bindable action reference](actions-reference.md#bindable-action-reference).

### Remembered verification

Runyte remembers clean keymap flow checks across launches in the private
`keymaps/verified` file under its per-user cache root. A matching build, target
platform and merged configuration can skip those checks; keymap construction,
structural validation and diagnostics still run. Invalid or unavailable cache
files fall back to verification. The file holds at most 64 markers and cache
hits do not rewrite it.

Delete `keymaps/verified` to force fresh flow verification. Development builds
identify the compiler by package version and Git commit; uncommitted compiler
changes can reuse an existing marker. Packaged sources without Git metadata use
the package version. See [storage roots](configuration.md#keymap-verification-cache)
for the cache locations.

### Quick examples

**Save with `Ctrl-s` in every mode:**

```yaml
keys:
  bind:
    normal:
      Ctrl-s: save
    select:
      Ctrl-s: save
    insert:
      Ctrl-s: save
    replace:
      Ctrl-s: save
```

**Use `Ctrl-x` as the leader:**

```yaml
keys:
  leader: Ctrl-x # Space f becomes Ctrl-x f, and so on
```

**Move the Git menu from `Space g` to `Space G`:**

```yaml
keys:
  rebind:
    Space g: Leader G
```

**Open the changed-file list with `F9`:**

```yaml
keys:
  bind:
    normal:
      F9: git-status
```

Bindings may also provide an authored discovery description:

```yaml
keys:
  preset: runyte
  bind:
    normal:
      F6:
        steps: [select-all, yank]
        description: Copy the whole document
```

Unknown preset names report a configuration error and keep the Runyte base.
Preset names never identify files. `vim` layers the embedded Vim-style
`buffer-types`, `modes` and `keys.bind` under your own sections, so your
modes and keys refine it; see [the Vim-style preset](vim-preset.md). The same mode-entry and conditional step
syntax is available in embedded presets and configured bindings.

### Changing the leader and window keys

```yaml
keys:
  leader: Ctrl-x
  window: Ctrl-a
```

- Each takes exactly one key.
- `window` cannot be an unmodified character, including `Space`. It is
  captured in Insert, Replace, and Terminal Insert modes, so a plain
  character would make that character impossible to type.

**A new window prefix** moves the whole window menu in Normal, Insert, and
Terminal Insert modes.

- The old `Ctrl-w` is then passed to terminal programs.
- The new key is taken from them. `Ctrl-a`, for example, is tmux's usual
  prefix and readline's beginning-of-line.

**A new leader** also becomes the key that dismisses modal lists, choice
popups, action menus, ordinary confirmations, and an empty picker.

- A bare `Space` becomes ordinary input there.
- Confirmations that ask you to type exact text, such as a branch name or a
  path, still treat every printable key, including the leader, as text.

### Moving default bindings

`keys.rebind` maps a default key sequence (left) to a new one (right).

```yaml
keys:
  leader: Ctrl-x
  window: Ctrl-a
  rebind:
    Space g: Leader G # the whole Git menu moves
    Space g l: Leader G q # ...but Git log goes here instead
    Ctrl-w x: Window e
    Space e: Space
    ",": F12
```

**Writing the two sides:**

| Side | What it accepts |
| --- | --- |
| Left | A default spelling only: a binding, alias, or prefix Runyte ships. Write `Space` and `Ctrl-w`, never `Leader` or `Window`. |
| Right | Any key sequence. `Leader` and `Window` mean the configured prefixes; literal `Space` and `Ctrl-w` mean those physical keys. |

**How rules combine:**

- All rules apply at once. File order does not matter.
- The longest matching left side wins. Above, `Space g d` becomes
  `Ctrl-x G d`, while `Space g l` becomes `Ctrl-x G q`.
- A narrower rule may deliberately move a key out of the namespace a broader
  rule chose.

**What `rebind` cannot do** (use `keys.bind` instead):

- remove a binding,
- bind a command that has no default key,
- move most direct single-key editing bindings.

### Mode properties

The Runyte preset declares Normal, Select, Insert and Replace using the same
properties as other named modes. `:help modes` shows this schema in the editor.
`Space h m` (`:describe-mode`) shows the active mode’s effective values,
inheritance chain and the source of each value. `Space h k` identifies the mode
that supplies an inspected binding.

<!-- mode-schema:start -->
| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `inherits` | A declared mode name, or null | none | Parent binding table searched after this mode's own bindings. |
| `use-bindings` | Up to 64 declared mode names; null or [] imports none | none | Direct binding tables searched in order after this mode's own bindings and before its parent. Does not import properties, parents or further imports. |
| `unbound-keys` | pass-to-buffer, overwrite, report; null resets to the default | report | Behavior after the whole binding chain has no match. This property is not inherited. |
| `motions` | move, select, extend; null inherits | inherited value, or move | Move carets, select crossed spans for supported motions, or extend every motion. A step’s extend flag overrides this property. |
| `selection-extent` | characterwise, linewise, block; null inherits | inherited value, or characterwise | Linewise modes operate on whole rows while retaining reversible motion endpoints. Block modes select a rectangle of display columns, one range per row; motions move its active corner. Block applies only over text. Independent of motions and per-step extend. |
| `include-empty-row-break` | true, false; null inherits | inherited value, or false | Cutting, changing, yanking or replacing a characterwise selection that ends on an empty row takes that row's line break, except the last row's. |
| `stop-at-final-line-break` | true, false; null inherits | inherited value, or false | Motions, whole-row deletions, undo, jumps and clicks keep carets on the text's rows, off the empty row shown after a final line break. A caret already there stays. |
| `leave-on-failure` | true, false; null inherits | inherited value, or false | Return from a submode after failed, no-op, unbound or cancelled input, without running its hook. |
| `insert-exit-previous` | true, false; null inherits | inherited value, or false | When fitting a pass-to-buffer mode's carets for Normal, move back one whole grapheme on the same row. |
| `collapse-on-prompt-cancel` | true, false; null inherits | inherited value, or false | Cancelling a prompt opened in this mode leaves one caret at the start of the selection: at the start of its first row in a linewise mode, unless the caret is above the anchor, and at its top-left corner in a block mode. Accepting the prompt keeps the selection. |
| `escape-runs-after-count` | true, false; null inherits | inherited value, or false | Escape after a count runs its binding. Otherwise the first Escape only drops the count. |
| `after-each` | A program; null disables inheritance | inherited value, or none | Runs once after each successful complete binding started and ended in this mode, sharing its prefixes and undo group. Hook steps never trigger hooks. |
| `display-name` | 1–64 UTF-8 bytes without control characters; null resets to the mode name | the mode name | Label shown in the status line. This property is not inherited. |
<!-- mode-schema:end -->

The preset uses `motions: select` for Normal, `extend` for Select, and `move`
for Insert and Replace. `select` starts a fresh crossed selection for word
and character-find motions (`w b e W B E f t F T`); other motions move carets.
`extend` retains the anchor for every motion. A program step’s `extend: true`
or `extend: false` takes priority for that step.

`selection-extent: linewise` makes the selected rows operative while preserving
raw anchor and caret positions: extending down and then up reverses naturally.
It is independent of `motions` and per-step `extend`. Children inherit the
property unless they explicitly choose `characterwise`, which resumes the
ordinary action-defined extent; it does not discard an existing explicit line
selection. Entering a mode without the property keeps the anchor and caret and
drops the whole-row extent, so later steps and keys act on the characters. A
command run from a prompt opened in a linewise mode still gets the rows. The
Runyte preset
keeps the characterwise default and its existing explicit line-selection keys.

`include-empty-row-break: true` makes a selection that ends on an empty row
take that row's line break when `cut-selection`, `cut-selection-for-change`,
`cut-selection-or-lines-for-change`, `delete-selection`, `yank` or a replacing
paste acts on it, as Vim's Visual mode does. It applies to inclusive
characterwise selections, whichever way they run, and leaves the last row's
break alone. The Vim preset sets it in Visual; the Runyte preset leaves it off.

`stop-at-final-line-break: true` keeps carets on the text's rows. A text that
ends in a line break is shown with an empty row after it, where Vim has none;
in such a mode no motion, whole-row deletion, undo, jump or click moves a caret
there. A caret already there stays, such as one that typing left. The Vim preset
sets it in Normal, in Visual and for operators; the Runyte preset leaves it off.

`collapse-on-prompt-cancel: true` ends the selection when a prompt opened in
the mode, such as the command palette, is cancelled. Such a prompt returns to
Normal, where the next command would otherwise act on what was selected. A
command run from the prompt still gets the selection, and a cursor search
returns to the mode it was opened in either way. The Vim preset sets it in
Visual; the Runyte preset leaves it off.

`escape-runs-after-count: true` lets one Escape leave a mode when a count has been
typed, so the next command cannot act on what was selected. Escape in an
unfinished key sequence still cancels only that. The Vim preset sets it in Visual;
the Runyte preset leaves it off.

In 0.5, the live `editor.selecting_motions` setting remains a shorthand for
preset modes declared with `motions: select`, including Normal and specialized
Normal text buffer types such as Help and Git pages. True means `select`, false means
`move`; terminal input and review are unaffected. User-defined modes and explicit
`motions` properties are never overwritten. Children inherit their parent’s
resulting value unless they declare their own.

An explicit property takes priority. If an explicitly authored shorthand
(configuration file or saved live setting) disagrees with explicit properties,
one non-fatal diagnostic names both. The default shorthand never conflicts, so
an exported keymap reloads without that diagnostic.

```yaml
modes:
  normal:
    motions: move
    display-name: NAV
  select:
    motions: extend
    display-name: SELECT
```

### Submodes and completion programs

A mode outside the current buffer type's role roots is a submode. Entry records
its source mode; entering a role root clears that return point. The status line
shows its display name. Escape first cancels any pending key or character input;
a later Escape returns to the source mode without changing the selection or
running a hook. With `leave-on-failure: true` the first Escape does both. A
binding authored directly on the submode for Escape takes priority over this
engine cancellation rule.

An `after-each` program runs once after a successful complete binding that
started and ended in the mode, including after character operands arrive.
Leaving the mode skips its hook: inherited `a` enters Insert without deleting. It shares that
binding's count, register, undo group and execution bounds. A count the binding
did not use reaches the hook's first step that accepts one, such as `indent`;
[`count: none`](#per-step-count-register-and-motion-selection) on that step keeps
it out. The hook does not run between steps, recursively for its own steps, or
for macro wrappers. Replayed bindings run their hooks. Failed, no-op and unbound input skips the hook and
leaves the submode active by default. `leave-on-failure: true` instead returns
to the captured source mode without running the hook or replaying the failed
key. Pending counts, key prefixes and character operands keep waiting, and
cancelling one with Escape returns too. A motion that moves only part of its
count succeeds. The property is inherited; `false` overrides an inherited opt-in. Background actions and most prompts end
execution without running the hook. After a [prompt that a list can wait
for](#action-sequences), such as `selections-keep-matching`, the hook runs once
the prompt is accepted, even when that action is the whole binding. In 0.5 only
the cursor searches did this, so a mode that has both an `after-each` program
and a binding for one of the other prompts now runs its program after it. To
open the prompt without it, leave the mode first, as in
`[{action: mode-enter, arg: normal}, selections-keep-matching]`.

```yaml
modes:
  delete-pending:
    inherits: normal
    motions: extend
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
keys:
  bind:
    normal:
      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}
    delete-pending:
      d: select-line
      i: null
      i w: select-inside-word
```

Here `3d2w` deletes six words, `dd` deletes a line, `diw` deletes the word
under the cursor, `d3d` deletes three lines,
and `"add` deletes a line into register `a`. `d` then Escape changes nothing.
`i: null` removes, in this submode only, the `i` inherited from Normal: a key
that runs an action cannot also begin a longer sequence such as `i w` (see
[How bindings are resolved](#how-bindings-are-resolved)).
The boolean `keep-count` and `keep-register` options belong on `mode-enter`;
`keep-count` also works on `register-select`, so that with
`'"': {action: register-select, keep-count: true}` in Normal, `3"add` deletes
three lines into `a`. They reserve still-pending prefixes for the very next
binding, including its hook; later steps in the current binding cannot consume
them. The next binding consumes the carried prefixes even when unused. A carried
count multiplies a newly typed count, up to 999999. Escape, failed or unbound
input, focus or buffer changes, and reload clear the carry, and a register chosen
with `register-select`. Without these options, prefixes expire at the binding
boundary.

### Named modes and buffer types

A binding lives in `keys.bind.<mode>`. Lookup starts in the active named mode,
then follows its single `inherits` parent until a binding is found. There is no
second global or buffer-type lookup. A binding table implicitly declares its mode,
even when the table is empty. The Runyte preset exposes three stable shared-mode
names:

- `common`: the parent shared by editing and specialized buffer-type modes, including
  Insert and Replace. An action here must be valid in every inheriting mode.
- `modal-keys`: shared by the preset's Normal/Select families and modal buffer types.
  Use it for former global Normal bindings; it does not supply text-entry keys.
- `insert-keys`: shared by the preset's Insert/Replace families, including
  terminal input modes. Actions must be valid in all those destinations.

They are ordinary inherited modes: a child may override or remove a key, and a
custom mode only receives their bindings if its inheritance reaches them.
For example:

```yaml
keys:
  bind:
    common:
      Ctrl-s: save
    modal-keys:
      F6: yank
    insert-keys:
      Alt-Left: move-left
```

Use a narrower named mode when an action is not valid everywhere that inherits
the shared table. For example, `insert-newline` belongs in a text Insert mode,
not `common` or the terminal's input table.

```yaml
modes:
  writing:
    inherits: normal
    unbound-keys: report
buffer-types:
  markdown:
    normal: writing
    select: markdown-select
    insert: insert
    replace: replace
keys:
  bind:
    common:
      Ctrl-s: save
    writing:
      j: move-up
      k: null
    list:
      F9: list-next
      Ctrl-n: null
    session-manager:
      F8: list-previous
```

An exact `null` suppresses that key throughout the inherited chain. It does
not reveal the parent binding or remove longer sequences beginning with the
same key. A child binding replaces the inherited key and its longer sequences.
Only one parent is supported; cycles, unknown parents and unknown role targets
are rejected. The effective graph has at most 256 modes, names have at most
64 ASCII letters, digits, hyphens or underscores, and inheritance has at most
64 levels.

A role's mode need not inherit `modal-keys`. The leader and the other built-in
prefixes are then named only where some key still continues them. The text
buffer type's Normal-role mode must still reach `open-command-palette`, so the
configuration can always be repaired. A configured graph whose Normal role
cannot is rejected, and the preset graph stays in effect.

`buffer-types` entries map `normal`, `select`, `insert` and `replace` roles to
named modes. The `normal` role supplies the starting mode. The scalar shorthand
`markdown: writing` supplies that normal role and uses shared `select`, `insert`
and `replace` modes when they exist. An explicit mapping supplies exactly the
listed roles. Entering an omitted role is unavailable and stops the binding.
Internal mode-entry steps resolve role names through this mapping; other declared
names enter that mode directly. Roles still determine action admission and
temporary restoration; input, overwrite, motion and selection behavior read
the named mode’s properties. Terminal activation preserves live input or review.

`unbound-keys` accepts `report`, `pass-to-buffer` and `overwrite`. It defaults
to `report`; the built-in Insert and Replace modes declare the corresponding
text-input policies. The `motions` property inherits; `unbound-keys` and
`display-name` belong to the mode itself.
Mode declarations merge property by property with the preset, while a supplied
buffer-type role mapping replaces that type's entire mapping. Reload retains a
submode by name only while its editing role stays the same; otherwise it returns
to the current buffer type's mapped role. If focus, reload or restoration carries
a role the destination omits, it falls back to Normal. The UI-owned `list` and
`session-manager` tables cannot be editing-role targets or parents of editor
modes. A shared table may contain an action
available in only some inheriting roles; execution still checks availability
in the active role before that action runs.

The preset's `normal` inherits shared modal keys, and `select` inherits `normal`.
Markdown inherits `normal`; other specialized buffer types have their own named modes.
For example, `keys.bind.markdown` changes Markdown normal and its inheriting
Select mode, while `keys.bind.markdown-select` changes Select alone. Terminal
input uses `keys.bind.terminal-insert`:

```yaml
keys:
  bind:
    terminal-insert:
      F6: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
      Ctrl-4: null
      'Ctrl-\': null
      'F7 h': pane-focus-left
```

Ordinary terminal keys still reach the child. An assigned action claims its
first key and following sequence. A null removes the exact binding; surviving
longer bindings retain their prefix. Terminal input uses its own mode bindings. Terminal review and specialized buffer types still
apply their runtime action availability checks.

Result lists use `keys.bind.list`; session-manager overrides use
`keys.bind.session-manager`. List bindings have one key and support `list-next`,
`list-previous`, `list-page-down`, `list-page-up`, `list-first`, `list-last`,
`list-toggle-preview`, `list-clear-filter`, `list-close-target`, `list-close`,
`list-accept`, `list-backspace` and `list-open-actions`. Exact modifier spellings
are independent. Numbered session choices and nested action menus retain their
own input ownership. `keys.ui.list-close` configures close confirmations.

Bindings accept action names, action lists, argument mappings, mode entry,
and conditional branches.
Prefixes have at most eight keys. Prompt, menu, overlay and native controls
remain under `keys.ui`; they are not named editor modes.

### Programs in lists and merge reviews

A binding in `keys.bind.list` or `keys.bind.session-manager` can run several list
actions, with options, conditions and a description:

```yaml
keys:
  bind:
    list:
      F6: { action: list-next, count: 5 }
      F7: { steps: [list-accept, view-align-center], description: Open and center }
      Esc: { if: list-filter-empty, then: [list-close], else: [list-clear-filter] }
```

Digits filter a list, so a binding takes no typed count; `count` repeats
`list-next`, `list-previous`, `list-page-down` and `list-page-up`. The conditions
a list can test are `list-filter-empty`, `recording-macro` and `register-empty`;
the others ask about the pane under the list and are rejected, as are macros and
`mode-enter`. The limits on editor programs apply: 16 steps and four levels of
conditions.

The steps run in the list the binding started in. Once one of them closes it, the
rest run in the editor, as `F7` does above. Loading the configuration checks
those steps against an ordinary text buffer in Normal, and they are checked again
when they run: what opened may be an image or a terminal. One that is impossible
there ends the binding with a message such as `view-align-center is unavailable
here`.

A step that opens another list, a menu or a confirmation is the last one to run.
So is accepting a row that only begins something, such as a macro, a Git
operation or a switch to another session. So is a step that fails, unless it sets
`continue-on-failure`; the steps before it stay applied.

Steps in a list change nothing in the pane under it, so there is nothing to undo.
Those that run in the editor are one undo step, and can wait for [a
prompt](#action-sequences) or a character. `repeat-last-change` does not repeat
either kind. A macro records the key and replays its steps.

`modes.list.after-each` sets a [completion
program](#submodes-and-completion-programs). It runs after a binding whose steps
succeeded, if the same list is still open. Editing the filter does not run it,
whether by typing or with a binding of `list-backspace` and `list-clear-filter`
alone, and the editor's own `after-each` does not run after steps that continue
there.
`session-manager` inherits it.

A step that approves something has to be the binding's first action, because the
question must have been on screen when the key was pressed. In the language
server permission list, `[list-next, list-accept]` moves to the next choice and
then stops with `list-accept approves this choice and must be the binding's first
step`.

The tables of a merge review, `git-merge-review`, `git-merge-detail` and
`git-merge-input`, run programs of `git-review-*` actions in the same way. The
review, its details and its acknowledgment field are one owner, so a binding can
go from one to another, and each step has to be possible where it then is.
`count` repeats `git-review-next` and `git-review-previous`, the conditions are
`recording-macro` and `register-empty`, and an `after-each` program runs after a
binding that stays in its part. `git-review-approve` must be the first step, and
`git-review-enter` approves a merge only as the first one. A review runs no
bindings of the tables it inherits from, such as `common`; bind its keys in its
own tables.

### Upgrading to 0.5

`keys.scopes` has been removed and produces a diagnostic. Move each buffer-type table
to its named mode under `keys.bind`: for example, `scopes.markdown.normal`
becomes `bind.markdown`, `scopes.terminal.insert` becomes `bind.terminal-insert`,
`scopes.global.list` becomes `bind.list`, and `scopes.session-manager.list`
becomes `bind.session-manager`.

Existing `keys.bind.normal` syntax remains valid with new semantics: it changes
text Normal and modes that explicitly inherit it, including Markdown. It no
longer overlays every specialized buffer type. Move former 0.4 global Normal bindings to
`keys.bind.modal-keys`. Use `keys.bind.common` only for actions valid in every
inheriting mode, including Insert and Replace. Check Select inheritance when translating old separate
Normal and Select tables. `copy-key-binding` emits the named table that supplies
the inspected key. Use `:keymap-export` to write the effective bindings as a configuration fragment.

### Action name migration

In 0.5, actions belonging to a subject family use subject-first names.
Replace old names in key bindings, sequences and `{ action: ... }` entries
using this table. Old names report their replacement; they are not aliases.
The same change applies to colon commands whose spelling matches a row.
Other colon spellings, such as `:terminal` and `:terminal-file-directory`,
remain available. Default keys and action behavior do not change.

Core text operations and syntax text objects keep their names. Viewport,
existing-selection and pane operations use `view-`, `selection-`/`selections-`
and `pane-` names; syntax selection growth uses `syntax-extend-selection`.
`Ctrl-w`, `keys.window`, UI actions and pointer action names stay unchanged. The four `enter-*-mode` actions are removed; use the
[replacement programs](#removed-bundled-mode-actions).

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

### Binding actions

Completion popup actions can be assigned separately from Insert/Replace editing:

```yaml
keys:
  ui:
    completion:
      next: [Ctrl-j]
      previous: [Ctrl-k]
      accept: [Ctrl-y]
```

Each action list replaces all its default bindings. `[]` removes them. Omitted
actions keep defaults. UI actions are independent of `keys.defaults`.
Configuration fragments merge by owner and action. A conflict with another
effective action restores the owner's defaults with a diagnostic.

| Completion action | Default keys | Effect |
| --- | --- | --- |
| `next` | Down, Ctrl-n | Select the next candidate |
| `previous` | Up, Ctrl-p | Select the previous candidate |
| `accept` | Tab | Insert the selected candidate |
| `cancel` | Ctrl-c | Dismiss and consume the key |
| `cancel-or-continue` | Esc | Dismiss; word completion and directory buffers pass the key to ordinary editing |
| `dismiss-and-continue` | Enter | Dismiss and pass the key to ordinary editing |

The continuation actions pass the **actual pressed key** once, including its
modifiers. If remapped to F9, they run the underlying F9 binding, not the old
Esc/Enter binding. They never synthesize input. UI bindings currently accept
single strokes, with up to 32 aliases per action. Configured modifiers match
exactly using the same character Shift normalization as editor bindings.
Unchanged defaults keep their existing handling of additional modifiers.

The `context-actions`, `path-actions`, and `program-actions` owners support `next`, `previous`,
`accept`, and `cancel`. Context and path actions default to Down/j,
Up/k/Shift-Tab, Enter, and Tab/Esc/Ctrl-c respectively. Program actions use
Down/Ctrl-n and Up/Ctrl-p/Shift-Tab for navigation, Enter to accept, and
Tab/Esc/Ctrl-c to cancel. The `path` popup supports `open-actions` (Tab) and
`cancel` (Esc/Ctrl-c). These menu owners also inherit the effective leader as a
cancel key. Reassigning or removing `cancel` removes that leader binding too.

The nested `buffer-actions`, `terminal-actions`, and `session-actions` owners
support `next`, `previous`, `accept`, `back`, and `cancel`. Their navigation uses
Down/Ctrl-n and Up/Ctrl-p/Shift-Tab. Enter accepts, Tab goes back, and Esc/Ctrl-c
cancels. Both back and cancel close the menu. They are separate actions because
back, like acceptance, refuses a stale selected row. Cancel can always dismiss
that stale menu. This distinction follows the actions when remapped. These
owners also inherit leader cancellation. Replacing cancel leaves back available.
Replace or remove both actions to change every dismissal key.

For terminal and session actions requiring a second confirmation, the
configured accept key both arms and confirms. Navigation disarms the
confirmation. An unbound key does not. Acceptance still revalidates the
captured target and requires the current presented frame where that gate
applies.

The `plugin-manager-actions` owner provides a transparent `cancel` action that
returns from the plugin action list to the manager, preserving its filter and
selection. Escape, Ctrl-c, and the empty-filter leader are its defaults. Other
input continues through `keys.bind.list`. This return action takes precedence over
scoped bindings in that list. Hints and acceptance authority use the same
order. Replacing or removing return bindings exposes any scoped action
underneath. For example, removing this owner's cancel makes Escape run
`list-close`, unless you also change Escape in `keys.bind.list`. Removing its
inherited leader restores literal filter input without an implicit Escape
translation.

The `confirmation` owner supports `accept` and `cancel` for file and directory
reloads, buffer and Git discard, and pull/rebase confirmation. Defaults are Enter
and Esc/Ctrl-c. `stash-confirmation` has the same actions but defaults to Enter
and Esc. Ctrl-c remains inert there. Both inherit leader cancellation only where
the existing overlay allows it (for example, an underlying nonempty filter
suppresses it). Replacing `cancel` also replaces inherited leader cancellation.
A remapped acceptance still revalidates the captured file, repository, or other
target, and requires the current presented frame wherever that check applies.

The `text-confirmation` owner handles branch switching/deletion and worktree
removal. It supports `accept`, `cancel`, `backspace`, `delete`, `move-left`,
`move-right`, `move-start`, and `move-end`. Editing defaults are Backspace,
Delete, Left, Right, Home, and End. Prompt-style Ctrl-h/Ctrl-a aliases are not
inherited. Text and pasted names remain structural input. Remapping acceptance
does not bypass an exact-name requirement or change the authorization required
by the captured operation. Untyped branch/worktree decisions use the same owner,
but their editing actions remain inactive.

The `filesystem-confirmation` owner supports `accept`, `cancel`, `next`,
`previous`, `page-up`, `page-down`, `first`, and `last`. Enter applies the
reviewed plan with trash deletion. Esc/Ctrl-c cancel. Navigation defaults are
Down/Ctrl-n, Up/Ctrl-p, PageDown/Ctrl-d, PageUp/Ctrl-u, Home, and End. Plain
`P` remains the structural permanent-deletion choice. Shift-P does not confirm
it. An inherited leader takes precedence over that choice, and the hint
reflects that precedence. Plugin-owned plans keep their host execution and
captured approval checks.

The `tree-destination` owner supports `accept` (Enter), `cancel` (Esc), and
`backspace`. Plain pane digits remain structural and still select immediately
when they identify one captured pane. `tree-delete` supports `cancel` (Enter or
Esc). The y/Y and n/N keys remain structural yes/no choices. Default
tree-delete keys accept Shift/Meta/Hyper but ignore Control/Alt/Super.
Configured cancellation matches its exact authored modifiers. Neither tree
owner adds a Ctrl-c alias. Both preserve conditional leader cancellation and
captured targets.

Merge-review controls use `keys.bind.git-merge-review`, `git-merge-detail`,
and `git-merge-input`. Acknowledgment editing uses `ui.merge-acknowledgment`
with `backspace`, `delete`, `move-left`, and `move-right`. Literal text remains
structural. Editing preserves the pending scoped key sequence and the existing
cursor behavior. Removing an editing alias permits that key to be assigned in
`git-merge-input`. Configurations cannot advertise a scoped action hidden by
an active editing binding.

`ui.merge-prefix.reset-and-continue` defaults to Escape with any modifiers.
It clears the pending review sequence, then resolves the same input through
the scoped keymap. Other default cancellation aliases do not interrupt an
unfinished sequence. Replacing or removing this action permits Escape inside
configured review sequences. A reset key owned by the scoped input layer cannot be used after the
first stroke of a sequence. Literal text and acknowledgment editing take precedence
over prefix reset. Outside acknowledgment editing, the leader keeps
its existing alias to the scoped Escape binding.

A key held down accepts none of the confirmations above, whichever key accepts
them: that takes a new press. The same goes for approving a merge and for
stopping or restarting a plugin from its action list. A macro can still accept
them, and a held key can still cancel, move and type. In some terminals the first
repeat [counts as a press](configuration.md#held-key-speed) and can still accept.

Plugin input uses separate owners for each interaction:

| Owner | Actions |
| --- | --- |
| `plugin-confirmation` | `accept`, `cancel` |
| `plugin-picker` | `accept`, `cancel`, `next`, `previous`, `backspace` |
| `plugin-form` | `accept`, `cancel`, `next`, `previous`, `backspace`, `delete`, `move-left`, `move-right`, `move-start`, `move-end` |
| `plugin-choice` | `accept`, `cancel`, `next`, `previous`, `move-left`, `move-right`, `toggle-selection` |
| `plugin-path-completion` | `accept`, `accept-or-continue`, `next`, `previous` |

These owners do not inherit leader cancellation. Form text and picker filters
remain literal input. Choice fields use plain Left/Right and Space by default.
Space is the configurable `toggle-selection` action there. Text fields keep
Space as text. Picker Backspace removes one character. Form editing keeps
its grapheme-aware cursor and deletion behavior.

Path completion takes precedence only while candidates are available. `accept`
defaults to Tab. `accept-or-continue` defaults to Enter and completes an
unfinished path, otherwise allowing the form to handle Enter. Completion
Up/Down cycle candidates. Modified navigation falls through to the form.
Repeating Tab may complete a path, while repeating conditional completion or
submission cannot submit a form. Remapped submission keeps fresh-input,
presented-frame, field-validation, and captured-context checks. Completion
cannot lend submission authority to another input owner.

The `provider-reload` owner supports `next`, `previous`, `accept`, and `cancel`.
`provider-overwrite` supports `accept` and `cancel`. Both keep fresh physical
approval and captured document checks. Reload defaults to plain Down/Tab and
Up, exact Ctrl-n/Ctrl-p, and any-modifier BackTab. Shift-Tab remains inert.
Enter accepts, Esc or exact Ctrl-c cancels, and the leader also cancels.
When Enter is the leader, reload cancels while overwrite accepts, preserving
its original precedence. Repeated acceptance cannot approve either dialog.

The `context-review` owner controls permission-review navigation: `next`,
`previous`, `toggle-selection`, `accept`, `cancel`, `first`, `last`, `page-up`,
`page-down`, `half-page-up`, and `half-page-down`. Choice defaults are Down, Up,
Tab/Shift-Tab/BackTab, Enter, and Esc. Scrolling inherits the approved normal-mode
editor motions, with plain Home/End fallbacks. Configuring a scrolling action
replaces its inherited motions as well. An empty list disables them. Removed
motion sequences remain consumed so they cannot become permission choices.
The single-key permission choices (1/2, r, x, n) remain structural. Remapped
acceptance still requires fresh physical input and a fully presented review.


The `session-directory` and `session-inventory` owners handle direct session
navigation independently of `keys.bind.list`. They support `next`, `previous`,
`page-up`, `page-down`, `first`, `last`, `accept`, `cancel`, and `backspace`.
Directory navigation also supports `enter-directory`: Tab browses into the
selected directory, while Enter opens it as a workspace. Inventory Tab has no
action. These owners preserve literal filter text and do not inherit leader
cancellation. Inventory cancellation returns to the session list with its
selection preserved. Directory cancellation restores the preceding editor mode.
Report hints show only the available return action.

```yaml
keys:
  ui:
    context-actions:
      next: [Ctrl-n]
      previous: [Ctrl-p]
    path:
      open-actions: [F9]
    program-actions:
      accept: [F8]
      cancel: [F9]
    path-actions:
      cancel: [F7]
```

Menu letters remain structural choices. Context menus reserve plain alphabetic
choice keys other than j/k. Path actions reserve r and s with any modifiers,
preserving their existing choice handling. An inherited leader keeps its old
cancellation precedence even if it matches a menu choice or navigation key.
Changing `cancel` restores the covered key's ordinary meaning. Hints show only
currently reachable shortcuts. Cancel in path actions returns to the path
popup. Cancel there closes it.

Prompt owners are `command-prompt` (the command palette), `text-prompt`
(search, rename, settings and other text entry), `path-prompt` (Finder path
and directory-tree Move), and `program-prompt` (Open with). They do not inherit
leader cancellation: literal characters, including spaces, remain text.

All prompt owners support `accept`, `cancel`, `save`, `move-left`, `move-right`,
`move-start`, `move-end`, `word-left`, `word-right`, `delete-backward`,
`delete-forward`, `delete-word-backward`, `delete-to-start`, `delete-to-end`,
and `backspace`. The defaults keep Ctrl-c/s/b/f/a/e, Alt-b/f, Ctrl-h/d/w/u/k,
and Backspace respectively. `backspace` resets completion selection;
`delete-backward` (Ctrl-h) preserves it. Non-command prompts additionally
support `delete` (Delete), which resets completion selection.
`delete-forward` (Ctrl-d) preserves it. The command palette's physical Delete
key remains unbound by default.

Command, path and program prompts support `next` (Down) and `previous`
(Up/Shift-Tab). Command prompts also support `first`/`last` (Home/End) and
`complete` (Tab). Path prompts support `complete` (Tab). Program prompts
support `open-actions` (Tab). Home/End in other prompts move the text cursor.
Plain characters and literal control characters cannot be assigned as prompt
actions. Defaults preserve their existing modifier rules. Configured keys
match exactly.

```yaml
keys:
  ui:
    command-prompt:
      accept: [F9]
      complete: [Ctrl-Space]
    text-prompt:
      cancel: [F10]
```

Accepting a command from an explicitly configured key keeps the same native
handoff eligibility as fresh Enter. Repeated or replayed input cannot acquire
that authority. Existing modified-Enter defaults keep their original limits.

The `file-picker` and `finder` owners support `accept`, `cancel`, `next`,
`previous`, `page-up`, `page-down`, `first`, `last`, `move-left`, `move-right`,
`move-start`, `move-end`, `backspace`, `delete-backward`, `delete`,
`delete-word-backward`, `delete-to-end`, `split-horizontal`, `split-vertical`,
and `toggle-preview`. `finder` also supports `toggle-mode` (plain Tab).
File-picker Tab aliases `next`. Modified Tab in Finder remains unbound. The
existing Ctrl-s/Ctrl-v shortcuts open files horizontally/vertically. Splits
remain unavailable for buffer and terminal rows.

These owners inherit leader cancellation only while the query is empty.
Once text exists, the leader resumes its configured ordinary meaning. Replacing
or removing `cancel` removes the inherited leader shortcut too. Literal filter
characters remain structural input. Picker `delete-backward` (Ctrl-h) keeps
its existing ranking-publication behavior. `backspace` defers held ranking
results until an action reads them.

```yaml
keys:
  ui:
    finder:
      accept: [F8]
      toggle-mode: [F9]
      toggle-preview: [F10]
    file-picker:
      split-horizontal: [Ctrl-F8]
      split-vertical: [Alt-F8]
```

`ui.macro-replay.cancel` stops cooperative macro replay. It defaults to Escape
with any modifiers and exact Ctrl-c. While replay is running, other physical
input remains ignored. Replacing this action removes both default aliases;
`[]` disables keyboard cancellation. The leader does not add a cancellation
alias. The progress message shows the effective keys.

`ui.hover.accept` opens the full documentation buffer from a long hover popup
(default: plain Enter). Short hovers and other keys keep dismissal followed
by normal input handling. Command prompts, completion and pending key sequences
keep precedence. Character operands and plain count digits remain structural.
Hover hints show only reachable aliases. The hover owner adds no leader alias. `[]` removes the expansion shortcut.

`ui.character-input.cancel` cancels a pending character operand, such as the
character after `f` or either operand of `m r`. It defaults to Escape with any
modifiers. Character keys, including modified characters, remain operands and
cannot be assigned to cancellation. Named keys and function keys are available.
Other non-character keys keep their existing “expected a character” result.
Removing cancellation does not make them valid operands. The owner adds no
leader alias.

`ui.grammar-prefix` supports `cancel` (Escape) and `back` (Backspace) while a
Normal/Select key sequence is pending. Cancellation clears its count. Backtracking
keeps it. Both default keys accept all modifiers. The same key can still start a
sequence when nothing is pending. Insert/Replace keep their existing prefix
fallback behavior. Character operands use their separate owner above.

`ui.key-hints` supports `next` and `previous`, defaulting to exact Ctrl-n/Ctrl-p
and plain Down/Up. Default arrows yield to registered continuations. Explicitly
configured arrows own pending hint input. Window-prefix hints in Insert/Replace
also support configured scrolling. Both frontends show effective scroll keys.

Prefix controls and hint scrolling are validated together against the final
binding map. Null removals can release conflicting bindings. Released control
keys can then appear inside configured sequences. If the final map still has a
collision, both of these UI owners return to defaults and binding edits are
compiled again against that policy. Other UI owners keep their configuration.
A key cannot belong to both prefix control and hint scrolling. Merge reviews
keep their separate scoped controls and do not pass through hint scrolling.

`ui.context-launcher.open-actions` replaces the Normal/Select action-menu shortcut
(default: plain Tab). Pending key sequences, character operands and the directory
tree keep precedence. Plain count digits remain structural. Replacing or
removing the shortcut releases Tab for `keys.bind` and scoped assignments.
Menu mnemonic letters keep their existing structural role.

When no native action is available, the launcher falls back. Without a ready
language server it reports that no actions are available. With one, it passes
the pressed key and count to the editor keymap. For a remapped launcher, assign
the desired editor fallback to that same key. It does not synthesize Tab. Help
prose and action tables show the effective key.

`ui.native-window` supports `font-increase`, `font-decrease`, and `paste-text`.
These actions run in the desktop window and use the same effective bindings as
its help. Defaults remain Ctrl-+/Ctrl-=, Ctrl--, and Ctrl-Shift-v (also Super-v
on macOS). For example:

```yaml
keys:
  ui:
    native-window:
      font-increase: [F8]
      font-decrease: [F7]
      paste-text: [Alt-v]
```

Plain text characters cannot be window shortcuts. Authored character chords yield
to structural operands and text owned by an active prompt or menu. Factory
shortcuts keep their historical precedence. Queued input keeps the bindings
from the frame where it was captured. Structural ownership is checked after
preceding editor input has been processed. Document previews still receive
navigation before window shortcuts, and pasting keeps its existing preview
dismissal behavior.

Native document previews use part of your `keys.bind.media` bindings:
movement and scrolling, pages and half-pages, document start/end, zoom, reset
zoom, copy, and return to source. Only a single implemented semantic action
executes locally, or the program that Escape runs by default in `media` or
`pdf-pages`, on any key. Other action chains, plugin commands, and other
commands continue through the source buffer's actual mode and scope. A Media-only unsupported command has no local
preview meaning and is omitted from preview hints.

`ui.native-preview` exposes `back`, `copy`, `keep-open-and-continue`, and
`forward-pane`. Back defaults to Escape. Copy also accepts the existing
Ctrl/Super C variants. Keep-open keeps the existing Space, colon, and Ctrl-w
forwarding behavior. Forward-pane controls the compatibility Ctrl-arrow and
fast-pane-key bypasses. Effective source pane commands remain host-owned even
with `forward-pane: []`. Plain count digits remain structural.

Replacing Back or Copy removes its inherited Media aliases as well as its
native compatibility aliases. Explicit Media assignments for that action
remain. An explicit UI alias overrides local navigation at that key. A
host-owned pane or prefix family takes precedence, and help omits masked
aliases. If a source command shares a first key with preview navigation,
pressing that key returns to source, so the complete command reaches the
editor.

Queued preview input keeps the painted map and document identity. Returning to
source preserves subsequent queued typing in that same pane and source. Input
for an unrelated replacement preview is discarded. A configured keep-open action
that enters Insert/Replace or starts a character operand hands subsequent input
to that editor interaction until it finishes. The preview map is limited to 512
local/forwarding entries and 512 compatibility aliases. If it exceeds those
limits, the preview reports this and input returns to source. It never installs
a partial map.

`ui.pane-resize` owns keyboard layout previews. Its actions are `next` / `previous`
(Tab / Shift-Tab), `move-left/right/up/down` (h/l/k/j and arrows),
`extend-left/right/up/down` (H/L/K/J and Shift+arrows), `back` (u, undo),
`accept` (Enter), and `cancel` (Esc). The legend uses the effective bindings.
This owner inherits no leader alias. The `resize` command opens the preview;
previous directional resize command bindings must be updated to it.

`ui.pane-move` owns the separate `:move` preview. It offers
`move-left/right/up/down`, `back`, `accept`, and `cancel`, with the same default
motion, undo, apply and cancel keys. Its bindings are independent of resizing.
Floating panes use the same `ui.pane-resize` owner as docked panes for `:resize`.

`ui.pane-merge` owns the `:merge` preview. It offers
`extend-left/right/up/down` (h/l/k/j and arrows; the shifted forms work too),
`back` (u or Backspace, undo), `accept` (Enter), and `cancel` (Esc). It inherits
no leader alias, and its legend uses the effective bindings. `pane-merge` opens
the preview.

Floating actions are `pane-floating-toggle-all`, `pane-floating-open`,
`pane-floating-toggle`, `pane-floating-new`, `pane-float`,
`pane-dock`, `pane-floating-hide`, `pane-floating-hide-all`,
`terminal-floating-toggle`, `terminal-floating-new`, and
`terminal-floating-next`. `pane-floating-open` opens a float showing the active
buffer, so a program can fill it, such as
`[pane-floating-open, open-navigator]`. Opening a float can change the mode, so
a later step must be available in every mode; `open-file-picker`, for one, is
refused there. The default `Ctrl-w P` runs `pane-floating-new`, which opens a
scratch float in one action. The existing `terminal-open` action retains
current-pane creation and can replace the default `Ctrl-w t` toggle.
`pane-move` opens the movement preview. These actions can be assigned in
terminal input modes.

Pane drag gestures can be changed independently of keyboard bindings:

```yaml
keys:
  pointer:
    pane-extend: [Ctrl-Alt-LeftDrag]
    # pane-move: [Alt-LeftDrag]     # default
    # pane-extend: [Shift-Alt-LeftDrag] # default
```

Each list replaces all gestures for that action. `[]` disables the action's
pointer bindings. Omitted actions keep their defaults, including with
`keys.defaults: false`. Modifiers match exactly. Pane gestures accept
`LeftDrag`, `MiddleDrag`, and `RightDrag`, with optional `Ctrl-`, `Alt-`,
`Shift-`, `Super-`, `Hyper-`, or `Meta-` modifiers. Shared pane borders keep
resizing priority. The action is captured when the button is pressed and lasts
through release, even when the modifiers or configuration change. Conflicting
or invalid pane bindings keep both default pane gestures and produce a
configuration diagnostic. Contextual help shows the effective gestures.
Configuration fragments merge `pointer` by action. A later action list replaces
the earlier list.

The same section exposes other editor-owned pointer actions:

| Actions | Accepted gestures | Default behavior |
| --- | --- | --- |
| `select`, `extend` | `LeftDrag`, `MiddleDrag`, `RightDrag` | Left selects; Shift-left extends the existing anchor |
| `pane-resize`, `tree-resize` | Button drags | Left drag on the corresponding border |
| `open-link` | `LeftClick`, `MiddleClick`, `RightClick` | Ctrl-left in the native window; Super-left on macOS |
| `copy` | Button clicks | Right click inside the current selection copies it |
| `scroll-up`, `scroll-down`, `scroll-left`, `scroll-right` | `WheelUp`, `WheelDown`, `WheelLeft`, `WheelRight` | Matching direction, three cells per host event |
| `tree-select` | Button clicks | Left click selects the presented tree row |
| `tree-open` | `LeftDoubleClick`, `MiddleDoubleClick`, `RightDoubleClick` | Two left clicks on the same presented row open it |
| `session-activate` | Button clicks | Left click activates the presented session-strip entry |
| `media-pan`, `media-region`, `media-auto-select` | Button drags | Middle/right or Alt-left pans; Shift-left selects a region; ordinary left selects PDF text, a wordless PDF region, or pans an image |
| `media-toggle-zoom` | Button double clicks | Ordinary left double-click toggles image fit/zoom where automatic selection would pan |
| `media-zoom`, `media-horizontal`, `media-scroll` | `Wheel` | Ctrl/Super zooms, otherwise Shift scrolls horizontally, otherwise pans or changes PDF pages at fit size |
| `preview-select` | Button drags | Left selects text in a native document preview; an inactive preview first receives focus |
| `preview-zoom`, `preview-horizontal`, `preview-scroll` | `Wheel` | Ctrl/Super zooms, otherwise Shift scrolls horizontally, otherwise ordinary two-axis scrolling |
| `input-overflow-dismiss` | Button clicks | Left click dismisses the native input-loss banner |

Drag bindings start on button-down and keep their button and target until
release. Click bindings act on button-down. Prefix any gesture with the same
exact modifiers as pane gestures. Defaults for ordinary clicks, resizing, and
wheel movement accept all modifiers. Default selection distinguishes Shift.
An authored alias always matches only its written modifiers.

```yaml
keys:
  pointer:
    select: [LeftDrag]
    extend: [Ctrl-LeftDrag]
    open-link: [Alt-MiddleClick]
    tree-open: [MiddleDoubleClick]
```

Selection and extension compete in one group, pane move and extension in
another, and the four wheel directions in a third. Replace conflicting lists
together. Inheriting a conflicting alias is an error. An invalid group keeps
its defaults without discarding valid mappings in other groups. Each action
accepts at most 192 aliases. Unknown action names reject the pointer section.

Hit regions keep their precedence. Resizing owns matching border presses,
pane gestures precede content actions, and link opening precedes live terminal
mouse reporting. Inside the active selection, copying takes priority over
selection. Elsewhere the selection gesture can still place a caret. For
unconditional right-button selection, configure `select: [RightDrag]` together
with `copy: []`. Live terminal SGR reports keep their original physical
buttons, modifiers, and wheel directions. Native media and preview gestures
have their own input ownership.

Native wheel bindings use continuous `Wheel` input, preserving trackpad deltas
and zoom pivots. They do not use the host's directional wheel steps. Media drag
actions compete in one group, media wheel actions in another, and preview wheel
actions in a third. For example:

```yaml
keys:
  pointer:
    media-pan: [MiddleDrag]
    media-region: [RightDrag]
    media-auto-select: [LeftDrag]
    media-zoom: [Alt-Wheel]
    media-horizontal: [Shift-Wheel]
    media-scroll: [Wheel]
    preview-select: [MiddleDrag]
```

Actions in one group may not share a gesture. When they do, Runyte reports the
overlap and keeps the whole group's defaults. If a list claims a gesture that
another action in the group holds by default, it must reassign that action too.
Ctrl- and Super-wheel belong to `preview-zoom` by default. An older
`preview-scroll` or `preview-horizontal` list that names them now needs its own
`preview-zoom` list.

Native surfaces consume removed gestures rather than passing them to hidden
source text. The factory preview right-click keeps source-selection copying;
replacing or removing `preview-select` also suppresses that fallback. A captured drag stays with its pane, page and document source.
Replacement or dismissal cancels the action while consuming its trailing release.
Pane gestures still take priority. Remapped native drags follow their initiating
button. Effective factory gestures keep their existing multi-button behavior.

Old-frame presses and wheel events are rejected after configuration reload.
A drag already in progress keeps its captured action. Contextual help displays
the effective pointer bindings, including removed actions as `unbound`.

`Ctrl-Alt-LeftDrag` avoids terminals that reserve Shift for native selection.
The terminal or window manager still needs to deliver the configured gesture.

`keys.bind` has a map for each named mode, including user-defined modes.
The basic assignment forms are:

| Value | Meaning | Example |
| --- | --- | --- |
| action name | Run one action. | `X: extend-line-above` |
| list | Run several actions in order. | `F6: [select-all, yank]` |
| `{ action, arg }` | Run a command with an argument. | `F7: { action: pipe, arg: sort }` |
| `null` | Remove the binding in this mode. | `F8: null` |

The mapping form also accepts `{ action: yank }` without an argument. `arg`
must be a string; quote numeric or boolean text. Omission and an empty string
retain each command's existing argument semantics. Unknown fields, `null`
arguments and `{ name: arg }` shorthand are rejected. Replace the old
`{ command: pipe, argument: sort }` syntax with
`{ action: pipe, arg: sort }`; the old form is no longer accepted.
### Per-step count, register and motion selection

Action mappings accept these optional fields:

| Field | Values | Meaning |
| --- | --- | --- |
| `count` | `inherit`, `none`, or an integer from 1 to 999999 | Reuse the binding-entry count, run without a count, or use a fixed count. Requires a count-accepting action. |
| `register` | `inherit`, `none`, or a quoted printable Unicode scalar | Reuse the binding-entry register, use the unnamed register, or select a fixed register. Requires a register-using action. |
| `extend` | `true` or `false` | Extend from the existing anchor or move a caret for this motion only. Requires a supported motion and does not change mode. |
| `exclusive` | `true`, `false` or `backward` | When extending a text motion, exclude the higher endpoint after the complete counted motion. Does not change mode or affect caret-only movement. |
| `continue-on-failure` | `true` or `false` | Run the rest of the program even when this step fails. Accepted by any action. |

Without a field, the first eligible executed step consumes that pending prefix.
Later eligible steps run without a count or use the unnamed register. Fixed,
`none`, and `inherit` overrides leave the pending prefix available; skipped
branches consume nothing. `register-select` explicitly updates the pending
register, while `register: inherit` still refers to the binding-entry prefix.
An operand wait preserves both captured and pending values. Any unused entry
prefix is discarded with its binding; it cannot affect the next key binding.

```yaml
keys:
  bind:
    normal:
      F6:
        - {action: move-right, count: 2, extend: true}
        - {action: yank, register: a}
        - {action: move-right, count: inherit, extend: false}
```

A failed step ends its program. With `continue-on-failure: true` the steps after
it still run, so that they can put the selection or mode back; the binding has
failed all the same. Its message stays, `.` does not record it, and an
`after-each` program that has not started does not run. The Vim preset uses it
so that a `=` that cannot reindent leaves a caret rather than selected rows:

```yaml
modes:
  reindent-pending:
    after-each:
      - {action: reindent, continue-on-failure: true}
      - {action: mode-enter, arg: normal}
      - selection-collapse-start
```

Without `extend`, the motion uses its normal selection policy. With the field,
that policy is overridden for this step, including in a preset without Select.
The action browser and generated reference list count, register, and extension
support; describe-key and copy-key-binding retain the authored options.

`exclusive: true` uses the motion endpoints as a half-open range: a
forward motion excludes its destination and a backward motion excludes its
starting character. It applies once after the complete count. Word motions
use their caret destinations, without the usual crossed-word adjustment;
a forward word motion that runs out of words ends just past the last
character, so the range still takes it and keeps the final line break.
`exclusive: backward` excludes the higher endpoint only when the action’s
semantic direction is backward. It is accepted for character-find actions
and their repeats; reversing a repeat does not change the remembered find
direction. This is useful for Vim-style operator motions, while Visual
bindings can keep inclusive endpoints.

An exclusive range whose end is at column zero of a later row than its start
excludes the preceding row's line terminator. The end is a forward motion's
destination or a backward motion's origin. If the range's start is at or
before the first nonblank character of its row, it instead selects whole rows
through the preceding row. When every range qualifies, the selection and
register become linewise; a change replaces those rows from their first
column and preserves the final line terminator. Mixed multi-selection spans
keep a characterwise register. Pointer and syntax half-open selections do not use
this rule.

The resulting range remains exclusive for edits and history; the next
successful ordinary motion restores inclusive endpoints. A failed motion
cannot trigger a submode hook. A successful adjacent till motion can trigger
it even without moving the caret: forward till selects the current character,
while backward till yields an empty exclusive range. Empty exclusive cuts
preserve the register; empty yanks clear it. `false` or an
omitted field keeps existing behavior. Use it on operator motions while
leaving Visual motions inclusive. Media, directory-tree and terminal
selections do not support this option. Shared bindings remain valid in buffer
types that admit their options. An unavailable inherited step stops that
buffer's execution path, including any later steps or hook; an explicitly
invalid scoped binding reports a configuration error. Help and hints omit
bindings whose first action is unavailable on the current surface.

An exclusive `move-left-on-line`, `move-right-on-line`, `move-line-start`,
`move-first-non-whitespace` or `move-first-non-blank` step that cannot move any
caret is an empty operand rather than a no-op, so a submode's hook runs on it: a
cut deletes nothing, a change still enters Insert, and an indent shifts the
caret's row. Cuts and yanks of it preserve the register.

Lists and merge reviews run [programs of their own](#programs-in-lists-and-merge-reviews).

### Removed bundled mode actions

The four `enter-*-mode` actions are removed in 0.5. Configuration using them
is rejected with a complete replacement program:

| Removed action | Replacement program |
| --- | --- |
| `enter-normal-mode` | `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]` |
| `enter-insert-mode` | `[{action: mode-enter, arg: insert}, selection-collapse-start]` |
| `enter-replace-mode` | `[{action: mode-enter, arg: replace}, selection-collapse-head]` |
| `enter-select-mode` | `[{action: mode-enter, arg: select}]` |

Mode entry comes first for Insert and Replace, so refusal on a read-only buffer
does not change its selection. The raw start and head collapses produce point
selections without converting half-open endpoints. Ordinary `selection-collapse`
first converts a half-open selection to inclusive coordinates; its cursor can
therefore differ from the raw head used by Replace.

### Mode entry and conditional programs

`mode-enter` preserves the selection and changes the active named mode. Its
`arg` names a declared editor mode or one of the buffer type's `normal`,
`select`, `insert`, and `replace` roles. A missing role is a configuration error. Entering Select initializes the native
media selection or captures and focuses terminal review output as appropriate.

```yaml
modes:
  composing: {inherits: normal}
buffer-types:
  text: {normal: composing, select: select, insert: insert, replace: replace}
keys:
  bind:
    composing:
      F6:
        - {action: mode-enter, arg: insert}
        - insert-newline
      F7:
        if: {mode: select}
        then: [yank]
        else: [select-all, yank]
```

Both `then` and `else` must be lists; either may be empty. A mode condition
using a role name tests editing-role membership, including inherited submodes.
Other names test the exact active named mode. The [condition contracts](actions-reference.md#condition-contracts) list every predicate and its
applicable buffer types. `selection-has-text` tests for a nonempty range, not
the grapheme a caret would yank. `register-empty` tests the pending register
until consumed, then the unnamed register. `{buffer-type: text}` tests an exact
buffer-type key; like mode guards, it narrows reachable branches during load
validation. A tree condition must only be reached in the directory tree, and a
media condition only in an image or PDF pane. Programs contain at most 16
steps in total and four levels of conditional nesting. A program must contain
an action, even when some branches are empty.

`{action: mode-enter, arg: select, temporary: true}` saves the current mode as
the return mode for a temporary selection gesture. Ordinary non-selection
actions restore that mode before running; selection operations can continue
or consume the gesture. A later explicit `mode-enter` without `temporary: true`
clears the return mode. Changing pane focus, buffer, terminal session, or buffer
type ends the gesture; its return mode never follows you into another buffer type.
A condition at the beginning of the next key program
restores the previous gesture first; a condition later in a program observes
the mode reached by preceding steps.


Use `{action: insert-counted, arg: before}` to opt into counted insertion.
Other positions are `after`, `line-start`, `line-end`, `above` and `below`.
The action owns the following Insert edits until exit; its bounded repetition
and cancellation rules are described in the [action reference](actions-reference.md).
Existing `mode-enter`, `append-after` and open-line actions keep their count rules.

An Insert mode can opt into `insert-exit-previous: true` so Escape rests on
its last inserted character. Fitting the selection for Normal moves each caret
back by one whole grapheme, without crossing a row boundary. The property is
inherited and can be disabled with `false`; it applies to `pass-to-buffer`,
not `overwrite` modes. The Runyte preset retains its existing Insert and Append
behavior. A `temporary: command` excursion only clamps the caret to the last
character on its row; it does not perform this Insert-exit retreat.

`{action: mode-enter, arg: normal, temporary: command}` enters a mode for
one complete command, then restores the originating mode. Counts, register
prefixes, character operands, operator submodes, prompts and nested macro calls
belong to that command. Failed, unbound or cancelled input also completes it.
A Visual command continues until its edit or cancellation; explicitly entering
Insert or Replace keeps that destination instead of restoring the origin.
A named submode continues the command until it reaches the resolved entry
mode or an editing role root. This also applies to names restored by selection
history. Changing pane, buffer, terminal session or buffer type cancels the return.
For example, bind this action to Insert `Ctrl-o` for a single Normal command.
The boolean `temporary: true` retains the selection-gesture behavior above.

Configuration checks every reachable step after inheritance and removals have
been applied. Each branch contributes its possible resulting modes to the
tail. A step with `continue-on-failure: true` also contributes the mode it
started in. Selection undo/redo and syntax shrink can restore historical modes;
insert an explicit `mode-enter` before a tail that needs one particular mode.
Diagnostics identify the buffer type, named mode, key and failing step. A bad
binding is rejected independently. Invalid graph changes restore the preset
graph while retaining valid key edits. Read-only buffers, terminal state and
unavailable language services remain runtime refusals and stop the program,
unless the step sets `continue-on-failure: true`.

Action names are the hyphenated names in the
[reference](actions-reference.md#bindable-action-reference). An action does not need a default key
to be bindable. Any action or colon command can also be named the way the
command palette names it, such as `theme` for `open-theme-settings` or `help`
for `show-help`.

Not everything is bindable: internal transitions, retired grammar commands,
unsupported actions, and list-only actions are excluded.

A complete example:

```yaml
keys:
  leader: Ctrl-x
  rebind:
    Space g: Leader G
  bind:
    normal:
      X: extend-line-above
      Alt-x: select-line-up
      F6: [select-all, yank]
      F7: { action: pipe, arg: sort }
      F8: null
    select:
      X: extend-line-above
    insert:
      Ctrl-s: save
```

**Modes are independent.** A binding in `normal` does nothing in `select`, and
`insert` and `replace` do not inherit from each other. Repeat a binding in
each mode where you want it.

**Arguments** use the command palette's own parsing rules.

- A structured value can also appear inside a list.
- Commands with a required argument must be given one.
- Actions do not gain new arguments by being bindable.

### Key binding recipes

**Yank the whole buffer:**

```yaml
keys:
  bind:
    normal:
      F6: [select-all, yank]
```

`yank` leaves the selection and mode alone, so the buffer stays selected
afterwards. The default `y` program adds `selection-collapse` and `mode-enter
normal`; terminal `y` omits the collapse. The former bundled
`yank-collapse-normal-mode` and `yank-line-collapse-normal-mode` actions now
report their replacement programs.

**Sort the selected lines:**

```yaml
keys:
  bind:
    normal:
      Alt-s: { action: pipe, arg: sort }
    select:
      Alt-s: { action: pipe, arg: sort }
```

**Switch to a particular theme** (`theme` is the palette name of
`open-theme-settings`):

```yaml
keys:
  bind:
    normal:
      F10: { action: theme, arg: mocha }
```

**Open a file:**

```yaml
keys:
  bind:
    normal:
      F11: { action: open, arg: README.md }
```

**Select a line and start typing at its end:**

```yaml
keys:
  bind:
    normal:
      Alt-a: [select-line, insert-line-end]
```

**Stop a key from doing anything** (here `J`, which joins lines by default).
Remove it in each mode where it is bound:

```yaml
keys:
  bind:
    normal:
      J: null
    select:
      J: null
```

**Open the action list with `F2`** (`help` is the palette name of
`show-help`):

```yaml
keys:
  bind:
    normal:
      F2: { action: help, arg: key-actions }
```

### Without the built-in keys

Everything above changes Runyte's own keyboard: keys you do not mention keep
their built-in meaning. Set `keys.defaults: false` to start from an empty one
instead, so the only keys that do anything are the ones `bind` assigns:

```yaml
keys:
  defaults: false
  bind:
    normal:
      ":": open-command-palette
      i: [{action: mode-enter, arg: insert}, selection-collapse-start]
      h: move-left
      l: move-right
    select:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
    insert:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
      Enter: insert-newline
      Backspace: delete-char-backward
    replace:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
```

- **What goes:** every built-in key in Normal, Select, Insert, and Replace
  modes that `bind` could assign. That includes the whole leader and window
  menus. It also includes keys that only show a message about a command Runyte
  does differently or doesn't have yet. That includes Insert mode's editing
  keys. Printable characters still type, but `Enter`, `Backspace`, `Delete`,
  `Tab`, the arrows, `Home`, `End`, and the page keys do nothing until `bind`
  assigns them.
- **What stays:** specialized buffer, list and terminal defaults are retained;
  replace them through their named `keys.bind` maps. A specialized buffer
  type keeps the shared keys it inherits as well: a directory listing, a Git
  page or help still moves, opens the command palette and has the leader and
  window menus. What `bind` assigns in a shared table such as `modal-keys`
  replaces those keys there too, with the keys it begins, and a `null` removes
  the exact key, as with the built-in keys on. To change a key for one buffer
  type only, bind it in that buffer type's mode, such as `keys.bind.directory`.
  Markdown inherits Normal, so it follows what `bind` assigns there. Separate prompt/UI-owner
  controls stay too. Structural context-menu and count input remain reserved.
  Unclaimed terminal input continues to reach the child.
- **Two exits stay too, unless `bind` reassigns them.** `Ctrl-\` (`Ctrl-4` on
  legacy terminals) still returns to Normal mode. Inside a terminal, `Esc`
  belongs to the program, and `Ctrl-\` is the only way out of its input. With
  `editor.fast_pane_keys` on, `Ctrl-h`, `Ctrl-j`, `Ctrl-k`, and `Ctrl-l` keep
  moving between panes.
- **`rebind` is ignored**, with a message for each entry, since there is no
  built-in binding left to move. `leader` and `window` still set what `Leader`
  and `Window` mean in `bind`, and may be keys that only a built-in binding
  used.
- **A way out is required.** The text buffer type's declared Normal-role mode
  must reach `open-command-palette`. Each other declared editing role needs
  an exit program whose every reachable branch ends by entering that Normal
  role, using its role alias or named mode. Omitted roles need no exit.
  `Ctrl-\` supplies an exit unless reassigned. If an exit is missing, Runyte
  reports it and keeps the built-in keys underneath your `bind`.

`:write-config` keeps `defaults: false` and writes only your own keys, without
the commented built-in examples, since none are underneath.

### How bindings are resolved

- **After remapping.** `keys.bind` sees the keyboard as `keys.rebind` and the
  prefixes left it. Left sides are final key sequences, and `Leader` and
  `Window` expand to the configured prefixes.
- **Exact replacement.** Assigning a key replaces its effective binding in
  that named mode. Lookup follows one inheritance chain; buffer types choose
  modes through their role maps.
- **No actions on prefixes.** Assigning an action to a prefix that still has
  keys under it is an error.
- **Reserved keys.** In Normal and Select, a leading `1`–`9` is still a count
  and `Tab` still opens context actions. `Escape` and `Backspace` cannot appear
  inside a sequence. Named prefixes and `keys.rebind` must respect these
  reservations too. Unreachable remappings are rejected and keep their
  working defaults.
- **Input ownership.** Prompts, lists and native confirmations retain their
  separate input owners. Terminal input uses its named mode before passing
  unclaimed keys to the child.

### Action sequences

A list runs its actions directly, one after another. It never types keys or
triggers other bindings.

**Selection and mode steps.** `select-all`, `selection-collapse`, `toggle-case`
and `replace-char` preserve the current mode. Their default keys (`%`, `;`,
`~` and `r`) include a separate mode step, so the keys behave as
before. `fit-selection-for-normal-mode` fits the selection without changing
mode: it collapses ranges and applies the existing Insert-exit caret rules.
Escape runs that action followed by a Normal `mode-enter` step. The removed bundled mode actions are replaced by the programs below. The default `v` key toggles
through a conditional: from Select it collapses and enters Normal;
otherwise it enters Select. Half-open mouse and syntax selections convert to
inclusive endpoints before collapse, so the resulting caret may be one
character before the old endpoint. On native media, leaving Select retains the
media selection for copying and does not move the hidden document caret.

The default macro-recording key also uses a conditional.
`macro-record-default` starts recording and refuses an existing recording;
`Space m m` stops any active recording, or starts the default one.
Directory-tree `h`/Left, `l`/Right, Enter, `v` and `s` use tree conditions with
`directory-tree-collapse`, `directory-tree-select-parent`,
`directory-tree-expand`, `directory-tree-select-first-child` and file-opening
actions. The old `directory-tree-left` and `directory-tree-right` names report
migration advice. Directory file-opening actions no longer toggle directories.

Image and PDF panes have the conditions `media-at-fit` and
`media-has-selection`, and the actions `media-selection-clear` and
`media-leave`. `media-leave` shows a PDF's page buffer, or opens the directory
holding an image, so a step after it has to work in both places. In the page
buffer, it opens the directory holding the PDF. The default Escape and `q` are
programs that do what the single action `media-back` does. This key leaves a
fitted page without clearing its selection first:

```yaml
keys:
  bind:
    media:
      F6: {if: media-at-fit, then: [media-leave], else: [media-fit]}
```

While a persistent session has no desktop window attached, its media panes
count as fitted and unselected.

Conditional and pure mode steps use the public syntax described above and can
be copied as configuration. `defaults: false` removes their default keys.

**Supplied operands and prompts.** `arg` is a string, with a 4096-byte limit.
The supported key-program arguments are:

| Actions | Argument |
| --- | --- |
| `find-next-char`, `find-previous-char`, `find-till-next-char`, `find-till-previous-char`, `replace-char`, `surround-add`, `surround-delete`, `register-select`, `macro-record`, `macro-replay` | Exactly one Unicode scalar, not a key spelling |
| `surround-replace` | Exactly two Unicode scalars: the old delimiter, then the new delimiter |
| `search`, `search-regex` | Nonempty document search pattern; a successful search enters Select |
| `search-cursor-forward`, `search-cursor-backward` | Regular expression; moves each caret to the next match start and preserves its editing mode |
| `terminal-search`, `terminal-search-regex` | Nonempty terminal review pattern; preserves the mode and document query |
| `directory-tree-search` | Nonempty regular expression over visible tree entries |
| `selections-keep-matching`, `selections-remove-matching` | Nonempty regular expression |
| `join-selections` | Literal delimiter; an empty string joins directly |
| `insert-text` | Nonempty literal text at every caret, including newlines and tabs |
| `search-workspace`, `search-workspace-regex` | Nonempty pattern; remains last-only because the search runs in the background |

**Steps after a prompt.** A list waits while one of these actions has its prompt
open, and goes on once the prompt is accepted, with the typed text as that
action's argument:

- `search`, `search-regex`
- `search-cursor-forward`, `search-cursor-backward`
- `selections-keep-matching`, `selections-remove-matching`
- `join-selections`
- `terminal-search`, `terminal-search-regex`
- `directory-tree-search`

```yaml
keys:
  bind:
    normal:
      # Type a pattern, then delete every match.
      F6: [search, cut-selection, {action: mode-enter, arg: normal}]
```

The remaining steps run in the mode the prompt was opened from, or in Select
after a `search` or `search-regex` that found something. Counts, register
prefixes and step options survive the prompt, and so does the undo group. `.`
and recorded macros type the same text again. An
[`after-each`](#submodes-and-completion-programs) program runs once the prompt
is accepted.

Cancelling the prompt ends the list: steps that already ran stay applied, the
rest and any `after-each` program do not run, and a pending count or register is
dropped. The same happens when the prompt is accepted with an invalid or
unmatched pattern, or after its pane, buffer, text or selection has changed, or
after a buffer the list had already edited was saved, and when the key bindings
are reloaded. `continue-on-failure: true` on the prompting
step lets the list go on after a pattern that finds nothing, but not after a
cancelled prompt. A paused list survives detaching from a persistent session.

A cursor search that finds nothing or does not move, and a join that joins
nothing, run no `after-each` program. A cursor search's prompt applies the motion
on acceptance; it does not preview selection changes while typing.

A binding with only one of these actions, in a mode without an `after-each`
program, has nothing left to run. Its prompt behaves as it does in the default
bindings: accepting `selections-keep-matching`, for instance, returns to Normal,
and `.` does not repeat it.

`insert-text` preserves the document's selected text: it inserts at each range's
head, then leaves a caret after the insertion. It works in every editing role
without changing modes, automatic indentation or pairing. Use an explicit
`delete-selection` or `delete-selection-for-change` step first for replacement.
All insertions form one transaction under the program's undo checkpoint;
read-only buffers refuse the edit. Empty strings are rejected at load.

Existing palette arguments remain available. Omitting an optional argument keeps
the interactive operand or prompt. Supplied arguments do not answer confirmations
or multi-step prompts.
An invalid pattern or a search with no matches stops the remaining steps.

```yaml
keys:
  bind:
    normal:
      F6: [{action: find-next-char, arg: ":"}, move-right]
      F7: [{action: search-regex, arg: "TODO|FIXME"}, yank]
      F8: [{action: surround-replace, arg: '(]'}, yank]
```

**Order.** Continuation follows each action's effects, including effects in
specialized buffer types. Selection, text, mode, presentation, pane and other synchronous
effects can continue. A character operand pauses the list; after it arrives,
the next step runs. Escape cancels the remaining steps.

Background effects must end the list, and so must prompts other than the ones
[listed above](#action-sequences): pickers, confirmations, the command palette,
workspace search, and the Git, rename, settings and file prompts. A supplied
argument that replaces a prompt removes that prompt requirement, but does not
remove background work. For example, `{ action: terminal-rename, arg: build }` can continue;
`file-picker-path` still starts a scan and `pipe` still starts a worker, even
with arguments. Plugin commands and queued macro replay must be last. The `goto-word` label
chooser also owns input and remains last-only.

Previously rejected lists such as `[{action: mode-enter, arg: insert}, move-right,
{action: mode-enter, arg: normal}]`, `[find-next-char, yank]`, `[surround-replace, yank]`,
`[pane-focus-right, move-left]`, and `[show-help, move-file-end]` are now
accepted. Colon commands with only synchronous effects can also continue.
Mixed-effect actions such as `pane-split-vertical` and `pane-split-horizontal` remain
last-only because their path-taking forms can prompt or start background work.
Each step must be admitted in every mode that can reach it. Use explicit
`mode-enter` steps to establish the mode required by later actions.

Nothing resumes a list after any other prompt, a confirmation, or a background
operation. If an earlier step opens a list or popup, a subsequent character-operand action
is unavailable while that surface owns input; the program stops without leaving
a pending operand behind.

**Failure.** An error or unavailable action stops the list. So does
`search-next` or `search-previous` finding no match, so the actions after it
never run against a selection the search did not choose. Mode-preserving word,
delimiter, syntax-object and syntax-relation actions likewise stop any configured
list when they produce no selection. For example, `[select-inside-parentheses,
move-right]` leaves the cursor in place when no enclosing pair exists.

- Actions that already ran stay applied.
- A list is not rolled back. A saved file stays saved.

**Counts.** Every binding follows the same rule: a count goes to the first
action whose descriptor accepts one; later actions run once. If no action
accepts a count, the count is dropped silently and the binding runs. This
applies to built-in and configured bindings, including single actions,
parameterized actions, colon commands and plugin commands. For example, `3`
before `[yank, move-right, move-right]` yanks once and moves right four times.
During macro replay, an accepted repetition count in a multi-action binding
is subject to the existing 128-repetition atomic limit; exceeding that limit
stops replay before any step runs. Dropped counts consume no repetition work.
Singleton counted commands retain their cooperative replay scheduling.

Paste actions interpret a count as N copies in one transaction, deciding once
whether each range is replaced or receives an insertion. The existing
`p`, `P`, `Space c p` and `Space c P` actions still enter Normal after
successful document paste. A counted paste selects the entire replacement.
For example, Select mode on `a` in `abc`, register `x`, and `3p` produces
`xxxbc` with `xxx` selected. Earlier versions left a caret after repeated
invocations; longer registers could repeatedly replace the same range instead
of inserting all copies. Expanded paste payloads are limited to 64 MiB across
all selections (1 MiB for terminal input).

Removed action names report their replacements: `yank-delete-selection`
and `yank-change-selection` become
`cut-selection` and `cut-selection-for-change` followed by Normal or Insert.
`change-selection` becomes `delete-selection-for-change` followed by Insert.
Both no-yank delete actions preserve mode: `delete-selection` clamps the caret
and honors transient whole rows; `delete-selection-for-change` preserves the
insertion seam and deletes operative spans. Neither writes a register.
`set-search-from-selection` is now `search-set-from-selection`.
`search-selection` becomes query setup, `search-select-all-matches`, and pure
Select entry with `{action: mode-enter, arg: select}`. These programs use the
public binding format. The additive
`search-extend-next`/`search-extend-previous` actions preserve mode;
the default `n` and `N` bindings add a Select entry after `search-next` or
`search-previous` in documents. Extension retains existing ranges and makes the added
match primary, wrapping through the query's matches.

Word and delimiter objects, syntax objects, expansion and relation selections, flipping a
selection, and splitting at line edges preserve the current mode. Their default
keys explicitly enter Select (Normal for line-edge splits). If a selection
command finds no result, its program stops with an informational status; a
counted command that selected successfully before reaching a boundary still
continues to its mode step. These actions retire transient `x`/`X` mode restoration.
Syntax shrink restores the selection, coordinate semantics and mode saved by
expansion. Each expansion records the mode in which it runs; explicit mode
steps do not invalidate that history. In Normal, `2 Space x e` records Normal
for both repetitions before the explicit Select step; the first shrink therefore
returns to Normal. The old bundled repeat recorded Select in its later frames.
Two separate `Space x e` presses still shrink through Select back to Normal.
Paragraph objects preserve mode and set whole-row selection extent. Their
default programs enter temporary Select explicitly.

**Undo.**

- A list of selection-only actions is one selection-history step.
- A binding's text edits form one undo step in each buffer it edits, including
  edits separated by character operands. Cancellation or failure keeps edits
  already made together; later unrelated edits start a separate step.
- A program ending in Insert or Replace keeps its group open for typing until
  that mode is left. For example, `[delete-selection, {action: mode-enter, arg: insert}]` and
  the text typed afterward undo together.
- Explicit `undo`, `redo` and `commit-undo-checkpoint` actions retain their
  history boundaries. A save's whitespace cleanup belongs to the program.
  Separate bindings replayed by a macro
  remain separate steps, while a counted binding remains one step.
  `repeat-last-change` has an outer undo group covering all replayed bindings
  and typing; explicit checkpoints inside that replay also stay in its group.

Paste stays literal, and macros record the physical keys you press, as before.

### Limits and errors

Mode-entry role targets are checked against every buffer type that can reach
the binding. A missing role reports the buffer type, mode, key and role, and
restores the preset role graph. Remove or replace inherited bindings that enter
a role before omitting that role. Effective overrides and exact removals apply
before this check; both conditional branches are checked.

| Limit | Value |
| --- | --- |
| Assignments in `keys.bind`, across all files | 65,536 |
| Keys per sequence | 8 |
| Actions per binding | 16 |
| Argument length | 4,096 bytes; `insert-text` permits LF, CR and tab, other arguments forbid controls |
| Conditional nesting | 4 levels |

- An empty list is rejected. Use `null` to remove a binding.
- Problems in `keys` never stop Runyte from starting. Malformed sections,
  unknown fields, bad key spellings, unmatched defaults, overlong sequences,
  and conflicts are reported in a `Key bindings` error notification. The
  affected section or rules are dropped and the built-in behavior stays.
- One bad assignment does not cancel valid remappings. Conflicting
  assignments are rejected whatever their order in the file.
- YAML syntax errors, and invalid settings outside `keys`, still stop startup
  as usual.

**Help and hints follow your bindings.** Help lists complete actions and
arguments. Key hints show the same descriptions, shortened to fit. A key you
removed or overwrote is no longer advertised. Teaching text shows another
binding for the action, or says it is unbound.

### Discovering actions and bindings

`Space h` is the Help prefix: `Space h k` runs `:describe-key`, and `Space h a`
runs `:browse-actions`; `Space h m` runs `:describe-mode`. `Space ?` still opens contextual help. The companion
`:copy-key-binding` command has no default key.
Describe key captures a sequence in the current buffer type and mode without running
it. Escape cancels. The result reports the accepted configuration source and
line when available, action steps, and YAML that the current compiler accepts.
Runtime plugin bindings use their plugin configuration instead. The copy command
copies the most recently inspected copyable binding.

The action browser opens a searchable picker. Enter inspects an action; Tab
filters to the current buffer type and mode. Details distinguish plain effective keys
from membership in composed bindings, and show descriptor contracts and runtime
capability gates. Document state and action-specific guards can still prevent an
action from running.

`:keymap-export [path]` writes the effective bindings, descriptions, mode graph,
configured macros, and UI/pointer overrides as a YAML configuration fragment. It has no default
key. Without a path it writes `keymap.yaml` beside the per-user configuration
file, like `:write-config`; relative paths use the working directory. Existing
files are never replaced. Choose another path to export again.

Load the fragment on top of the same preset, platform and fast-pane-key setting.
It contains root `modes`, `buffer-types` and `keys` sections: merge those sections
into your configuration, or use the fragment as a configuration file. Remappings
are resolved to explicit keys and exact removals. Export, load and export again
produces identical YAML and executable bindings. Planned/unsupported bindings,
representative targets and alias teaching metadata are omitted. Bindings of
lists and merge reviews are included; one left as the preset has it still counts
as the preset's when loaded. Structural UI-owned bindings remain supplied by the
preset; plugin registrations and bindings remain in `plugins[].bindings`.
The export refuses a result above 65,536 assignments before writing a file.
Generated descriptions use canonical action names and arguments, escape control
characters, and are limited to 1024 UTF-8 bytes; explicit descriptions are
preserved.

Do not load an export made by a later release into 0.5.0. It reports an error for
each binding of a list, a merge review or a table they inherit from, such as
`common`, and leaves it out.

### Configured macros

Macros replay keys through the live keymap, starting in the current mode and
pane. Define a name under `keys.macros`, then bind it with `{ macro: name }`:

```yaml
keys:
  macros:
    greeting:
      keys: "ihello<Esc>"
      description: Insert a greeting
    next-word: "w"
  bind:
    normal:
      F6: { macro: greeting }
      F7: { macro: next-word }
    insert:
      Ctrl-j: { macro-keys: "<Esc>o" }
```

`{ macro: name }` always refers to a defined name; an unknown name is an error.
Use `{ macro-keys: "keys" }` for an inline recording. Macro bindings work in
all modes and buffer types that execute programs, including terminal Insert,
where ordinary replayed keys reach the child process. Lists and merge reviews
cannot run them. A macro cannot be a program step, though a program may end
with the existing `macro-replay` action to replay a recorded register.

Plain characters are keys. Angle brackets name special keys: `<Esc>`, `<Enter>`,
`<Space>`, `<lt>` for `<`, and `<gt>` for `>`. Modifier forms accept short
`C-`, `A-`, `S-`, `D-` or the ordinary `Ctrl-`, `Alt-`, `Shift-`, `Super-`
spellings, for example `<C-w>` and `<Shift-Left>`. Write shifted characters
literally, rather than `<S-a>`. Control characters must use named key spellings.

A file `macros.d/greeting.yaml` beside the configuration defines `greeting`:

```yaml
keys: "ihello<Esc>"
description: Insert a greeting
```

Definitions may be repeated only when their parsed keys and descriptions are
identical. A conflict rejects that name and its referencing bindings, with both
sources in the diagnostics. Other valid names remain available. Configuration
reload rereads these files. Names use 1–128 ASCII letters, digits, dots, hyphens
or underscores and cannot begin with a dot. Limits are 256 named macros,
10,000 keys per macro, 1,024 UTF-8 bytes per control-free description, and
256 files of at most 1 MiB each in `macros.d`.

Counts repeat a macro, and the invoking register prefix does not leak into its
keys or the next binding. Replay shares recorded macros' recursion, nesting,
work and cancellation limits. `:keymap-export` includes every effective named
macro under `keys.macros`, plus named and inline macro bindings. Its identical
definitions can be loaded beside the same `macros.d` directory.

Save the last completed recording with `:macro-save <name>`, or choose a
recorded register with `:macro-save <name> @<register>`. Spell the space register
as `@<Space>` and a less-than sign as `@<lt>`. The command writes
`macros.d/<name>.yaml` beside the loaded configuration (or the default
configuration when none is loaded), and refuses to overwrite an existing file.
Run `:config-reload` afterward to make the saved definition available. Saving
does not add a binding; assign one with `{ macro: name }`.

Only recordings represented exactly by compact key notation can be saved.
Mouse events, literal text/paste events, empty recordings, unfinished recordings
and keys that cannot round-trip are refused with a reason.

Copy a configured definition with `:copy-macro <name>`. Unknown names are
errors. Copy a recording with `:copy-macro @<register> [name]`, or use
`:copy-macro` without arguments for the last completed recording. The clipboard
receives a complete `keys.macros` YAML entry, preserving keys and description.
Recorded entries default to `macro-<register>`; registers unsuitable for a
portable name use `macro-u<hex-codepoint>` (for example `macro-u0040` for
the default `@` register). An explicit name overrides this default.

`Space m l` and `:help macros` open the same list of recorded and configured
macros. Each entry shows compact keys, description and source; unrepresentable
recordings show the refusal reason. Enter replays the selected macro. The list's
actions menu offers YAML copy, and recorded entries also offer save with an
editable name in the command palette. Contextual help continues to show macro
bindings in its normal key table.

### Sharing binding tables

`use-bindings` reuses a table without inheriting its mode properties or the
rest of its ancestry. For example:

```yaml
modes:
  motions: {}
  normal: {use-bindings: [motions]}
  operator: {use-bindings: [motions], motions: extend}
keys:
  bind:
    motions: {h: move-left, l: move-right}
```

Lookup checks a mode's own bindings, then its imports in list order, then its
parent using the same rule. The first occurrence of a table wins. Imports
include direct entries and exact removals; they do not recursively import
other tables, mode properties or compiler-retained defaults for unrelated
buffer types. An empty list adds no imports at that node. Import names must
exist; reciprocal imports are finite because they do not expand recursively.

### Replacing a menu in one mode

A binding in a child mode replaces inherited bindings with that key prefix.
For example, `keys.bind.insert: {Ctrl-w: delete-word-backward}` makes Insert
`Ctrl-w` delete a word, while Normal and Select keep the window menu. The
separate terminal input mode retains its window menu too. A leaf and longer
bindings with that prefix in the same table remain a configuration error.
`keys.window` remaps window menu prefixes; it does not move a bare `Ctrl-w`
command authored for a mode.

<!-- navigation -->
[Contents](README.md) · [Previous: Configuration](configuration.md) · [Next: The Vim-style preset](vim-preset.md)
