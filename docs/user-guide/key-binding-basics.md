## Basics

Most people need only what is in this chapter: choose a preset, change or move a few
keys, and write a macro.

All of it goes in your `config.yaml`: your keys under `tables`, and the preset
and the other settings for all keys under `keys`. The [Configuration
chapter](configuration.md#where-the-configuration-lives) says where that file is. After a
change, run `:config-reload`.

The examples are for the Runyte preset. With the [Vim preset](vim-preset.md), a key in
`text-normal` or `text-select` works in text too, and `vim-normal` and `visual` hold the
keys of Normal and Visual in almost every buffer.

### Presets

A **preset** is a complete set of keys to start from. Your own keys go on top of it,
so you only write what you want to be different.

```yaml
keys:
  preset: vim
```

| `keys.preset` | You start with |
| --- | --- |
| `runyte` | Runyte's own keys. You also get them when you leave `preset` out. |
| `vim` | Keys close to Vim's. See [The Vim-style preset](vim-preset.md). |
| `null` | No keys in text but your own. See [Without the built-in keys](key-binding-advanced.md#without-the-built-in-keys). |
| A name of your own | The preset in `presets.d/<name>.yaml`. |

You can also switch presets in the settings page, `:settings`.

#### Use somebody else's preset

1. Read the file. A key can run any program on your computer, so treat a preset
   like a shell script.
2. Put it in the `presets.d` directory beside your configuration file, for example
   as `presets.d/colemak.yaml`.
3. Write `preset: colemak` under `keys`, and run `:config-reload`.

Your own keys still go on top, so you can change a key without touching the
file. To make a preset, see [Presets of your
own](key-binding-advanced.md#presets-of-your-own).

<a id="quick-examples"></a>
### Bind

`bind` gives a key something to do. You need it most of the time.

#### Try it

1. Open your `config.yaml`. If there is none yet, create it.
2. Add this and save:

   ```yaml
   tables:
     text-normal:
       bind:
         Ctrl-p: open-file-picker
   ```

3. Run `:config-reload`.
4. Press `Ctrl-p`. The Finder opens.

`text-normal` is the **table** the key is in. A table holds keys, and a table the editor
can be in is a **mode**: in Normal mode, in a text file, the editor is in `text-normal`.
A mode is named after the kind of buffer and the role, here `text` and Normal. `bind` holds the
table's keys.
`Ctrl-p` is the **key**, and `open-file-picker` is the **action** it runs - one thing
Runyte can do, with a name.

#### Finding the name of an action

| You know | Do this |
| --- | --- |
| A key that already does it | Run `:describe-key` (`Space h k`) and press the key. |
| Roughly what it's called | Run `:browse-actions` (`Space h a`) and type. |
| Nothing yet | Look through the [Action reference](actions-reference.md#action-reference). |

`:describe-key` only shows what the key does, it doesn't run it. After it, run
`:copy-key-binding` to copy that key as YAML, ready to paste into your
configuration.

#### Several actions

Write a list. The actions run in order. This copies the whole buffer to the system
clipboard:

```yaml
tables:
  text-normal:
    bind:
      F6: [select-all, clipboard-yank]
```

Add a description and Runyte shows it in help and key hints:

```yaml
tables:
  text-normal:
    bind:
      F6:
        steps: [select-all, clipboard-yank]
        description: Copy the whole buffer
```

#### An action with an argument

Some actions need to know more, such as which file to open. This sorts the selected
lines with the `sort` program:

```yaml
tables:
  text-normal:
    bind:
      Alt-s: { action: pipe, arg: sort }
```

<a id="key-binding-recipes"></a>
#### Recipes

Each of these is a single key:

```yaml
tables:
  text-normal:
    bind:
      F10: { action: theme, arg: mocha }      # switch to a theme
      F11: { action: open, arg: README.md }   # open a file
      F2: { action: help, arg: key-actions }  # show the list of actions
      F7: yank                                # copy and stay where you are
      Alt-a: [select-line, insert-line-end]   # select a line, type at its end
```

`theme`, `open` and `help` are commands. You bind one by its name without the colon. The
reference [lists them](actions-reference.md#colon-commands).

The usual `y` also drops the selection and goes back to Normal mode. `yank` on its own
does neither, so `F7` keeps the selection.

#### Remove or move one key

To remove a key, give it `null`. `J` joins lines, and now it does nothing:

```yaml
tables:
  text-normal:
    bind:
      J: null
```

To move it, also bind its action to the new key:

```yaml
tables:
  text-normal:
    bind:
      J: null
      Alt-j: join-lines
```

To move a whole menu at once, see [Rebind](#rebind).

#### Where a key works

Under `tables`, the name of the table says where the key works. So far that was
`text-normal`. These are the ones you need most often:

| Where the key should work | With Runyte's keys | With Vim's keys |
| --- | --- | --- |
| Normal mode in text | `text-normal`, in Markdown too | `text-normal` |
| Normal mode in almost every buffer | - | `vim-normal` |
| Only Select (Visual) mode in text | `text-select` | `text-select` |
| While typing text | `text-insert` | `text-insert` |
| Everywhere you are not typing: text, directories, Git pages, help | `modal` | `modal`, for keys Vim doesn't use |
| One kind of buffer, such as a directory listing | `directory-normal` | `directory-normal` |

The reference has [the complete
table](key-binding-reference.md#where-a-key-works-in-full), with the names for
terminals, the Git lists and the buffer list.

`text-insert` is for typing text, and `terminal-insert` is for typing in a terminal. Both
inherit `typing`, so a key you bind there works in both. In a terminal, most other keys
go to the program. `typing` is a **shared table**: no buffer uses it directly, so it is
not a mode, and modes inherit its keys. `modal` and `git-lists` are shared tables too.

This opens the Navigator with `F9` from anywhere, terminals included:

```yaml
tables:
  modal:
    bind:
      F9: open-navigator
  typing:
    bind:
      F9: open-navigator
```

A key in `text-normal` works in Select mode too, unless `text-select` has the same key.
With the Vim preset this is different: a key in `text-normal` or `vim-normal` doesn't work
in Visual, so bind it in `text-select` or `visual` too. [How it works](key-binding-syntax.md#how-it-works) explains why, and
[What the modes inherit](key-binding-reference.md#what-the-modes-inherit) shows every
mode with the mode it inherits from.

#### Keys for all the Git lists

The Git status, the branch list, the log and six more are **Git lists**. Each one is a
buffer in a pane, with a Normal and a Select mode of its own, and the keys of
`modal` work there too. `git-lists` is one place for a key that should
work in all of them. This adds `Alt-j` and `Alt-k` for moving, and gives `Alt-j`
another use in the log:

```yaml
tables:
  git-lists:
    bind:
      Alt-j: move-down
      Alt-k: move-up
  git-log-normal:
    bind:
      Alt-j: git-log-next-page # only in the log
```

The Git lists are the status, branches, worktrees, log, network, blame, stashes, the
comparison of two revisions, and the list of files with conflicts. Diffs, commits,
files with conflicts, commit messages and the merge review don't get these keys.

The Git lists don't use the keys of `list`. That table is for the **overlay lists**,
such as the buffer list and the lists of symbols and diagnostics, which open in an
overlay above the pane. An overlay list has no Normal or Select mode, and the letters
you type there filter it. A Git list is a buffer like a file, so it takes its keys from
tables, and `git-lists` is one of them. The Finder has keys of its own, under
[`keys.ui`](key-binding-reference.md#prompts-menus-and-other-controls).

A key that a Git list has itself wins. `Enter` checks out a branch in the branch list
and opens a commit in the log. If you bind `Enter` in `git-lists`, both stay as
they are. Yours works only where there is no other `Enter`, as in the stash list. To
change it in the log, bind it in `git-log-normal`.

With the Vim preset, a key in `git-log-normal` works in Normal only. For Visual, bind it in
`git-log-select` too. A key in `git-lists` also replaces Visual's own key of
that name, such as `y` or `d`. [Vim modes](key-binding-syntax.md#vim-modes)
explains why.

#### Prefixes and menus

Many keys in Runyte are two or three keys pressed one after another, such as `g d`
or `Space g g`.

| Word | What it means | Example |
| --- | --- | --- |
| **Prefix** | The key or keys you press first | `Space g` |
| **Menu** | All the keys that start with the same prefix | The Git menu: `Space g g`, `Space g l`, `Space g b` and so on |
| **Key hints** | The popup that shows the menu after you press its prefix | What you see after `Space g` |

You make a menu by binding its keys. Here `F5` becomes a prefix, with two keys in
its menu:

```yaml
tables:
  text-normal:
    bind:
      F5 a: select-all
      F5 b: open-buffer-picker
```

The key hints show a menu's title on its prefix's row, such as "Goto" for `g`. To give
your menu one, write `menu` and the title in the place of an action:

```yaml
tables:
  text-normal:
    bind:
      F5: { menu: My tools }
      F5 a: select-all
      F5 b: open-buffer-picker
```

Now `F5` reads "My tools" in the key hints, in help and in `:describe-key`. Runyte's own
titles are written the same way, in the `modal` table of the preset.

A title follows the same rules as a key:

| You write | What happens |
| --- | --- |
| A title in a shared table, such as `modal` | Every table that inherits it shows the title |
| Another title for the same prefix in a table that inherits it | That table and the ones that inherit it show yours |
| `null` on the prefix | The title is gone in that table and the ones that inherit it. The keys in the menu stay. |
| A title on a key that runs an action | Reported. The title is left out, and the key keeps its action. |
| A title on a key that starts no key | Reported, and left out |

The [Key binding reference](key-binding-reference.md#menu-titles) lists the limits of a
title.

#### Replacing a menu in one mode

A key either runs an action or is a prefix. If you bind an action to a prefix, its whole
menu is gone in that mode.

That can be what you want. `Ctrl-w` is the prefix of the window menu, also while you
type. In a shell, `Ctrl-w` deletes a word, and this makes it do the same in Insert mode:

```yaml
tables:
  text-insert:
    bind:
      Ctrl-w: delete-word-backward
```

| Where | What `Ctrl-w` does now |
| --- | --- |
| Insert mode | Deletes the word before the caret |
| Normal, Select, Replace and typing in a terminal | Opens the window menu, as before |

You can't keep some of the menu's keys:

```yaml
tables:
  text-insert:
    bind:
      Ctrl-w: delete-word-backward
      Ctrl-w l: pane-focus-right   # error, Ctrl-w already runs an action
```

To keep one of them, give it a key of its own, for example `Alt-l: pane-focus-right`.

If you also change the [window key](#leaders), with `window: Ctrl-a`, the menu moves to
`Ctrl-a` in every mode. `Ctrl-w` still deletes a word in Insert mode. The Vim preset has
this `Ctrl-w` already, as Vim does.

#### When something is wrong

A mistake in `keys` or `tables` never stops Runyte from starting. It tells you what is
wrong in a `Key bindings` notification and keeps the key it had before. If a key does
something you didn't expect, `:describe-key` shows what it runs and which file and line
that came from.

### Rebind

`rebind` moves the keys of the preset to other keys. It works on the keys that start
with `Space` or `Ctrl-w`: a whole menu, such as the Git menu under `Space g`, or one
key in it. It also moves five short keys that repeat a key from those menus, listed
below. Move every other key, such as those under `g`, `m` or `z`, with `bind`, as in
[Remove or move one key](#remove-or-move-one-key).

<a id="moving-default-bindings"></a>
#### Move a whole menu

The Git menu is every key that starts with `Space g`, a dozen of them. To move it
with `bind`, you would write every one of them twice: once to remove it and once to
add it. `rebind` does it in one line:

```yaml
keys:
  rebind:
    Space g: Leader G
```

Now `Space G g` opens the Git status and `Space g` does nothing. You didn't need to
know the name of a single action, and keys added to the menu in a later version of
Runyte move too.

| | `rebind` | `bind` |
| --- | --- | --- |
| Left side | The key in the preset | The key you want |
| Right side | The key you want | What it should do |
| Works on | Keys that start with `Space` or `Ctrl-w`, and five short keys | Every key |
| Good for | Moving a menu, or one key inside it | Everything else |

You can move one key of a menu somewhere else:

```yaml
keys:
  rebind:
    Space g: Leader G
    Space g l: Leader L
```

The order of the lines doesn't matter. Runyte looks up each of its own keys once and
uses the longest line that matches, so `Space g l` goes to `Space L` and the rest of
the menu to `Space G`. A key that has moved doesn't move again, so you can swap two
menus, or move three in a circle. Here the Git menu goes to `Space h`, the help menu
to `Space m`, and the macro menu to `Space g`:

```yaml
keys:
  rebind:
    Space g: Leader h
    Space h: Leader m
    Space m: Leader g
```

Your keys in `tables` are added afterwards, so write them with the new keys.

`Leader` on the right side means your leader key, which is `Space` unless you change
it. On the left side, always write the key as it is in the preset. The Git menu is
`Space g` there, even if your leader is `Ctrl-x`.

These are the five short keys that `rebind` moves too:

| Key | The same as |
| --- | --- |
| `,` | `Space s c`, keep only the primary selection |
| `&` | `Space s a`, align the selections |
| `Alt-u`, `Alt-U` | `Space s u`, `Space s U`, undo and redo a selection |
| `Ctrl-x` while typing | `Space l c`, complete |

To move `Space` or `Ctrl-w` itself, [set `leader` or `window`](#leaders).

<a id="changing-the-leader-and-window-keys"></a>
### Leaders

Most of Runyte's longer keys start with one of two: the **leader** (`Space`) or the
**window** key (`Ctrl-w`). Change one, and every key that starts with it moves:

```yaml
keys:
  leader: Ctrl-x
  window: Ctrl-a
```

Now the Finder is `Ctrl-x f`, and `Ctrl-a v` splits a pane.

In your own keys, write `Leader x` and `Window x`, and not `Space x` and `Ctrl-w x`. Then
they follow when you change the leader or the window key.

With the Vim preset, pick keys that Vim doesn't use. `Ctrl-a` and `Ctrl-x`, for
example, change the number under the caret there.

A prefix should do nothing more than open its menu. For now, these two and `Z` also do
something that is built into the editor:

| Prefix | What it does besides opening its menu |
| --- | --- |
| The leader, `Space` | Closes overlay lists, menus and simple confirmations |
| The window key, `Ctrl-w` | Is taken from the programs in your terminals |
| `Z` | Stays active after a key, so `Z j j j` scrolls three times |

#### The leader

The leader closes the Finder and the overlay lists while their filter is empty,
action menus, and confirmations where you don't have to type a name. It does so even if no
key of yours starts with it.

- Binding your keys to another prefix doesn't change what closes an overlay list. Only
  `leader` does.
- You can't bind the leader key itself in Normal or Select mode. If you want
  `Space` to run an action, set `leader` to another key first.
- It is one key. `leader: g l` is an error.

#### The window key

In a terminal, almost every key you type goes to the program. The window key never
does, so that you can always get to another pane. If you set it to `Ctrl-a`, tmux and the
shell no longer get that key. It is tmux's usual prefix and the shell's
beginning-of-line.

- Changing it gives `Ctrl-w` back to your shell, where it deletes a word. Removing
  `Ctrl-w` with `null` doesn't, and neither does starting without a preset.
- It also works while you type, so it can't be a plain character. You couldn't type that
  character any more. (In the Vim preset's Insert mode, `Ctrl-w` deletes a word instead,
  as in Vim.)
- It is the only prefix with key hints while you type. You can bind a prefix of
  your own in `typing`, and it works, but the hints don't appear after you press
  it.

#### The Z prefix

`Z` has almost the same menu as `z`, for scrolling the view, but it stays active until
you press `Esc`.

- Only Runyte's own keys do this. If you bind `Z x`, or bind `Z j` again yourself,
  `Z` ends after that key.
- You can't move it with [`rebind`](#move-a-whole-menu), which works for the `Space` and
  `Ctrl-w` menus.

You can make a menu that stays active on any key, with a mode of your own.
`scrolling` is a new table, and `F5` enters it, so it is a mode:

```yaml
tables:
  text-normal:
    bind:
      F5: { action: mode-enter, arg: scrolling }
  scrolling:
    display-name: SCROLL
    leave-on-failure: true # a key that isn't bound here takes you back
    bind:
      j: view-scroll-down
      k: view-scroll-up
```

Press `F5`, then `j` and `k` as often as you like, and `Esc` to go back. See
[Submodes](key-binding-advanced.md#submodes-and-completion-programs).

<a id="configured-macros"></a>
### Macros

A **macro** presses keys for you, as if you typed them. This page shows how to write
one in the configuration and put it on a key. To record and replay one while you
work, see [Macros](key-bindings.md#macros) in the Key bindings chapter.

Use a list of actions when you can. A macro depends on what its keys do at the
moment, so it changes when you change those keys.

#### Write a macro

`F7` here does the same as typing `x` and then `d`:

```yaml
tables:
  text-normal:
    bind:
      F7: { macro-keys: "xd" }
```

You can also give a macro a name under `keys.macros`, and then bind the name with
`{ macro: name }`. A named macro can be on several keys, and it shows up in the list
of macros, `Space m l`:

```yaml
keys:
  macros:
    greeting:
      keys: "ihello<Esc>"
      description: Insert a greeting
    next-word: "w"
tables:
  text-normal:
    bind:
      F6: { macro: greeting }
      F8: { macro: next-word }
```

#### A file for each macro

A macro can also have a file of its own, in the `macros.d` directory beside your
configuration file. This is `macros.d/semicolon.yaml`:

```yaml
keys: "A;<Esc>j"
description: Add a semicolon and go down
```

The name of the file is the name of the macro, so you bind it with
`{ macro: semicolon }`. Run `:config-reload` after you add a file.

#### Keep a macro you recorded

A recorded macro is gone when you quit Runyte or end the persistent session. Two
commands turn the last recording into configuration:

- `:macro-save semicolon` writes it to `macros.d/semicolon.yaml`. It never overwrites
  a file.
- `:copy-macro` copies it to the clipboard as YAML, to paste into your configuration.

To take the recording in register `a` instead, write `:macro-save semicolon @a` or
`:copy-macro @a`.

#### How to write the keys

| You write | It presses |
| --- | --- |
| `x`, `A`, `;` | That character. Write `A`, not `<S-a>`. |
| `<Esc>`, `<Enter>`, `<Space>`, `<Left>` | A key with a name |
| `<C-w>` or `<Ctrl-w>` | A key with `Ctrl`. `A-`, `S-` and `D-` are `Alt-`, `Shift-` and `Super-`. |
| `<lt>`, `<gt>` | `<` and `>` |

This is only for macros. Everywhere else in the configuration you write `Ctrl-w l`,
with spaces and without brackets.

#### Macro details

A macro starts in the mode and pane you are in. It works in every mode, and in a
terminal its keys go to the program. Overlay lists and merge reviews can't run macros.

A count before the key repeats the macro. `Esc` or `Ctrl-c` stops a long one.

A macro can't be one of several actions on a key. A list of actions can end with
`macro-replay`, which replays a recorded register.

Some recordings can't be saved: those with mouse events or pasted text, and empty or
unfinished ones. The error says why.

If the same name is in the configuration and in `macros.d` with different keys, the
name and the keys bound to it are rejected. The error names both places.

| Limit | Value |
| --- | --- |
| Named macros | 256 |
| Keys in a macro | 10,000 |
| Name | 1-128 letters, digits, dots, hyphens or underscores, not starting with a dot |
| Description | 1,024 bytes |
| Files in `macros.d` | 256, up to 1 MiB each |

<!-- navigation -->
[Contents](README.md) · [Previous: Custom key bindings](custom-key-bindings.md) · [Next: Syntax](key-binding-syntax.md)
