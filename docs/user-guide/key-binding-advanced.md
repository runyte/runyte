## Advanced

This chapter is for building a keymap of your own, when changing keys isn't enough. It
assumes you have read [How it works](key-binding-syntax.md#how-it-works).

| You want | Read |
| --- | --- |
| A key that runs several actions | [Action sequences](#action-sequences) |
| To give one step its own count or register | [Options for one step](#options-for-one-step) |
| A key that does one thing here and another there | [One key with two jobs](#one-key-with-two-jobs) |
| To leave a mode for one command and come back | [Temporary modes](#temporary-modes) |
| Other keys for one kind of buffer | [Named modes and buffer types](#named-modes-and-buffer-types) |
| The same keys in several modes | [Sharing binding tables](#sharing-binding-tables) |
| A key that waits for the next one, like Vim's `d` | [Submodes](#submodes-and-completion-programs) |
| No keys but your own | [Without the built-in keys](#without-the-built-in-keys) |
| A complete keymap to keep or to share | [Presets of your own](#presets-of-your-own) |
| A file with all the keys you have now | [Exporting your keymap](#exporting-your-keymap) |

Start from a preset and add to it. The [complete examples](#complete-examples) show
what that looks like, for Runyte's and for Vim's keys. The exact rules and limits are
in the [reference](key-binding-reference.md#programs).

The other examples are for the Runyte preset. Their keys in `text-normal` and
`text-select` work in text with the Vim preset too.

### Complete examples

Start from a preset, `runyte` or `vim`, and write only what you want to be
different. Everything you don't mention keeps working, and you get the
preset's new keys when you upgrade. A keymap [written from
nothing](#without-the-built-in-keys) has to bind every key you use in text, down
to `Enter` and `Backspace` in Insert.

#### Runyte's keys with a few changes

The [Specification](key-binding-syntax.md#specification) explains the words
used here.

This is a whole configuration. It changes six things and leaves the rest of the
Runyte preset alone:

```yaml
keys:
  preset: runyte
  variables:
    Leader: Ctrl-x                     # every Space menu moves to Ctrl-x
key-tables:
  text-normal:                              # also in Select, which inherits Normal
    bind:
      Ctrl-p: open-file-picker         # the Finder on one key
      J: null                          # J does nothing
      F6:                              # copy the whole buffer
        steps: [select-all, clipboard-yank]
        description: Copy the whole buffer to the clipboard
      F8: {action: mode-enter, arg: delete-pending} # wait for what to delete
  text-insert:
    bind:
      Alt-l: pane-focus-right          # go to the pane on the right while typing
  delete-pending:
    inherits: text-normal
    motions: extend
    display-name: DEL
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
    bind:
      d: select-line                   # F8 d deletes the line
```

#### Vim's keys with a few changes

The Vim preset has tables of its own, so many of your keys go in other tables. A key
you bind in `text-normal` or `text-select` works in text only:

| Table | Keys for |
| --- | --- |
| `vim-normal` | Normal, in almost every buffer |
| `visual` | Visual, in almost every buffer |
| `text-normal`, `text-select` | Normal and Visual in text |
| `text-insert`, `text-replace` | Insert and Replace, as in the Runyte preset |
| `op-motions` | Motions, in Normal, in Visual and after an operator such as `d` |
| `delete-pending`, `change-pending` and so on | The second key of one operator |

```yaml
keys:
  preset: vim
key-tables:
  vim-normal:
    bind:
      Ctrl-p: open-file-picker         # the Finder on one key
      K: show-documentation            # as in Vim; it needs a language server
      g c: {action: mode-enter, arg: comment-pending, keep-count: true} # wait
  op-motions:
    bind:
      g l: move-line-end-down          # so d g l deletes to the end of the line
  delete-pending:
    bind:
      x: select-lines-for-operator     # d x deletes the line, like d d
  comment-pending:                     # g c j or g c i p: comment what I select
    inherits: operator-pending         # the motions and text objects d has
    display-name: gc
    after-each: [toggle-comments, selection-collapse-start, {action: mode-enter, arg: normal}]
    bind:
      c: select-lines-for-operator     # g c c comments the line
```

This `g c` takes the place of the preset's own, which moves the caret to the
middle of the window.

### Action sequences

A key can run several actions, one after another. Write them as a list:

```yaml
key-tables:
  text-normal:
    bind:
      F6: [select-all, clipboard-yank]
```

What a key runs is called a **program**. This one is a list. It runs the actions
themselves and doesn't press any keys, so it keeps working when you change your other
keys.

#### Selection and mode steps

Actions that select or edit text don't change the mode. Runyte's own keys have a step
for that, as you can see in the preset:

| Key | Its program |
| --- | --- |
| `%` | `[select-all, {action: mode-enter, arg: select}]` |
| `d` | `[cut-selection, {action: mode-enter, arg: normal}]` |
| `Esc` | `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]` |

So decide which mode your key should end in, and write that step yourself. With
`F6: select-all` you have everything selected and are still in Normal.

When you leave Insert or Select with a key of your own, put
`fit-selection-for-normal-mode` before the step into Normal, as `Esc` does. It puts the
caret on a character, where Normal expects it.

You don't have to start from nothing. Run `:describe-key` (`Space h k`), press a key
that does almost what you want, and then run `:copy-key-binding` to copy its program.

#### Arguments instead of prompts

Some actions ask for something, such as a character or a pattern. Give them an `arg`
and they don't ask:

```yaml
key-tables:
  text-normal:
    bind:
      F6: [{action: find-next-char, arg: ":"}, move-right]
      F7: [{action: search-regex, arg: "TODO|FIXME"}, yank]
      F8: {action: surround-replace, arg: '(]'}
```

`F6` goes to the character after the next colon. `F7` finds the next `TODO` or `FIXME`
and copies it. `F8` changes the round brackets around the caret to square ones.

| Actions | What to write in `arg` |
| --- | --- |
| `find-next-char`, `find-previous-char`, `find-till-next-char`, `find-till-previous-char`, `replace-char` | One character |
| `surround-add`, `surround-delete` | One character |
| `surround-replace` | Two characters, the old one and the new one |
| `register-select`, `macro-record`, `macro-replay` | The name of a register, which is one character |
| `search`, `search-regex`, `search-workspace`, `search-workspace-regex` | A pattern |
| `search-cursor-forward`, `search-cursor-backward` | A regular expression |
| `selections-keep-matching`, `selections-remove-matching` | A regular expression |
| `terminal-search`, `terminal-search-regex`, `directory-tree-search` | A pattern |
| `join-selections` | The text to put between the joined lines. `""` puts nothing there. |
| `insert-text` | The text to insert, which can have several lines |

Write a character as itself, so a space is `" "`. A pattern can't be empty.

Other actions and colon commands take an argument too. The `arg` column of the [action
reference](actions-reference.md#action-reference) says what each one takes. An
argument never answers a question such as whether to delete a file.

`insert-text` inserts at every caret and leaves selected text alone. To replace the
selection, put `delete-selection` before it.

#### Steps after a prompt

Leave `arg` out, and the list waits for you. This asks for a pattern, and then deletes
every match:

```yaml
key-tables:
  text-normal:
    bind:
      F6: [search, cut-selection, {action: mode-enter, arg: normal}]
```

Press `F6`, type a pattern and press `Enter`. If you press `Esc`, or nothing matches,
the list stops there.

These actions can wait in a list: `search`, `search-regex`, `search-cursor-forward`,
`search-cursor-backward`, `selections-keep-matching`, `selections-remove-matching`,
`join-selections`, `terminal-search`, `terminal-search-regex` and
`directory-tree-search`. So can the actions that wait for one character, such as
`find-next-char`, but not `macro-replay`.

After a `search` or `search-regex` that finds something you are in Select. After the
others you are in the mode you started from. [Prompts in a
program](key-binding-reference.md#prompts-in-a-program) has the details.

#### What has to come last

Some actions start work that goes on in the background, or ask you something in a way
that a list can't wait for. They can only be its last step:

- pickers, confirmations, the command palette, and the Git, rename, settings and file
  prompts,
- `save`, `pipe`, workspace search, and the actions that ask a language server, such as
  `goto-definition`,
- plugin commands, `macro-replay`, `repeat-last-change` and `goto-word`,
- `pane-split-vertical` and `pane-split-horizontal`.

If one of them is in the middle, Runyte reports the key when it loads your
configuration. The [action reference](actions-reference.md#action-reference)
says `last` in the Position column for these actions.

Going to another pane or opening help is done at once, so `[pane-focus-right, move-left]`
and `[show-help, move-file-end]` work.

With an argument, an action that only opened a prompt can stand anywhere. So
`{action: terminal-rename, arg: build}` can have steps after it. `pipe` can't, because
its program still runs in the background.

#### When a step fails

The list stops. `[select-inside-parentheses, move-right]` doesn't move the caret when
there are no parentheses around it, and a search that finds nothing doesn't go on to
the step that deletes the match.

What ran before that stays. If the first step deleted something, it stays deleted.

To go on after a step that fails, add `continue-on-failure: true` to that step. [Options
for one step](#options-for-one-step) shows how to write it.

#### Counts

If you type a count, the first action that can use one takes it, and the others run
once:

| You press | With `F6: [yank, move-right, move-right]` |
| --- | --- |
| `F6` | Copies, then moves two characters |
| `3 F6` | Copies, then moves three characters and one more |

`yank` doesn't take a count, so it goes to the first `move-right`. A register that you
type before the key works the same way. If no action can use them, they are dropped.

#### Undo

One `u` undoes everything the key did, in each buffer it changed. If the key leaves you
in Insert or Replace, what you type there belongs to the same step. After
`[delete-selection, {action: mode-enter, arg: insert}]`, one `u` takes away your text and
brings back what you deleted.

<a id="per-step-count-register-and-motion-selection"></a>
### Options for one step

A step can say for itself which count and register it uses, and whether it selects.
Write such a step in curly brackets:

```yaml
key-tables:
  text-normal:
    bind:
      F6:
        - {action: move-right, count: 2, extend: true}
        - {action: yank, register: a}
        - {action: move-right, count: inherit, extend: false}
```

`F6` selects to the second character on the right and copies that into register `a`.
Then it moves on without selecting. It moves as far as the count you typed, so `5 F6`
moves five characters.

| Option | What it does |
| --- | --- |
| `count: 2` | Runs the action with this count |
| `count: none` | Runs it without a count, also if you typed one |
| `count: inherit` | Uses the count you typed before the key |
| `register: a` | Uses this register. `none` and `inherit` work as for `count`. |
| `extend: true` | The motion selects what it moves over, whatever the mode does. `false` only moves. |
| `exclusive: true` | The motion leaves out the last character, [as in Vim](key-binding-reference.md#exclusive) |
| `continue-on-failure: true` | The list goes on even if this step fails |

Not every action takes every option. The [action
reference](actions-reference.md#action-reference) has a column for each, and
Runyte reports an option that doesn't fit. The details are under [Step
options](key-binding-reference.md#step-options).

### Mode entry and conditional programs

`mode-enter` changes the mode and keeps the selection. Its `arg` is one of the four roles,
`normal`, `select`, `insert` and `replace`, or the name of a mode. With a role, you get
the mode that the buffer uses for it. In an image or a PDF, entering Select starts a
selection, and in a terminal it lets you go through the output.

This starts a new line from Normal, and leaves you typing on it:

```yaml
key-tables:
  text-normal:
    bind:
      F6: [{action: mode-enter, arg: insert}, insert-newline]
```

`insert-newline` works only while you type, so it has to come after the step that enters
Insert.

#### One key with two jobs

A program can look at where you are before it does something. `F7` copies the
selection if there is one, and the whole buffer if there is none:

```yaml
key-tables:
  text-normal:
    bind:
      F7:
        if: selection-has-text
        then: [yank]
        else: [select-all, yank]
```

It works in Select too, because Select inherits Normal. Both `then` and `else`
have to be there. Write `[]` if there is nothing to do.

| Condition | Is true when |
| --- | --- |
| `{mode: select}` | You are in this role, or in a [submode](#submodes-and-completion-programs) that inherits it. Any other name means exactly that mode. |
| `{buffer-type: directory}` | The pane shows this buffer type |
| `selection-has-text` | Something is selected. A caret on a character doesn't count. |
| `multiple-selections` | There are two or more selections |
| `selection-linewise` | Whole lines are selected |
| `register-empty` | There is nothing in the register you chose, or in the unnamed one |
| `read-only` | You can't edit the text here |
| `recording-macro` | You are recording a macro |

There are [a few more](actions-reference.md#condition-contracts), for lists, the directory
tree, images and PDFs. They work only there. `media-at-fit` is one of them. This key
zooms back out if you have zoomed in, and leaves the image or PDF if you see all of it:

```yaml
key-tables:
  media-normal:
    bind:
      F6: {if: media-at-fit, then: [media-leave], else: [media-fit]}
```

#### Temporary modes

Usually you stay in a mode until you leave it. With `temporary`, Runyte takes you
back by itself. There are two kinds:

![Two ways to enter a mode for a moment. With temporary: true, x in Normal enters Select, more x keys stay there, and j returns to Normal before it moves. With temporary: command, Ctrl-o in Insert enters Normal, g g runs there as the one command, and you are back in Insert.](https://runyte.com/images/guide/temporary-modes.svg)

`temporary: true` lasts while you keep selecting lines. Runyte's own `x` works
this way. It selects the line and enters Select temporarily:

```yaml
key-tables:
  text-normal:
    bind:
      F6:
        - select-line
        - {action: mode-enter, arg: select, temporary: true}
```

Press `F6` and the status line shows `SEL`. Press `x` to add the next line, and you
are still in Select. Press `j`, and Runyte goes back to Normal before it moves, so `j`
moves the caret and doesn't extend the selection.

| What you do next | What happens |
| --- | --- |
| Select more lines or paragraphs with `x`, `X` or `m i p`, or undo and redo a selection | You stay in the temporary Select |
| Cut, copy or paste, or select something new, such as everything | You stay in Select, and it is no longer temporary. That's why Runyte's `d` has a step to Normal. |
| Enter a mode with a key of its own, such as `v` | The temporary Select is over |
| Most other things, such as moving or `indent` | Runyte goes back to the mode you came from, and then runs the key |

Because of the last row, a key that starts with `if: {mode: select}` doesn't see the
temporary Select. Ask for `selection-has-text` if you want to know whether something is
selected.

`temporary: command` lasts for one command:

```yaml
key-tables:
  text-insert:
    bind:
      Ctrl-o: {action: mode-enter, arg: normal, temporary: command}
```

While you type, press `Ctrl-o` and then `g g`. The caret goes to the start of the file,
and you are back in Insert. The Vim preset has this key already.

One command can be several keys. `Ctrl-o d w` deletes a word and comes back, if your `d`
is [an operator](#an-operator-like-vims-d). Runyte also takes you back if the
key fails or isn't bound. After a `v`, it takes you back when you have used or cancelled
the selection. If the command itself enters Insert or Replace, you stay there.

If you go to another pane or buffer, Runyte no longer takes you back.

### Named modes and buffer types

Make a mode of your own when you want keys for one role in one kind of buffer, such as
typing in Markdown, or when a buffer should behave differently. Write it as a new table
under `key-tables`, and say who uses it under `buffer-types`.

#### A key only while you type Markdown

Markdown shares `text-insert` with all other text. Give it an Insert mode of its own:

```yaml
key-tables:
  markdown-insert:
    inherits: text-insert             # everything else works as before
    unbound-keys: pass-to-buffer # a key without a binding is typed
    bind:
      Alt-b: { action: insert-text, arg: "**" }
buffer-types:
  markdown:
    normal: markdown-normal
    select: markdown-select
    insert: markdown-insert
```

What you write for a buffer type replaces what the Runyte preset has for it, so write
Normal and Select too. With the Vim preset or a preset of your own, it merges role by role
with what that preset writes for the buffer type, if it writes anything. Replace isn't
written here, so it comes from
[`default`](key-binding-reference.md#roles-a-buffer-type-leaves-out): `text-replace`.

With the Runyte preset, a role you leave out comes from `default`, not from the preset's
entry for the buffer type, so a `terminal` you write without Insert types in `text-insert`,
not in `terminal-insert`. With the Vim preset or a preset of your own, a role you leave out
comes first from what that preset writes for the buffer type, and then from `default`.

#### Another Normal mode for one buffer type

Here moving in a commit message doesn't select what you move over. Only the mode for
Normal is new. Select is the one the buffer type already had, and Insert and Replace
come from `default`:

```yaml
key-tables:
  plain:
    inherits: commit-message-normal
    motions: move
buffer-types:
  commit-message:
    normal: plain
    select: commit-message-select
```

There is a short form, `commit-message: plain`. Be careful with it: it doesn't keep the
other three, but sets them to the modes of text, `text-select`, `text-insert` and
`text-replace`. A commit message would lose its own Select mode.

You don't need a new mode to change a property of one that exists. Write the
property in the table of that mode. This does the same for Markdown:

```yaml
key-tables:
  markdown-normal:
    motions: move
```

All the properties are listed under [Mode
properties](key-binding-reference.md#mode-properties).

#### How null and inheritance combine

A key in your mode hides the same key in the mode it inherits from. What happens to
longer keys that start with it depends on what you write:

| You write in your mode | The parent's `Space g` menu |
| --- | --- |
| `Space g: null` | Stays. `null` removes only a key that is exactly `Space g`, and the parent has no such key. |
| `Space g: save` | Is gone, because `Space g` runs an action now. The `Key bindings` notification says which menu your key hides. |
| `Space g l: null` | Loses one key, `Space g l` |

It works the other way round too. A key either runs an action or starts longer keys, so
a longer key in your mode hides a shorter one that the mode inherits:

| You write in your mode | The parent's `x` |
| --- | --- |
| `x x: save` | Does nothing in your mode, because `x` waits for the next key now. The `Key bindings` notification says which key yours hides. |
| `Esc x: save` | Not possible while `Esc` runs something. Your key is reported and left out, and `Esc` stays. |

These keys stay, as `Esc` does, also when you bound them yourself:

- a key that opens the command palette,
- a key that only goes back to Normal, with nothing else but steps that change the
  selection or move the caret,
- a key that runs the same steps as `Esc` does there, such as one that closes a list.

A key that does more, such as copying before it goes back to Normal, is hidden like any
other. So is a key that runs a macro, whatever the macro does.

To have a key like `Esc x` anyway, write `Esc: null` beside it. Make sure that another key
still takes you out of the mode.

The modes that inherit yours get the longer key too. With the Runyte preset, `x x` in
`text-normal` works in Select as well.

To bring back a key you removed in a parent, bind it again in the mode where you
want it.

<a id="merging-and-reloading"></a>
#### Rules for modes

- In a table of the preset you write only what you want to change. The other
  properties and keys stay as they are in the preset.
- Under `buffer-types` you write each role the buffer type has, or [the short
  form](#another-normal-mode-for-one-buffer-type). A role you leave out comes from
  `default`, and a role written `null` is one the buffer type doesn't have.
- If you set `inherits` for a mode of the Git lists, let it inherit `git-lists`, or it
  won't get the keys you bind there. With the Vim preset, the mode for Visual, such as
  `git-log-select`, has to inherit `git-lists-visual`. A complete keymap that you exported
  from an earlier version sets all of them.
- A table has one parent at most, and it can't be its own parent in a roundabout way.
- A table name has up to 64 letters, digits, hyphens and underscores.
- If your modes or `buffer-types` would leave Normal in text without a key for
  `open-command-palette`, you couldn't fix your configuration from inside Runyte. So
  Runyte leaves out those changes and says so.

#### Keys while you type in a terminal

Most keys go to the program in the terminal. The ones the terminal's table binds don't.
These tables decide which:

| Table | Where its keys work |
| --- | --- |
| `typing` | Wherever you type, terminals included |
| `terminal-typing` | In terminals only |
| `text-typing` | In text only, so terminals give these keys to the program |

The preset's `Window` menu, `Ctrl-\` to Normal and copy are in `typing`. The keys for
editing text, such as `Enter`, `Tab` and the arrows, are in `text-typing`. This takes two
keys in terminals only:

```yaml
key-tables:
  terminal-insert:
    bind:
      F6: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
      F7 h: pane-focus-left
      Ctrl-4: null
      'Ctrl-\': null
```

`F6` takes you to Normal, as `Ctrl-\` does in the preset, and `F7 h` goes to the pane on
the left. The program no longer gets `F6`, and not `F7` either, because a longer key
starts with it.

The two `null` lines give `Ctrl-\` back to the program. (Some terminals send `Ctrl-4`
for it, so it has both names.) Don't remove it without another key to Normal, such as
`F6` here.

### Sharing binding tables

A table inherits from one other table. With `use-bindings` it can also borrow the keys
of several more, without their properties and without what they inherit:

```yaml
key-tables:
  motions:
    bind: {h: move-left, l: move-right}
  text-normal: {use-bindings: [motions]}
  operator: {use-bindings: [motions], motions: extend}
```

`motions` is a table for keys that two modes need. `text-normal` only moves with them.
`operator` selects with the same keys, because it has `motions: extend`.

Runyte looks for a key in this order, and the first one it finds wins:

1. the mode itself,
2. the tables in `use-bindings`, from left to right,
3. the table it inherits from, and then what that one borrows, and so on.

A `null` in a borrowed table counts as well. Borrowing goes one step: you don't get the
keys that the borrowed table inherits or borrows itself.

The Vim preset uses this for motions, and for the keys you bind in [all the Git
lists](key-binding-basics.md#keys-for-all-the-git-lists). [Vim
modes](key-binding-syntax.md#vim-modes) shows how.

### Submodes and completion programs

Vim's `d` waits. You press it, and the next key says what to delete: `w` for a word, `d`
for the line. That is more than a two-key sequence such as `g g`, because after `d` you
can press any key that selects something, with a count of its own.

The two presets differ here:

| Preset | Deleting a word |
| --- | --- |
| Runyte | Select first, then act: `w` selects the word and `d` deletes it. `d` never waits. |
| Vim | Act first, then say on what: `d` waits, and `w` answers. `c`, `y`, `>` and others wait in the same way. |

This section builds such a key on the Runyte preset. If you want all of Vim's
keys, [choose the Vim preset](vim-preset.md). To add one more key that waits to the Vim
preset, see [its example](#vims-keys-with-a-few-changes).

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
key-tables:
  text-normal:
    bind:
      d: {action: mode-enter, arg: delete-pending} # d enters the new mode
  delete-pending:                    # a new mode; the name is up to you
    inherits: text-normal                 # it has all of Normal's keys...
    motions: extend                  # ...and every motion selects, j and l too
    display-name: DEL                # the status line shows this
    after-each:                      # after each key that finishes here:
      - cut-selection                #   delete what it selected,
      - {action: mode-enter, arg: normal} # and go back to Normal
    bind:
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
key-tables:
  text-normal:
    bind:
      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}
  delete-pending:
    inherits: text-normal
    motions: extend
    display-name: DEL
    after-each: [cut-selection, {action: mode-enter, arg: normal}]
    bind:
      d: select-line
      i: null                        # i no longer enters Insert here...
      i w: select-inside-word        # ...so it can start i w
```

`keep-count` and `keep-register` pass on the count and the register you typed
before `d`. Without them, both are gone once `d` has run. The next key uses
them. If you type a count there too, the two are multiplied, so `3 d 2 w` deletes six
words.

`i: null` removes the `i` that the submode inherits from Normal, in this submode only.
[A key can't do both](key-binding-basics.md#replacing-a-menu-in-one-mode): run an action, and
start a longer key such as `i w`.

<a id="when-after-each-runs"></a>

#### What happens after each key

It depends on how the key ends:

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
pane or buffer. The [scrolling
mode](key-binding-basics.md#the-z-prefix) in Basics works that way.

Any mode can have an `after-each`, not only a submode. The rest of the rules are in the
reference, for [submodes](key-binding-reference.md#submode-details) and for
[`after-each`](key-binding-reference.md#after-each-details).

#### When a submode stops working

Every key that works in a submode runs its `after-each`, so one mistake there can turn
off many keys at once. If that happens after a change or an upgrade, open the
`Key bindings` notification and fix the error about `after-each` first.

| Mistake in `after-each` | What stops working |
| --- | --- |
| A step that can't run at that point, such as one for Normal after a step that enters Insert | Your keys that work in the submode: the ones you bound in it, and the ones you bound in the modes it inherits or borrows. If it inherits `text-normal`, that includes your keys for Normal. Keys that enter another mode keep working |
| The same mistake in the `after-each` of a preset's mode, such as `text-normal` | The properties you wrote in the table of that mode. Your other tables and your keys stay |
| An action that doesn't exist | Every property you wrote in `key-tables`, and your `buffer-types`. Your submode keeps only the keys you bound in it: it inherits nothing, and no `after-each` runs |

The preset's own keys keep working in all these cases. With the Vim preset, a
submode that inherits `operator-pending` and has a step that can't run is left
out as a whole, with the keys you bound in it. The key that enters it stops
working too.

#### What d w does in the Vim preset

The Vim preset is built from the same parts. Text uses the mode `text-normal` for
Normal. It has no keys of its own and inherits `vim-normal`, so that is where `d` is
found:

```yaml
# From the Vim preset
buffer-types:
  text: {normal: text-normal, select: text-select}
```

There, `d` enters a submode, and passes on a count and a register:

```yaml
# From the Vim preset
key-tables:
  vim-normal:
    bind:
      d: {action: mode-enter, arg: delete-pending, keep-count: true, keep-register: true}
```

The submode waits for a motion, and then runs its `after-each`. `operator-pending` holds what `d`,
`c`, `y` and the other operators have in common, and `delete-pending` adds its
own `after-each`:

```yaml
# From the Vim preset, shortened
key-tables:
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
key-tables:
  delete-pending:
    bind:
      d: select-lines-for-operator
      w: select-word-for-delete
```

It selects the word, `after-each` deletes it, and you are back in `vim-normal`.

To see where a key comes from in the editor, run `:describe-key` (`Space h k`) and press the key,
such as `d`. `:describe-mode` (`Space h m`) shows the mode you are in and where its keys come from.
Neither works after Vim's `d`, which takes the next key itself: for those modes,
read the preset.

### Without the built-in keys

With `preset: null` you start without a preset. The only keys that do anything in
text are the ones you bind:

```yaml
keys:
  preset: null
key-tables:
  text-normal:
    bind:
      ":": open-command-palette
      i: [{action: mode-enter, arg: insert}, selection-collapse-start]
      h: move-left
      l: move-right
  text-select:
    bind:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
  text-insert:
    bind:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
      Enter: insert-newline
      Backspace: delete-char-backward
  text-replace:
    bind:
      Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
  terminal-typing:
    bind:
      'Ctrl-\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]
```

It is the most work of all the ways to change your keys, and you won't get the keys of
new features when you upgrade. If you want only a few keys gone, remove them with `null`.

<a id="what-goes"></a>
#### What goes and what stays

| Where | What you have left |
| --- | --- |
| Normal and Select, in text and Markdown | None of the preset's keys, not even the `Space` and `Ctrl-w` menus. Markdown keeps its own `?`. |
| Insert and Replace | Characters are typed. `Enter`, `Backspace`, `Delete`, `Tab`, the arrows, `Home`, `End` and the page keys do nothing. |
| Directories, Git pages, help and other buffer types | All their keys, also the ones for moving and the menus |
| Overlay lists, such as the buffer list | All their keys |
| Typing in a terminal | None. Every key goes to the program, apart from the ones you bind in `typing`, `terminal-typing` or `terminal-insert`. |
| Prompts, menus and the mouse | All of them. They are in the [control tables](key-binding-reference.md#prompts-menus-and-other-controls) and [`pointer`](key-binding-reference.md#mouse-gestures), which belong to the editor. |

To change the keys that stay in directories and the other buffer types, bind them in
`modal`, or in the buffer type's own mode, such as `directory-normal`. `null` removes them.

<a id="what-stays"></a>
A few more things stay:

- Counts, and `Tab` for the actions under the caret.
- The variables `Leader` and `Window` stay, so that you can write `Leader x` and
  `Window x` in your tables and move them with `keys.variables`.

#### A way out is required

Runyte checks that you can't lock yourself out:

| Where | What it needs |
| --- | --- |
| Normal in text | A key for `open-command-palette` |
| Select, Insert and Replace in text | A key that always ends in Normal |
| Insert and Replace in a terminal | A key that always ends in Normal. `Esc` goes to the program there, so bind another key, such as `Ctrl-\` in `terminal-typing`. |
| Normal in a terminal | A key for `open-command-palette`. A terminal gets `:` from `modal`, unless you remove it. |

A key you bind in `typing` works in text and in terminals, so one entry there can be the
way out of Insert and Replace in both.

If one is missing, Runyte puts its own keys under yours and says which entries to add, each with the table it goes in, as in `key-tables.text-normal.bind: {':': open-command-palette}`.

### Presets of your own

A preset is a file with the same three sections you write in your configuration:
`keys`, `key-tables` and `buffer-types`. Save it as `presets.d/<name>.yaml` beside your
configuration file, and choose it by that name:

```yaml
# presets.d/colemak.yaml
keys:
  preset: runyte             # start from Runyte's keys
key-tables:
  text-normal:
    bind:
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
under `keys` works in a preset too, such as `variables` and `macros`, and so do
control tables under `key-tables`. A preset can't have `pointer`.

Runyte puts the three together one table at a time. If the same key is in the same
table more than once, the first of these wins:

1. Your own configuration: `config.yaml`.
2. The preset you chose: `presets.d/colemak.yaml`.
3. What that preset builds on: `runyte`.

This only decides what is in each table. Which table a key comes from is decided when
you press it, [as always](key-binding-syntax.md#when-two-tables-have-the-same-key). So
your `Enter` in `modal` doesn't replace the preset's `Enter` in `directory-normal`.

The settings page lists the presets in `presets.d`. Only the one you chose is read.
Run `:config-reload` after you change or add one.

#### Turn your keys into a preset

Cut the `keys`, `key-tables` and `buffer-types` sections out of `config.yaml` and put
them in `presets.d/<name>.yaml`. Then write `keys: {preset: <name>}` in
`config.yaml`. Leave `pointer` in `config.yaml`: the mouse gestures belong to
the editor, and a preset can't have them.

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

#### When a preset has a mistake

Runyte reports it with the name of the file, and leaves out only the part that is
wrong. What the preset builds on takes its place there.

If there is no preset with the name you chose, or its file can't be read, Runyte says
so and uses its own keys. It also puts its own keys under a preset that builds on
`null` and has no way to open the command palette or to leave a mode.

### Exporting your keymap

`:keymap-export` writes all the keys you have now to `keymap.yaml`, beside your
configuration file: the preset's keys and your own in `key-tables`, beside the properties of
each mode, your macros and the entries you wrote in control tables, and the mouse gestures under `pointer`. Use it to look something up,
or as the start of a [preset of your own](#turn-your-keys-into-a-preset). If you export
from the Vim preset, write `preset: vim` under `keys` at the top, because the file
doesn't say what it was made from.

Give it a path to write somewhere else, as in `:keymap-export ~/keys.yaml`. It never
replaces a file.

You can load the file as a configuration, or copy parts of it into yours. Use it with the
same preset, the same operating system and the same `editor.fast_pane_keys`.

- Every variable is written with its keys under `keys.variables`, and every key with
  the variables it was written with, such as `Git g`.
- The keys a plugin offers and those under `plugins[].bindings` are left out. Your
  table entries for plugin commands are written as you wrote them.
- The control tables have only your entries. Their built-in entries belong to the
  editor, so they are there whatever the file says.
- `pointer` has the mouse gestures as they are now, built-in ones included.
- Runyte 0.5 doesn't read `key-tables`. It leaves out the keys and modes of an export from
  0.6, and doesn't say so.

<!-- navigation -->
[Contents](README.md) · [Previous: Syntax](key-binding-syntax.md) · [Next: Key binding reference](key-binding-reference.md)
