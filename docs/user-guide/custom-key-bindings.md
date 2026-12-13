## Custom key bindings

You can change almost any key in Runyte. Key bindings live in the `keys`
section of the [configuration file](configuration.md#where-the-configuration-lives),
or in files of their own in
[`keybinds.d/`](configuration.md#themes-and-key-bindings-in-their-own-files)
beside it. The settings page never writes them, so this is the one part of the
configuration you edit by hand. After editing, run `:config-reload`.

Upgrading a configuration from 0.4? See [Migrating to 0.5](migrating-to-0.5.md).

### Quick examples

#### Open the Finder with `Ctrl-p`

```yaml
keys:
  bind:
    normal:
      Ctrl-p: open-file-picker
```

`open-file-picker` is an **action** - one thing Runyte can do, with a name.
Every key runs one or more actions. Select mode inherits Normal's keys, so
`Ctrl-p` works there too.

#### Run several actions from one key

This copies the whole buffer to the system clipboard:

```yaml
keys:
  bind:
    normal:
      F6: [select-all, clipboard-yank]
```

The actions run in order. Neither of them changes the selection afterwards,
so the whole buffer stays selected. You can add a description, which help and
key hints show:

```yaml
keys:
  bind:
    normal:
      F6:
        steps: [select-all, clipboard-yank]
        description: Copy the whole buffer to the clipboard
```

#### Make a key do nothing

Here `J`, which joins lines by default:

```yaml
keys:
  bind:
    normal:
      J: null
```

#### Move a built-in key or menu

Here the Git menu moves from `Space g` to `Space G`, and the leader from
`Space` to `Ctrl-x`:

```yaml
keys:
  leader: Ctrl-x # Space f becomes Ctrl-x f, and so on
  rebind:
    Space g: Leader G
```

To check a key after reloading, press `Space h k` and then the key. Runyte
shows what it runs and where that binding came from. If something in `keys`
is wrong, Runyte still starts. It reports the problem in a `Key bindings`
notification and keeps the built-in key.

### How key bindings work

Runyte's keys are built from a few parts. Knowing them makes the rest of this
chapter easy to follow. Here they all are in one configuration, and each part
is explained below it:

```yaml
keys:
  preset: runyte                       # the preset: the keys you start from
  bind:                                # your own keys, one table per mode
    normal:                            # keys for Normal mode
      Ctrl-p: open-file-picker         # an action
      F6: [select-all, clipboard-yank] # a program: actions run in order
      F7: { macro-keys: "xd" }         # a macro: keys replayed as if typed
      F8: { action: mode-enter, arg: delete-pending } # enter a submode
    select:                            # Select inherits Normal's keys...
      F6: clipboard-yank               # ...unless it binds the key itself
    modal-keys:                        # a shared table: Normal and Select
      F9: open-navigator               # in almost every buffer type
    directory:                         # a directory listing, a buffer type
      F10: directory-toggle-hidden-files # with a mode of its own
    delete-pending:                    # keys for the submode declared below
      d: select-line
modes:                                 # modes you declare, beside keys
  delete-pending:                      # a submode: "delete what?"
    inherits: normal                   # keys it lacks come from Normal
    display-name: DEL                  # shown in the status line
    after-each: [cut-selection, { action: mode-enter, arg: normal }]
```

With this configuration, `F7` presses `x` and `d` for you, so it deletes the
line. `F8` asks "delete what?", and the next key answers: `w` deletes a word,
`d` the line, and `Esc` nothing.

An **action** is one operation with a name, such as `move-word-forward`,
`yank` or `save`. The [Bindable action
reference](actions-reference.md#bindable-action-reference) lists every action
you can use in your own bindings, and `:help key-actions` shows the same list
inside the editor. An action doesn't need a default key to be bound.

A **program** is what a key runs when it is more than one action: a short
list of steps, like `[select-all, clipboard-yank]` above. Steps can take an
argument, a count or a register, and a program can branch on a condition.

A **macro** is a sequence of keys replayed as if you typed them. Use a macro
when you want "press these keys", and a program when you want "run these
actions".

A **mode** is the input state you are in: Normal, Select, Insert or Replace.
Each mode has its own table of keys, `keys.bind.<mode>`, and modes inherit
keys from each other. Select inherits Normal, so a key bound in `normal` also
works in Select unless Select binds that key itself.

Three shared tables sit above the modes. `common` holds keys for every mode,
`modal-keys` for Normal and Select in almost every buffer type, and `insert-keys` for
Insert, Replace and terminal input. A fourth, `git-browser-keys`, holds keys for
[the Git lists](#keys-for-all-the-git-lists).

A **submode** is a mode you enter for a moment, such as `delete-pending`
above. Runyte remembers where you came from, and `Esc` takes you back. Its
`after-each` program runs after each key binding that finishes in it, and here
it deletes what that binding selected and returns to Normal. See [Submodes and completion
programs](#submodes-and-completion-programs).

A **buffer type** is the kind of content a pane shows: text, terminal,
directory, directory tree, an image, a Git list, settings and so on. Each
buffer type picks the modes it uses. Text uses `normal`, but a directory
listing uses `directory`, which inherits `modal-keys` and not `normal`. That's
why a key bound in `normal` works in text and Markdown but not in a directory
listing. Use `modal-keys` to reach both.

A **preset** is the complete set of modes and keys you start from: `runyte`
(the default) or `vim`, the [Vim-style preset](vim-preset.md). Your own
bindings go on top of it.

`Space h m` shows the mode you are in, the modes it inherits from, and where
each of its settings comes from.

### The keys section

Everything about keys lives under `keys`, except the declarations of modes and
buffer types, which sit beside it at the top of the file. A configuration that
uses each part once looks like this:

```yaml
keys:
  preset: runyte             # start from Runyte's keys
  leader: Space              # the leader prefix, Space by default
  window: Ctrl-w             # the window prefix, Ctrl-w by default
  rebind:                    # move a built-in key: the Git menu to Space G
    Space g: Leader G
  bind:                      # your own keys, one table per mode
    normal:
      F6: [select-all, clipboard-yank]
      J: null                # J no longer joins lines
    insert:
      Ctrl-s: save
  macros:                    # keys to replay, bound with { macro: name }
    greeting: "ihello<Esc>"
  pointer:                   # mouse gestures
    pane-move: [Ctrl-Alt-LeftDrag]
  ui:                        # keys in prompts, menus and popups
    completion:
      next: [Ctrl-j]
modes:                       # declare a mode of your own
  writing:
    inherits: markdown       # Markdown's Normal keys, and more
    display-name: WRT
buffer-types:                # Markdown starts in it
  markdown: writing
```

Only write the parts you change. A configuration with only `keys.bind` is
fine, and so is one with no `keys` at all.

| Key | What it does |
| --- | --- |
| `keys.preset` | The preset to start from: `runyte` (the default), `vim`, the name of [one of your own](custom-key-bindings.md#presets-of-your-own), or `null` for none. See [Without the built-in keys](custom-key-bindings.md#without-the-built-in-keys). |
| `keys.leader` | Replaces `Space` as the leader prefix. |
| `keys.window` | Replaces `Ctrl-w` as the window prefix. |
| `keys.rebind` | Moves keys Runyte already ships to other keys. |
| `keys.bind` | Assigns actions to keys, per mode. Also removes keys. |
| `keys.macros` | Named macros. See [Configured macros](#configured-macros). |
| `keys.pointer` | Mouse gestures. See [Mouse gestures](#mouse-gestures). |
| `keys.ui` | Keys in prompts, menus, popups and confirmations. See [Prompts, menus and other controls](#prompts-menus-and-other-controls). |
| `modes` | Declares modes: what they inherit and how they behave. |
| `buffer-types` | Which modes each buffer type uses. |

An unknown preset name is reported, and Runyte uses `runyte`. `vim` puts the
Vim-style modes and keys under your own `modes`, `buffer-types` and
`keys.bind`, so what you write refines it.

Plugin commands are bound separately, with `plugins[].bindings` in the
[plugin guide](../plugins.md).

### Changing the leader and window keys

```yaml
keys:
  leader: Ctrl-x
  window: Ctrl-a
```

Each takes exactly one key. `window` cannot be a plain character, not even
`Space`, because it also works in Insert, Replace and terminal input, where a
plain character would become impossible to type.

A new window prefix moves the whole window menu in Normal, Insert and
terminal input. The old `Ctrl-w` then goes to programs in terminals, and the
new key no longer does. `Ctrl-a`, for example, is tmux's usual prefix and the
shell's beginning-of-line.

A new leader also becomes the key that closes lists, choice popups, action
menus, ordinary confirmations and an empty picker. A bare `Space` is then
ordinary input there. Confirmations that ask you to type exact text, such as a
branch name or a path, still treat every printable key as text, the leader
included.

### Moving default bindings

`keys.rebind` moves a built-in key sequence (left) to a new one (right):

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

| Side | What it accepts |
| --- | --- |
| Left | A default spelling only: a binding, alias, or prefix Runyte ships. Write `Space` and `Ctrl-w`, never `Leader` or `Window`. |
| Right | Any key sequence. `Leader` and `Window` mean the configured prefixes. Literal `Space` and `Ctrl-w` mean those physical keys. |

All rules apply at once, so their order doesn't matter. The longest matching
left side wins. Above, `Space g d` becomes `Ctrl-x G d`, while `Space g l`
becomes `Ctrl-x G q`.

`rebind` cannot remove a key, bind an action that has no default key, or move
most single-key editing keys. Use `keys.bind` for those.

### Binding actions

`keys.bind` has a table for each mode, including modes you declare. A key can
be bound to:

| Value | Meaning | Example |
| --- | --- | --- |
| action name | Run one action. | `X: extend-line-above` |
| list | Run several actions in order. | `F6: [select-all, clipboard-yank]` |
| `{ action, arg }` | Run a command with an argument. | `F7: { action: pipe, arg: sort }` |
| `null` | Remove the binding in this mode. | `F8: null` |

Three more forms are described further on. `{ steps: [...], description: ... }`
adds a description, `if`/`then`/`else` [branches](#mode-entry-and-conditional-programs),
and `{ macro: name }` or `{ macro-keys: "..." }` [replays keys](#configured-macros).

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
    insert:
      Ctrl-s: save
```

Action names are the hyphenated names in the
[reference](actions-reference.md#bindable-action-reference). Colon commands
work too, and any action can also be named the way the command palette names
it, such as `theme` for `open-theme-settings` or `help` for `show-help`.
Internal transitions, retired commands, unsupported actions and list-only
actions can't be bound.

Arguments follow the command palette's own rules. `arg` must be a string, so
quote numbers and `true`/`false`. A command with a required argument must be
given one, and an action doesn't gain new arguments by being bindable. The
mapping form also works without an argument, as `{ action: yank }`. Unknown
fields, `arg: null` and the `{ name: arg }` shorthand are rejected, and so is
the old `{ command: pipe, argument: sort }` form.

### Key binding recipes

#### Sort the selected lines

```yaml
keys:
  bind:
    normal:
      Alt-s: { action: pipe, arg: sort }
```

#### Switch to a particular theme

`theme` is the palette name of `open-theme-settings`:

```yaml
keys:
  bind:
    normal:
      F10: { action: theme, arg: mocha }
```

#### Open a file

```yaml
keys:
  bind:
    normal:
      F11: { action: open, arg: README.md }
```

#### Select a line and start typing at its end

```yaml
keys:
  bind:
    normal:
      Alt-a: [select-line, insert-line-end]
```

#### Open the action list with `F2`

`help` is the palette name of `show-help`:

```yaml
keys:
  bind:
    normal:
      F2: { action: help, arg: key-actions }
```

#### Open the Navigator with `F9` everywhere, terminals included

```yaml
keys:
  bind:
    modal-keys:
      F9: open-navigator
    insert-keys:
      F9: open-navigator
```

`modal-keys` covers Normal and Select in almost every buffer type, such as directory
listings and Git pages as well as text. `insert-keys` covers Insert, Replace
and terminal input. The preset binds `open-navigator` in both tables already,
as `Space n` and `Ctrl-w n`.

#### Copy and keep the selection

`yank` leaves the selection and the mode alone. The default `y` runs `yank`,
then `selection-collapse`, then a step back to Normal mode (terminal `y`
leaves out the collapse). To copy and keep the selection, bind `yank` on its
own:

```yaml
keys:
  bind:
    normal:
      F7: yank
```

### Named modes and buffer types

Every key lives in one mode's table, `keys.bind.<mode>`. When you press a key,
Runyte looks in the active mode's table first. If the key isn't there, it
looks in the mode that one `inherits`, and so on up the chain. It runs the
first binding it finds. There is no separate global table on top. Writing a
table for a mode name declares that mode, even if the table is empty.

The Runyte preset has three shared tables meant for your own keys:

| Table | Reaches |
| --- | --- |
| `common` | Every editing mode and every buffer type, Insert and Replace included. An action here must make sense in all of them. |
| `modal-keys` | Normal and Select in every buffer type except the Git merge review pages. Use it for keys that should work wherever you are not typing. |
| `insert-keys` | Insert and Replace, terminal input included. |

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

`git-browser-keys` is one more, in both presets, for
[the Git lists](#keys-for-all-the-git-lists).

They are ordinary modes. A child can override or remove their keys, and a mode
you declare gets their keys only if it inherits from them. Use a narrower
mode when an action doesn't make sense everywhere. `insert-newline`, for
example, belongs in a text Insert mode, not in `common` or terminal input.

#### Your own modes

Declare a mode under `modes`, and give it to a buffer type under
`buffer-types`:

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

A `buffer-types` entry maps the four editing **roles** (`normal`, `select`,
`insert` and `replace`) to modes. The `normal` role is the mode the buffer
type starts in. The short form `markdown: writing` sets only the `normal` role
and uses the shared `select`, `insert` and `replace` modes. A full mapping
lists exactly the roles the buffer type has. It replaces the preset's whole
mapping for that buffer type, so list every role you need. A key that tries
to enter a role the buffer type doesn't have stops there.

`unbound-keys` decides what happens to a key no binding claims. `report` (the
default) says the key isn't bound, `pass-to-buffer` types it, as Insert does,
and `overwrite` types over the text, as Replace does.

#### How null and inheritance combine

`null` hides that exact key for this mode and every mode below it. It does not
bring back the parent's binding, and it doesn't remove longer sequences that
start with the same key. Binding a key in a child replaces the inherited key
and its longer sequences too.

Each mode has one parent. Cycles, unknown parents and unknown role targets are
rejected. You can have up to 256 modes and 64 levels of inheritance. Mode
names are up to 64 ASCII letters, digits, hyphens or underscores.

A role's mode doesn't have to inherit `modal-keys`. The text buffer type's
Normal mode must still reach `open-command-palette`, so you can always fix
your configuration from inside Runyte. If it can't, your mode changes are
rejected and the preset's modes stay.

#### Merging and reloading

Your mode declarations merge with the preset one setting at a time. A
`buffer-types` mapping is different. It replaces that buffer type's whole
mapping.

On reload, Runyte stays in a submode only while its role is unchanged.
Otherwise it goes to the buffer type's mode for that role, or to Normal if
the buffer type lacks the role.

A shared table can hold an action that only some of the modes below it can
run. Runyte checks that the action is available before it runs.

`list` and `session-manager` are tables for lists, not editing modes. They
can't be a buffer type's role or an editing mode's parent.

#### The preset's modes

In the preset, `normal` inherits `modal-keys`, and `select` inherits `normal`.
Markdown inherits `normal`. Other buffer types, such as `directory`,
`terminal` and the Git pages, have their own modes. So `keys.bind.markdown`
changes Markdown's Normal and its Select, while `keys.bind.markdown-select`
changes only Select.

#### Keys for all the Git lists

`git-browser-keys` is one place for keys that should work in every Git list:

```yaml
keys:
  bind:
    git-browser-keys:
      Alt-j: move-down
      Alt-k: move-up
    git-log:
      Alt-j: git-log-next-page # only in the log
```

It reaches Normal and Select (Visual in the Vim preset) in `git-status`,
`git-branches`, `git-worktrees`, `git-log`, `git-network`, `git-blame`,
`git-stash`, `git-comparison` and `git-conflicts`. Those are the names of the
modes, and the mode for Select adds `-select`, as in `git-log-select`.

It does not reach diffs, commits, files with conflicts, commit messages or a
merge review.

A key that a buffer type has itself wins. `Enter` checks out a branch in the
branch list and opens a commit in the log, and an `Enter` in `git-browser-keys`
changes neither. It works only where there is no other `Enter`, as in the stash
list. To change `Enter` in the log, bind it in `git-log`.

The modes inherit from each other like this:

```text
Runyte    git-log         → git-browser-keys → modal-keys → common
          git-log-select  → git-log → git-browser-keys → …

Vim       git-log         → git-browser-keys → vim-normal → …
          git-log-select  → git-browser-visual → visual → …
                            + git-browser-keys
```

In the Vim preset, Visual does not inherit Normal. `git-browser-visual` takes the
keys of `git-browser-keys` through [`use-bindings`](#sharing-binding-tables), and
nothing else of Normal. So with the Vim preset:

- A key in `git-log` works in Normal only. In Visual the shared key stays, unless
  you bind it in `git-log-select` too.
- An `Enter` in `git-browser-keys` also works in Visual, where the Git lists have
  none of their own.
- A shared key also replaces Visual's own key of that name, such as `y` or `d`.
- `V` and `Ctrl-v` enter `visual-line` and `visual-block`, which all buffer types
  share, so they have neither the keys of one list nor the shared ones.

If your configuration sets `inherits` for one of these modes, as a complete
keymap from an earlier version does, that mode gets the shared keys only if it
inherits `git-browser-keys`. In the Vim preset, a mode for Visual has to inherit
`git-browser-visual` instead.

#### Keys while you type in a terminal

Terminal input uses `keys.bind.terminal-insert`:

```yaml
keys:
  bind:
    terminal-insert:
      F6: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
      Ctrl-4: null
      'Ctrl-\': null
      'F7 h': pane-focus-left
```

Keys you don't bind still go to the program in the terminal. A key you bind
there is taken from the program, along with the sequence it starts.

#### Lists

Result lists use `keys.bind.list`. The session manager uses
`keys.bind.session-manager`, which inherits `list`. List keys are single keys,
and their actions are `list-next`, `list-previous`, `list-page-down`,
`list-page-up`, `list-first`, `list-last`, `list-toggle-preview`,
`list-clear-filter`, `list-close-target`, `list-close`, `list-accept`,
`list-backspace` and `list-open-actions`. Modifiers must match exactly.
Numbered session choices and action menus inside a list keep their own keys.
`keys.ui.list-close` configures the close confirmation.

Prefixes have at most eight keys. Prompts, menus, popups and native controls
are set under [`keys.ui`](#prompts-menus-and-other-controls), not as modes.

### Sharing binding tables

`use-bindings` borrows another mode's table without inheriting its settings or
its parents:

```yaml
modes:
  motions: {}
  normal: {use-bindings: [motions]}
  operator: {use-bindings: [motions], motions: extend}
keys:
  bind:
    motions: {h: move-left, l: move-right}
```

Runyte looks in a mode's own table, then in its borrowed tables in list order,
then in its parent by the same rule. The first match wins. Borrowing takes
only the table's own keys and `null`s. It doesn't take the tables that table
borrows, its mode settings, or built-in keys for other buffer types. An empty
list borrows nothing. Borrowed names must exist, and two modes may borrow from
each other.

### Replacing a menu in one mode

A menu is a key that starts longer sequences, such as `Ctrl-w` for the window
menu or `Space g` for the Git menu. Binding that key to an action in one mode
replaces the whole menu there, and the other modes keep it:

```yaml
keys:
  bind:
    insert:
      Ctrl-w: delete-word-backward # as in a shell
```

| Where | What `Ctrl-w` does |
| --- | --- |
| Insert mode | Deletes the word before the caret |
| Normal, Select, Replace and terminal input | Opens the window menu, as before |

This works because Insert inherits the window menu from `insert-keys`, and a
binding in a mode replaces what it inherits. A mode that inherits from Insert
gets the new `Ctrl-w` too.

You can't keep part of the menu in the same table. A key either runs an action
or starts longer sequences, so this is an error:

```yaml
keys:
  bind:
    insert:
      Ctrl-w: delete-word-backward
      Ctrl-w l: pane-focus-right   # error: Ctrl-w already runs an action
```

To keep a few window keys in Insert, give them a key of their own, such as
`Alt-l: pane-focus-right`.

`keys.window` moves the window menu, but it doesn't move a bare `Ctrl-w` you
bound in a mode. With `window: Ctrl-a`, the menu moves to `Ctrl-a` everywhere,
and `Ctrl-w` still deletes a word in Insert.

### Mode properties

Each mode has properties that decide how it behaves. The Runyte preset
declares Normal, Select, Insert and Replace with the same properties you can
use. `:help modes` shows this table in the editor. `Space h m`
(`:describe-mode`) shows the current mode's values and where each comes from,
and `Space h k` shows which mode supplied a key.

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

A short example:

```yaml
modes:
  normal:
    motions: move
    display-name: NAV
  select:
    motions: extend
    display-name: SELECT
```

#### `motions`

The preset uses `motions: select` in Normal, `extend` in Select, and `move`
in Insert and Replace. With `select`, a word or character-find motion
(`w b e W B E f t F T`) selects what it crosses, and other motions just move
the caret. With `extend`, every motion keeps the anchor. A program step's
`extend: true` or `extend: false` wins for that step.

`editor.selecting_motions` is a shorthand for this property. It applies to the
preset's modes that use `select`, including Normal and the Normal of Help and
Git pages. `true` means `select` and `false` means `move`. It doesn't touch
terminals, modes you declare, or a mode where you set `motions` yourself.
Children inherit the result unless they set their own. If you set both and
they disagree, the mode property wins and Runyte tells you once. The default
shorthand never counts as a disagreement, so an exported keymap reloads
without a warning.

#### `selection-extent`

`selection-extent: linewise` makes a mode act on whole rows. The anchor and
caret keep their real positions, so extending down and then up reverses
naturally. It doesn't depend on `motions` or a step's `extend`. Children
inherit it unless they set `characterwise`. Entering a mode without it keeps
the anchor and caret but drops the whole-row extent, so later keys act on
characters. A command run from a prompt opened in a linewise mode still gets
the rows. The Runyte preset stays characterwise and has its own keys for line
selections.

`selection-extent: block` selects a rectangle of columns over one or more rows,
and the [`block-` actions](actions-reference.md#edit-a-rectangle-of-text) work
on it. It applies only over text.

#### Vim-style properties

These are off in the Runyte preset. The Vim preset uses them to behave the way
Vim does.

| Property | What `true` does | Vim preset |
| --- | --- | --- |
| `include-empty-row-break` | When a characterwise selection ends on an empty row, `cut-selection`, `cut-selection-for-change`, `cut-selection-or-lines-for-change`, `delete-selection`, `yank` and a replacing paste take that row's line break too, except the last row's. | Visual |
| `stop-at-final-line-break` | Runyte shows an empty row after a final line break, where Vim has none. No motion, whole-row deletion, undo, jump or click puts a caret there. A caret already there, for example after typing, stays. | Normal, Visual, operators |
| `collapse-on-prompt-cancel` | Cancelling a prompt opened in this mode, such as the command palette, ends the selection, so the next command doesn't act on it. A command run from the prompt still gets the selection. | Visual |
| `escape-runs-after-count` | One `Esc` leaves the mode even after a count was typed. `Esc` in an unfinished key sequence still cancels only the sequence. | Visual |
| `insert-exit-previous` | See [Counted insertion](#counted-insertion). | Insert |

### Submodes and completion programs

Vim's `d` waits: you press it, and the next key says what to delete - `w` a
word, `d` the line. This is more than a two-key sequence such as `g g`. After
`d` you can press any key that selects something, with a count of its own.

The two presets differ here:

| Preset | Deleting a word |
| --- | --- |
| Runyte | Select first, then act: `w` selects the word and `d` deletes it. `d` never waits. |
| Vim | Act first, then say on what: `d` waits, and `w` answers. `c`, `y`, `>` and others wait in the same way. |

This section builds such a key on the Runyte preset. If you want all of Vim's
keys, you don't have to build them: [choose the Vim preset](vim-preset.md). To
add one more key that waits to the Vim preset, see [its
example](#vims-keys-with-a-few-changes).

A key that waits has two parts:

- A **submode** is a mode you enter for a moment. The one below is called
  `delete-pending`, and it means "delete what?".
- A **completion program** is what Runyte runs after a key has done its work in
  that mode. You write it in the mode's `after-each` property. The one below
  deletes what the key selected and goes back to Normal.

![In Normal mode, d enters the submode delete-pending, and nothing is deleted yet. There, w selects a word or d selects the line. Then after-each runs by itself: it cuts the selection and enters Normal mode. Esc goes back to Normal from the submode without deleting anything.](https://runyte.com/images/guide/submode.svg)

#### An operator like Vim's `d`

This configuration gives the Runyte preset a `d` that waits:

```yaml
modes:
  delete-pending:                    # a new mode; the name is up to you
    inherits: normal                 # it has all of Normal's keys...
    motions: extend                  # ...and every motion selects, j and l too
    display-name: DEL                # the status line shows this
    after-each:                      # after each key that finishes here:
      - cut-selection                #   delete what it selected,
      - {action: mode-enter, arg: normal} # and go back to Normal
keys:
  bind:
    normal:
      d: {action: mode-enter, arg: delete-pending} # d enters the new mode
    delete-pending:
      d: select-line                 # so d d deletes the line
```

Reload with `:config-reload`, put the caret at the start of a word, and try it:

1. Press `d`. The status line shows `DEL`, and nothing is deleted yet.
2. Press `w`. It selects the word. The key is done, so `after-each` runs: the
   word is gone and the status line shows `NOR`.
3. Press `d` twice. The second `d` selects the line, and `after-each` deletes
   it.
4. Press `d` and then `Esc`. You are back in Normal, and nothing changed.

With these keys, `d` no longer deletes a selection you already made. To keep
Runyte's `d`, bind the first `d` to a free key instead, such as `F8`.

The other keys of Normal work in the submode too, and `after-each` runs after
them: `d u` undoes, and then deletes the character under the caret. To remove a
key from the submode, bind it to `null` there, as the next example does with
`i`.

<a id="carrying-a-count-and-register-into-a-submode"></a>

#### Text objects, counts and registers

The Vim preset's `d` also understands `d i w` (delete the word under the
caret), `3 d d` (three lines) and `" a d d` (a line, into register `a`). A few
more lines add them:

```yaml
modes:
  delete-pending:
    inherits: normal
    motions: extend
    display-name: DEL
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
keys:
  bind:
    normal:
      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}
    delete-pending:
      d: select-line
      i: null                        # i no longer enters Insert here...
      i w: select-inside-word        # ...so it can start i w
```

`keep-count` and `keep-register` pass on the count and the register you typed
before `d`. Without them, both are gone once `d` has run. The next key uses
them, together with its `after-each`. A count typed there multiplies the first
one, so `3 d 2 w` deletes six words. `Esc`, a key that fails, and a change of
pane, buffer or configuration drop them.

`i: null` removes the `i` that the submode inherits from Normal, in this
submode only. A key that runs an action can't also start a longer sequence
such as `i w` (see [How bindings are resolved](#how-bindings-are-resolved)).

<a id="when-after-each-runs"></a>

#### What happens after each key

Everything depends on how the key ends:

| In the submode, you press | Does `after-each` run? | Where you are then |
| --- | --- | --- |
| A key that does its work there, such as `w` | Yes | Where `after-each` takes you: Normal, in the examples above |
| A key that enters another mode, such as the `a` it has from Normal | No | In that mode. Nothing is deleted |
| A key that fails, changes nothing or isn't bound | No | Still in the submode. With `leave-on-failure: true` on the mode, back where you came from |
| `Esc` | No | Back where you came from |

A "key" here is the whole thing you type, with its count and any character it
waits for, such as `2 f x`.

A submode has no time limit. Without an `after-each` that leaves it, you stay
until you press `Esc`, press a key that enters another mode, or move to another
pane or buffer.

#### When a submode stops working

Runyte checks your keys when it loads them, and rejects the ones with mistakes.
Every key that works in a submode runs its `after-each`, so one mistake there
can turn off many of your keys at once:

| Mistake in `after-each` | What stops working |
| --- | --- |
| A step that can't run at that point, such as one for Normal after a step that enters Insert | Your keys that work in the submode: the ones you bound in it, and the ones you bound in the modes and tables it inherits. If it inherits `normal`, that includes your keys for Normal. Keys that enter another mode keep working |
| The same mistake in the `after-each` of a preset's mode, such as `normal` | What you wrote under `modes` for that mode. Your other modes and your keys stay |
| An action that doesn't exist | Everything you wrote under `modes` and `buffer-types`. Your submode keeps only the keys you bound in it: it inherits nothing, and no `after-each` runs |

The preset's own keys keep working in all these cases. With the Vim preset, a
submode that inherits `operator-pending` and has a step that can't run is left
out as a whole, with the keys you bound in it. The key that enters it stops
working too.

If many keys stop working after a change or an upgrade, open the `Key bindings`
notification and fix the error about `after-each` first. [How programs are
checked](#how-programs-are-checked) says what Runyte looks for.

<a id="what-makes-a-mode-a-submode"></a>

#### Submode details

Each buffer type uses one mode each for Normal, Select, Insert and Replace.
These four jobs are called **roles**. Any other mode you enter with
`mode-enter` is a submode.

- A submode edits like the role mode it inherits from, or like Normal if it
  inherits from none. `delete-pending` inherits `normal`, so it edits as
  Normal. Settings such as `motions` come from the submode itself and then from
  the modes it inherits.
- If you have typed part of a key, a count or a character, the first `Esc`
  cancels that and the next one leaves. With `leave-on-failure: true`, one
  `Esc` does both. If you bind `Esc` in the submode, your binding runs instead
  of leaving, but a half-typed key is still cancelled first.
- `leave-on-failure` is inherited, and `false` turns it off again. Runyte never
  replays the key that failed. A motion that could only do part of its count
  hasn't failed.
- A reload that changes the submode's role also ends it.

#### after-each details

Any mode can have an `after-each`, not only a submode.

- It runs once, when the whole key binding is complete - not between its steps,
  and not for its own steps. Keys replayed by a macro run it, but the macro
  itself doesn't.
- It shares the key's count, register and undo step, so one `u` undoes both. A
  count the key didn't use goes to the first `after-each` step that takes one,
  such as `indent`. Write [`count: none`](#per-step-count-register-and-motion-selection)
  on that step to keep it out.
- `keep-count` also works on `register-select`. With
  `'"': {action: register-select, keep-count: true}` in Normal, `3 " a d d`
  deletes three lines into `a`. Counts multiply up to 999999. Later steps of the
  key that carries a count or register can't use it, and the next key uses it up
  even if it doesn't need it.
- Actions that run in the background, and most prompts, end the key without
  running it. After [a prompt a list can wait for](#steps-after-a-prompt), such
  as `selections-keep-matching`, it runs once you accept the prompt. `search`
  and `search-regex` are the exception: they enter Select, so it doesn't run. In
  0.5 only the cursor searches ran it. To open such a prompt without it, leave
  the mode first: `[{action: mode-enter, arg: normal}, selections-keep-matching]`.

### Mode entry and conditional programs

`mode-enter` changes the mode and keeps the selection. Its `arg` is a mode
name or one of the roles `normal`, `select`, `insert` and `replace`. A role
means the buffer type's mode for that role, and a role the buffer type doesn't
have is a configuration error. Entering Select also starts a selection in an
image or PDF, or switches a terminal to reviewing its output.

A program can branch with `if`, `then` and `else`:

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

`then` and `else` must both be lists, and either may be empty. A condition on
a role name, such as `{mode: select}`, is true in that role's mode and in
submodes that inherit it. Any other mode name must match exactly.
`{buffer-type: text}` tests the buffer type. The [table of
conditions](actions-reference.md#condition-contracts) lists every condition
and where it applies.

A few conditions are easy to misread. `selection-has-text` tests for a
non-empty range, not for the character a caret would yank. `register-empty`
tests the pending register until something uses it, then the unnamed
register. Tree conditions work only in the directory tree, and media
conditions only in an image or PDF pane.

A program has at most 16 steps and four levels of conditions, and must contain
at least one action.

#### Temporary modes

A submode needs an `after-each` or an `Esc` to bring you back. A **temporary**
mode brings you back by itself. Add `temporary` to the `mode-enter` step that
enters any mode. There are two kinds:

![Two ways to enter a mode for a moment. With temporary: true, x in Normal enters Select, more x keys stay there, and j returns to Normal before it moves. With temporary: command, Ctrl-o in Insert enters Normal, g g runs there as the one command, and you are back in Insert.](https://runyte.com/images/guide/temporary-modes.svg)

`temporary: true` lasts while you keep selecting lines. Runyte's own `x` works
this way. It selects the line and enters Select temporarily:

```yaml
keys:
  bind:
    normal:
      F6:
        - select-line
        - {action: mode-enter, arg: select, temporary: true}
```

Press `F6` and the status line shows `SEL`. Press `x` to add the next line,
and you are still in Select. Press `j`, and Runyte goes back to Normal before
it moves, so `j` moves the caret instead of extending the selection.

| The next action | What happens |
| --- | --- |
| Selecting lines or paragraphs, such as `x`, `X` or `m i p`, or selection undo and redo | The temporary selection goes on, in Select |
| Some actions on the selection, such as `cut-selection`, `yank` or a paste, or making a new selection, such as `select-all` | The temporary selection ends and you stay in Select. That's why Runyte's `d` ends with its own `mode-enter` to Normal |
| Most other actions, such as a motion or `indent` | Runyte returns to the mode you came from, then runs it |

A plain `mode-enter` ends the temporary selection, and so does changing pane,
buffer, terminal session or buffer type.
A condition at the start of the next key's program sees the mode after it has
ended. A condition later in a program sees the mode the earlier steps left.

`temporary: command` lasts for one complete command:

```yaml
keys:
  bind:
    insert:
      Ctrl-o: {action: mode-enter, arg: normal, temporary: command}
```

While typing, press `Ctrl-o` and then `g g`. The caret goes to the start of
the file, and you are back in Insert, ready to type there. The Vim preset
binds `Ctrl-o` this way.

Counts, registers, characters, submodes, prompts and macros all belong to that
one command, so `Ctrl-o d w` in a configuration with the `delete-pending` mode
above deletes a word and returns to Insert. A failed, unbound or cancelled key
ends the command too. A Visual command lasts until its edit or cancellation. If the
command enters Insert or Replace, you stay there. Changing pane, buffer,
terminal session or buffer type cancels the return.

#### Counted insertion

`{action: insert-counted, arg: before}` turns on counted insertion, where a
count repeats what you type. The Vim preset binds `i` to it. Other positions
are `after`, `line-start`, `line-end`, `above` and `below`. The [action
reference](actions-reference.md#limits) describes the limits. `mode-enter`,
`append-after` and the open-line actions keep their own count rules.

An Insert mode can set `insert-exit-previous: true`, so that `Esc` leaves the
caret on the last typed character, as Vim does. Each caret moves back one
character, never onto the previous row. The property is inherited, and
`false` turns it off. It applies only to modes with
`unbound-keys: pass-to-buffer`. The Runyte preset doesn't use it. A
`temporary: command` trip only keeps the caret on its row.

#### How programs are checked

When the configuration loads, Runyte follows every step that can run, after
inheritance and `null`s are applied. It works out which modes each branch can
end in, and checks that the next step is allowed in all of them. A step with
`continue-on-failure: true` can also leave you in the mode it started in.
Selection undo and redo and syntax shrink can go back to an earlier mode, so
put a `mode-enter` before steps that need one particular mode.

An error names the buffer type, mode, key and step. A bad binding is rejected
on its own. For a mistake under `modes` or `buffer-types`, Runyte leaves out
that mode or buffer type, or both sections if it has to, and keeps your valid
keys. Read-only buffers, terminal state and missing language servers are
checked when the key runs. They stop the program unless the step sets
`continue-on-failure: true`.

### Action sequences

A list runs its actions one after another. It never types keys or triggers
other bindings.

#### Selection and mode steps

Actions that select or edit don't change the mode. Their default keys add a
separate mode step. For example, `select-all`, `selection-collapse`,
`toggle-case` and `replace-char` keep the mode, and their keys (`%`, `;`, `~`
and `r`) add the step. `fit-selection-for-normal-mode` fits the selection for
Normal without changing mode, and `Esc` runs it followed by a step into Normal.

Word and delimiter objects, syntax objects, extending by syntax, flipping a
selection, and splitting at line edges also keep the mode. Their default keys
enter Select (or Normal, for line-edge splits). If one finds nothing, the
program stops with a message. Paragraph objects select whole rows, and their
default keys enter a temporary Select.

`search-extend-next` and `search-extend-previous` add the next match to the
selection and keep the mode. In documents, the default `n` and `N` add a
Select step after `search-next` or `search-previous`.

Syntax shrink returns to the selection and mode saved when extending. In Normal,
`2 Space x e` records Normal for both steps before entering Select, so the
first shrink goes back to Normal. Two separate `Space x e` presses still
shrink through Select back to Normal.

Some default keys use conditions:

- `v` collapses and enters Normal from Select, and enters Select otherwise.
  Mouse and syntax selections are converted first, so the caret can end up one
  character before the old end. In an image or PDF, leaving Select keeps the
  selection for copying.
- `Space m m` stops any recording, or starts the default one.
  `macro-record-default` alone refuses while a recording is running.
- In the directory tree, `h`/`Left`, `l`/`Right`, `Enter`, `v` and `s` use tree
  conditions with `directory-tree-collapse`, `directory-tree-select-parent`,
  `directory-tree-expand`, `directory-tree-select-first-child` and the
  file-opening actions. Opening a file no longer toggles a directory.

Image and PDF panes have the conditions `media-at-fit` and
`media-has-selection`, and the actions `media-selection-clear` and
`media-leave`. `media-leave` shows a PDF's page buffer, or opens the directory
holding an image, so a step after it has to work in both. In the page buffer,
it opens the directory holding the PDF. The default `Esc` and `q` do what
`media-back` does. This key leaves a fitted page without clearing its
selection first:

```yaml
keys:
  bind:
    media:
      F6: {if: media-at-fit, then: [media-leave], else: [media-fit]}
```

While a persistent session has no desktop window attached, its media panes
count as fitted and unselected.

The built-in conditional and mode steps use the same syntax you write, so you
can copy them. `preset: null` removes their keys.

#### Arguments instead of prompts

Some actions normally wait for a character or ask in a prompt. Give them `arg`
and they don't. `arg` is a string of at most 4096 bytes:

| Actions | Argument |
| --- | --- |
| `find-next-char`, `find-previous-char`, `find-till-next-char`, `find-till-previous-char`, `replace-char`, `surround-add`, `surround-delete`, `register-select`, `macro-record`, `macro-replay` | Exactly one Unicode scalar, not a key spelling |
| `surround-replace` | Exactly two Unicode scalars: the old delimiter, then the new delimiter |
| `search`, `search-regex` | Nonempty document search pattern. A successful search enters Select. |
| `search-cursor-forward`, `search-cursor-backward` | Regular expression. Moves each caret to the next match start and keeps its mode. |
| `terminal-search`, `terminal-search-regex` | Nonempty terminal review pattern. Keeps the mode and the document search. |
| `directory-tree-search` | Nonempty regular expression over visible tree entries |
| `selections-keep-matching`, `selections-remove-matching` | Nonempty regular expression |
| `join-selections` | Literal delimiter. An empty string joins directly. |
| `insert-text` | Nonempty literal text at every caret, including newlines and tabs |
| `search-workspace`, `search-workspace-regex` | Nonempty pattern. Still last, because the search runs in the background. |

```yaml
keys:
  bind:
    normal:
      F6: [{action: find-next-char, arg: ":"}, move-right]
      F7: [{action: search-regex, arg: "TODO|FIXME"}, yank]
      F8: [{action: surround-replace, arg: '(]'}, yank]
```

An invalid pattern, or a search with no match, stops the rest of the list.
Leaving out an optional argument keeps the usual character wait or prompt. An
argument never answers a confirmation or a prompt with several steps.

`insert-text` inserts at each range's head and leaves a caret after the text.
The selected text stays. It works in every editing role without changing the
mode, and without automatic indentation or pairing. To replace the selection,
put `delete-selection` or `delete-selection-for-change` first. All insertions
are one undo step, and read-only buffers refuse it.

#### Steps after a prompt

A list waits while one of these actions has its prompt open. Once you accept
the prompt, the list goes on, with what you typed as that action's argument:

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
after a `search` or `search-regex` that found something. Counts, registers,
step options and the undo step all survive the prompt. `.` and recorded
macros type the same text again. An
[`after-each`](#submodes-and-completion-programs) program runs once the prompt
is accepted.

Cancelling the prompt ends the list. Steps that already ran stay applied. The
rest, any `after-each` and a pending count or register are dropped. The same
happens when the pattern is invalid or finds nothing, when the pane, buffer,
text or selection changed in the meantime, when a buffer the list already
edited was saved, and when key bindings are reloaded.
`continue-on-failure: true` on the prompting step lets the list go on after a
pattern that finds nothing, but not after a cancel. A paused list survives
detaching from a persistent session.

A cursor search that finds nothing or doesn't move, and a join that joins
nothing, run no `after-each`. A cursor search moves when you accept it, not
while you type. A binding with only one of these actions, in a mode without
`after-each`, behaves as in the default keys. Accepting
`selections-keep-matching`, for example, returns to Normal, and `.` doesn't
repeat it.

#### What has to come last

Most steps can be followed by more steps: anything that changes the
selection, text, mode, view or panes right away. A step that waits for a
character pauses the list until the character arrives, and `Esc` cancels the
rest.

These must be the last step:

- background work,
- prompts other than the ones in [Steps after a prompt](#steps-after-a-prompt):
  pickers, confirmations, the command palette, workspace search, and the Git,
  rename, settings and file prompts,
- plugin commands, `macro-replay` and the `goto-word` label chooser,
- `pane-split-vertical` and `pane-split-horizontal`, because their path forms
  can prompt or work in the background.

An argument that replaces a prompt lifts that rule, but background work stays
last. `{ action: terminal-rename, arg: build }` can be followed by more steps,
while `file-picker-path` still starts a scan and `pipe` still starts a worker.

Lists such as `[{action: mode-enter, arg: insert}, move-right,
{action: mode-enter, arg: normal}]`, `[find-next-char, yank]`,
`[surround-replace, yank]`, `[pane-focus-right, move-left]` and
`[show-help, move-file-end]` all work. Colon commands that act at once can be
followed by more steps too. Each step must be allowed in every mode that can
reach it, so use `mode-enter` steps to get to the mode later steps need.

Nothing resumes a list after any other prompt, a confirmation, or background
work. If an earlier step opens a list or popup, a later step that waits for a
character can't run, and the program stops there.

#### When a step fails

An error or an unavailable action stops the list. So does `search-next` or
`search-previous` finding nothing, so later steps never act on a selection the
search didn't choose. Word, delimiter and syntax actions that find nothing stop
the list too. `[select-inside-parentheses, move-right]` leaves the cursor where
it was when there are no parentheses around it. Actions that already ran stay
applied. A list is not rolled back, and a saved file stays saved.

#### Counts

A count goes to the first action that accepts one, and later actions run
once. If no action accepts a count, it is dropped and the binding runs anyway.
This is the same for built-in keys and your own, colon commands and plugin
commands. For example, `3` before `[yank, move-right, move-right]` yanks once
and moves right four times. During macro replay, a counted binding with
several actions may repeat at most 128 times. A larger count stops the replay
before any step runs.

A counted paste inserts N copies at once and selects the whole result. In
Select mode on `a` in `abc`, with `x` in the register, `3p` gives `xxxbc` with
`xxx` selected. `p`, `P`, `Space c p` and `Space c P` still return to Normal
after pasting into a document. A paste can expand to at most 64 MiB across all
selections (1 MiB into a terminal).

#### Undo

A list of selection-only actions is one step in the selection history.

A binding's edits are one undo step in each buffer it edits, even across a
character wait. A cancel or failure keeps the edits made so far together.

A program that ends in Insert or Replace keeps its undo step open until you
leave that mode. `[delete-selection, {action: mode-enter, arg: insert}]` and
the text you type afterwards undo together.

`undo`, `redo` and `commit-undo-checkpoint` keep their own boundaries. A save's
whitespace cleanup belongs to the program. Bindings replayed by a macro stay
separate steps, and a counted binding stays one. `repeat-last-change` undoes
as one step, including everything it replayed.

Pasted text stays literal, and macros record the keys you physically press.

### Per-step count, register and motion selection

A step written as a mapping can take these options:

| Field | Values | Meaning |
| --- | --- | --- |
| `count` | `inherit`, `none`, or an integer from 1 to 999999 | Reuse the count typed before the key, run without a count, or use a fixed count. The action must accept a count. |
| `register` | `inherit`, `none`, or a quoted printable Unicode scalar | Reuse the register typed before the key, use the unnamed register, or use a fixed register. The action must use a register. |
| `extend` | `true` or `false` | Extend from the anchor, or move a caret, for this motion only. The action must be a supported motion. Doesn't change the mode. |
| `exclusive` | `true`, `false` or `backward` | When extending a text motion, leave out the higher end after the whole counted motion. Doesn't change the mode or affect caret-only movement. |
| `continue-on-failure` | `true` or `false` | Run the rest of the program even when this step fails. Accepted by any action. |

```yaml
keys:
  bind:
    normal:
      F6:
        - {action: move-right, count: 2, extend: true}
        - {action: yank, register: a}
        - {action: move-right, count: inherit, extend: false}
```

Without these fields, the first step that can use the typed count or register
takes it. Later steps run without a count and use the unnamed register. A
fixed value, `none` or `inherit` leaves the typed prefix for a later step, and
a branch that doesn't run uses nothing. `register-select` changes the pending
register, while `register: inherit` still means the one typed before the key.
Whatever is left over is dropped when the binding ends.

The [action reference](actions-reference.md#bindable-action-reference) lists
which actions take a count, a register and `extend`. `Space h k` and
`:copy-key-binding` show the options you wrote.

#### `continue-on-failure`

A failed step ends the program. With `continue-on-failure: true`, the steps
after it still run, so they can put the selection or mode back. The binding
still counts as failed. Its message stays, `.` doesn't record it, and an
`after-each` that hasn't started doesn't run. The Vim preset uses it so that
a `=` that can't reindent leaves a caret, not selected rows:

```yaml
modes:
  reindent-pending:
    after-each:
      - {action: reindent, continue-on-failure: true}
      - {action: mode-enter, arg: normal}
      - selection-collapse-start
```

#### `extend`

Without `extend`, a motion uses its mode's `motions` setting. With it, that
setting is overridden for this step, even in a preset without Select.

#### `exclusive`

`exclusive: true` treats the motion as a half-open range, as Vim's operators
do. A forward motion leaves out where it lands, and a backward motion leaves
out where it started. It applies once, after the whole count. Word motions use
their caret positions. A forward word motion that runs out of words ends just
past the last character, so the range still takes it and keeps the final line
break. `exclusive: backward` does this only for backward motions, and is
accepted by the character-find actions and their repeats. Use it on Vim-style
operator motions and leave Visual keys inclusive.

When an exclusive range ends at column zero of a later row, it leaves out the
previous row's line break. If it also starts at or before the first non-blank
character of its row, it selects whole rows instead. When every range does
this, the selection and register become linewise, and a change replaces those
rows from their first column and keeps the final line break. Mouse and syntax
selections don't use this rule.

The range stays exclusive for the edit and its history. The next ordinary
motion makes the ends inclusive again. A till motion next to its target
succeeds without moving: forward selects the current character, and backward
gives an empty range. An empty exclusive cut keeps the register, and an empty
yank clears it.

An exclusive `move-left-on-line`, `move-right-on-line`, `move-line-start`,
`move-first-non-whitespace` or `move-first-non-blank` that can't move counts
as an empty range, not a no-op. A submode's `after-each` still runs on it. A
cut deletes nothing, a change still enters Insert, and an indent shifts the
row. Images, PDFs, the directory tree and terminals don't support `exclusive`.

#### Options in shared tables

A shared binding stays valid in buffer types that accept its options. Where an
inherited step isn't available, the program stops there for that buffer type,
`after-each` included. An invalid binding in a buffer type's own mode is a
configuration error. Help and key hints leave out bindings whose first action
isn't available where you are.

Lists and merge reviews run [programs of their own](#programs-in-lists-and-merge-reviews).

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

### Programs in lists and merge reviews

A key in `keys.bind.list` or `keys.bind.session-manager` can run several list
actions, with options, conditions and a description:

```yaml
keys:
  bind:
    list:
      F6: { action: list-next, count: 5 }
      F7: { steps: [list-accept, view-align-center], description: Open and center }
      Esc: { if: list-filter-empty, then: [list-close], else: [list-clear-filter] }
```

Digits filter a list, so you can't type a count before a key there. `count`
repeats `list-next`, `list-previous`, `list-page-down` and `list-page-up`. A
list can test the conditions `list-filter-empty`, `recording-macro` and
`register-empty`. Other conditions, macros and `mode-enter` are rejected. The
usual limits apply: 16 steps and four levels of conditions.

The steps run in the list. Once a step closes it, the rest run in the editor,
as `F7` does above. Those are checked against a text buffer in Normal when the
configuration loads. They are checked again when they run, because what
opened may be an image or a terminal. A step that can't run there ends the
binding with a message such as `view-align-center is unavailable here`.

A step that opens another list, a menu or a confirmation is the last to run.
So is accepting a row that only starts something, such as a macro, a Git
operation or a switch to another session. So is a step that fails, unless it
sets `continue-on-failure`. The steps before it stay applied.

Steps in a list change nothing in the pane under it, so there is nothing to
undo. Steps that run in the editor are one undo step, and can wait for [a
prompt](#steps-after-a-prompt) or a character. `repeat-last-change` repeats
neither kind. A macro records the key and replays its steps.

`modes.list.after-each` sets a [completion
program](#submodes-and-completion-programs) for lists, and `session-manager`
inherits it. It runs after a binding whose steps succeeded, if the same list
is still open. Editing the filter doesn't run it, whether you type or use a
binding of only `list-backspace` and `list-clear-filter`. The editor's own
`after-each` doesn't run after steps that continue there.

A step that approves something has to be the binding's first action, because
the question must have been on screen when you pressed the key. In the
language server permission list, `[list-next, list-accept]` moves to the next
choice and then stops with `list-accept approves this choice and must be the
binding's first step`.

A merge review's tables, `git-merge-review`, `git-merge-detail` and
`git-merge-input`, run programs of `git-review-*` actions the same way. The
review, its details and its acknowledgment field count as one place, so a
binding can move between them. Each step has to make sense where it then is.
`count` repeats `git-review-next` and `git-review-previous`, the conditions are
`recording-macro` and `register-empty`, and `after-each` runs after a binding
that stays in its part. `git-review-approve` must be the first step, and
`git-review-enter` approves a merge only as the first step. A review runs no
keys from the tables it inherits, such as `common`, so bind its keys in its
own tables.

### Prompts, menus and other controls

Prompts, menus, popups, confirmations and the desktop window aren't modes.
Their keys live under `keys.ui.<owner>.<action>`, and each action takes a list
of keys:

```yaml
keys:
  ui:
    completion:
      next: [Ctrl-j]
      previous: [Ctrl-k]
      accept: [Ctrl-y]
```

A list replaces all the default keys for that action, and `[]` removes them.
Actions you don't mention keep their defaults, even with
`keys.preset: null`. Files in `keybinds.d` merge by owner and action. If an
action's keys clash with another action, that owner goes back to its defaults
and Runyte tells you. Each key is a single keystroke, up to 32 per action.
Modifiers you write must match exactly. Default keys keep their usual handling
of extra modifiers.

Remapping a key never weakens the checks behind it. A remapped accept key
still needs a fresh press where the default did, still checks that the file,
branch or other target hasn't changed, and still can't skip typing an exact
name where one is asked for. Help and key hints show the keys you set.

#### The owners

| Owner | Controls | Actions |
| --- | --- | --- |
| `completion` | The completion popup | `next`, `previous`, `accept`, `cancel`, `cancel-or-continue`, `dismiss-and-continue` |
| `context-actions`, `path-actions` | Context and path action menus | `next`, `previous`, `accept`, `cancel` |
| `program-actions` | The "open with" action menu | `next`, `previous`, `accept`, `cancel` |
| `path` | The path popup | `open-actions`, `cancel` |
| `buffer-actions`, `terminal-actions`, `session-actions` | Action menus inside the buffer, terminal and session lists | `next`, `previous`, `accept`, `back`, `cancel` |
| `plugin-manager-actions` | The plugin action list | `cancel` |
| `list-close` | The close confirmation in lists | `next`, `previous`, `accept`, `cancel` |
| `confirmation` | Reload, discard, and pull/rebase confirmations | `accept`, `cancel` |
| `stash-confirmation` | Stash confirmations | `accept`, `cancel` |
| `text-confirmation` | Switching or deleting a branch, removing a worktree | `accept`, `cancel`, `backspace`, `delete`, `move-left`, `move-right`, `move-start`, `move-end` |
| `filesystem-confirmation` | The review of a directory edit before it is applied | `accept`, `cancel`, `next`, `previous`, `page-up`, `page-down`, `first`, `last` |
| `tree-destination` | The directory-tree destination question | `accept`, `cancel`, `backspace` |
| `tree-delete` | The directory-tree delete question | `cancel` |
| `command-prompt`, `text-prompt`, `path-prompt`, `program-prompt` | The command palette, text entry (search, rename, settings and others), Finder path and tree Move, and "open with" | See [Prompts](#prompts) |
| `file-picker`, `finder` | The file picker and the Finder | See [Pickers](#pickers) |
| `session-directory`, `session-inventory` | Session navigation | `next`, `previous`, `page-up`, `page-down`, `first`, `last`, `accept`, `cancel`, `backspace`, and `enter-directory` in the directory list |
| `context-review` | The permission review | `next`, `previous`, `toggle-selection`, `accept`, `cancel`, `first`, `last`, `page-up`, `page-down`, `half-page-up`, `half-page-down` |
| `provider-reload` | Reloading a plugin's remote document | `next`, `previous`, `accept`, `cancel` |
| `provider-overwrite` | Overwriting a plugin's remote document | `accept`, `cancel` |
| `plugin-confirmation` | Plugin confirmations | `accept`, `cancel` |
| `plugin-picker` | Plugin pickers | `accept`, `cancel`, `next`, `previous`, `backspace` |
| `plugin-form` | Plugin forms | `accept`, `cancel`, `next`, `previous`, `backspace`, `delete`, `move-left`, `move-right`, `move-start`, `move-end` |
| `plugin-choice` | Choice fields in plugin forms | `accept`, `cancel`, `next`, `previous`, `move-left`, `move-right`, `toggle-selection` |
| `plugin-path-completion` | Path completion in plugin forms | `accept`, `accept-or-continue`, `next`, `previous` |
| `merge-acknowledgment` | The acknowledgment field of a merge review | `backspace`, `delete`, `move-left`, `move-right` |
| `merge-prefix` | An unfinished key sequence in a merge review | `reset-and-continue` |
| `macro-replay` | A running macro | `cancel` |
| `hover` | A long hover popup | `accept` |
| `character-input` | Waiting for a character, as after `f` | `cancel` |
| `grammar-prefix` | An unfinished key sequence in Normal or Select | `cancel`, `back` |
| `key-hints` | Scrolling the key hints | `next`, `previous` |
| `context-launcher` | The `Tab` action menu in Normal and Select | `open-actions` |
| `native-window` | The desktop window | `font-increase`, `font-decrease`, `paste-text` |
| `native-preview` | Document previews in the desktop window | `back`, `copy`, `keep-open-and-continue`, `forward-pane` |
| `pane-resize`, `pane-move`, `pane-merge` | The `:resize`, `:move` and `:merge` previews | See [Pane previews](#pane-previews) |

#### The leader in menus

Some owners also cancel with the leader key:

- the action menus `context-actions`, `path`, `path-actions`,
  `program-actions`, `buffer-actions`, `terminal-actions`, `session-actions`
  and `plugin-manager-actions`,
- `list-close`,
- the confirmations `confirmation`, `stash-confirmation`,
  `text-confirmation`, `filesystem-confirmation`, `tree-destination`,
  `tree-delete`, `provider-reload` and `provider-overwrite`,
- `file-picker` and `finder`, while the filter is empty.

A confirmation takes the leader only where it already did, for example not
while a filter under it holds text. Replacing or removing `cancel` removes the
leader too. The other owners don't take the leader.

#### Completion

| Completion action | Default keys | Effect |
| --- | --- | --- |
| `next` | `Down`, `Ctrl-n` | Select the next candidate |
| `previous` | `Up`, `Ctrl-p` | Select the previous candidate |
| `accept` | `Tab` | Insert the selected candidate |
| `cancel` | `Ctrl-c` | Close and use up the key |
| `cancel-or-continue` | `Esc` | Close. Word completion and directory buffers pass the key on to ordinary editing. |
| `dismiss-and-continue` | `Enter` | Close and pass the key on to ordinary editing |

The two continuing actions pass on the key you actually pressed, modifiers
included. Remap one to `F9` and it runs your `F9` binding, not the old `Esc`
or `Enter` one.

#### Menus

Context and path actions move with `Down`/`j` and `Up`/`k`/`Shift-Tab`,
accept with `Enter`, and cancel with `Tab`/`Esc`/`Ctrl-c`. Context menus keep
their plain letter choices other than `j` and `k`. Path actions keep `r` and
`s`. Cancel in path actions returns to the path popup, and cancel there closes
it.

Program actions move with `Down`/`Ctrl-n` and `Up`/`Ctrl-p`/`Shift-Tab`,
accept with `Enter`, and cancel with `Tab`/`Esc`/`Ctrl-c`. The path popup has
`open-actions` (`Tab`) and `cancel` (`Esc`/`Ctrl-c`).

Buffer, terminal and session actions move with `Down`/`Ctrl-n` and
`Up`/`Ctrl-p`/`Shift-Tab`, accept with `Enter`, go back with `Tab` and cancel
with `Esc`/`Ctrl-c`. Back and cancel both close the menu. Back, like accept,
refuses a row that is out of date, while cancel always closes. Change both to
change every closing key. Where a terminal or session action asks twice, the
accept key both arms and confirms it, and moving disarms it.

The plugin action list has one action, `cancel`, which returns to the plugin
manager with its filter and selection. It defaults to `Esc`, `Ctrl-c` and the
leader while the filter is empty. Other keys go to `keys.bind.list`. If you
remove this `cancel`, `Esc` runs `list-close` from `keys.bind.list` instead.

A menu's letter choices can't be remapped. A leader that matches a menu choice
or navigation key still cancels.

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

#### Confirmations

| Owner | Default keys |
| --- | --- |
| `confirmation` | `Enter` accepts. `Esc` and `Ctrl-c` cancel. |
| `stash-confirmation` | `Enter` and `Esc`. `Ctrl-c` does nothing there. |
| `text-confirmation` | Editing uses `Backspace`, `Delete`, `Left`, `Right`, `Home` and `End`. The prompt keys `Ctrl-h` and `Ctrl-a` don't apply. |
| `filesystem-confirmation` | `Enter` applies the change, moving deleted files to the trash. `Esc` and `Ctrl-c` cancel. Moving uses `Down`/`Ctrl-n`, `Up`/`Ctrl-p`, `PageDown`/`Ctrl-d`, `PageUp`/`Ctrl-u`, `Home` and `End`. Plain `P` still chooses permanent deletion, and `Shift-P` doesn't confirm it. |
| `tree-destination` | `Enter` accepts and `Esc` cancels. Pane digits still pick a pane at once. No `Ctrl-c`. |
| `tree-delete` | `Enter` or `Esc` cancels. `y`/`Y` and `n`/`N` stay yes and no. No `Ctrl-c`. |
| `provider-reload`, `provider-overwrite` | `Enter` accepts, and `Esc`, `Ctrl-c` and the leader cancel. Reload also moves with `Down`/`Tab`/`Ctrl-n` and `Up`/`Ctrl-p`/`BackTab`, while `Shift-Tab` does nothing. When `Enter` is the leader, reload cancels with it, while overwrite accepts. |
| `context-review` | `Down`, `Up`, `Tab`/`Shift-Tab`/`BackTab` to toggle, `Enter` and `Esc`. Scrolling uses your Normal-mode motions, plus `Home` and `End`. Setting a scrolling action replaces those motions, and `[]` turns them off. The choices `1`/`2`, `r`, `x` and `n` can't be remapped. |

A held key never accepts these confirmations, whatever key accepts them. It
takes a new press. The same goes for approving a merge and for stopping or
restarting a plugin from its action list. A macro can still accept them, and a
held key can still cancel, move and type. In some terminals the first repeat
[counts as a press](configuration.md#held-key-speed) and can still accept.

#### Prompts

The four prompt owners never take the leader, so spaces and every other
character stay text. They all have these actions:

| Action | Default key |
| --- | --- |
| `cancel` | `Ctrl-c` |
| `save` | `Ctrl-s` |
| `move-left`, `move-right` | `Ctrl-b`, `Ctrl-f` |
| `move-start`, `move-end` | `Ctrl-a`, `Ctrl-e` |
| `word-left`, `word-right` | `Alt-b`, `Alt-f` |
| `delete-backward`, `delete-forward` | `Ctrl-h`, `Ctrl-d` |
| `delete-word-backward` | `Ctrl-w` |
| `delete-to-start`, `delete-to-end` | `Ctrl-u`, `Ctrl-k` |
| `backspace` | `Backspace` |
| `accept` | `Enter` |

`backspace` resets the completion selection, and `delete-backward` keeps it.
Prompts other than the command palette also have `delete` (`Delete`), which
resets it. The command palette leaves `Delete` unbound.

Command, path and program prompts have `next` (`Down`) and `previous`
(`Up`/`Shift-Tab`). The command prompt also has `first`/`last` (`Home`/`End`)
and `complete` (`Tab`). The path prompt has `complete` (`Tab`), and the
program prompt has `open-actions` (`Tab`). In other prompts `Home` and `End`
move the cursor. Plain characters can't be prompt keys.

```yaml
keys:
  ui:
    command-prompt:
      accept: [F9]
      complete: [Ctrl-Space]
    text-prompt:
      cancel: [F10]
```

#### Pickers

`file-picker` and `finder` have `accept`, `cancel`, `next`, `previous`,
`page-up`, `page-down`, `first`, `last`, `move-left`, `move-right`,
`move-start`, `move-end`, `backspace`, `delete-backward`, `delete`,
`delete-word-backward`, `delete-to-end`, `split-horizontal`, `split-vertical`
and `toggle-preview`. `finder` also has `toggle-mode` (`Tab`). In the file
picker, `Tab` is another `next`. `Ctrl-s` and `Ctrl-v` open a file in a
horizontal or vertical split, but not a buffer or terminal row. The leader
cancels only while the filter is empty, and is ordinary input after that.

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

#### Session navigation

`session-directory` and `session-inventory` work separately from
`keys.bind.list`. In the directory list, `enter-directory` (`Tab`) browses
into a directory, while `Enter` opens it as a workspace. `Tab` does nothing in
the inventory. Cancel in the inventory returns to the session list with its
selection kept. Cancel in the directory list returns to the editor.

#### Plugin input

Plugin form text and picker filters stay literal input. Choice fields use
plain `Left`/`Right`, and `Space` is their `toggle-selection`. Text fields
keep `Space` as text. Path completion takes keys only while it has
candidates. `accept` is `Tab`, and `accept-or-continue` is `Enter`, which
completes an unfinished path and otherwise lets the form have `Enter`.
`Up`/`Down` cycle candidates. Repeating `Tab` can complete a path, but a
repeated key can't submit a form.

#### Small controls

| Owner and action | What it does |
| --- | --- |
| `macro-replay.cancel` | Stops a running macro. Defaults to `Esc` and `Ctrl-c`. `[]` turns keyboard cancelling off. Other keys are ignored while a macro runs. |
| `hover.accept` | `Enter` opens a long hover in a full buffer. `[]` turns that off. |
| `character-input.cancel` | `Esc` cancels the wait for a character, such as after `f` or `m r`. Character keys can't be assigned to it. |
| `grammar-prefix` `cancel` and `back` | While a key sequence is pending in Normal or Select, `Esc` cancels it and drops the count, and `Backspace` steps back and keeps the count. |
| `key-hints` `next` and `previous` | Scroll the key hints. Defaults to `Ctrl-n`/`Ctrl-p` and `Down`/`Up`. A key can't both scroll hints and control a key sequence. If they clash, both owners go back to their defaults. |
| `context-launcher.open-actions` | `Tab` opens the action menu in Normal and Select. Remapping it frees `Tab` for `keys.bind`. If there are no actions and a language server is ready, the key goes on to your keymap, so bind what you want there to the same key. |
| `merge-acknowledgment` | Edits the acknowledgment text in a merge review. |
| `merge-prefix.reset-and-continue` | `Esc` clears an unfinished review key sequence, then runs `Esc` as usual. Remove it to use `Esc` inside review key sequences. |

#### The desktop window

`native-window` has `font-increase`, `font-decrease` and `paste-text`. The
defaults are `Ctrl-+`/`Ctrl-=`, `Ctrl--` and `Ctrl-Shift-v` (also `Super-v` on
macOS). Plain characters can't be window shortcuts.

```yaml
keys:
  ui:
    native-window:
      font-increase: [F8]
      font-decrease: [F7]
      paste-text: [Alt-v]
```

Document previews in the desktop window use some of your `keys.bind.media`
keys: moving and scrolling, pages and half pages, start and end, zoom, reset
zoom, copy, and back to the source. Only a single action runs in the preview,
or the program `Esc` runs by default in `media` or `pdf-pages`. Other keys go
to the source buffer.

`native-preview` adds four actions:

| Action | Default |
| --- | --- |
| `back` | `Esc` |
| `copy` | The usual copy keys, `Ctrl` or `Super` with `c` |
| `keep-open-and-continue` | `Space`, `:` and `Ctrl-w`, which reach the source while the preview stays open |
| `forward-pane` | `Ctrl` with an arrow, and the fast pane keys |

Replacing `back` or `copy` also drops the keys they take over from `media`,
except ones you bound in `keys.bind.media` yourself. If a source command
starts with a key the preview uses, that key returns to the source, so the
whole command reaches the editor.

#### Pane previews

`pane-resize` controls the keyboard resize preview, for docked and floating
panes alike. The `resize` command opens it.

| Action | Default keys |
| --- | --- |
| `next`, `previous` | `Tab`, `Shift-Tab` |
| `move-left`, `move-right`, `move-up`, `move-down` | `h`, `l`, `k`, `j` and the arrows |
| `extend-left`, `extend-right`, `extend-up`, `extend-down` | `H`, `L`, `K`, `J` and `Shift` with the arrows |
| `back` | `u` (undo) |
| `accept` | `Enter` |
| `cancel` | `Esc` |

`pane-move` controls `:move` with the same moves and keys, set separately.
`pane-merge` controls `:merge`. Its `extend-*` actions use `h`, `l`, `k`, `j`,
the arrows and their shifted forms, and `back` is `u` or `Backspace`. None of
these previews take the leader.

The floating-pane actions are `pane-floating-toggle-all`,
`pane-floating-open`, `pane-floating-toggle`, `pane-floating-new`,
`pane-float`, `pane-dock`, `pane-floating-hide`, `pane-floating-hide-all`,
`terminal-floating-toggle`, `terminal-floating-new` and
`terminal-floating-next`. They work in terminal input too.
`pane-floating-open` opens a float showing the active buffer, so a program can
fill it, as in `[pane-floating-open, open-navigator]`. Opening a float can
change the mode, so a later step must work in every mode. `open-file-picker`,
for one, is refused there. The default `Ctrl-w P` runs `pane-floating-new`,
which opens a scratch float. `terminal-open` can replace the default
`Ctrl-w t` to open a terminal in the current pane. `pane-move` opens the move
preview.

### Mouse gestures

`keys.pointer` changes what mouse gestures do. To move and resize panes by
dragging:

```yaml
keys:
  pointer:
    pane-extend: [Ctrl-Alt-LeftDrag]
    # pane-move: [Alt-LeftDrag]     # default
    # pane-extend: [Shift-Alt-LeftDrag] # default
```

`Ctrl-Alt-LeftDrag` helps in terminals that keep `Shift` for their own text
selection. The terminal or window manager still has to pass the gesture on.

As with `keys.ui`, a list replaces the action's defaults, `[]` turns the
action off, and actions you leave out keep their defaults, even with
`keys.preset: null`. Modifiers (`Ctrl-`, `Alt-`, `Shift-`, `Super-`,
`Hyper-`, `Meta-`) must match exactly. Pane gestures take `LeftDrag`,
`MiddleDrag` and `RightDrag`. Dragging a border between panes always resizes.

The other mouse actions:

| Actions | Accepted gestures | Default behavior |
| --- | --- | --- |
| `select`, `extend` | `LeftDrag`, `MiddleDrag`, `RightDrag` | Left selects. Shift-left extends from the existing anchor. |
| `pane-resize`, `tree-resize` | Button drags | Left drag on the matching border |
| `open-link` | `LeftClick`, `MiddleClick`, `RightClick` | Ctrl-left in the native window, Super-left on macOS |
| `copy` | Button clicks | Right click inside the current selection copies it |
| `scroll-up`, `scroll-down`, `scroll-left`, `scroll-right` | `WheelUp`, `WheelDown`, `WheelLeft`, `WheelRight` | Matching direction, three cells per wheel step |
| `tree-select` | Button clicks | Left click selects the tree row under it |
| `tree-open` | `LeftDoubleClick`, `MiddleDoubleClick`, `RightDoubleClick` | Two left clicks on the same row open it |
| `session-activate` | Button clicks | Left click switches to the session under it in the session strip |
| `media-pan`, `media-region`, `media-auto-select` | Button drags | Middle, right or Alt-left pans. Shift-left selects a region. Plain left selects PDF text, a region where a PDF has no words, or pans an image. |
| `media-toggle-zoom` | Button double clicks | Plain left double-click toggles image fit and zoom where a plain drag would pan |
| `media-zoom`, `media-horizontal`, `media-scroll` | `Wheel` | Ctrl or Super zooms, otherwise Shift scrolls sideways, otherwise pans or turns PDF pages at fit size |
| `preview-select` | Button drags | Left selects text in a native document preview. An inactive preview gets focus first. |
| `preview-zoom`, `preview-horizontal`, `preview-scroll` | `Wheel` | Ctrl or Super zooms, otherwise Shift scrolls sideways, otherwise ordinary scrolling |
| `input-overflow-dismiss` | Button clicks | Left click closes the native input-loss banner |

```yaml
keys:
  pointer:
    select: [LeftDrag]
    extend: [Ctrl-LeftDrag]
    open-link: [Alt-MiddleClick]
    tree-open: [MiddleDoubleClick]
```

A drag starts on button-down and keeps its button and target until you let
go, even if the modifiers or the configuration change meanwhile. A click acts
on button-down. Default clicks, resizing and wheel movement accept any
modifiers, and the default selection tells `Shift` apart. A gesture you write
matches only its own modifiers.

#### Gesture groups

Some actions compete for the same gestures:

- selection and extension,
- pane move and pane extend,
- the four wheel directions,
- the media drags,
- the media wheel actions,
- the preview wheel actions.

Actions in one group can't share a gesture. If they do, Runyte reports it and
keeps the whole group's defaults, while other groups keep your changes. If you
give an action a gesture another action in its group has by default, reassign
that action too. For example, `Ctrl`- and `Super`-wheel belong to
`preview-zoom` by default, so a `preview-scroll` list that names them needs a
`preview-zoom` list as well. An unknown action name rejects the whole
`pointer` section, and each action takes at most 192 gestures.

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

#### Which gesture wins

Border resizing comes first, then pane gestures, then what is inside the pane.
Opening a link comes before a terminal program's own mouse handling. Inside
the selection, copying comes before selecting, and elsewhere the selection
gesture can still place a caret. To always select with the right button, set
`select: [RightDrag]` together with `copy: []`. Programs in terminals that
read the mouse still get the real buttons, modifiers and wheel directions.

In the desktop window, wheel actions use smooth `Wheel` input, keeping
trackpad movement and the zoom point. A gesture you removed is swallowed, not
passed to the text underneath. In a preview, right-click copies the source
selection by default. Replacing or removing `preview-select` turns that off.

After a reload, clicks and wheel events from before the reload are ignored,
but a drag in progress finishes as it started. Contextual help shows the
gestures in effect, and removed ones as `unbound`.

### How bindings are resolved

| Rule | What it means |
| --- | --- |
| Remapping comes first | `keys.bind` sees the keyboard after `keys.rebind`, `leader` and `window` have changed it. Write the final keys on the left, with `Leader` and `Window` for the prefixes. |
| A binding replaces the key | Binding a key replaces what it did in that mode. Runyte looks along one inheritance chain, and buffer types choose their modes through `buffer-types`. |
| A prefix can't run an action | Binding an action to a key that still starts longer sequences is an error. |
| Some keys are reserved | In Normal and Select, a leading `1`-`9` is still a count and `Tab` still opens context actions. `Esc` and `Backspace` can't appear inside a sequence. Prefixes and `keys.rebind` follow these rules too. A remapping that could never be reached is rejected, and the default stays. |
| Other places keep their keys | Prompts, lists and confirmations have their own keys under `keys.ui`. Terminal input looks in its mode first, then passes the key to the program. |

### Complete examples

Start from a preset, `runyte` or `vim`, and write only what you want to be
different. Everything you don't mention keeps working, and you get the
preset's new keys when you upgrade. A keymap [written from
nothing](#without-the-built-in-keys) has to bind every key you use in text, down
to `Enter` and `Backspace` in Insert.

#### Runyte's keys with a few changes

This is a whole configuration. It changes six things and leaves the rest of the
Runyte preset alone:

```yaml
keys:
  preset: runyte
  rebind:
    Space g: Leader G                  # the Git menu moves to Space G
  bind:
    normal:                            # also in Select, which inherits Normal
      Ctrl-p: open-file-picker         # the Finder on one key
      J: null                          # J does nothing
      F6:                              # copy the whole buffer
        steps: [select-all, clipboard-yank]
        description: Copy the whole buffer to the clipboard
      F8: {action: mode-enter, arg: delete-pending} # wait for what to delete
    insert:
      Alt-l: pane-focus-right          # go to the pane on the right while typing
    delete-pending:
      d: select-line                   # F8 d deletes the line
modes:
  delete-pending:
    inherits: normal
    motions: extend
    display-name: DEL
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
```

#### Vim's keys with a few changes

The Vim preset has modes of its own, so many of your keys go in other tables. A
key you bind in `normal` or `select` does nothing in text with this preset:

| Table | Keys for |
| --- | --- |
| `vim-normal` | Normal |
| `visual` | Visual |
| `insert`, `replace` | Insert and Replace, as in the Runyte preset |
| `op-motions` | Motions, in Normal, in Visual and after an operator such as `d` |
| `delete-pending`, `change-pending` and so on | The second key of one operator |

```yaml
keys:
  preset: vim
  bind:
    vim-normal:
      Ctrl-p: open-file-picker         # the Finder on one key
      K: show-documentation            # as in Vim; it needs a language server
      g c: {action: mode-enter, arg: comment-pending, keep-count: true} # wait
    op-motions:
      g l: move-line-end-down          # so d g l deletes to the end of the line
    delete-pending:
      x: select-lines-for-operator     # d x deletes the line, like d d
    comment-pending:
      c: select-lines-for-operator     # g c c comments the line
modes:
  comment-pending:                     # g c j or g c i p: comment what I select
    inherits: operator-pending         # the motions and text objects d has
    display-name: gc
    after-each: [toggle-comments, selection-collapse-start, {action: mode-enter, arg: normal}]
```

This `g c` takes the place of the preset's own, which moves the caret to the
middle of the window.

#### How a preset is put together

A preset is ordinary configuration with the same three sections you write
yourself:

| Section | What it says |
| --- | --- |
| `buffer-types` | Which modes each kind of buffer uses for Normal, Select, Insert and Replace |
| `modes` | Which modes there are, which mode each one gets keys from, and how it behaves |
| `keys.bind` | What each key does, one table per mode |

To see how they work together, follow `d w` through the Vim preset. Text uses
the mode `vim-normal` for Normal, so that is where `d` is looked up:

```yaml
# From the Vim preset
buffer-types:
  text: {normal: vim-normal, select: visual, insert: insert, replace: replace}
```

There, `d` enters a submode, and passes on a count and a register:

```yaml
# From the Vim preset
keys:
  bind:
    vim-normal:
      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}
```

The submode says what to do with the answer. `operator-pending` holds what `d`,
`c`, `y` and the other operators have in common, and `delete-pending` adds its
own `after-each`:

```yaml
# From the Vim preset, shortened
modes:
  operator-pending: {use-bindings: [op-motions, op-objects], motions: extend, leave-on-failure: true}
  delete-pending:
    inherits: operator-pending
    display-name: d
    after-each: [cut-selection, selection-collapse-start, {action: mode-enter, arg: normal}]
```

Now `w` is looked up. `delete-pending` has one of its own. If it hadn't,
Runyte would look in `operator-pending`, then in the shared tables
`op-motions` and `op-objects`:

```yaml
# From the Vim preset
keys:
  bind:
    delete-pending:
      d: select-lines-for-operator
      w: select-word-for-delete
```

It selects the word, `after-each` deletes it, and you are back in `vim-normal`.

To see where a key comes from in the editor, press `Space h k` and then the key,
such as `d`. `Space h m` shows the mode you are in and where its keys come from.
Neither works after Vim's `d`, which takes the next key itself: for those modes,
read the preset.

### The Vim preset in full

This is the file behind `keys.preset: vim`:
[`src/keymap/presets/vim.yaml`](../../src/keymap/presets/vim.yaml). It builds on
the modes and shared tables of [the Runyte
preset](#the-runyte-preset-in-full). Use it as a reference. To change a key, write
only that key in your own configuration, as [in the
examples](#complete-examples).

The website shows the whole file below. In the editor or on GitHub, follow the
link, or run [`:keymap-export`](#exporting-your-keymap) to write every key of
your own setup to a file.

<!-- file: src/keymap/presets/vim.yaml -->

### The Runyte preset in full

These are all the keys of `keys.preset: runyte`, the default, written as you
would write them yourself:
[`docs/keymaps/runyte.yaml`](../keymaps/runyte.yaml). It is long because it
names every buffer type and every list. The Finder, prompts and menus have their
keys under [`keys.ui`](#prompts-menus-and-other-controls) instead.

To find a key you use in text, look in these tables under `keys.bind`:

| Table | Keys for |
| --- | --- |
| `modal-keys` | Normal and Select, in text and almost everywhere else |
| `insert-keys` | Insert and Replace, and typing in a terminal |
| `directory`, `git-log`, `help` and so on | One buffer type, on top of `modal-keys` |
| `list` | The buffer list and the other result lists |

As with the Vim preset, use it as a reference and write only your changes.

The website shows the whole file below. In the editor or on GitHub, follow the
link, or run [`:keymap-export`](#exporting-your-keymap) to write every key of
your own setup to a file.

<!-- file: docs/keymaps/runyte.yaml -->

### Without the built-in keys

Everything above changes a preset: keys you do not mention keep the meaning they
have there. Set `keys.preset: null` to start without one, so the only keys that
do anything in text are the ones `bind` assigns. Leaving `preset` out is not the
same: it starts from the Runyte preset.

```yaml
keys:
  preset: null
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

#### What goes

Every built-in key in Normal, Select, Insert and Replace that `bind` could
assign goes, including the whole leader and window menus. So do the keys that
only explain that Runyte does something differently. Insert mode's editing
keys go too. Printable characters still type, but `Enter`, `Backspace`,
`Delete`, `Tab`, the arrows, `Home`, `End` and the page keys do nothing until
you bind them.

#### What stays

Other buffer types, lists and terminals keep their keys. Change them through
their own tables. Those buffer types also keep the shared keys they inherit,
so a directory listing, a Git page or help still moves, opens the command
palette and has the leader and window menus. What you bind in a shared table
such as `modal-keys` replaces those keys there too, and `null` removes them.
To change a key for one buffer type only, bind it in that buffer type's mode,
such as `keys.bind.directory`. Markdown inherits Normal, so it follows what
you bind there.

Keys under `keys.ui`, the `Tab` context menu and count digits stay. Keys you
don't bind in a terminal still reach the program.

Two exits stay, unless you rebind them. `Ctrl-\` (`Ctrl-4` on legacy
terminals) still returns to Normal mode. Inside a terminal, `Esc` belongs to
the program, so `Ctrl-\` is the only way out. With `editor.fast_pane_keys` on,
`Ctrl-h`, `Ctrl-j`, `Ctrl-k` and `Ctrl-l` keep moving between panes.

`rebind` is ignored, with a message for each entry, since there is no built-in
key left to move. `leader` and `window` still set what `Leader` and `Window`
mean in `bind`.

#### A way out is required

The text buffer type's Normal mode must reach `open-command-palette`. Every
other role it declares needs an exit whose every branch ends by entering that
Normal role. Roles it doesn't declare need no exit, and `Ctrl-\` counts as an
exit unless you rebind it. If an exit is missing, Runyte says so and keeps the
built-in keys underneath your `bind`.

`:write-config` keeps `preset: null` and writes only your own keys, without
the commented built-in examples.

### Presets of your own

A preset is a file with the same three sections you write in your configuration:
`keys`, `modes` and `buffer-types`. Save it as `presets.d/<name>.yaml` beside your
configuration file, and choose it by that name:

```yaml
# presets.d/colemak.yaml
keys:
  preset: runyte             # start from Runyte's keys
  bind:
    normal:
      n: move-down
      e: move-up
      i: move-right
```

```yaml
# config.yaml
keys:
  preset: colemak
```

`preset` inside the file says what it builds on: `runyte`, `vim`, or `null` for
nothing. It can't build on another preset of your own. Everything else you can write
under `keys` works in a preset too, such as `leader`, `rebind`, `macros` and `ui`.

Runyte puts the three together one mode at a time. If the same key is in the same
mode more than once, the first of these wins:

1. Your own configuration: `config.yaml` and `keybinds.d/`.
2. The preset you chose: `presets.d/colemak.yaml`.
3. What that preset builds on: `runyte`.

This only decides what is in each mode. Which mode a key comes from is decided when
you press it, as always. So your `Enter` in `modal-keys` doesn't replace the preset's
`Enter` in `directory`.

The settings page lists the presets in `presets.d`. Only the one you chose is read.
Run `:config-reload` after you change or add one.

#### Turn your keys into a preset

Cut the `keys`, `modes` and `buffer-types` sections out of `config.yaml` and put
them in `presets.d/<name>.yaml`. Then write `keys: {preset: <name>}` in
`config.yaml`. If you have files in `keybinds.d/`, move what is in them too.

The name can have letters, digits, dots, hyphens and underscores. It can't be
`runyte`, `vim` or `null`. Put quotes around a name that looks like a number, as in
`preset: '2'`.

#### Share it

A preset is one file of up to 1 MiB, so you can send it, or keep it in a Git
repository. Start it with a comment that says what it is for and which version of
Runyte you made it with. It can use the macros in your `macros.d`, but they don't come
along, so put them under its own `keys.macros` before you share it.

A key can run any program. Read a preset that somebody else made before you use it, as
you would read a shell script.

#### presets.d or keybinds.d?

| Directory | What's in it | When it's used |
| --- | --- | --- |
| `presets.d/` | Complete presets, one per file | Only the one you choose |
| `keybinds.d/` | Pieces of your own `keys` section | Always, all of them |

#### When a preset has a mistake

Runyte reports it with the name of the file, and leaves out only the part that is
wrong. What the preset builds on takes its place there.

If there is no preset with the name you chose, or its file can't be read, Runyte says
so and uses its own keys. It also puts its own keys under a preset that builds on
`null` and has no way to open the command palette or to leave a mode.

### Configured macros

A macro replays keys through your current keymap, starting in the current
mode and pane, as if you typed them. Define one under `keys.macros`, then bind
it with `{ macro: name }`:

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

`{ macro-keys: "..." }` writes the keys inline. An unknown name is an error.
Macro bindings work in every mode and buffer type that runs programs,
including terminal input, where the keys reach the program. Lists and merge
reviews can't run them. A macro can't be a step in a program, but a program
may end with `macro-replay` to replay a recorded register.

Plain characters are keys. Angle brackets name special keys: `<Esc>`,
`<Enter>`, `<Space>`, `<lt>` for `<`, and `<gt>` for `>`. Modifiers can be
short (`C-`, `A-`, `S-`, `D-`) or long (`Ctrl-`, `Alt-`, `Shift-`, `Super-`),
as in `<C-w>` and `<Shift-Left>`. Write shifted characters as they are, `A`
rather than `<S-a>`. Control characters need their named spelling.

A count repeats a macro. A register typed before it doesn't leak into its
keys or the next binding. Replay has the same limits on nesting and work as
recorded macros, and can be cancelled the same way.

#### Macro files

A file `macros.d/greeting.yaml` beside the configuration defines `greeting`:

```yaml
keys: "ihello<Esc>"
description: Insert a greeting
```

A name may be defined twice only if both definitions are identical.
Otherwise that name, and the keys bound to it, are rejected, and the error
names both places. Reloading the configuration rereads these files.

Names have 1-128 ASCII letters, digits, dots, hyphens or underscores, and
can't start with a dot. You can have 256 named macros, 10,000 keys per macro,
a description of 1,024 bytes without control characters, and 256 files of up
to 1 MiB in `macros.d`.

#### Saving and copying recordings

`:macro-save <name>` saves your last recording, and
`:macro-save <name> @<register>` saves a register (write `@<Space>` for the
space register and `@<lt>` for `<`). It writes `macros.d/<name>.yaml` beside
the loaded configuration, or the default one, and never overwrites a file.
Run `:config-reload` to use it, and bind a key to it with `{ macro: name }`.
Recordings with mouse events, pasted text or keys the notation can't write
back exactly can't be saved. Neither can empty or unfinished ones. The error
says why.

`:copy-macro <name>` copies a configured macro, `:copy-macro @<register>
[name]` copies a recording, and `:copy-macro` alone copies the last
recording. The clipboard gets a complete `keys.macros` entry. A recording is
named `macro-<register>` by default, or `macro-u<hex-codepoint>` when the
register can't be part of a name (`macro-u0040` for the default `@`
register).

`Space m l` and `:help macros` list recorded and configured macros with their
keys, description and source. `Enter` replays one. The action menu copies it
as YAML or, for a recording, saves it under a name you can edit.

`:keymap-export` includes every named macro and the keys bound to them.

### Discovering actions and bindings

`Space h` is the Help menu:

| Key | Command | What it does |
| --- | --- | --- |
| `Space h k` | `:describe-key` | Press a key and see what it runs, without running it. |
| `Space h a` | `:browse-actions` | Search every action. `Enter` shows its details, and `Tab` narrows to what works here. |
| `Space h m` | `:describe-mode` | Show the current mode, its parents and its settings. |
| (none) | `:copy-key-binding` | Copy the key you just described, as YAML. |

Describe key shows where the binding came from (file and line, when known),
its steps, and YAML you can paste. `Esc` cancels. Plugin bindings point to
their plugin configuration instead. The action browser shows each action's
plain keys, the programs it takes part in, and what it can do. The document
and the action's own checks can still stop it from running. `Space ?` still
opens contextual help.

To build your own bindings, start from the [Bindable action
reference](actions-reference.md#bindable-action-reference). It lists every
action, the modes it can be bound in, the options each step can take, and the
conditions a program can test.

#### Exporting your keymap

`:keymap-export [path]` writes everything in effect as YAML: bindings,
descriptions, modes, macros, `keys.ui` and `keys.pointer`. Without a path it
writes `keymap.yaml` beside your configuration file. It never replaces a
file, so pick another path to export again.

The file has `modes`, `buffer-types` and `keys` sections. Merge them into your
configuration, or use the file as one. `rebind` rules come out as plain keys
and `null`s. Exporting, loading and exporting again gives the same file. Load
it with the same preset, platform and `editor.fast_pane_keys` setting.

It leaves out planned and unsupported bindings, plugin bindings (which stay in
`plugins[].bindings`) and the fixed keys of prompts and menus. List and merge
review keys are included, and one left as the preset has it still counts as
the preset's. The export refuses to write more than 65,536 assignments.
Generated descriptions use action names and arguments, up to 1024 bytes, and
descriptions you wrote are kept.

Note that 0.5.0 can't load an export from a later release. It reports each
list, merge review or shared table (such as `common`) binding as an error and
leaves it out.

### Limits and errors

| Limit | Value |
| --- | --- |
| Assignments in `keys.bind`, across all files | 65,536 |
| Keys per sequence | 8 |
| Actions per binding | 16 |
| Argument length | 4,096 bytes. `insert-text` allows LF, CR and tab, and other arguments allow no control characters. |
| Conditional nesting | 4 levels |

Problems in `keys` never stop Runyte from starting. Malformed sections,
unknown fields, bad key spellings, defaults that don't exist, overlong
sequences and conflicts are reported in a `Key bindings` notification. The
problem section or rule is dropped and the built-in behavior stays. One bad
rule doesn't cancel the good ones, and conflicting rules are rejected whatever
their order. YAML syntax errors, and invalid settings outside `keys`, still
stop startup.

An empty list is rejected. Use `null` to remove a binding. Mode changes are
checked against every buffer type that can reach the key. A step that enters a
role the buffer type doesn't have is reported with the buffer type, mode, key
and role, and the preset's modes are put back. Remove or replace inherited
keys that enter a role before you leave that role out.

Help and key hints follow your bindings. Help lists each key's actions and
arguments, and key hints show the same descriptions, or a shorter wording where
one is too long to fit. A key you removed or replaced is no longer shown.
Teaching text shows another key for the action, or says it has none.

### Remembered verification

When you start Runyte with a new key configuration, it checks every binding
against the modes it can reach. It remembers a clean result in
`keymaps/verified` under its [cache
directory](configuration.md#keymap-verification-cache), so the next start with
the same build, platform and configuration skips that check. Building the
keymap and reporting problems always run. A broken or missing file just means
the check runs again. The file holds at most 64 results.

Delete `keymaps/verified` to force a fresh check. Development builds tell
builds apart by version and Git commit, so uncommitted changes to Runyte itself
can reuse an old result.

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
[Contents](README.md) · [Previous: Themes](themes.md) · [Next: Commands](commands.md)
