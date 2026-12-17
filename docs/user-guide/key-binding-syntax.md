## Syntax

[Specification](#specification) lists every word you can write. [How it
works](#how-it-works) explains modes, and why a key does what it does. The last two pages
show the modes that come with each preset: [Runyte modes](#runyte-modes) and [Vim
modes](#vim-modes).

<a id="binding-actions"></a>
### Specification

A key binding configuration mixes two kinds of words:

- **Keywords**, such as `keys`, `key-tables`, `bind`, `steps` and `inherits`. Runyte gives
  them their meaning, and you can't rename them or add new ones.
- Names and keys, such as `text-normal`, `delete-pending` and `Ctrl-p`. You choose
  these. Some names come with Runyte, and others you make up.

On runyte.com, the examples show keywords in pink, and names and keys in green.

#### The whole structure

Replace the words in capitals. The rest are keywords:

```yaml
keys:
  preset: PRESET
  variables:
    VARIABLE: KEYS
  macros:
    MACRO: "the keys to press"

key-tables:
  TABLE:
    inherits: TABLE
    use-bindings: [TABLE]
    display-name: TEXT
    after-each: [ACTION]
    bind:
      KEYS: BINDING
  CONTROL:
    bind:
      KEYS: CONTROL-ACTION

buffer-types:
  default:
    insert: MODE             # for every buffer type that names no Insert mode
  BUFFER-TYPE:
    normal: MODE             # in Normal, this buffer type starts in MODE
    select: MODE
    insert: MODE
    replace: MODE

pointer:
  REGION:
    GESTURE: MOUSE-ACTION
```

You write only the parts you need, in any order. A table takes [more
properties](key-binding-reference.md#mode-properties) than the four shown here, and
`bind` holds its keys.

`buffer-types` says which mode each [role](#what-a-role-is-for)
starts in, for one kind of buffer. The presets fill it in for all of them, so you need
it only when you [make a mode of your
own](key-binding-advanced.md#named-modes-and-buffer-types) and want a buffer to
start in it.

Under `buffer-types`, `normal`, `select`, `insert` and `replace` on the left are
keywords for the four roles. No table has one of these names: a mode's name is its
buffer type and its role, such as `text-normal` or `directory-select`. `default` is a
keyword too. It isn't a buffer type: it gives the roles a buffer type leaves out. See
[Roles a buffer type leaves out](key-binding-reference.md#roles-a-buffer-type-leaves-out).

| In capitals | What to write |
| --- | --- |
| `PRESET` | `runyte`, `vim`, or [another preset](key-binding-basics.md#presets) |
| `KEYS` | One key, or several with spaces between them, such as `g d`. A [variable](#variables-in-keys) stands for its keys, as `Leader` stands for the [leader](key-binding-basics.md#leaders). |
| `VARIABLE` | A name for keys: one the preset has, such as `Leader`, or a name you make up. See [Variables in keys](#variables-in-keys). |
| `TABLE` | A table that [comes with the preset](key-binding-reference.md#built-in-buffer-types-and-modes), or a name you make up for a new one |
| `MODE` | A table that a buffer type starts in. That makes it a mode. |
| `BINDING` | What the key does. See [What a key can do](#what-a-key-can-do). |
| `MACRO` | A name you make up for a [macro](key-binding-basics.md#configured-macros) |
| `BUFFER-TYPE` | One of [Runyte's buffer types](key-binding-reference.md#built-in-buffer-types-and-modes). You can't add your own. |
| `CONTROL`, `CONTROL-ACTION` | The table of a prompt, menu or other control, and [what it can do](key-binding-reference.md#the-owners) |
| `REGION`, `GESTURE`, `MOUSE-ACTION` | A [region of the screen](key-binding-reference.md#pointer-regions), a gesture such as `Alt-LeftDrag`, and one of the region's [mouse actions](key-binding-reference.md#mouse-gestures) |
| `TEXT` | Any text |

Check the spelling of a table. A name that Runyte doesn't know makes a new table, so
`nromal` gives no error, but its keys never work.

#### Variables in keys

A variable's name stands for its keys wherever you write keys: in a key of `bind`, and
in a menu title's prefix. With `Leader` on `Space`, `Leader g g` is `Space g g`.

| Rule | Example |
| --- | --- |
| A name starts with a capital letter and has only letters and digits | `Leader`, `Tools`, `Git2` |
| A name can't be a key | `Space`, `Enter`, `F5` and `G` are keys |
| A variable can stand anywhere in a key | `g Tools`, `Leader Tools x` |
| A variable is whole keys and takes no modifier | `Ctrl-Leader` is an error |
| A variable can use other variables | `Tools: Leader F5` |

Variables work in some places and not yet in others:

| Where | Variables |
| --- | --- |
| Keys under `bind` in `key-tables`, with menu titles | Work |
| Keys in a [preset of your own](key-binding-advanced.md#presets-of-your-own) in `presets.d` | Work |
| The presets' own keys, their `alias` keys and the keys `editor.fast_pane_keys` adds | Written with them |
| Keys of prompts, menus and other controls in their control tables | Work |
| The keys a macro presses | Not yet: write the keys to press |
| Mouse gestures under `pointer` | No: a gesture is no key |

A key that names a variable nobody declared is an error, like a key that doesn't exist.
[Variables](key-binding-basics.md#variables) shows what to do with them, and the
reference lists [their limits](key-binding-reference.md#key-variables).

#### What a key can do

This is what you can write in the place of `BINDING`:

| You write | The key |
| --- | --- |
| `ACTION` | Runs one action |
| `[ACTION, ACTION]` | Runs several actions in order |
| `{ action: ACTION, arg: TEXT }` | Runs an action with an argument |
| `{ steps: [ACTION, ACTION], description: TEXT }` | Runs several actions, with a description for help and key hints |
| `{ steps: [ACTION], when: input-empty }` | Is there only while a [condition](#an-entry-that-is-there-only-sometimes) holds |
| `{ if: CONDITION, then: [ACTION], else: [ACTION] }` | Does one thing or [another](key-binding-advanced.md#one-key-with-two-jobs) |
| `{ macro: MACRO }` | Presses the keys of a named macro |
| `{ macro-keys: "xd" }` | Presses these keys |
| `{ menu: TEXT }` | Is a [prefix with this title](key-binding-basics.md#prefixes-and-menus) in the key hints. It runs nothing. |
| `null` | Does nothing. This removes a key, or the title of a menu. |

`ACTION` is a name from the [Action
reference](actions-reference.md#action-reference), such as `save`, or a
command without its colon, such as `write`. You can't add actions, but you can put
several together. In a table read in Normal or Select, `ACTION` can also be a plugin
command by its full name, such as `plugin.case.uppercase`. See [Binding keys to plugin
commands](plugins.md#binding-keys-to-plugin-commands).

In a list, each `ACTION` can also be a whole `{ action: ... }` or `{ if: ... }`. A
macro can't be in a list.

Curly brackets and indented lines mean the same in YAML, so these two keys are alike:

```yaml
key-tables:
  text-normal:
    bind:
      F6: { action: pipe, arg: sort }
      F7:
        action: pipe
        arg: sort
```

#### An entry that is there only sometimes

With `when:` beside `steps`, a key is in its table only while a condition holds.
While it doesn't, the table has no entry for that key. The key is then unbound there,
and typed if it is text. No table it inherits from takes its place.

Each condition can be written only in some tables. Anywhere else the key is
reported and left out.

| Condition | Holds when | Where you can write it |
| --- | --- | --- |
| `input-empty` | The filter or the text field is empty, or there is none | The overlay lists: `list`, `session-manager` and tables that inherit them. Control tables, such as `picker`. |
| `persistent-session` | Runyte runs in a persistent session | A key of its own, not a sequence, in a typing table: `typing` and the tables that inherit it. Not in control tables. |

Some control tables take no condition: those of the controls that [take one key for
a reason of their own](key-binding-reference.md#limits-of-control-tables), such as
`completion`, and the permission review's `context-review`.

The preset closes an overlay list with the leader this way:

```yaml
key-tables:
  list:
    bind:
      Leader: { steps: [list-close], when: input-empty }
```

Once you type in the filter, `Space` is text again. In an overlay list, a key that types,
such as `Space` or `x`, can only be bound alone and with `when: input-empty`, or removed
with `null`. See [Keys in lists](key-binding-reference.md#keys-in-lists).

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
key-tables:
  text-normal:
    bind:
      F8: { action: mode-enter, arg: delete-pending }
  delete-pending:
    inherits: text-normal
    motions: extend
    after-each: [cut-selection, { action: mode-enter, arg: normal }]
    bind:
      d: select-line
```

| Word | What it is |
| --- | --- |
| `key-tables`, `bind`, `action`, `arg`, `inherits`, `motions`, `after-each` | Keywords |
| `delete-pending` | A table we made up. `F8` enters it, so it is a mode. |
| `text-normal` | A mode that comes with the preset |
| `F8`, `d` | Keys |
| `mode-enter`, `select-line`, `cut-selection` | Runyte's actions |
| `extend` | One of the values that `motions` takes |

<a id="how-key-bindings-work"></a>
### How it works

You don't need this page to change a few keys. Read it when a key works in one place and
not in another, or before you make modes of your own.

Runyte itself knows four **roles**: Normal, Select, Insert and Replace. The preset's
tables hold your keys, and the tables the editor can be in are its **modes**. This is
how roles and modes fit together in a text file, with the Vim preset:

![On the left is Runyte with its four roles: Normal, Select, Insert and Replace. On the right are the tables the keys are in, with the Vim preset. The modes are drawn bright, and the tables that are not modes dim. In a text file, the role Normal starts in the mode text-normal, Select in text-select, Insert in text-insert and Replace in text-replace. The modes visual-line and visual-block have the role Select too, because they inherit text-select. text-normal inherits vim-normal, which inherits vim-nav, which inherits modal, which inherits common. text-select inherits visual, which reaches vim-nav through more tables that the diagram leaves out. text-insert and text-replace inherit text-typing, which inherits typing, which also inherits common. The preset has many more modes, such as the ones for directories, terminals and Git.](https://runyte.com/images/guide/roles-and-modes.svg)

#### What a role is for

A role is what the editor knows about the state you are in. It needs one when it changes
mode by itself: if you select text with the mouse, it goes to Select, and
`open-line-below` goes to Insert. It doesn't know what the preset calls those modes.

The preset says which mode each role starts in, under `buffer-types`. For text, the
presets have:

```yaml
# From the presets
buffer-types:
  default: {insert: text-insert, replace: text-replace}
  text: {normal: text-normal, select: text-select}
```

These are the solid lines in the diagram. Text names no Insert or Replace mode, so it
takes them from `default`, as most buffer types do. Every mode
is named after its buffer type and its role, so the modes for text are `text-normal`,
`text-select`, `text-insert` and `text-replace` with either preset. In the Vim preset,
`text-normal` and `text-select` have no keys of their own: they inherit `vim-normal` and
`visual`, which hold Vim's keys.

#### What a mode is

A mode is a table that the editor can be in. There are more tables than roles, for two
reasons:

- Several modes can have the same role. In Vim, `V` and `Ctrl-v` select in other ways
  than `v`, so the preset has `visual-line` and `visual-block` beside `text-select`. They
  **inherit** `text-select`, which gives them its keys and its role.
- Some tables only hold keys for others to inherit, such as `modal` and `common`. The
  editor is never in them, so they are not modes. A key in `common` works in every mode
  in the diagram that has no such key of its own, because they all inherit it in the
  end.

#### Which name do you need?

- Under `key-tables`, the name of the **table**, because that is where the keys are.
- Under `buffer-types`, both: the **role** on the left, and the **mode** it starts in
  on the right.
- To change mode, either one. `{ action: mode-enter, arg: select }` enters the **role**,
  so it goes to the right mode wherever you are. `{ action: mode-enter, arg: visual-line }`
  enters exactly that **mode**. `normal`, `select`, `insert` and `replace` always mean
  the role, here and in `if: { mode: ... }`. Every other name means a table.

#### What happens when you press a key

Say you use the Vim preset and have bound `F9` like this. You press it in a text file, in
Normal mode:

```yaml
keys:
  preset: vim
key-tables:
  modal:
    bind:
      F9: open-navigator
```

![You are in a text file, in the Normal role, and press F9. Together they give the mode text-normal. Runyte looks for F9 there, then in vim-normal and vim-nav, which it inherits, then in op-motions, which vim-nav borrows, and then in modal, which vim-nav inherits. modal has F9, bound to open-navigator. Runyte does not get to the last table, common.](https://runyte.com/images/guide/key-lookup.svg)

1. Runyte checks what is in the pane (its buffer type, here `text`) and which role you are
   in. Together they give the mode, here `text-normal`.
2. It looks for the key in that mode, then in the table it inherits from, and so on.
   (`vim-nav` also borrows keys from another table. [Vim
   modes](#inheriting-and-borrowing) shows the full order.)
3. It stops at the first one that has the key, and runs what is bound there. If
   that is `null`, the key does nothing.
4. If no table has the key, Normal and Select tell you it isn't bound. Insert and
   Replace type it, and in a terminal it goes to the program.

While you type text, the list is shorter: `text-insert`, then `text-typing`, then
`typing`, then `common`. In a terminal it is `terminal-insert`, then `terminal-typing`,
then `typing`, then `common`.

`:describe-mode` (`Space h m`) shows this chain for the place you are in now.

#### Before a mode gets the key

A mode reads a key only when nothing else is open. A prompt, a menu, a confirmation
or another **control** reads the key first, from its own control table. This is the
whole way of a key:

![You press a key. If a control is open, such as a picker, Runyte looks for the key in the control's own table and then in the control tables it inherits, for a picker navigation and prompt. If one of them has the key, its steps run. If none has it, the key goes nowhere, or is typed where the control takes text, except that completion and hover pass it on to the mode, along a dashed arrow labelled completion, hover. An overlay list reads its keys from the table list in the same way. If no control is open, the buffer type and the role give the mode, such as text-normal. Runyte looks for the key in the mode, then in the tables it borrows with use-bindings, from left to right, then in the table it inherits, such as modal, and so on up to common. The first table that has the key decides: an action runs, a prefix shows its menu and waits for the next key, and null does nothing. If no table has the key, Normal and Select report it as not bound, Insert and Replace type it, and typing in a terminal sends it to the program. Variables were replaced by their keys when the configuration loaded, so a table holds Space g g and not Git g, and an entry with when whose condition doesn't hold is not there.](https://runyte.com/images/guide/key-resolution.svg)

| What is open | It reads the key from | A key it doesn't have |
| --- | --- | --- |
| A prompt, a picker, a menu, a confirmation, a pane preview, a plugin's question | Its [control table](key-binding-reference.md#prompts-menus-and-other-controls) | Goes nowhere. Where the control takes text, a key that types is typed. |
| An overlay list, such as the buffer list | `list` | Is typed into the filter, if it types |
| A hover popup | `hover` | Closes the popup and goes on to the mode |
| The completion popup while you type | `completion` | Goes on to the mode |
| Nothing | The mode and the tables it inherits | Is reported, typed, or sent to the program, as in step 4 |

Two things happened when Runyte loaded your configuration. Every
[variable](#variables-in-keys) was replaced by its keys, so a table holds `Space g g`,
not `Git g`. And an entry with [`when:`](#an-entry-that-is-there-only-sometimes) is
there only while its condition holds. While it doesn't, no table it inherits from
takes its place.

A key that starts a longer key is a **prefix**. Runyte waits for the next key and
shows the menu in the key hints. In a terminal, a prefix that a typing table binds is
taken from the program too.

<a id="when-two-modes-have-the-same-key"></a>
#### When two tables have the same key

The mode you are in wins over the tables it inherits. In the Runyte preset, `text-select`
inherits `text-normal`. Here `F6` copies the whole buffer in Normal mode, and only the
selection in Select mode:

```yaml
key-tables:
  text-normal:
    bind:
      F6: [select-all, clipboard-yank]
  text-select:
    bind:
      F6: clipboard-yank
```

It works the same way with the preset's keys. If you bind `Enter` in `modal`,
`Enter` still opens the file in a directory listing, because `directory-normal` has an
`Enter` of its own.

`null` stops the search too. With `F6: null` in `text-select`, `F6` does nothing in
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
`directory-normal` and Select is `directory-select`, with either preset.

A Markdown file has a buffer type of its own, `markdown`, because it can be shown as a
rendered page. Its Normal mode is `markdown-normal`, and in the Runyte preset it inherits
`text-normal`. So the keys you bind there work in Markdown too.

Some modes are shared. Renaming a file in a directory listing is ordinary typing, so
it uses the same `text-insert` as text. Typing in a terminal is different, because most
keys have to reach the program, so it has `terminal-insert`.

The reference [lists all buffer
types](key-binding-reference.md#built-in-buffer-types-and-modes) with their modes. [Named
modes and buffer types](key-binding-advanced.md#named-modes-and-buffer-types) shows how to
give one a mode of your own.

<a id="how-bindings-are-resolved"></a>
#### From the preset to your keys

Runyte puts your keymap together in three steps, when it starts and again when you
run `:config-reload`. Take this configuration:

```yaml
keys:
  preset: runyte            # step 1
  variables:                # step 2
    Leader: Ctrl-x
key-tables:                     # step 3
  text-normal:
    bind:
      Ctrl-p: open-file-picker
```

The Runyte preset writes the Git status as `Git g`, and `Git` is `Leader g`. This is
what happens to it:

| Step | What it does | The Git status |
| --- | --- | --- |
| 1. `preset` | Runyte starts with the keys of the preset, with `Leader` on `Space` | `Space g g` |
| 2. `variables` | Your variables give their keys to every key written with them | `Ctrl-x g g` |
| 3. `key-tables` | Your own keys from `config.yaml` are added | `Ctrl-x g g` |

![Three steps from left to right. Step 1 is the preset, runyte, and the Git status is on Space g g. Step 2 is the variables, with Leader: Ctrl-x, and the Git status is on Ctrl-x g g. Step 3 is key-tables, with Ctrl-p bound to an action, and you also have Ctrl-p.](https://runyte.com/images/guide/keymap-steps.svg)

So write a key in `key-tables` with the variables, as the preset does. A new key in the Git
menu is `Git x`, and it moves with the Git menu and with the leader.

### Runyte modes

These are the modes you will meet most often with the Runyte preset:

| You are in | Text | Directory listing | Terminal | In the status line |
| --- | --- | --- | --- | --- |
| Normal | `text-normal` | `directory-normal` | `terminal-normal` | `NOR` |
| Select | `text-select` | `directory-select` | `terminal-select` | `SEL` |
| Insert | `text-insert` | `text-insert` | `terminal-insert` | `INS` |
| Replace | `text-replace` | `text-replace` | `terminal-replace` | `REP` |

So a key in `directory-normal` works only in directory listings. A key in `text-insert`
works while you type in text and in directory listings, but not in a terminal.

<a id="the-presets-modes"></a>
#### Which keys they inherit

A table can **inherit** from one other table, and then it has that table's keys too.
This is how the tables of the Runyte preset overlap:

![The tables of the Runyte preset as a tree, with common on the left and arrows pointing to the table each one inherits. Three things inherit common: modal, typing, and the modes of a merge review, such as git-merge-review-normal. Five things inherit modal: text-normal, directory-normal, terminal-normal, the modes of ten more buffer types such as diff, and git-lists. text-select and markdown-normal inherit text-normal, and markdown-select inherits markdown-normal. directory-select inherits directory-normal, and terminal-select inherits terminal-normal. git-status-normal and the eight other Git lists inherit git-lists, and git-status-select inherits git-status-normal. text-typing and terminal-typing inherit typing. text-insert and text-replace inherit text-typing, and terminal-insert and terminal-replace inherit terminal-typing. The modes, which the editor can be in, are drawn brighter than the shared tables common, modal, typing, text-typing, terminal-typing and git-lists. Apart from this tree are list, the table of the overlay lists such as the buffer list, which session-manager inherits, and the 38 control tables of prompts, menus and other controls, such as context-actions, which inherits menu, which inherits navigation. Control tables belong to the editor and inherit only each other. With the Vim preset, vim-nav, vim-normal and visual sit between modal and the modes.](https://runyte.com/images/guide/key-tables.svg)

The same tree as text:

```text
common
├── modal                                 when you are not typing
│   ├── text-normal                       Normal mode in text
│   │   ├── text-select                   Select mode in text
│   │   └── markdown-normal               Normal mode in Markdown
│   │       └── markdown-select           Select mode in Markdown
│   ├── directory-normal                  Normal mode in a directory listing
│   │   └── directory-select              Select mode there
│   ├── terminal-normal                   Normal mode in a terminal
│   │   └── terminal-select
│   ├── commit-message-normal             Normal mode in a commit message
│   │   └── commit-message-select
│   ├── git-lists                         no keys yet: a place for yours
│   │   ├── git-status-normal             Normal mode in the Git status
│   │   │   └── git-status-select
│   │   └── ...                           the other Git lists
│   └── ...                               diffs, help, settings and others
│
├── typing                                when you are typing
│   ├── text-typing                       typing text
│   │   ├── text-insert                   Insert mode
│   │   └── text-replace                  Replace mode
│   └── terminal-typing                   typing in a terminal
│       ├── terminal-insert
│       └── terminal-replace
│
└── git-merge-review-normal ...           the merge review

list                                      the overlay lists
└── session-manager
```

Read it from a mode up to the top. `text-select` inherits `text-normal`, so a key in
`text-normal` works in Select mode too. `directory-normal` inherits `modal` and not
`text-normal`, so a key in `text-normal` does not work in a directory listing, or in a
commit message.

| You bind a key in | It works in |
| --- | --- |
| `text-normal` | Normal and Select, in text and Markdown |
| `text-select` | Select in text. Markdown has its own, `markdown-select`. |
| `git-lists` | Normal and Select in [all the Git lists](key-binding-basics.md#keys-for-all-the-git-lists) |
| `modal` | All of the above, and directories, other Git pages, help, terminals |
| `text-typing` | Insert and Replace in text, and everywhere text is typed, such as renaming in a directory listing |
| `terminal-typing` | Insert and Replace in a terminal |
| `typing` | Both of the above |
| `common` | Every buffer, also while typing |

No buffer uses `common`, `modal`, `typing`, `text-typing`, `terminal-typing` or
`git-lists` directly. They are shared tables, not modes: they exist so that modes can
inherit their keys.

The pages of a Git merge review inherit `common` and not `modal`. Overlay lists,
such as the buffer list, are separate: they have no Normal or Select mode, and their keys are in
`list`. The Git lists are buffers and use the modes above.

### Vim modes

In text, the Vim preset has these modes:

| You are in | Role | Mode | In the status line |
| --- | --- | --- | --- |
| Normal | `normal` | `text-normal` | `NORMAL` |
| Visual | `select` | `text-select` | `VISUAL` |
| Visual line, after `V` | `select` | `visual-line` | `V-LINE` |
| Visual block, after `Ctrl-v` | `select` | `visual-block` | `V-BLOCK` |
| Insert | `insert` | `text-insert` | `INSERT` |
| Replace | `replace` | `text-replace` | `REPLACE` |

A key you bind in `text-select` works in all three Visual modes in text, and a key in
`visual-line` only after `V`. A key in `visual` works in Visual mode in every buffer
type. Directory listings, terminals and the other buffer types have the same mode names
as [in the Runyte preset](#runyte-modes).

#### Inheriting and borrowing

The Vim preset adds tables of its own below `modal`. Vim's keys win over
Runyte's, and the `Space` and `Ctrl-w` menus still work. A `+` means that the table
also **borrows** the keys of another one:

```text
common
├── modal
│   └── vim-nav                     Normal and Visual mode    + op-motions
│       ├── vim-normal              the keys of Normal mode
│       │   ├── text-normal             Normal mode in text
│       │   │   └── markdown-normal     Normal mode in Markdown
│       │   ├── directory-normal        Normal mode in a directory listing
│       │   ├── git-lists               no keys yet: a place for yours
│       │   │   ├── git-status-normal   Normal mode in the Git status
│       │   │   └── ...                 the other Git lists
│       │   └── ...                     and so on
│       └── vim-visual-base         the keys of Visual mode
│           └── vim-visual-objects                            + op-objects
│               └── visual
│                   ├── text-select     Visual mode in text
│                   │   ├── visual-line     after V
│                   │   ├── visual-block    after Ctrl-v
│                   │   └── markdown-select Visual mode in Markdown
│                   ├── git-lists-visual                      + git-lists
│                   │   ├── git-status-select   Visual mode in the Git status
│                   │   └── ...                 the other Git lists
│                   └── ...
└── typing
    ├── text-typing
    │   └── text-insert             Insert mode
    └── ...                         as in the Runyte preset

operator-pending                    after an operator         + op-motions
│                                                             + op-objects
├── delete-pending                  after d
├── change-pending                  after c
├── yank-pending                    after y
└── ...
```

Two things are different from the Runyte preset:

- `text-normal` and `text-select` inherit `vim-normal` and `visual`, where the Vim keys
  are. A key you bind in `text-normal` works in text with either preset.
- Some keys are borrowed. `op-motions` holds `w`, `b`, `$` and the other motions
  once, and Normal, Visual and every operator borrow them. So a motion you add to
  `op-motions` works in all three.

A table has one parent, set with `inherits`. It can borrow from several tables, with
`use-bindings`. Runyte looks in the table itself, then in what it borrows, then in
the parent. In a text file that makes:

| | In Normal | In Visual |
| --- | --- | --- |
| 1 | `text-normal` | `text-select` |
| 2 | `vim-normal` | `visual` |
| 3 | `vim-nav` | `vim-visual-objects` |
| 4 | `op-motions`, borrowed by `vim-nav` | `op-objects`, borrowed by `vim-visual-objects` |
| 5 | `modal` | `vim-visual-base` |
| 6 | `common` | `vim-nav` |
| 7 | | `op-motions`, borrowed by `vim-nav` |
| 8 | | `modal` |
| 9 | | `common` |

Borrowing takes only the keys written in that table itself, and not what it inherits.

The Git lists show why that matters. Unlike Runyte's Select, Visual doesn't inherit
Normal, so a key in `git-lists` would not reach it. `git-lists-visual` sits
in between and borrows that one table:

| | Normal in the log | Visual in the log |
| --- | --- | --- |
| 1 | `git-log-normal` | `git-log-select` |
| 2 | `git-lists` | `git-lists-visual` |
| 3 | `vim-normal`, and on as in text | `git-lists`, borrowed by `git-lists-visual` |
| 4 | | `visual`, and on as in text |

Visual gets your shared keys and nothing else of Normal. `git-log-normal` is not in the
right column, so a key you bind there works in Normal only, and `Enter`, which every list
but the stashes has in Normal, is free in Visual. `V` and `Ctrl-v` enter `visual-line`
and `visual-block`, which all buffers share, so they have neither the keys of one list
nor the shared ones.

See [Sharing binding tables](key-binding-advanced.md#sharing-binding-tables).

<!-- navigation -->
[Contents](README.md) · [Previous: Basics](key-binding-basics.md) · [Next: Advanced](key-binding-advanced.md)
