## Basics

Most people need only what is in this chapter: choose a preset, change or move a few
keys, and write a macro.

All of it goes in your `config.yaml`: your keys under `key-tables`, and the preset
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
   key-tables:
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
key-tables:
  text-normal:
    bind:
      F6: [select-all, clipboard-yank]
```

Add a description and Runyte shows it in help and key hints:

```yaml
key-tables:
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
key-tables:
  text-normal:
    bind:
      Alt-s: { action: pipe, arg: sort }
```

<a id="key-binding-recipes"></a>
#### Recipes

Each of these is a single key:

```yaml
key-tables:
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
key-tables:
  text-normal:
    bind:
      J: null
```

To move it, also bind its action to the new key:

```yaml
key-tables:
  text-normal:
    bind:
      J: null
      Alt-j: join-lines
```

To move a whole menu at once, see [Variables](#variables).

#### Where a key works

Under `key-tables`, the name of the table says where the key works. So far that was
`text-normal`. These are the ones you need most often:

| Where the key should work | With Runyte's keys | With Vim's keys |
| --- | --- | --- |
| Normal mode in text | `text-normal`, in Markdown too | `text-normal` |
| Normal mode in almost every buffer | - | `vim-normal` |
| Only Select (Visual) mode in text | `text-select` | `text-select` |
| While typing text | `text-insert` | `text-insert` |
| Everywhere you are not typing: text, directories, Git pages, help | `modal` | `modal`, for keys Vim doesn't use |
| One kind of buffer, such as a directory listing | `directory-normal` | `directory-normal` |
| A prompt, menu or popup | [Its control table](#keys-in-prompts-menus-and-popups), such as `completion` | The same |

The reference has [the complete
table](key-binding-reference.md#where-a-key-works-in-full), with the names for
terminals, the Git lists and the buffer list.

`text-insert` is for typing text, and `terminal-insert` is for typing in a terminal. Both
inherit `typing`, so a key you bind there works in both. Text also inherits
`text-typing`, and terminals `terminal-typing`, for keys meant for one of them. In a
terminal, every key its tables don't bind goes to the program, and a key you bind in
`typing` is taken from the program in every terminal. `typing` is a **shared
table**: no buffer uses it directly, so it is not a mode, and modes inherit its keys.
`modal`, `git-lists`, `text-typing` and `terminal-typing` are shared tables too.

This opens the Navigator with `F9` from anywhere, terminals included:

```yaml
key-tables:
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
key-tables:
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
tables, and `git-lists` is one of them. The Finder has keys of its own, in its
[control table](key-binding-reference.md#prompts-menus-and-other-controls).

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
key-tables:
  text-normal:
    bind:
      F5 a: select-all
      F5 b: open-buffer-picker
```

The key hints show a menu's title on its prefix's row, such as "Goto" for `g`. To give
your menu one, write `menu` and the title in the place of an action:

```yaml
key-tables:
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
key-tables:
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
key-tables:
  text-insert:
    bind:
      Ctrl-w: delete-word-backward
      Ctrl-w l: pane-focus-right   # error, Ctrl-w already runs an action
```

To keep one of them, give it a key of its own, for example `Alt-l: pane-focus-right`.

If you also change the [window key](#leaders), with `Window: Ctrl-a` under
`keys.variables`, the menu moves to `Ctrl-a` in every mode. `Ctrl-w` still deletes a word in Insert mode. The Vim preset has
this `Ctrl-w` already, as Vim does.

#### Keys in prompts, menus and popups

Prompts, menus, confirmations and popups such as completion are **controls**. A
control isn't a mode. Each one has a table of its own, a **control table**, with
actions of its own, such as `next` and `accept`. This gives the completion popup
`Ctrl-j` and `Ctrl-k` for moving, and takes `Tab` away from it:

```yaml
key-tables:
  completion:
    bind:
      Ctrl-j: next
      Ctrl-k: previous
      Any-Tab: null
```

Your entries add to the built-in ones, so `Down` and `Up` still move. `Any-Tab` is how
the built-in `Tab` is written: it works whatever other modifiers you hold. The
reference lists [every control table](key-binding-reference.md#the-owners), with its
actions and its keys, and [what a control table can't
do](key-binding-reference.md#limits-of-control-tables).

#### When something is wrong

A mistake in `keys` or `key-tables` never stops Runyte from starting. It tells you what is
wrong in a `Key bindings` notification and keeps the key it had before. Some notices are
**advice**, at the info level: Runyte keeps what you wrote, and tells you about
something you may not have meant, such as a variable that no key uses. If a key does
something you didn't expect, `:describe-key` shows what it runs and which file and line
that came from.

<a id="rebind"></a>
### Variables

A **variable** is a name for one or more keys. The presets write their menus with
variables, so that you can move a whole menu by giving its variable other keys. The
Runyte preset has one for each menu with a title, except `Z`:

| Variable | Keys | Menu |
| --- | --- | --- |
| `Leader` | `Space` | Application commands |
| `Window` | `Ctrl-w` | Pane commands, and Move between panes while you type |
| `Buffers` | `Leader b` | Buffers |
| `Clipboard` | `Leader c` | Clipboard |
| `Tree` | `Leader d` | Directory tree |
| `Git` | `Leader g` | Git |
| `Help` | `Leader h` | Help |
| `Lsp` | `Leader l` | Language (LSP) |
| `LspGoto` | `Lsp g` | Language navigation |
| `Macros` | `Leader m` | Macros |
| `Config` | `Leader o` | Configuration |
| `Layout` | `Leader p` | Text layout and whitespace |
| `Selections` | `Leader s` | Selections |
| `Terminals` | `Leader t` | Terminals |
| `Search` | `Leader /` | Look past this buffer |
| `Panes` | `Leader w` | Windows |
| `Syntax` | `Leader x` | Syntax (Tree-sitter) |
| `SyntaxPrevious` | `Syntax [` | Previous syntax object |
| `SyntaxNext` | `Syntax ]` | Next syntax object |
| `Goto` | `g` | Goto |
| `Match` | `m` | Match |
| `MatchInside` | `Match i` | Select inside |
| `MatchAround` | `Match a` | Select around |
| `View` | `z` | View alignment |

A variable can use another one. `Git` is `Leader g`, so the Git menu moves when you move
the leader, and you can also move it on its own.

<a id="moving-default-bindings"></a>
<a id="move-a-whole-menu"></a>
#### Move a menu

Give a variable other keys under `keys.variables`, and every key written with it
moves, in every table:

```yaml
keys:
  variables:
    Leader: Ctrl-x
    Window: Ctrl-a
    Git: Leader G
```

Now the Finder is `Ctrl-x f`, `Ctrl-a v` splits a pane, and `Ctrl-x G g` opens the Git
status. You didn't need to know the
name of a single action, and keys added to these menus in a later version of Runyte
move too.

The key hints and help show the keys you press, such as `Ctrl-x g g`. `:describe-key`
shows both: the keys you press, and the keys as written, such as `Git g`. It also
names the variable that moved the key and the line in your file. `:copy-key-binding`
copies a key as written, so the copy moves with its variables too.

#### A variable of your own

A name the preset doesn't have makes a new variable. Write your keys with it, and you
can move them all by changing one line:

```yaml
keys:
  variables:
    Tools: Leader F5
key-tables:
  text-normal:
    bind:
      Tools: { menu: My tools }
      Tools a: select-all
      Tools b: open-buffer-picker
```

Here `Space F5 a` selects everything. A variable can use another one, as `Tools` uses
`Leader` here, and it can stand anywhere in a key, such as `g Tools`.

Runyte tells you about a variable of yours that no key uses. That is how a misspelled
name shows up: `Leadr: Ctrl-x` is reported, and the leader stays where it was.

#### Move one key

A variable moves only the keys written with it. To move one key of a menu, or a key
that is in no menu, remove it with `null` and bind its action to the new key:

```yaml
key-tables:
  modal:
    bind:
      Git l: null
      Leader L: git-log
```

Now `Space L` opens the Git log, and `Space g l` does nothing. The rest of the Git
menu stays where it was.

<a id="changing-the-leader-and-window-keys"></a>
### Leaders

Most of Runyte's longer keys start with one of two: the **leader** (`Space`) or the
**window** key (`Ctrl-w`). They are the variables `Leader` and `Window`, so you move
them as you move [any variable](#variables):

```yaml
keys:
  variables:
    Leader: Ctrl-x
```

Now the Finder is `Ctrl-x f`.

In your own keys, write `Leader x` and `Window x`, and not `Space x` and `Ctrl-w x`. Then
they follow when you change the leader or the window key.

With the Vim preset, pick keys that Vim doesn't use. `Ctrl-a` and `Ctrl-x`, for
example, change the number under the caret there.

Two prefixes do more than open a menu. The leader also closes menus, lists and
confirmations, through ordinary entries that you can see and change. `Z` stays active
after a key, so `Z j j j` scrolls three times. That job is built into the editor.

#### The leader

The leader closes menus, confirmations, and the Finder while its filter is empty. It
does so through entries written with `Leader`, so they move with it, and you can
change or remove each one like any other key:

| Table | Entry | What it does |
| --- | --- | --- |
| `list` | `Leader: { steps: [list-close], when: input-empty }` | Closes an overlay list while its filter is empty. After that, `Space` is filter text. |
| `git-merge-review-normal` | `Leader: git-review-cancel` | Cancels the merge review |
| `git-merge-detail-normal` | `Leader: git-review-back` | Goes back to the review |
| `menu`, `confirmation`, `tree-delete` | `Leader: cancel` | Closes action menus, questions and confirmations |
| `picker` | `Leader: { steps: [cancel], when: input-empty }` | Closes the Finder while its filter is empty |

The first three come with the preset. The others are in the editor's [control
tables](key-binding-reference.md#the-leader-in-menus), so they are there with every
preset and without one.

- `Leader: null` in `list` removes it. `Space` is then typed in the filter, and in a
  list without a filter, such as a report, it does nothing.
  Changing or removing `Esc` doesn't change it.
- Binding the leader key itself works like binding any prefix. In `text-normal`,
  `Space: save` saves, and the leader's menu is gone in text. The `Key bindings`
  notification tells you so. In `modal`, where the menu's keys are, it is a conflict
  and is reported. If you want `Space` to run an action, give `Leader` another key
  first.
- It can be several keys. If one of them types, such as `x` in `F12 x`, the entries in
  `list`, `picker` and a few other tables are left out, because that key is filter
  text there. The leader
  works everywhere else. The `Key bindings` notification tells you so at the info
  level, one line for each table. To stop it, write `Leader: null` in those tables.
- If the leader's new keys already close or confirm something in a control, such as
  `Enter` in a menu, the change is refused, and the leader stays on `Space`. See [The
  leader in controls](key-binding-reference.md#the-leader-in-menus).

#### The window key

The window key is an ordinary prefix. Its menu is in `typing`, which every typing mode
inherits, terminals included. In a terminal, a key the current table binds goes to the
editor, and every other key goes to the program. So the window key works in a terminal
because `typing` binds it, and any key you bind there works the same way.

If you set it to `Ctrl-a`, tmux and the shell no longer get that key. It is tmux's usual
prefix and the shell's beginning-of-line.

- Changing `Window` gives `Ctrl-w` back to your shell, where it deletes a word. So does
  removing every key under `Window` in `terminal-insert` with `null`.
- A key that types a character can't start a binding while you type, so `Window: w` is
  reported and the window key stays on `Ctrl-w`. (In the Vim preset's Insert mode,
  `Ctrl-w` deletes a word instead, as in Vim.)
- Every prefix in a typing table opens the key hints, yours too.
- Press the window key twice, `Ctrl-w Ctrl-w`, to send it to the program in a terminal.
  The action is `terminal-send-key`. Bind it under any key in `typing` or
  `terminal-typing` to send that key on, or give it one key as `arg:`. If the key you
  bind ends with a variable, such as `Window`, it sends all the keys of the variable.

#### The Z prefix

`Z` has almost the same menu as `z`, for scrolling the view, but it stays active until
you press `Esc`.

- Only Runyte's own keys do this. If you bind `Z x`, or bind `Z j` again yourself,
  `Z` ends after that key.
- It has no [variable](#variables), so you can't move it with one.

You can make a menu that stays active on any key, with a mode of your own.
`scrolling` is a new table, and `F5` enters it, so it is a mode:

```yaml
key-tables:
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
key-tables:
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
key-tables:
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
