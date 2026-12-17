## Migrating to 0.6

Runyte 0.6 changes where your keys can be. This page lists each change and
what to write instead. If you upgrade from a version before 0.5, follow
[Migrating to 0.5](migrating-to-0.5.md) first.

A change here never stops Runyte from starting. Runyte reports what it no
longer reads in the `Key bindings` notification and loads the rest of your
configuration.

<a id="modes-and-keysbind-are-now-tables"></a>
### `modes` and `keys.bind` are now `key-tables`

In 0.5 a mode's properties were under `modes`, and its keys under `keys.bind`.
In 0.6 both go in one place: the mode's **table** under `key-tables`. A table has
its properties first, and then its keys under `bind`. A table is a mode when
the editor can be in it. Shared tables such as `modal` are tables too, with
keys and no mode of their own.

```yaml
# 0.5
keys:
  preset: vim
  bind:
    vim-normal:
      F5: { action: mode-enter, arg: scrolling }
    scrolling:
      j: view-scroll-down
      k: view-scroll-up
modes:
  scrolling:
    display-name: SCROLL
    leave-on-failure: true
```

```yaml
# 0.6
keys:
  preset: vim
key-tables:
  vim-normal:
    bind:
      F5: { action: mode-enter, arg: scrolling }
  scrolling:
    display-name: SCROLL
    leave-on-failure: true
    bind:
      j: view-scroll-down
      k: view-scroll-up
```

To move your configuration:

1. Add a `key-tables` section at the top level of the file, beside `keys`.
2. Move the properties of each mode under `modes` into a table with the same
   name.
3. Move the keys of each table under `keys.bind` into `bind` in the table with
   the same name.
4. Delete `modes`, and `bind` under `keys`.

A mode that had no properties and no keys becomes a table with nothing in it,
such as `scrolling: {}`.

The rest of `keys`, such as `preset` and `macros`, stays
where it is, and so does `buffer-types`. Do the same in a preset of your own
in `presets.d/`.

Runyte 0.6 doesn't read `modes`, or `bind` under `keys`. If your file still
has one, Runyte loads the rest of it, the `key-tables` included, and tells you
about each in the `Key bindings` notification:

```text
modes was removed in 0.6 and is not read; write each mode's properties in its table under key-tables (see "Migrating to 0.6" in the user guide)
keys.bind was removed in 0.6 and is not read; write each table's keys under bind in the table under key-tables (see "Migrating to 0.6" in the user guide)
```

In a preset of your own, the message starts with the name of the file, such
as `presets.d/mine.yaml:`. `:write-config` writes `modes` and `keys.bind`
back as they are; it doesn't move them for you.

Messages and `:describe-key` name a place as `key-tables` writes it, so a key is
`key-tables.text-normal.bind.F6` and a property is `key-tables.text-normal.display-name`:

```text
key-tables.text-normal.bind.F6: unknown command: no-such-action
```

`:keymap-export` and `:copy-key-binding` write `key-tables` too.

### `leader`, `window` and `rebind` are now variables

`keys.leader`, `keys.window` and `keys.rebind` are gone. The presets write their
menus with **variables**, names for keys, and you move a menu by giving its
variable other keys under `keys.variables`. The leader is the variable `Leader`,
and the window key is `Window`:

```yaml
# 0.5
keys:
  leader: Ctrl-x
  window: Ctrl-a
```

```yaml
# 0.6
keys:
  variables:
    Leader: Ctrl-x
    Window: Ctrl-a
```

`Leader x` and `Window x` in your tables mean what they did.

`rebind` moved keys of the preset to other keys. What you write instead depends
on what the rule moved:

