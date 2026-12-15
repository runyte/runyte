## Syntax

[Specification](#specification) lists every word you can write. [How it
works](#how-it-works) explains modes, and why a key does what it does. The last two pages
show the modes that come with each preset: [Runyte modes](#runyte-modes) and [Vim
modes](#vim-modes).

<a id="binding-actions"></a>
### Specification

A key binding configuration mixes two kinds of words:

- **Keywords**, such as `keys`, `bind`, `steps` and `inherits`. Runyte gives them
  their meaning, and you can't rename them or add new ones.
- Names and keys, such as `normal`, `delete-pending` and `Ctrl-p`. You choose
  these. Some names come with Runyte, and others you make up.

On runyte.com, the examples show keywords in pink, and names and keys in green.

#### The whole structure

Replace the words in capitals. The rest are keywords:

```yaml
keys:
  preset: PRESET
  leader: KEY
  window: KEY
  rebind:
    KEYS: KEYS               # the keys in the preset, then yours
  bind:
    MODE:
      KEYS: BINDING
  macros:
    MACRO: "the keys to press"
  ui:
    CONTROL:
      CONTROL-ACTION: [KEY]
  pointer:
    MOUSE-ACTION: [GESTURE]

modes:
  MODE:
    inherits: MODE
    use-bindings: [MODE]
    display-name: TEXT
    after-each: [ACTION]

buffer-types:
  BUFFER-TYPE:
    normal: MODE             # in Normal, this buffer type starts in MODE
    select: MODE
    insert: MODE
    replace: MODE
```

You write only the parts you need, in any order. `modes` takes [more
properties](key-binding-reference.md#mode-properties) than the four shown here.

`buffer-types` says which mode each [role](#what-a-role-is-for)
starts in, for one kind of buffer. The presets fill it in for all of them, so you need
it only when you [make a mode of your
own](key-binding-advanced.md#named-modes-and-buffer-types) and want a buffer to
start in it.

Four words are used in both ways. Under `buffer-types`, `normal`, `select`, `insert`
and `replace` on the left are keywords for the four roles. Under `keys.bind` they
are names of modes.

| In capitals | What to write |
| --- | --- |
| `PRESET` | `runyte`, `vim`, or [another preset](key-binding-basics.md#presets) |
| `KEY` | One key, such as `F5`, `x` or `Ctrl-p` |
| `KEYS` | One key, or several with spaces between them, such as `g d`. `Leader` and `Window` stand for the [leader and window keys](key-binding-basics.md#leaders). |
| `MODE` | A mode that [comes with the preset](key-binding-reference.md#built-in-buffer-types-and-modes), or a name you make up and declare under `modes` |
| `BINDING` | What the key does. See [What a key can do](#what-a-key-can-do). |
| `MACRO` | A name you make up for a [macro](key-binding-basics.md#configured-macros) |
| `BUFFER-TYPE` | One of [Runyte's buffer types](key-binding-reference.md#built-in-buffer-types-and-modes). You can't add your own. |
| `CONTROL`, `CONTROL-ACTION` | A prompt, menu or other control, and [what it can do](key-binding-reference.md#the-owners) |
| `MOUSE-ACTION`, `GESTURE` | One of the [mouse actions](key-binding-reference.md#mouse-gestures) and a gesture, such as `Alt-LeftDrag` |
| `TEXT` | Any text |

Check the spelling of a mode. A name that Runyte doesn't know makes a new mode, so
`nromal` gives no error, but its keys never work.

#### What a key can do

This is what you can write in the place of `BINDING`:

| You write | The key |
| --- | --- |
| `ACTION` | Runs one action |
| `[ACTION, ACTION]` | Runs several actions in order |
| `{ action: ACTION, arg: TEXT }` | Runs an action with an argument |
| `{ steps: [ACTION, ACTION], description: TEXT }` | Runs several actions, with a description for help and key hints |
| `{ if: CONDITION, then: [ACTION], else: [ACTION] }` | Does one thing or [another](key-binding-advanced.md#one-key-with-two-jobs) |
| `{ macro: MACRO }` | Presses the keys of a named macro |
| `{ macro-keys: "xd" }` | Presses these keys |
| `null` | Does nothing. This removes a key. |

`ACTION` is a name from the [Action
reference](actions-reference.md#action-reference), such as `save`, or a
command without its colon, such as `write`. You can't add actions, but you can put
several together.

In a list, each `ACTION` can also be a whole `{ action: ... }` or `{ if: ... }`. A
macro can't be in a list.

Curly brackets and indented lines mean the same in YAML, so these two keys are alike:

```yaml
keys:
  bind:
    normal:
      F6: { action: pipe, arg: sort }
      F7:
        action: pipe
        arg: sort
```

<a id="fixed-words-beside-an-action"></a>
#### Keywords beside an action

| Word | What it does |
| --- | --- |
| `action` | The action to run |
| `arg` | Its argument |
| `count`, `register` | Which [count and register](key-binding-advanced.md#options-for-one-step) it uses |
| `extend`, `exclusive` | How a [motion](key-binding-advanced.md#options-for-one-step) selects |
| `continue-on-failure` | Runs the next actions even if this one [fails](key-binding-reference.md#continue-on-failure) |
| `temporary`, `keep-register` | Only with `mode-enter`: how to [enter the mode](key-binding-advanced.md#temporary-modes) |
| `keep-count` | Only with `mode-enter` and `register-select`: keeps the count you typed for the next key |

An argument is always text, so put quotes around numbers and around `true` and
`false`. An action that needs an argument is an error without one, and so is an
argument that the action doesn't take.

#### An example, word by word

Here `F8` waits for another key, and `F8 d` deletes the line:

```yaml
keys:
  bind:
    normal:
      F8: { action: mode-enter, arg: delete-pending }
    delete-pending:
      d: select-line
modes:
  delete-pending:
    inherits: normal
    motions: extend
    after-each: [cut-selection, { action: mode-enter, arg: normal }]
```

| Word | What it is |
| --- | --- |
| `keys`, `bind`, `action`, `arg`, `modes`, `inherits`, `motions`, `after-each` | Keywords |
| `delete-pending` | A mode we made up. It is declared under `modes`, and the other two places use the same name. |
| `normal` | A mode that comes with the Runyte preset |
| `F8`, `d` | Keys |
| `mode-enter`, `select-line`, `cut-selection` | Runyte's actions |
| `extend` | One of the values that `motions` takes |

<a id="how-key-bindings-work"></a>
### How it works

You don't need this page to change a few keys. Read it when a key works in one place and
not in another, or before you make modes of your own.

Runyte itself knows four **roles**: Normal, Select, Insert and Replace. Your keys are in
**modes**, and the preset declares those. This is how the two fit together in a text file,
with the Vim preset:

![On the left is Runyte with its four roles: Normal, Select, Insert and Replace. On the right is the Vim preset with its modes. The role Normal starts in the mode vim-normal, Select in visual, Insert in insert and Replace in replace. The modes visual-line and visual-block have the role Select too, because they inherit visual. vim-normal and visual inherit vim-nav, which inherits modal-keys, which inherits common. Between visual and vim-nav are more modes. insert and replace inherit insert-keys, which also inherits common. The preset has many more modes, such as the ones for directories, terminals and Git.](https://runyte.com/images/guide/roles-and-modes.svg)

#### What a role is for

A role is what the editor knows about the state you are in. It needs one when it changes
mode by itself: if you select text with the mouse, it goes to Select, and
`open-line-below` goes to Insert. It doesn't know what the preset calls those modes.

The preset says which mode each role starts in, under `buffer-types`. For text, the Vim
preset has:

```yaml
# From the Vim preset
buffer-types:
  text: {normal: vim-normal, select: visual, insert: insert, replace: replace}
```

These are the solid lines in the diagram. With the Runyte preset, the modes for text have
the same names as the roles: `normal`, `select`, `insert` and `replace`.

#### What a mode is

A **mode** is a table of keys with a name. There are more modes than roles, for two
reasons:

- Several modes can have the same role. In Vim, `V` and `Ctrl-v` select in other ways
  than `v`, so the preset has `visual-line` and `visual-block` beside `visual`. They
  **inherit** `visual`, which gives them its keys and its role.
- Some modes only hold keys for others to inherit, such as `modal-keys` and `common`. A
  key in `common` works in every mode in the diagram that has no such key of its own,
  because they all inherit it in the end.

#### Which name do you need?

- Under `keys.bind`, the name of the **mode**, because that is where the keys are.
- Under `buffer-types`, both: the **role** on the left, and the **mode** it starts in
  on the right.
- To change mode, either one. `{ action: mode-enter, arg: select }` enters the **role**,
  so it goes to the right mode wherever you are. `{ action: mode-enter, arg: visual-line }`
  enters exactly that **mode**.

#### What happens when you press a key

Say you use the Vim preset and have bound `F9` like this. You press it in a text file, in
Normal mode:

```yaml
keys:
  preset: vim
  bind:
    modal-keys:
      F9: open-navigator
```

![You are in a text file, in the Normal role, and press F9. Together they give the mode vim-normal. Runyte looks for F9 there, then in the mode it inherits from, vim-nav, and then in modal-keys, where it finds open-navigator. It does not get to the last one, common.](https://runyte.com/images/guide/key-lookup.svg)

1. Runyte checks what is in the pane (its buffer type, here `text`) and which role you are
   in. Together they give the mode, here `vim-normal`.
2. It looks for the key in that mode, then in the mode it inherits from, and so on.
   (`vim-nav` also borrows keys from another mode. [Vim modes](#inheriting-and-borrowing)
   shows the full order.)
3. It stops at the first one that has the key, and runs what is bound there. If
   that is `null`, the key does nothing.
4. If no mode has the key, Normal and Select tell you it isn't bound. Insert and
   Replace type it.

While you type, the list is shorter: `insert`, then `insert-keys`, then `common`.

`:describe-mode` (`Space h m`) shows this chain for the place you are in now.

#### When two modes have the same key

The mode you are in wins over the modes it inherits. In the Runyte preset, `select`
inherits `normal`. Here `F6` copies the whole buffer in Normal mode, and only the
selection in Select mode:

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

#### Other kinds of buffers

So far everything was in a text file. Runyte shows other things in its panes too, and a
key should do what makes sense there. Take `p`, paste:

| You are in | What `p` does |
| --- | --- |
| A file | Pastes text |
| A directory listing | Pastes the files you copied |
| A terminal | Pastes text into the program that runs in it |

That's why every pane has a **buffer type**, such as `text`, `directory` or `terminal`.
The roles are the same four in almost all of them, but each buffer type has its own line under
`buffer-types`, and so its own modes. In a directory listing, Normal is the mode
`directory` and Select is `directory-select`, with either preset.

A Markdown file has a buffer type of its own, `markdown`, because it can be shown as a
rendered page. Its Normal mode is also called `markdown`, and it inherits the Normal mode
of text. So the keys you bind there work in Markdown too.

Some modes are shared. Renaming a file in a directory listing is ordinary typing, so
it uses the same `insert` as text. Typing in a terminal is different, because most
keys have to reach the program, so it has `terminal-insert`.

The reference [lists all buffer
types](key-binding-reference.md#built-in-buffer-types-and-modes) with their modes. [Named
modes and buffer types](key-binding-advanced.md#named-modes-and-buffer-types) shows how to
give one a mode of your own.

<a id="how-bindings-are-resolved"></a>
#### From the preset to your keys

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

1. Runyte starts with the keys of the preset.
2. `leader` and `window` change the two keys most menus start with.
3. `rebind` moves keys inside those menus.
4. `bind` adds your own keys, first from `config.yaml` and then from the files
   in `keybinds.d/`. A later file wins over an earlier one.

So write a key in `bind` the way it is after the moves. A new key in the Git menu is
`Leader G x` here, and not `Space g x`. (`Leader` and `Window` stand for the two
keys from step 2, also in `bind`.)

### Runyte modes

These are the modes you will meet most often with the Runyte preset:

| You are in | Text | Directory listing | Terminal | In the status line |
| --- | --- | --- | --- | --- |
| Normal | `normal` | `directory` | `terminal` | `NOR` |
| Select | `select` | `directory-select` | `terminal-select` | `SEL` |
| Insert | `insert` | `insert` | `terminal-insert` | `INS` |
| Replace | `replace` | `replace` | `terminal-replace` | `REP` |

So a key in `directory` works only in directory listings. A key in `insert` works while
you type in text and in directory listings, but not in a terminal.

<a id="the-presets-modes"></a>
#### Which keys they inherit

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
| `git-browser-keys` | Normal and Select in [all the Git lists](key-binding-basics.md#keys-for-all-the-git-lists) |
| `modal-keys` | All of the above, and directories, other Git pages, help, terminals |
| `common` | Every buffer, also while typing |

No buffer uses `common`, `modal-keys`, `insert-keys` or `git-browser-keys` directly.
They exist so that other modes can inherit their keys. The `-keys` in their names is only
a convention, and `common` is shared without it.

The pages of a Git merge review inherit `common` and not `modal-keys`. Overlay lists,
such as the buffer list, are separate: they have no Normal or Select mode, and their keys are in
`list`. The Git lists are buffers and use the modes above.

### Vim modes

In text, the Vim preset has these modes:

| You are in | Role | Mode | In the status line |
| --- | --- | --- | --- |
| Normal | `normal` | `vim-normal` | `NORMAL` |
| Visual | `select` | `visual` | `VISUAL` |
| Visual line, after `V` | `select` | `visual-line` | `V-LINE` |
| Visual block, after `Ctrl-v` | `select` | `visual-block` | `V-BLOCK` |
| Insert | `insert` | `insert` | `INSERT` |
| Replace | `replace` | `replace` | `REPLACE` |

A key you bind in `visual` works in all three Visual modes, and a key in `visual-line`
only after `V`. Directory listings, terminals and the other buffer types have the same
mode names as [in the Runyte preset](#runyte-modes).

#### Inheriting and borrowing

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

See [Sharing binding tables](key-binding-advanced.md#sharing-binding-tables).

<!-- navigation -->
[Contents](README.md) · [Previous: Basics](key-binding-basics.md) · [Next: Advanced](key-binding-advanced.md)
