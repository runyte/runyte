## Custom key bindings

You can change almost any key in Runyte: move it, remove it, or make it do something
else. Your keys live in the `keys` section of the [configuration
file](configuration.md#where-the-configuration-lives). You write it by hand. The
settings page can only choose the preset.

#### bind, rebind or a macro?

There are three ways to change what a key does:

| | What it does | Use it to |
| --- | --- | --- |
| `bind` | Gives a key something to do | Add, change or remove a key. This is the one you need most of the time. |
| `rebind` | Moves Runyte's keys to other keys | Move a whole menu, such as Git under `Space g`, without listing its keys |
| A macro | Makes a key press other keys | Repeat something you already type by hand |

Here is one of each:

```yaml
keys:
  bind:
    normal:
      Alt-j: join-lines            # bind: this key runs this action
      F7: { macro-keys: "xd" }     # a macro: the same as typing x and then d
  rebind:
    Space g: Leader G              # rebind: the Git menu moves to Space G
```

A macro also goes under `bind`, because you still say which key starts it.

If both would work, choose an action instead of a macro. An action does the same
thing whatever your keys are, and a macro changes when you change the keys it
presses.

The sections start with one key and go on to whole presets. [Key binding
syntax](#key-binding-syntax) explains every word you can write, [How key bindings
work](how-key-bindings-work.md) tells you why a key does what it does, and [Building
your own keymap](building-your-own-keymap.md) is for modes and keymaps of your own.

<a id="quick-examples"></a>
### Change your first key

#### Try it

1. Open your `config.yaml`. The [Configuration
   chapter](configuration.md#where-the-configuration-lives) says where it is. If
   there is none yet, create it.
2. Add this and save:

   ```yaml
   keys:
     bind:
       normal:
         Ctrl-p: open-file-picker
   ```

3. Run `:config-reload`.
4. Press `Ctrl-p`. The Finder opens.

On the left is the key, on the right is what it does. `open-file-picker` is an
**action** - one thing Runyte can do, with a name. `normal` is the mode the key
works in.

Do you use the [Vim preset](vim-preset.md)? Write `vim-normal` wherever the examples
in this chapter say `normal`, and `visual` where they say `select`.

#### Finding the name of an action

| You know | Do this |
| --- | --- |
| A key that already does it | Run `:describe-key` (`Space h k`) and press the key. |
| Roughly what it's called | Run `:browse-actions` (`Space h a`) and type. |
| Nothing yet | Look through the [list of actions](actions-reference.md#bindable-action-reference). |

`:describe-key` only shows what the key does, it doesn't run it. After it, run
`:copy-key-binding` to copy that key as YAML, ready to paste into your
configuration.

#### When something is wrong

A mistake in `keys` never stops Runyte from starting. It tells you what is wrong in
a `Key bindings` notification and keeps the key it had before. If a key does
something you didn't expect, `:describe-key` shows what it runs and which file and
line that came from.

### Give a key more to do

#### Several actions

Write a list. This copies the whole buffer to the system clipboard:

```yaml
keys:
  bind:
    normal:
      F6: [select-all, clipboard-yank]
```

The actions run in order. Add a description and Runyte shows it in help and key
hints:

```yaml
keys:
  bind:
    normal:
      F6:
        steps: [select-all, clipboard-yank]
        description: Copy the whole buffer
```

#### An action with an argument

Some actions need to know more, such as which file to open. This sorts the selected
lines with the `sort` program:

```yaml
keys:
  bind:
    normal:
      Alt-s: { action: pipe, arg: sort }
```

#### Pressing other keys

A key can also press other keys for you. That is a macro. See [Macros in
your configuration](#macros-in-your-configuration).

### Choose where a key works

Under `bind`, the first name says where the key works. So far that was `normal`.
These are the ones you need most often:

| Where the key should work | With Runyte's keys | With Vim's keys |
| --- | --- | --- |
| Normal mode | `normal`, in text and Markdown | `vim-normal`, in almost every buffer |
| Only Select (Visual) mode, in text | `select` | `visual` |
| While typing text | `insert` | `insert` |
| While typing, in text and in terminals | `insert-keys` | `insert-keys` |
| While typing in a terminal | `terminal-insert` | `terminal-insert` |
| Everywhere you are not typing: text, directories, Git pages, help | `modal-keys` | `modal-keys`, for keys Vim doesn't use |
| One kind of buffer, such as a directory listing | `directory` | `directory` |
| The buffer list and other lists | `list` | `list` |

This opens the Navigator with `F9` from anywhere, terminals included:

```yaml
keys:
  bind:
    modal-keys:
      F9: open-navigator
    insert-keys:
      F9: open-navigator
```

A key in `normal` works in Select mode too, unless `select` has the same key. The
next chapter [explains
why](how-key-bindings-work.md#modes-and-the-keys-they-inherit) and [lists every
name](key-binding-reference.md#built-in-buffer-types-and-modes) you can use here.

### Remove or move a key

To remove a key, give it `null`. `J` joins lines, and now it does nothing:

```yaml
keys:
  bind:
    normal:
      J: null
```

To move it, remove the old key and bind the action to the new one:

```yaml
keys:
  bind:
    normal:
      J: null
      Alt-j: join-lines
```

<a id="moving-default-bindings"></a>
#### Moving a whole menu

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
| Left side | The key Runyte has now | The key you want |
| Right side | The key you want | What it should do |
| Works on | Keys that start with `Space` or `Ctrl-w` | Every key |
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
the menu to `Space G`. A key that has moved doesn't move again. Your `bind` keys are
added afterwards, so write them with the new keys.

`Leader` on the right side means your leader key, which is `Space` unless you change
it.

<a id="changing-the-leader-and-window-keys"></a>
### Change the leader and window keys

Most of Runyte's longer keys start with one of two: the **leader** (`Space`) or the
**window** key (`Ctrl-w`). Change one, and every key that starts with it moves:

```yaml
keys:
  leader: Ctrl-x
  window: Ctrl-a
```

Now the Finder is `Ctrl-x f`, and `Ctrl-a v` splits a pane.

Each of them is a single key. The window key also works while you type, in terminals
too, so it can't be a plain character - you couldn't type that character any more.
(In the Vim preset's Insert mode, `Ctrl-w` deletes a word instead, as in Vim.) The
programs in your terminals don't get the window key either. `Ctrl-a`, for example,
is also tmux's usual prefix and the shell's beginning-of-line.

The leader has a second job: it closes lists, menus and simple confirmations. A new
leader takes over that job too.

With the Vim preset, pick keys that Vim doesn't use. `Ctrl-a` and `Ctrl-x`, for
example, change the number under the caret there.

### Choose a preset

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
| `null` | No keys in text but your own. See [Without the built-in keys](building-your-own-keymap.md#without-the-built-in-keys). |
| A name of your own | The preset in `presets.d/<name>.yaml`. |

You can also switch presets in the settings page, `:settings`.

#### Use somebody else's preset

1. Read the file. A key can run any program on your computer, so treat a preset
   like a shell script.
2. Put it in the `presets.d` directory beside your configuration file, for example
   as `presets.d/colemak.yaml`.
3. Write `preset: colemak` under `keys`, and run `:config-reload`.

Your own `bind` still goes on top, so you can change a key without touching the
file. To make a preset, see [Presets of your
own](building-your-own-keymap.md#presets-of-your-own).

<a id="configured-macros"></a>
### Macros in your configuration

A **macro** presses keys for you, as if you typed them. This page shows how to write
one in the configuration and put it on a key. To record and replay one while you
work, see [Macros](key-bindings.md#macros).

Use a list of actions when you can. A macro depends on what its keys do at the
moment, so it changes when you change those keys.

#### Write a macro

`F7` here does the same as typing `x` and then `d`:

```yaml
keys:
  bind:
    normal:
      F7: { macro-keys: "xd" }
```

You can also give a macro a name under `macros`, and then bind the name with
`{ macro: name }`. A named macro can be on several keys, and it shows up in the list
of macros, `Space m l`:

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
terminal its keys go to the program. Lists and merge reviews can't run macros.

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

### Key binding recipes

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

<a id="binding-actions"></a>
### Key binding syntax

A key binding configuration mixes two kinds of words:

- **Fixed words**, such as `keys`, `bind`, `steps` and `inherits`. Runyte gives them
  their meaning, and you can't rename them or add new ones.
- **Names and keys**, such as `normal`, `delete-pending` and `Ctrl-p`. You choose
  these. Some names come with Runyte, and others you make up.

On runyte.com, the examples show fixed words in pink, and names and keys in green.

#### The whole structure

Replace the words in capitals. The rest are fixed words:

```yaml
keys:
  preset: PRESET
  leader: KEY
  window: KEY
  rebind:
    KEYS: KEYS               # the old keys, then the new ones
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
    normal: MODE
    select: MODE
    insert: MODE
    replace: MODE
```

You write only the parts you need, in any order. `modes` takes [more
properties](key-binding-reference.md#mode-properties) than the four shown here.

| In capitals | What to write |
| --- | --- |
| `PRESET` | `runyte`, `vim`, or [another preset](#choose-a-preset) |
| `KEY` | One key, such as `F5`, `x` or `Ctrl-p` |
| `KEYS` | One key, or several with spaces between them, such as `g d`. `Leader` and `Window` stand for the [leader and window keys](#change-the-leader-and-window-keys). |
| `MODE` | A mode that [comes with the preset](key-binding-reference.md#built-in-buffer-types-and-modes), or a name you make up and declare under `modes` |
| `BINDING` | What the key does. See the next part. |
| `MACRO` | A name you make up for a [macro](#macros-in-your-configuration) |
| `BUFFER-TYPE` | One of [Runyte's buffer types](key-binding-reference.md#built-in-buffer-types-and-modes). You can't add your own. |
| `CONTROL`, `CONTROL-ACTION` | A prompt, menu or other control, and [what it can do](key-binding-reference.md#the-owners) |
| `MOUSE-ACTION`, `GESTURE` | One of the [mouse actions](key-binding-reference.md#mouse-gestures) and a gesture, such as `Alt-LeftDrag` |
| `TEXT` | Any text |

Check the spelling of a mode. A name that Runyte doesn't know makes a new mode, so
`nromal` gives no error, but its keys never work.

Four words are used in both ways. Under `buffer-types`, `normal`, `select`, `insert`
and `replace` on the left are fixed words for the four
[roles](how-key-bindings-work.md#roles-and-mode-names). Under `keys.bind` they are
names of modes.

#### What a key can do

This is what you can write in the place of `BINDING`:

| You write | The key |
| --- | --- |
| `ACTION` | Runs one action |
| `[ACTION, ACTION]` | Runs several actions in order |
| `{ action: ACTION, arg: TEXT }` | Runs an action with an argument |
| `{ steps: [ACTION, ACTION], description: TEXT }` | Runs several actions, with a description for help and key hints |
| `{ if: CONDITION, then: [ACTION], else: [ACTION] }` | Does one thing or [another](building-your-own-keymap.md#mode-entry-and-conditional-programs) |
| `{ macro: MACRO }` | Presses the keys of a named macro |
| `{ macro-keys: "xd" }` | Presses these keys |
| `null` | Does nothing. This removes a key. |

`ACTION` is a name from the [Bindable action
reference](actions-reference.md#bindable-action-reference), such as `save`, or a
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

#### Fixed words beside an action

| Word | What it does |
| --- | --- |
| `action` | The action to run |
| `arg` | Its argument |
| `count`, `register` | Which [count and register](building-your-own-keymap.md#per-step-count-register-and-motion-selection) it uses |
| `extend`, `exclusive` | How a [motion](building-your-own-keymap.md#per-step-count-register-and-motion-selection) selects |
| `continue-on-failure` | Runs the next actions even if this one [fails](building-your-own-keymap.md#continue-on-failure) |
| `temporary`, `keep-count`, `keep-register` | Only with `mode-enter`: how to [enter the mode](building-your-own-keymap.md#temporary-modes) |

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
| `keys`, `bind`, `action`, `arg`, `modes`, `inherits`, `motions`, `after-each` | Fixed words |
| `delete-pending` | A mode we made up. It is declared under `modes`, and the other two places use the same name. |
| `normal` | A mode that comes with the Runyte preset |
| `F8`, `d` | Keys |
| `mode-enter`, `select-line`, `cut-selection` | Runyte's actions |
| `extend` | One of the values that `motions` takes |

Upgrading a configuration from 0.4? See [Migrating to 0.5](migrating-to-0.5.md).

<!-- navigation -->
[Contents](README.md) · [Previous: Configuration](configuration.md) · [Next: How key bindings work](how-key-bindings-work.md)