| The `rebind` rule moved | What you write in 0.6 |
| --- | --- |
| `Space` or `Ctrl-w` | The variable `Leader` or `Window`, as above |
| A menu with a title, such as `Space g` or `Space l g` | Its variable, such as `Git` or `LspGoto`. The [Key binding reference](key-binding-reference.md#key-variables) lists them. |
| One key, such as `Space g l`, or a short key such as `,` | `null` on the key, and its action on the new key |

This moves the Git menu from `Space g` to `Space G`:

```yaml
# 0.5
keys:
  rebind:
    Space g: Leader G
```

```yaml
# 0.6
keys:
  variables:
    Git: Leader G
```

A key you remove and bind again goes in the table the preset has it in. Most of
the leader's keys are in `modal`, and `:describe-key` names the table of any key.
This moves the Git log from `Space g l` to `Space L`:

```yaml
# 0.5
keys:
  rebind:
    Space g l: Leader L
```

```yaml
# 0.6
key-tables:
  modal:
    bind:
      Git l: null
      Leader L: git-log
```

A variable moves only the keys written with it. With a variable of your own you
can write a menu of your own that moves in one line:

```yaml
keys:
  variables:
    Tools: Leader F5
key-tables:
  text-normal:
    bind:
      Tools a: select-all
      Tools b: open-buffer-picker
```

Runyte 0.6 doesn't read `leader`, `window` or `rebind`. If your file still has
one, Runyte loads the rest of it and tells you about each in the `Key bindings`
notification, as it does for `keys.bind`:

```text
keys.leader was removed in 0.6 and is not read; write variables: { Leader: KEY } under keys (see "Migrating to 0.6" in the user guide)
keys.window was removed in 0.6 and is not read; write variables: { Window: KEY } under keys (see "Migrating to 0.6" in the user guide)
keys.rebind was removed in 0.6 and is not read; move a menu with its variable under keys.variables, and one key with null and a binding of its action in its table under key-tables (see "Migrating to 0.6" in the user guide)
```

`:write-config` writes them back as they are. `:keymap-export` writes
`keys.variables`, and every key with the variables it was written with, such as
`Git g`.

### The leader alone is a key like any other

In 0.5 you couldn't bind the leader key alone in Normal or Select mode, and an
overlay list or a merge review took the leader as `Esc`. In 0.6 the leader is a
prefix like any other, and lists and merge reviews have entries for it:

| What you do | 0.5 | 0.6 |
| --- | --- | --- |
| `text-normal: {bind: {Space: save}}` | Refused | Saves. The leader's menu is gone in text, and the `Key bindings` notification tells you so. |
| `modal: {bind: {Space: save}}` | Refused | Reported as a conflict with the leader's keys, as for any prefix |
| Remove or change `Esc` in `list` | The leader follows `Esc` | The leader keeps closing the list while its filter is empty. `Leader: null` in `list` removes that. |
| Press the leader after the first key of your own sequence in a merge review | The review is cancelled | The keys pressed so far are dropped |

The entries are in the [table of the leader's jobs](key-binding-basics.md#the-leader).
A list entry can be there only while the filter is empty, with
[`when: input-empty`](key-binding-syntax.md#an-entry-that-is-there-only-sometimes).

A moved `Leader` now follows the rules of the other variables. Under
`keys.preset: null`, a buffer type keeps some keys of its own, such as `g b` in the
directory tree. `Leader: g` would hide the leader's Buffers menu there, so it is
reported and the leader stays on `Space`.

A `keys` section with a YAML tag, such as `keys: !mine {...}`, is now refused whole,
its `preset` included, and the `Key bindings` notification says so. Remove the tag.

Three reports in the `Key bindings` notification are advice and keep what you wrote: a
variable no key uses, a key of yours that hides a menu, and a list entry of the preset
that your variables would give filter text. They show at the info level, apart from
errors.

### The window key is a key like any other

In 0.5 a terminal kept the window key from its program by a rule of its own. In 0.6 one
rule covers every key: in a terminal, a key the current table binds goes to the editor,
and every other key goes to the program. The typing keys are now in three tables:

| Table | Where its keys work |
| --- | --- |
| `typing` | Wherever you type, terminals included: the `Window` menu, `Ctrl-\` to Normal, copy, and `Shift-Left`/`Shift-Right` |
| `text-typing` | In text only: the keys that edit text |
| `terminal-typing` | In terminals only |

What changes for you:

| What you do | 0.5 | 0.6 |
| --- | --- | --- |
| Remove or change a text editing key, such as `Ctrl-u: null` | Write it in `typing` | Write it in `text-typing`. In `typing` it no longer finds the key. |
| A key of yours meant for text only | Write it in `typing`, and terminals take it from the program too | Write it in `text-typing`, and terminals leave it to the program |
| `Shift-Left` in text, outside a persistent session | Says there is no persistent session | Does nothing. In a terminal it goes to the program, as in 0.5. |
| `Window: w`, or a key in a typing table that starts with a character, such as `j k` | `Window` refused for being a character; `j k` loads and loses the `j` | Reported and left out, because typed text stays text |
| A prefix of your own in a typing table | Works, without key hints | Opens the key hints |
| `Ctrl-w Ctrl-w` in a terminal | Says there is no such key | Sends `Ctrl-w` to the program, through the new action `terminal-send-key` |

With `keys.preset: null`, no key stays for being the window key or the way out of a
terminal any more:

| What | 0.5 | 0.6 |
| --- | --- | --- |
| `Ctrl-\` to Normal | Stayed | Gone, like the other keys of the preset |
| The fast pane keys, with `editor.fast_pane_keys` | Stayed | Gone |
| The window keys, copy and the session keys in a terminal | Stayed in terminals | Gone, so every key typed into a terminal reaches the program unless you bind it |
| The check for a way out | Text only | Also a way to Normal from typing in a terminal, and the palette in a terminal's Normal |

If your configuration has no way out of a terminal, Runyte puts its own keys under yours
and says which entries to add. For a terminal they are these two lines, under
`key-tables` (the second only if you removed `:` from a terminal's Normal mode):

```yaml
key-tables:
  terminal-typing:
    bind:
      'Ctrl-\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
  terminal-normal:
    bind:
      ':': open-command-palette
```

The message writes them as `key-tables.terminal-typing.bind: {'Ctrl-\': ...}`. A
terminal that sends `Ctrl-\` as `Ctrl-4` reaches the same entry. The example in
[Without the built-in keys](key-binding-advanced.md#without-the-built-in-keys) also has
one.

`Window` can also be several keys now, like any variable. Help in a terminal now lists
exactly the keys the terminal takes from the program, so a key you removed no longer shows
there.

### Menu titles are entries in a table

In 0.5 the titles of the menus in the key hints, such as "Goto" for `g`, came from a
`namespaces` section that only the built-in preset could have. In 0.6 a title is an
entry on the prefix, in the table that has the menu's keys:

```yaml
key-tables:
  modal:
    bind:
      Space g: { menu: Git }
```

Your configuration couldn't give a title in 0.5: a `namespaces` section there was
ignored, or rejected your `keys`. In 0.6 Runyte reports a `namespaces` section in
your configuration or a preset file once and doesn't read it. Write each title as a [`menu`
entry](key-binding-basics.md#prefixes-and-menus) instead, then delete the section.

### A `null` on a prefix keeps the keys after it

In 0.5, with the Vim preset, `g: null` removed all the preset's keys that start with
`g`. In 0.6 a `null` removes only that exact key, as it always did over Runyte's own
keys. The keys after it stay. On a prefix, the `null` removes the menu's title.

To remove a whole menu, give each key in it `null`.

### A display name needs a character that shows

In 0.6 a mode's `display-name` follows the rules of a menu title. It needs at least one
character that shows, and it can't have invisible format characters, such as a
zero-width space or a right-to-left override. A name that breaks this rule is reported,
the same way a name over 64 bytes is.

### `keybinds.d/` is no longer read

Runyte 0.5 read every `.yaml` file in a `keybinds.d/` directory beside the
configuration file and added it to your `keys` section. Runyte 0.6 doesn't
read the directory. If it is still there and has `.yaml` files, or Runyte
can't list what is in it, Runyte tells you once each time it loads the
configuration.

Move the keys the files hold into the `key-tables` section of your configuration file, and
their other settings into `keys`, or move both into a [preset of your
own](key-binding-advanced.md#presets-of-your-own) in `presets.d/`. Then delete the
directory. When two files set the same key, keep the one from the file that came last in
name order, since that is the one 0.5 used. A `keybinds.d` file also won over the keys
written in the configuration file itself, so where both set a key, keep the one from
`keybinds.d`.

```yaml
# 0.5: keybinds.d/normal.yaml
bind:
  normal:
    F5: save
```

```yaml
# 0.6: config.yaml
key-tables:
  text-normal:
    bind:
      F5: save
```

`:write-config` now writes your keys in the configuration file too, and
doesn't write the built-in keys as comments any more.

### Shared tables have new names

The presets' shared tables have names without `-keys`:

| 0.5 | 0.6 |
| --- | --- |
| `modal-keys` | `modal` |
| `insert-keys` | `typing`, or `text-typing` for the keys that edit text |
| `git-browser-keys` | `git-lists` |
| `git-browser-visual` (Vim preset) | `git-lists-visual` |

Change the name wherever you wrote it: as the name of a table under `key-tables`,
in `inherits` and `use-bindings`, in `buffer-types`, in `mode-enter`
and in an `if: {mode: ...}` condition. Runyte leaves out a table under an old
name, and an `inherits` or `use-bindings` that names one, and tells you the
new name. In the other places the old name is a mistake like any unknown
mode, and the message adds the new name.

`modal`, `typing`, `git-lists` and `git-lists-visual` are now the names of
built-in tables. If you made a mode of your own with one of these names,
rename it first. Otherwise your properties change the built-in table, and
its keys work in every mode that inherits it. Runyte doesn't report this.

```yaml
# 0.5
keys:
  bind:
    modal-keys:
      F9: open-navigator
```

```yaml
# 0.6
key-tables:
  modal:
    bind:
      F9: open-navigator
```

### Modes are named after their buffer type and role

Every mode now has the name of its buffer type and its role. The four modes of text
were `normal`, `select`, `insert` and `replace`, and are now `text-normal`,
`text-select`, `text-insert` and `text-replace`. The Normal mode of every other buffer
type ends in `-normal`: `directory` is now `directory-normal`, and `git-log` is
`git-log-normal`. Select modes such as `directory-select` keep their names, and so do
`terminal-insert`, `terminal-replace`, the shared tables and the Vim preset's own
tables, such as `vim-normal` and `visual`.

| 0.5 | 0.6 |
| --- | --- |
| `normal` | `text-normal` |
| `select` | `text-select` |
| `insert` | `text-insert` |
| `replace` | `text-replace` |
| `directory` | `directory-normal` |
| `directory-tree` | `directory-tree-normal` |
| `terminal` | `terminal-normal` |
| `markdown` | `markdown-normal` |
| `git-conflict-markdown` | `git-conflict-markdown-normal` |
| `commit-message` | `commit-message-normal` |
| `diff` | `diff-normal` |
| `media` | `media-normal` |
| `pdf-pages` | `pdf-pages-normal` |
| `settings` | `settings-normal` |
| `help` | `help-normal` |
| `workspace-search` | `workspace-search-normal` |
| `git-conflict-file` | `git-conflict-file-normal` |
| `git-revision-diff` | `git-revision-diff-normal` |
| `git-status` | `git-status-normal` |
| `git-branches` | `git-branches-normal` |
| `git-worktrees` | `git-worktrees-normal` |
| `git-log` | `git-log-normal` |
| `git-network` | `git-network-normal` |
| `git-blame` | `git-blame-normal` |
| `git-stash` | `git-stash-normal` |
| `git-comparison` | `git-comparison-normal` |
| `git-conflicts` | `git-conflicts-normal` |
| `git-merge-review` | `git-merge-review-normal` |
| `git-merge-detail` | `git-merge-detail-normal` |
| `git-merge-input` | `git-merge-input-normal` |

Change the name wherever you wrote it as a table: as the name of a table under
`key-tables`, in `inherits` and `use-bindings`, as a mode under `buffer-types`, in
`mode-enter` and in an `if: {mode: ...}` condition. Runyte leaves out a table under an
old name, and an `inherits` or `use-bindings` that names one, and tells you the new
name. A table under an old name is not read as a new table of your own:

```text
normal was renamed to text-normal in 0.6; left out: key-tables.normal (see "Migrating to 0.6" in the user guide)
```

A buffer type under `buffer-types` that uses an old name for one of its modes is left
out as a whole, so it keeps the preset's modes, and the message names it. This catches
`insert: insert, replace: replace`, which [Migrating to 0.5](migrating-to-0.5.md) showed:

```text
insert was renamed to text-insert in 0.6; left out: buffer-types.directory (see "Migrating to 0.6" in the user guide)
```

In `mode-enter` and in a condition the old name is a mistake like any unknown table, and
the message adds the new name.

The short form of a buffer type, such as `commit-message: plain`, now takes the modes of
text for the other three roles: `text-select`, `text-insert` and `text-replace`. With the
Vim preset that makes Select the Visual mode of text, where 0.5 gave Runyte's Select.

`normal`, `select`, `insert` and `replace` are still the names of the four roles. On the
left under `buffer-types`, as in `text: {normal: text-normal}`, and in `mode-enter` and
`if: {mode: ...}`, they mean the role, as before, so `{action: mode-enter, arg: normal}`
needs no change. The other old names are still the names of buffer types, so
`buffer-types.directory` and `if: {buffer-type: directory}` stay as they are.

```yaml
# Before: the old names
key-tables:
  plain:
    inherits: commit-message
  normal:
    bind:
      F6: { action: mode-enter, arg: directory }
```

```yaml
# After: the new names
key-tables:
  plain:
    inherits: commit-message-normal
  text-normal:
    bind:
      F6: { action: mode-enter, arg: directory-normal }
```

With the Vim preset, text now starts in `text-normal` and `text-select`. They have no keys
of their own and inherit `vim-normal` and `visual`, so the keys you bound there still work.
`visual-line` and `visual-block` inherit `text-select`, and Markdown's modes inherit the
modes of text, as in the Runyte preset. A key you bind in `text-normal` works in text and
Markdown with either preset.

A mode of your own gets its role from the mode of text it inherits. If it inherited
`visual`, it was in the Select role in text. Now it is in Normal, because text starts in
`text-select`. Let it inherit `text-select` to keep Select, and `text-normal` in place of
`vim-normal` for Normal:

```yaml
key-tables:
  my-visual:
    inherits: text-select    # was: visual
```

The 30 new names are the names of built-in tables. If you made a mode of your own with
one of them, such as `text-normal`, rename it first. Otherwise your properties change the
built-in table, and its keys work in every mode that inherits it.

### A buffer type takes the roles it leaves out from `default`

In 0.5 a buffer type had only the roles you wrote for it. In 0.6 a role you leave out
comes from `default` under `buffer-types`, and the presets put `text-insert` and
`text-replace` there. With the Runyte preset it comes from `default`, not from what the
preset has for that buffer type. With the Vim preset or a preset of your own, your entry
first merges with what that preset writes for the buffer type.

| You write, with the Runyte preset | In 0.5 | In 0.6 |
| --- | --- | --- |
| `text: {normal: kak-normal, insert: kak-insert}` | No Select and no Replace | No Select, and Replace is `text-replace` |
| `terminal: {normal: terminal-normal, select: terminal-select}` | No Insert and no Replace | Insert is `text-insert`, not `terminal-insert`, and Replace is `text-replace` |
| A merge review with only `normal` and `select` | No Insert and no Replace | Insert and Replace come from `default` |
| Any of these, with `keys.preset: null` instead | Only the roles you wrote | The same. The presets' `default` doesn't reach a buffer type you write there. |

Write a role yourself where `default` has the wrong mode for it, and write `null` for a
role the buffer type shouldn't have:

```yaml
buffer-types:
  git-merge-review: {normal: git-merge-review-normal, select: git-merge-review-select, insert: null, replace: null}
```

You no longer need to write Insert and Replace when they are `text-insert` and
`text-replace`:

```yaml
# Before: every role written out
buffer-types:
  commit-message: {normal: plain, select: commit-message-select, insert: text-insert, replace: text-replace}
```

```yaml
# After: Insert and Replace come from default
buffer-types:
  commit-message: {normal: plain, select: commit-message-select}
```

See [Roles a buffer type leaves out](key-binding-reference.md#roles-a-buffer-type-leaves-out).

### Overlay lists take sequences

In 0.5 a key in an overlay list, such as the buffer list, was one key. In 0.6 it can be
a sequence of up to 4 keys, and a prefix can have a menu title:

| What you do | 0.5 | 0.6 |
| --- | --- | --- |
| `list: {bind: {F5 Down: list-last}}` | Refused | Works |
| `list: {bind: {F5: {menu: Rows}}}` | Not possible | Gives `F5` its title in the key hints |
| `list: {bind: {x: list-next}}` | Works, and `x` no longer typed | Refused. Write `x: { steps: [list-next], when: input-empty }`, or use a key that doesn't type. |
| Type `Meta-x` or `Hyper-x` in a list's filter | Types `x` | Types nothing, so you can bind it |

The rules are in [Keys in lists](key-binding-reference.md#keys-in-lists).

### Keys in menus, prompts and confirmations

The built-in keys of menus, prompts and confirmations now follow two rules.
A key either works whatever other modifiers you hold, or it works only as
written. And controls of one kind, such as all the action menus or all the
confirmations, share the same keys. These keys changed:

- In every action menu, `Down` and `Ctrl-n` move down, and `Up`, `Ctrl-p`
  and `Shift-Tab` move up, whatever other modifiers you hold. `j` and `k`
  move too, but only on their own: `Alt-j` no longer moves. `Enter` runs the
  selected action with any modifiers, `Ctrl-Enter` included. The context and
  path menus didn't have `Ctrl-n` and `Ctrl-p` before, and the "open with",
  buffer, terminal and session menus didn't have `j` and `k`.
- The close question in lists and the question when a plugin's document is
  reloaded use the same keys as the menus, except that `Tab` moves to the
  next answer. `Shift-Enter` and `Ctrl-Enter` now answer too.
- In the command palette and the other prompts, `Esc`, `Enter`, `Backspace`,
  `Delete`, the arrow keys, `Home`, `End`, `Tab` and `Shift-Tab` work
  whatever modifiers you hold. `Ctrl-Enter` accepts, `Ctrl-Backspace` deletes
  one character and `Ctrl-Left` moves one character. `Alt-b` and `Alt-f`
  move by a word only on their own.
- When you type a branch or worktree name to confirm, `Ctrl-b`, `Ctrl-f`,
  `Ctrl-a` and `Ctrl-e` move the cursor, as they do in prompts.
- `Ctrl-c` cancels every confirmation except the directory tree's delete
  question, the stash confirmation and the tree's pane-number question
  included, whatever other modifiers you hold.
- Overwriting a plugin's remote document accepts `Enter` with any modifiers.
  A held key still never accepts it.
- In plugin forms, pickers, choice fields and confirmations, `Enter`, `Esc`,
  `Ctrl-c` and the arrow keys work whatever modifiers you hold, so
  `Shift-Enter` submits or confirms. A held key still never does. In forms,
  `Ctrl-b`, `Ctrl-f`, `Ctrl-a` and `Ctrl-e` move the cursor. In a choice
  field, `Ctrl-b` and `Ctrl-f` change the choice. In a plugin picker,
  `Ctrl-n` and `Ctrl-p` move with any modifiers, and `Tab` moves to the next
  row.
- In the review of a directory edit, `Shift-Tab` moves up.
- In the session list, `Tab` moves to the next session.
- In the Finder, `Tab` still switches the mode, and `Ctrl-Tab` and the other
  modified forms of `Tab` move to the next row.
- `Shift` no longer changes a letter key in any control: `Shift-Space` toggles
  a plugin choice field, `Shift-Ctrl-c` stops a running macro, and
  `Shift-Ctrl-n` and `Shift-Ctrl-p` scroll the key hints.
- In the directory tree's delete question, `Enter` and `Esc` cancel whatever
  modifiers you hold. `y`, `Y`, `n` and `N` answer only on their own:
  `Meta-y` and `Hyper-y` no longer delete.

If you write plugins: forms, confirmations and remote-document overwrites
are now accepted by a physical `Enter` with or without modifiers. What makes
the press count is unchanged. It has to be physical and fresh, on a frame the
person has seen, and generated input still can't approve.

`Shift-Tab` and `BackTab` are now one key in the control tables. Either
spelling matches what your terminal sends when you press Shift-Tab. In 0.5 a
`Shift-Tab` there never matched, because terminals report Shift-Tab as
`BackTab`.

### `keys.ui` is now control tables

In 0.5 the keys of prompts, menus, confirmations and the other controls were
lists under `keys.ui.<owner>.<action>`. In 0.6 each control has a table under
`key-tables`, like a mode, and each entry binds keys to an action of that
control. Runyte reports a `keys.ui` it finds and doesn't read it.
[Prompts, menus and other controls](key-binding-reference.md#prompts-menus-and-other-controls)
has the tables and their actions.

In 0.5 a list replaced the action's keys. In 0.6 your entries add to the
built-in ones, so write an entry for each key you want and `null` for each
built-in key you don't. Here `next` loses `Down` and `Ctrl-n`, `accept` loses
`Tab`, and the command palette loses its cancel keys, as the 0.5 lists said.

```yaml
# 0.5
keys:
  ui:
    completion:
      next: [Ctrl-j]
      accept: [Ctrl-y]
    command-prompt:
      cancel: []
```

```yaml
# 0.6
key-tables:
  completion:
    bind:
      Ctrl-j: next
      Any-Down: null
      Any-Ctrl-n: null
      Ctrl-y: accept
      Any-Tab: null
  command-prompt:
    bind:
      Any-Esc: null
      Any-Ctrl-c: null
```

Some owners now share a table. `buffer-actions`, `terminal-actions` and
`session-actions` are `list-actions`. `text-prompt` and `path-prompt` are
`prompt`, which the other prompts inherit. `file-picker` and `finder` are
`picker`. `session-directory` and `session-inventory` are `session-picker`.
`confirmation` and `stash-confirmation` are `confirmation`. `list-close` and
`provider-reload` are `question`. `grammar-prefix` and `key-hints` are
`prefix`. `macro-replay` is `macro-running`. `pane-resize` and `pane-move`
are `pane-preview`. Controls that share a table share your entries too, so one
key can't mean one thing in the file picker and another in the Finder.

A table's keys also reach the tables that inherit it. An entry in `menu` works
in every action menu and question. An entry in `confirmation` also reaches the
review of a directory edit, the tree's destination question and the overwrite
of a plugin's document. An entry in `prompt` reaches the pickers, the typed
confirmations and the plugin forms. To keep a key out of one of them, write
`null` for it in that table.

What else changed:

| 0.5 | 0.6 |
| --- | --- |
| A key was one keystroke, and an action had a list of up to 32 | An entry can be a sequence of up to 4 keys and run up to 8 steps, in the controls that take them |
| A key you listed matched only as written | `Any-Esc: back` works whatever other modifiers you hold, and `Esc: back` only as written |
| The leader cancelled 19 controls, and replacing `cancel` removed it | The leader's cancel is an entry, `Leader: cancel`, in those tables. `Leader: null` in a table removes it there. |
| A leader on a key another action had took the key | A leader on a key that its table, or a table that inherits it, writes for another action is refused, and the leader stays on `Space`: `Enter`, `j`, `k` or `Tab` for the menus, `y` or `n` for the tree's delete question, `P` for the review of a directory edit. Over the navigation keys and the prompt keys the leader still wins. In a desktop document preview the leader and the window key keep it open wherever you put them; on one of the preview's own keys the preview's action wins, and Runyte tells you. |
| A leader on `Enter` still accepted when overwriting a plugin's document | Refused, as above |
| A mistake left out the owner's whole list | A mistake leaves out only its entry |
| Keys in `keys.ui` couldn't use variables | Variables work here as in every table |

### `keys.pointer` is now `pointer`

In 0.5 each mouse action had a list of gestures under `keys.pointer`. In 0.6
the mouse gestures go in the top-level `pointer`, with one table for each of
eight regions of the screen, such as `pane`, `text` or `media`. Each entry
binds one gesture to an action of its region. Runyte reports a `keys.pointer` it finds and doesn't read it.
[Mouse gestures](key-binding-reference.md#mouse-gestures) has the tables and
the rules.

In 0.5 a list replaced the action's gestures. In 0.6 your entries go over the
built-in ones, so write `null` for each built-in entry you don't want, and an
entry for each gesture you do want.

```yaml
# 0.5
keys:
  pointer:
    pane-extend: [Ctrl-Alt-LeftDrag]
    select: [LeftDrag]
    extend: [Ctrl-LeftDrag]
    open-link: [Alt-MiddleClick]
    tree-open: [MiddleDoubleClick]
    copy: []
```

```yaml
# 0.6
pointer:
  pane:
    Alt-Shift-LeftDrag: null
    Ctrl-Alt-LeftDrag: pane-extend
  text:
    Any-LeftDrag: null
    Any-Shift-LeftDrag: null
    LeftDrag: select
    Ctrl-LeftDrag: extend
    Ctrl-LeftClick: null
    Super-LeftClick: null
    Alt-MiddleClick: open-link
    Any-RightClick: null
  tree:
    Any-LeftDoubleClick: null
    MiddleDoubleClick: tree-open
```

What else changed:

| 0.5 | 0.6 |
| --- | --- |
| Default gestures were described in words, such as "any modifiers" | They are entries, such as `Any-LeftDrag: select` and `Any-Shift-LeftDrag: extend` |
| Actions in one group couldn't share a gesture, and a clash kept the whole group's defaults | One entry decides each gesture: an exact one first, then the `Any-` entry with the most modifiers. Two `Any-` entries for different actions that tie are an error, and only your entries for that trigger in that region are left out. |
| `open-link` and `copy` could list the same gesture: the desktop window opened the link and a terminal copied | They are in one table and can't share a gesture |
| An unknown action rejected the whole section | A mistake leaves out only its entry or its region's table |
| A preset could have `keys.pointer` | The mouse gestures belong to the editor. A preset can't have them, and Runyte reports a `pointer` in a preset. |
| Each action took at most 192 gestures | Each region takes at most 256 entries, built-in ones included |

In 0.5 removing a gesture from one action could leave it to nobody. In 0.6 a
broader `Any-` entry of another action can pick it up. Write
`ignore` for a gesture that should do nothing, as in `Shift-LeftDrag: ignore`.

### Plugin commands can be bound in key tables

Nothing you wrote for 0.5 changes here: `plugins[].bindings` works as before.
In 0.6 you can also bind a plugin command in a key table by its full name,
such as `F12: plugin.case.uppercase`. Such an entry turns off the key the
plugin offers for that command. The
[plugins chapter](plugins.md#binding-keys-to-plugin-commands) explains how.

<!-- navigation -->
[Contents](README.md) · [Previous: Migrating to 0.5](migrating-to-0.5.md) · [Next: Project layout](project-layout.md)
