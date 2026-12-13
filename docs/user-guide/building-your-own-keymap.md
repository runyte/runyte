## Building your own keymap

This chapter is for when changing keys isn't enough: you want a mode of your own,
an operator like Vim's `d`, or a complete preset. It assumes you have read [How
key bindings work](how-key-bindings-work.md).

Start from a preset and add to it. The [complete examples](#complete-examples) show
what that looks like, for Runyte's and for Vim's keys.

### Complete examples

Start from a preset, `runyte` or `vim`, and write only what you want to be
different. Everything you don't mention keeps working, and you get the
preset's new keys when you upgrade. A keymap [written from
nothing](#without-the-built-in-keys) has to bind every key you use in text, down
to `Enter` and `Backspace` in Insert.

#### Runyte's keys with a few changes

[Key binding syntax](custom-key-bindings.md#key-binding-syntax) explains the words
used here.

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

### Named modes and buffer types

Make a mode of your own when you want keys for one role in one kind of buffer, such
as typing in Markdown, or when a buffer should behave differently. Declare it under `modes`, and
say who uses it under `buffer-types`.

#### A key only while you type Markdown

Markdown shares `insert` with all other text. Give it an Insert mode of its own:

```yaml
modes:
  markdown-insert:
    inherits: insert             # everything else works as before
    unbound-keys: pass-to-buffer # a key without a binding is typed
buffer-types:
  markdown:
    normal: markdown
    select: markdown-select
    insert: markdown-insert
    replace: replace
keys:
  bind:
    markdown-insert:
      Alt-b: { action: insert-text, arg: "**" }
```

Write all four roles. A list under `buffer-types` replaces the preset's whole list
for that buffer type.

#### Another Normal mode for one buffer type

Here moving in a commit message doesn't select what you move over. Only `normal` is
new. The other three are the ones the buffer type already had:

```yaml
modes:
  plain:
    inherits: commit-message
    motions: move
buffer-types:
  commit-message:
    normal: plain
    select: commit-message-select
    insert: insert
    replace: replace
```

There is a short form, `commit-message: plain`. Be careful with it: it doesn't keep the
other three, but sets them to `select`, `insert` and `replace`. A commit message would
lose its own Select mode, and with the Vim preset you would get Runyte's `select` and
not Visual.

You don't need a new mode to change a property of one that exists. This does the
same for Markdown:

```yaml
modes:
  markdown:
    motions: move
```

All the properties are listed under [Mode
properties](key-binding-reference.md#mode-properties).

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
are set under [`keys.ui`](key-binding-reference.md#prompts-menus-and-other-controls), not as modes.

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
such as `i w` (see [How bindings are resolved](how-key-bindings-work.md#from-the-preset-to-your-keys)).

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

#### What d w does in the Vim preset

Text uses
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

The submode waits for a motion, and then runs its `after-each`. `operator-pending` holds what `d`,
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
Runyte would look in `operator-pending`, then in the borrowed tables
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

To see where a key comes from in the editor, run `:describe-key` (`Space h k`) and press the key,
such as `d`. `:describe-mode` (`Space h m`) shows the mode you are in and where its keys come from.
Neither works after Vim's `d`, which takes the next key itself: for those modes,
read the preset.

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

### Without the built-in keys

With `preset: null` you start without a preset. The only keys that do anything in
text are the ones you bind:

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
assign goes, including the whole leader and window menus. Insert mode's editing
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
Runyte preset underneath your `bind`.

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

This only decides what is in each mode. Which mode a key comes from is decided when you
press it, [as always](how-key-bindings-work.md#when-two-modes-have-the-same-key). So
your `Enter` in `modal-keys` doesn't replace the preset's `Enter` in `directory`.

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

### Exporting your keymap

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

<!-- navigation -->
[Contents](README.md) · [Previous: How key bindings work](how-key-bindings-work.md) · [Next: Key binding reference](key-binding-reference.md)
