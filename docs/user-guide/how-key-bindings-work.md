## How key bindings work

You don't need this chapter to change a few keys. Read it when a key works in one
place and not in another, or before you build modes of your own.

### What happens when you press a key

Say you have bound `F9` like this, and you press it in a Markdown file, in Normal
mode:

```yaml
keys:
  bind:
    modal-keys:
      F9: open-navigator
```

![You are in a Markdown buffer, in the Normal role, and press F9. Together they give the mode markdown. Runyte looks for F9 there, then in the mode it inherits from, normal, and then in modal-keys, where it finds open-navigator. It does not get to the last one, common.](https://runyte.com/images/guide/key-lookup.svg)

1. Runyte checks what is in the pane (the **buffer type**) and whether you are in
   Normal, Select, Insert or Replace (the **role**). Together they give the
   **mode**, which is a table of keys with a name. Runyte names the Normal mode of
   most buffer types after the buffer type, so this one is called `markdown`.
2. It looks for the key in that mode, then in the mode it inherits from, and so on.
3. It stops at the first one that has the key, and runs what is bound there. If
   that is `null`, the key does nothing.
4. If no mode has the key, Normal and Select tell you it isn't bound. Insert and
   Replace type it.

While you type, the list is shorter: `insert`, then `insert-keys`, then `common`.

`:describe-mode` (`Space h m`) shows this chain for the place you are in now.

### Roles and mode names

Normal, Select, Insert and Replace are the four **roles**. You have the same four
almost everywhere, but not the same keys. Normal in a directory listing has other
keys than Normal in text, so it is another mode, with another name.

#### Runyte preset

| You are in | Role | Mode in text | In the status line |
| --- | --- | --- | --- |
| Normal | `normal` | `normal` | `NOR` |
| Select | `select` | `select` | `SEL` |
| Insert | `insert` | `insert` | `INS` |
| Replace | `replace` | `replace` | `REP` |

#### Vim preset

| You are in | Role | Mode in text | In the status line |
| --- | --- | --- | --- |
| Normal | `normal` | `vim-normal` | `NORMAL` |
| Visual | `select` | `visual` | `VISUAL` |
| Visual line, after `V` | `select` | `visual-line` | `V-LINE` |
| Visual block, after `Ctrl-v` | `select` | `visual-block` | `V-BLOCK` |
| Insert | `insert` | `insert` | `INSERT` |
| Replace | `replace` | `replace` | `REPLACE` |

Vim's Visual is Runyte's Select role. It has three modes instead of one, because `V`
and `Ctrl-v` select differently. `visual` is the one the role starts in. The other
two inherit it, so a key you bind in `visual` works in all three, and a key in
`visual-line` only after `V`.

#### Which name do you need?

- Under `keys.bind`, the name of the **mode**, because that is where the keys are.
- Under `buffer-types`, both: the **role** on the left, and the **mode** it starts in
  on the right.
- To change mode, either one. `{ action: mode-enter, arg: select }` enters the
  **role**, in the mode that the buffer uses for it: `select`, `visual`,
  `directory-select` and so on. `{ action: mode-enter, arg: visual-line }` enters
  exactly that **mode**.

### Buffer types and their modes

Runyte shows more than text in its panes, and a key should do what makes sense for
the thing you are looking at. Take `p`, paste:

| You are in | What `p` does |
| --- | --- |
| A file | Pastes text |
| A directory listing | Pastes the files you copied |
| A terminal | Pastes text into the program that runs in it |

That's why every pane has a **buffer type**, and each buffer type has modes, and so
keys, of its own. These are the three you will meet most often:

| Buffer type | What it is | Normal | Select | Insert | Replace |
| --- | --- | --- | --- | --- | --- |
| `text` | Files and other text | `normal` | `select` | `insert` | `replace` |
| `directory` | A directory listing | `directory` | `directory-select` | `insert` | `replace` |
| `terminal` | A terminal | `terminal` | `terminal-select` | `terminal-insert` | `terminal-replace` |

Some modes are shared. Renaming a file in a directory listing is ordinary typing, so
it uses the same `insert` as text. Typing in a terminal is different, because most
keys have to reach the program, so it has `terminal-insert`.

The table tells you where to put a key:

- A key in `directory` works only in directory listings.
- A key in `insert` works while you type in text and in directory listings, but not in
  a terminal.

(These are the modes of the Runyte preset. With the Vim preset, `text` uses
`vim-normal` and `visual`, and the other two lines are the same.)

#### Other buffer types

There are many more. Markdown files have a type of their own, because they can be
shown as a rendered page. So do images, PDFs, help, the settings page and commit
messages, and each of the Git pages, such as the status, the log and the branches.
The reference [lists them all](key-binding-reference.md#built-in-buffer-types-and-modes)
with their modes.

You can also decide yourself which modes a buffer type uses, under `buffer-types`.
[Named modes and buffer types](building-your-own-keymap.md#named-modes-and-buffer-types)
shows how to give Markdown an Insert mode of its own.

### Modes and the keys they inherit

A mode can **inherit** from one other mode, and then it has that mode's keys too.
These are the modes of the Runyte preset:

```text
common
├── modal-keys                      when you are not typing
│   ├── normal                      Normal mode in text
│   │   ├── select                  Select mode in text
│   │   └── markdown                Normal mode in Markdown
│   │       └── markdown-select     Select mode in Markdown
│   ├── directory                   Normal mode in a directory listing
│   │   └── directory-select        Select mode there
│   ├── terminal                    Normal mode in a terminal
│   │   └── terminal-select
│   ├── commit-message              Normal mode in a commit message
│   │   └── commit-message-select
│   ├── git-browser-keys            no keys yet: a place for yours
│   │   ├── git-status              Normal mode in the Git status
│   │   │   └── git-status-select
│   │   └── ...                     the other Git lists
│   └── ...                         diffs, help, settings and others
│
└── insert-keys                     when you are typing
    ├── insert                      Insert mode
    ├── replace                     Replace mode
    ├── terminal-insert             typing in a terminal
    └── terminal-replace
```

Read it from a mode up to the top. `select` inherits `normal`, so a key in `normal`
works in Select mode too. `directory` inherits `modal-keys` and not `normal`, so a
key in `normal` does not work in a directory listing, or in a commit message.

| You bind a key in | It works in |
| --- | --- |
| `normal` | Normal and Select, in text and Markdown |
| `select` | Select in text. Markdown has its own, `markdown-select`. |
| `git-browser-keys` | Normal and Select in [all the Git lists](custom-key-bindings.md#keys-for-all-the-git-lists) |
| `modal-keys` | All of the above, and directories, other Git pages, help, terminals |
| `common` | Every buffer, also while typing |

No buffer uses `common`, `modal-keys`, `insert-keys` or `git-browser-keys` directly.
They exist so that other modes can inherit their keys. The `-keys` in the name has no
special meaning.

The pages of a Git merge review inherit `common` and not `modal-keys`. Lists, such
as the buffer list, are separate: their keys are in `list`.

#### When two modes have the same key

The mode you are in wins over the modes it inherits. Here `F6` copies the whole
buffer in Normal mode, and only the selection in Select mode:

```yaml
keys:
  bind:
    normal:
      F6: [select-all, clipboard-yank]
    select:
      F6: clipboard-yank
```

It works the same way with the preset's keys. If you bind `Enter` in `modal-keys`,
`Enter` still opens the file in a directory listing, because `directory` has an
`Enter` of its own.

`null` stops the search too. With `F6: null` in `select`, `F6` does nothing in
Select mode, and still works in Normal mode.

### The Vim preset's modes

The Vim preset adds modes of its own below `modal-keys`. Vim's keys win over
Runyte's, and the `Space` and `Ctrl-w` menus still work. A `+` means that the mode
also **borrows** the keys of another one:

```text
common
├── modal-keys
│   └── vim-nav                     Normal and Visual mode    + op-motions
│       ├── vim-normal              Normal mode in text
│       │   ├── markdown            Normal mode in Markdown
│       │   ├── directory           Normal mode in a directory listing
│       │   ├── git-browser-keys    no keys yet: a place for yours
│       │   │   ├── git-status      Normal mode in the Git status
│       │   │   └── ...             the other Git lists
│       │   └── ...                 and so on
│       └── vim-visual-base         the keys of Visual mode
│           └── vim-visual-objects                            + op-objects
│               └── visual              Visual mode in text
│                   ├── visual-line     after V
│                   ├── visual-block    after Ctrl-v
│                   ├── markdown-select Visual mode in Markdown
│                   ├── git-browser-visual                    + git-browser-keys
│                   │   ├── git-status-select   Visual mode in the Git status
│                   │   └── ...                 the other Git lists
│                   └── ...
└── insert-keys
    ├── insert                      Insert mode
    └── ...                         as in the Runyte preset

operator-pending                    after an operator         + op-motions
│                                                             + op-objects
├── delete-pending                  after d
├── change-pending                  after c
├── yank-pending                    after y
└── ...
```

Two things are different from the Runyte preset:

- Text uses `vim-normal` and `visual`. Runyte's `normal` and `select` are still
  there, but no buffer uses them, so a key you bind in them does nothing.
- Some keys are borrowed. `op-motions` holds `w`, `b`, `$` and the other motions
  once, and Normal, Visual and every operator borrow them. So a motion you add to
  `op-motions` works in all three.

A mode has one parent, set with `inherits`. It can borrow from several modes, with
`use-bindings`. Runyte looks in the mode itself, then in what it borrows, then in
the parent. In a text file that makes:

| | In Normal | In Visual |
| --- | --- | --- |
| 1 | `vim-normal` | `visual` |
| 2 | `vim-nav` | `vim-visual-objects` |
| 3 | `op-motions`, borrowed by `vim-nav` | `op-objects`, borrowed by `vim-visual-objects` |
| 4 | `modal-keys` | `vim-visual-base` |
| 5 | `common` | `vim-nav` |
| 6 | | `op-motions`, borrowed by `vim-nav` |
| 7 | | `modal-keys` |
| 8 | | `common` |

Borrowing takes only the keys written in that mode itself, and not what it inherits.

The Git lists show why that matters. Unlike Runyte's Select, Visual doesn't inherit
Normal, so a key in `git-browser-keys` would not reach it. `git-browser-visual` sits
in between and borrows that one table:

| | Normal in the log | Visual in the log |
| --- | --- | --- |
| 1 | `git-log` | `git-log-select` |
| 2 | `git-browser-keys` | `git-browser-visual` |
| 3 | `vim-normal`, and on as in text | `git-browser-keys`, borrowed by `git-browser-visual` |
| 4 | | `visual`, and on as in text |

Visual gets your shared keys and nothing else of Normal. `git-log` is not in the right
column, so a key you bind there works in Normal only, and `Enter`, which every list
but the stashes has in Normal, is free in Visual. `V` and `Ctrl-v` enter `visual-line`
and `visual-block`, which all buffers share, so they have neither the keys of one list
nor the shared ones.

See [Sharing binding tables](building-your-own-keymap.md#sharing-binding-tables).

### From the preset to your keys

Runyte puts your keymap together in four steps, when it starts and again when you
run `:config-reload`. Take this configuration:

```yaml
keys:
  preset: runyte            # step 1
  leader: Ctrl-x            # step 2
  rebind:                   # step 3
    Space g: Leader G
  bind:                     # step 4
    normal:
      Ctrl-p: open-file-picker
```

In the Runyte preset, `Space g g` opens the Git status. This is what happens to it:

![Four steps. First the preset, where Git status is Space g g. Then leader and window: with leader Ctrl-x it is Ctrl-x g g. Then rebind: with Space g moved to Leader G it is Ctrl-x G g. Last come your own keys from bind.](https://runyte.com/images/guide/keymap-steps.svg)

1. Runyte starts with the keys of the **preset**.
2. **`leader`** and **`window`** change the two keys most menus start with.
3. **`rebind`** moves keys inside those menus.
4. **`bind`** adds your own keys, first from `config.yaml` and then from the files
   in `keybinds.d/`. A later file wins over an earlier one.

So write a key in `bind` the way it is after the moves. A new key in the Git menu is
`Leader G x` here, and not `Space g x`. (`Leader` and `Window` stand for the two
keys from step 2, also in `bind`.)

### Prefixes, menus and key hints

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
keys:
  bind:
    normal:
      F5 a: select-all
      F5 b: open-buffer-picker
```

Runyte's own menus have titles in the key hints, such as "Goto" for `g`. You can't
give yours a title yet.

#### A key can't do both

A key either runs an action or is a prefix. If you bind an action to a prefix, its
menu is gone in that mode. [The next page](#replacing-a-menu-in-one-mode) shows when
that is useful.

Three of Runyte's prefixes, `Space`, `Ctrl-w` and `Z`, do more than open a menu. See
[The three special prefixes](#the-three-special-prefixes).

### Replacing a menu in one mode

`Ctrl-w` is the prefix of the window menu, also while you type. In a shell, `Ctrl-w`
deletes a word. If you want that in Insert mode, bind it there:

```yaml
keys:
  bind:
    insert:
      Ctrl-w: delete-word-backward
```

| Where | What `Ctrl-w` does now |
| --- | --- |
| Insert mode | Deletes the word before the caret |
| Normal, Select, Replace and typing in a terminal | Opens the window menu, as before |

Insert inherits the window menu from `insert-keys`. Your `Ctrl-w` is in `insert`
itself, so it wins, and the whole menu is gone there.

You can't keep some of the menu's keys:

```yaml
keys:
  bind:
    insert:
      Ctrl-w: delete-word-backward
      Ctrl-w l: pane-focus-right   # error, Ctrl-w already runs an action
```

The Vim preset has this `Ctrl-w` already, as Vim does.

To keep one of the keys, give it a place of its own, for example `Alt-l:
pane-focus-right`.

If you also change the window key, with `window: Ctrl-a`, the menu moves to `Ctrl-a`
in every mode. `Ctrl-w` still deletes a word in Insert mode.

### The three special prefixes

A prefix should be nothing more than a key with a menu, and everything it does should
be written in the preset, where you can change it. That is where we want to get. For
now, three of Runyte's prefixes do something extra that is built into the editor. You
need to know about it when you move them, or when you write a keymap of your own.

| Prefix | What it does besides opening its menu |
| --- | --- |
| The leader, `Space` | Closes lists, menus and simple confirmations |
| The window key, `Ctrl-w` | Is taken from the programs in your terminals |
| `Z` | Stays active after a key, so `Z j j j` scrolls three times |

#### The leader

The leader closes the Finder and other lists while their filter is empty, action
menus, and confirmations where you don't have to type a name. It does so even if no
key of yours starts with it.

- Set it with `keys.leader`. Binding your keys to another prefix doesn't change
  what closes a list. Only `leader` does.
- You can't bind the leader key itself in Normal or Select mode. If you want
  `Space` to run an action, set `leader` to another key first.
- It is one key. `leader: g l` is an error.
- Write `Leader` in your keys, as in `Leader x`, and not `Space x`. Then they
  follow when you change it.

#### The window key

In a terminal, almost every key you type goes to the program. The window key never
does, so that you can always get to another pane.

- Set it with `keys.window`. This also gives `Ctrl-w` back to your shell, where it
  deletes a word. Removing `Ctrl-w` with `null` doesn't, and neither does starting
  without a preset.
- It can't be a plain character, because you couldn't type that character any more.
- It is the only prefix with key hints while you type. You can bind a prefix of
  your own in `insert-keys`, and it works, but the hints don't appear after you press
  it.
- Write `Window` in your keys, as in `Window x`, for the same reason as `Leader`.

#### The Z prefix

`Z` has almost the same menu as `z`, for scrolling the view, but it stays active until
you press `Esc`.

- Only Runyte's own keys do this. If you bind `Z x`, or bind `Z j` again yourself,
  `Z` ends after that key.
- You can't move it with [`rebind`](custom-key-bindings.md#moving-a-whole-menu), which
  works for the `Space` and `Ctrl-w` menus.

You can make a menu that stays active on any key, with a mode of your own:

```yaml
modes:
  scrolling:
    display-name: SCROLL
    leave-on-failure: true # a key that isn't bound here takes you back
keys:
  bind:
    normal:
      F5: { action: mode-enter, arg: scrolling }
    scrolling:
      j: view-scroll-down
      k: view-scroll-up
```

Press `F5`, then `j` and `k` as often as you like, and `Esc` to go back. See
[Submodes](building-your-own-keymap.md#submodes-and-completion-programs).

<!-- navigation -->
[Contents](README.md) · [Previous: Custom key bindings](custom-key-bindings.md) · [Next: Building your own keymap](building-your-own-keymap.md)
