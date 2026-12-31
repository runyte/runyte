## Key binding reference

Everything you can write in `keys`, `key-tables`, `buffer-types` and `pointer`, with
the defaults and the allowed values. The [Specification](key-binding-syntax.md#specification)
shows how the parts fit together. For the actions themselves, see the [Action
reference](actions-reference.md#action-reference).

### The keys section

| Key | Values | Default | What it does |
| --- | --- | --- | --- |
| `keys.preset` | `runyte`, `vim`, `null`, or the name of a file in `presets.d/` | `runyte` | The keys you [start from](key-binding-basics.md#presets). |
| `keys.variables` | Name: keys | The preset's 24, such as `Leader: Space` and `Window: Ctrl-w` | [Variables](#key-variables): names for keys, which move every key written with them. |
| `keys.macros` | Name: keys | empty | [Named macros](key-binding-basics.md#configured-macros). |
| `key-tables.CONTROL` | `bind` with keys: action | see [the list](#the-owners) | Keys in [prompts, menus and other controls](#prompts-menus-and-other-controls). |
| `key-tables` | Table: [properties](#mode-properties), and `bind` with key: action | the preset's | [Your keys](key-binding-basics.md#bind), and tables of your own or changes to the preset's. |
| `buffer-types` | Buffer type: a mode, or one mode per role. `default`: one mode per role. | [the preset's](#built-in-buffer-types-and-modes) | Which modes a buffer type uses. A role it leaves out comes from [`default`](#roles-a-buffer-type-leaves-out). A single mode is its Normal mode, and the other roles get the modes of text: `text-select`, `text-insert` and `text-replace`. |
| `pointer` | Region: gesture: action | [the built-in tables](#pointer-regions) | [Mouse gestures](#mouse-gestures). |

`key-tables`, `buffer-types` and `pointer` are beside `keys`, at the top of the file.

A plugin command is bound by its full name, such as `F12: plugin.case.uppercase`.
The [plugins chapter](plugins.md#binding-keys-to-plugin-commands) explains how.

A mistake in these sections never stops Runyte from starting. It is reported in the
`Key bindings` notification, and the part with the mistake is left out. Some reports
are **advice**: Runyte keeps what you wrote, and tells you about something you may
not have meant. [Limits and errors](#limits-and-errors) has the details.

### Built-in buffer types and modes

Almost every buffer type has a mode for each of the four
[roles](key-binding-syntax.md#what-a-role-is-for): Normal, Select, Insert and Replace. The
last four columns show which one. A mode is named after its buffer type and its role: in
a directory listing, Normal is the mode `directory-normal` and Select is
`directory-select`. Insert and Replace are shared, so most buffer types type in
`text-insert`.

To bind a key, use the name of the mode as the name of the table, as in
`key-tables.directory-normal.bind`. The name of the buffer type goes under `buffer-types`.

| Buffer type | What it is | Mode in Normal | Mode in Select | Mode in Insert | Mode in Replace |
| --- | --- | --- | --- | --- | --- |
| `text` | Files and other text | `text-normal` | `text-select` | `text-insert` | `text-replace` |
| `markdown` | Markdown files and their rendered page | `markdown-normal` | `markdown-select` | `text-insert` | `text-replace` |
| `commit-message` | A commit message you are writing | `commit-message-normal` | `commit-message-select` | `text-insert` | `text-replace` |
| `diff` | A diff, such as the changes you review before a commit | `diff-normal` | `diff-select` | `text-insert` | `text-replace` |
| `directory` | Directory listing | `directory-normal` | `directory-select` | `text-insert` | `text-replace` |
| `directory-tree` | Directory tree | `directory-tree-normal` | `directory-tree-select` | `text-insert` | `text-replace` |
| `changes-tree` | Changed files in the agent review | `changes-tree-normal` | `changes-tree-select` | `text-insert` | `text-replace` |
| `media` | Images | `media-normal` | `media-select` | `text-insert` | `text-replace` |
| `pdf-pages` | The text of a PDF | `pdf-pages-normal` | `pdf-pages-select` | `text-insert` | `text-replace` |
| `settings` | The settings page | `settings-normal` | `settings-select` | `text-insert` | `text-replace` |
| `help` | Help pages | `help-normal` | `help-select` | `text-insert` | `text-replace` |
| `workspace-search` | Search results in the workspace | `workspace-search-normal` | `workspace-search-select` | `text-insert` | `text-replace` |
| `terminal` | Terminals | `terminal-normal` | `terminal-select` | `terminal-insert` | `terminal-replace` |
| `git-status` | Git status | `git-status-normal` | `git-status-select` | `text-insert` | `text-replace` |
| `git-branches` | Branches | `git-branches-normal` | `git-branches-select` | `text-insert` | `text-replace` |
| `git-worktrees` | Worktrees | `git-worktrees-normal` | `git-worktrees-select` | `text-insert` | `text-replace` |
| `git-log` | Commit log | `git-log-normal` | `git-log-select` | `text-insert` | `text-replace` |
| `git-network` | Commit network | `git-network-normal` | `git-network-select` | `text-insert` | `text-replace` |
| `git-blame` | Blame | `git-blame-normal` | `git-blame-select` | `text-insert` | `text-replace` |
| `git-stash` | Stashes | `git-stash-normal` | `git-stash-select` | `text-insert` | `text-replace` |
| `git-comparison` | Comparison of two revisions | `git-comparison-normal` | `git-comparison-select` | `text-insert` | `text-replace` |
| `git-revision-diff` | The diff of a commit | `git-revision-diff-normal` | `git-revision-diff-select` | `text-insert` | `text-replace` |
| `git-conflicts` | The list of files with conflicts | `git-conflicts-normal` | `git-conflicts-select` | `text-insert` | `text-replace` |
| `git-conflict-file` | A file with conflicts | `git-conflict-file-normal` | `git-conflict-file-select` | `text-insert` | `text-replace` |
| `git-conflict-markdown` | A Markdown file with conflicts | `git-conflict-markdown-normal` | `git-conflict-markdown-select` | `text-insert` | `text-replace` |
| `git-merge-review` | Merge review | `git-merge-review-normal` | `git-merge-review-select` | - | - |
| `git-merge-detail` | Merge review, details | `git-merge-detail-normal` | `git-merge-detail-select` | - | - |
| `git-merge-input` | Merge review, typing an answer | `git-merge-input-normal` | `git-merge-input-select` | - | - |

These are the modes of both presets. In the Vim preset, `text-normal` and `text-select`
inherit `vim-normal` and `visual`, which hold the Vim keys.

The last three are not buffers. A merge review opens over the buffer you are in, and these
are its states: choosing what to do, reading the details, and typing the answer that a
risky merge asks for. In the last one, you can't bind a key that types a character or edits
the answer, such as `x` or `Backspace`.

#### Roles a buffer type leaves out

`default` under `buffer-types` is not a buffer type. It gives the roles that a buffer type
leaves out. The presets put the shared modes for typing there, so most buffer types name
only Normal and Select:

```yaml
buffer-types:
  default: {insert: text-insert, replace: text-replace}
  directory: {normal: directory-normal, select: directory-select}
  git-merge-review: {normal: git-merge-review-normal, select: git-merge-review-select, insert: null, replace: null}
```

| For a role, the buffer type has | It starts in |
| --- | --- |
| A mode | That mode |
| `null` | Nothing. The buffer type has no such role, as a merge review has no Insert. This holds with every preset. |
| Nothing | The mode `default` has for the role, if there is one |
| Nothing, in a buffer type you write with `keys.preset: null` | The mode your own `default` has for the role, if you wrote one. The presets' `default` doesn't apply there. |

With the Runyte preset, a buffer type you write replaces the preset's entry for it, so a
role it leaves out comes from `default`. A `terminal` you write without Insert types in
`text-insert`, not in `terminal-insert`. With the Vim preset or a preset of your own, your
entry first merges role by role with what that preset writes for the buffer type, if it
writes anything, and a role neither of them names comes from `default`.

Your `default` merges role by role over the preset's. With `default: {insert: my-insert}`,
every buffer type that doesn't name its own Insert mode types in `my-insert`. A terminal
names `terminal-insert`, so it keeps it, and Replace stays `text-replace`. A `null` in your
`default` keeps the preset's mode for that role.

`default` takes the long form only, and the short form of a buffer type, such as
`text: text-normal`, doesn't use it.

#### Where a key works, in full

Under `key-tables`, the name of the table says where a key works. The
[Basics](key-binding-basics.md#where-a-key-works) show the names you need most often.
This is the whole table:

| Where the key should work | With Runyte's keys | With Vim's keys |
| --- | --- | --- |
| Normal mode in text | `text-normal`, in Markdown too | `text-normal` |
| Normal mode in almost every buffer | - | `vim-normal` |
| Only Select (Visual) mode in text | `text-select` | `text-select` |
| Only Visual mode, in almost every buffer | - | `visual` |
| While typing text in Insert mode | `text-insert` | `text-insert` |
| While typing text, in Insert and Replace | `text-typing` | `text-typing` |
| While typing, in text and in terminals | `typing` | `typing` |
| While typing in a terminal | `terminal-typing`, or `terminal-insert` for Insert only | `terminal-typing`, or `terminal-insert` |
| Everywhere you are not typing: text, directories, Git pages, help | `modal` | `modal`, for keys Vim doesn't use |
| All the Git lists: status, branches, log and so on | `git-lists` | `git-lists` |
| One kind of buffer, such as a directory listing | `directory-normal` | `directory-normal` |
| The overlay lists: the buffer list and other result lists | `list` | `list` |
| A prompt, menu, confirmation or popup | Its [control table](#the-owners), such as `completion` | The same |

The tree in [Which keys they inherit](key-binding-syntax.md#which-keys-they-inherit)
shows how these fit together, and the next table gives the parent of every table.

#### What the modes inherit

| Table | Runyte preset | Vim preset |
| --- | --- | --- |
| `common` | - | - |
| `modal`, `typing` | `common` | `common` |
| `text-normal` | `modal` | `vim-normal` |
| `text-select` | `text-normal` | `visual` |
| `vim-normal` | - | `vim-nav`, which inherits `modal` |
| `visual` | - | `vim-visual-objects`, which inherits `vim-visual-base`, which inherits `vim-nav` |
| `visual-line`, `visual-block` | - | `text-select` |
| `text-typing`, `terminal-typing` | `typing` | `typing` |
| `text-insert`, `text-replace` | `text-typing` | `text-typing` |
| `terminal-insert`, `terminal-replace` | `terminal-typing` | `terminal-typing` |
| `markdown-normal` | `text-normal` | `text-normal` |
| `git-conflict-markdown-normal` | `markdown-normal` | `markdown-normal` |
| `media-normal`, `pdf-pages-normal` | `modal` | `modal` |
| `git-merge-review-normal`, `git-merge-detail-normal`, `git-merge-input-normal` | `common` | `common` |
| `git-lists` | `modal` | `vim-normal` |
| `git-status-normal`, `git-branches-normal`, `git-worktrees-normal`, `git-log-normal`, `git-network-normal`, `git-blame-normal`, `git-stash-normal`, `git-comparison-normal`, `git-conflicts-normal` | `git-lists` | `git-lists` |
| The Normal mode of every other buffer type | `modal` | `vim-normal` |
| `markdown-select`, `git-conflict-markdown-select` | the same name with `-normal` for `-select` | `text-select` |
| `media-select`, `pdf-pages-select` | `media-normal`, `pdf-pages-normal` | `media-normal`, `pdf-pages-normal` |
| `git-merge-review-select`, `git-merge-detail-select`, `git-merge-input-select` | the same name with `-normal` for `-select` | the same name with `-normal` for `-select` |
| `git-lists-visual` | - | `visual`, and borrows `git-lists` |
| `git-status-select`, `git-branches-select`, `git-worktrees-select`, `git-log-select`, `git-network-select`, `git-blame-select`, `git-stash-select`, `git-comparison-select`, `git-conflicts-select` | the same name with `-normal` for `-select` | `git-lists-visual` |
| Every other `-select` mode | the same name with `-normal` for `-select` | `visual` |

`list` and `session-manager` are tables for the overlay lists, such as the buffer list.
`session-manager` inherits `list`. They can't be used under `buffer-types`, and an
editing mode can't inherit them.

#### Modes only the Vim preset has

| Table | When you are in it |
| --- | --- |
| `visual-line`, `visual-block` | After `V` and `Ctrl-v` |
| `delete-pending`, `change-pending`, `yank-pending` | After `d`, `c` and `y` |
| `indent-pending`, `unindent-pending`, `reindent-pending` | After `>`, `<` and `=` |
| `case-pending`, `lowercase-pending`, `uppercase-pending` | After `g ~`, `g u` and `g U` |
| `operator-pending` | Never, so it is not a mode. The modes after an operator inherit it. |
| `vim-nav`, `vim-visual-base`, `vim-visual-objects` | Never. They sit between `modal` and the modes above. |
| `git-lists-visual` | Never. It brings the keys of `git-lists` to Visual mode in the Git lists. |
| `op-motions`, `op-objects` | Never. They hold the motions and the text objects that other tables borrow. |

### Reserved keys

In Normal and Select, some keys keep their job whatever you bind:

| Key | What it does |
| --- | --- |
| `1` to `9` at the start | A count, such as `3 w` |
| `Tab` at the start | Opens the actions for what is under the caret |
| `Esc` and `Backspace` inside a sequence | Leave the sequence, or go back one key |

A prefix or a variable that could never be reached because of this is reported, and
the key it had before stays.

### Key variables

`keys.variables` gives each [variable](key-binding-basics.md#variables) its keys. The
Runyte preset declares one for each menu with a title, except `Z`. `Leader` is the
[leader](key-binding-basics.md#leaders) and `Window` the [window
key](key-binding-basics.md#leaders):

| Variable | Keys | Menu |
| --- | --- | --- |
| `Leader` | `Space` | Application commands |
| `Window` | `Ctrl-w` | Pane commands, and Move between panes while you type |
| `Agent` | `Leader a` | Agent |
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

The Vim preset declares none of its own, so all of these work under it too. Moving
`Goto`, `Match` or `View` there moves Runyte's keys under them and leaves Vim's own
`g`, `z`, `m`, `i` and `a` where they are. A preset of your own in `presets.d` can
declare more, and your configuration goes over it.

| Limit | Value |
| --- | --- |
| Variables in `keys.variables` | 256 |
| Length of a name | 32 bytes |
| Keys of a variable, and of a sequence, with every variable in it replaced by its keys | 1 to 8 |
| A value that is a number or `true` | Refused. Put it in quotes, as in `Tools: '5'`. |

Every variable, `Leader` and `Window` included, can be several keys. Two things can
go wrong with the keys you give one.

If they start with a key that types, such as `w`, the keys the preset writes with the
variable in a typing table would start with typed text. Your override is refused
whole, reported, and the preset's keys are put back: `Window: w` leaves the window key
on `Ctrl-w`.

If they break a rule of one table only, the preset's entry written with the variable
is left out of that table, and the variable moves everywhere else:

| The variable's keys | Where the entry is left out |
| --- | --- |
| Have a key that types after the first, such as `x` in `Leader: F12 x` | `list`, `picker`, `plugin-manager-actions` and `text-confirmation`, where `x` is filter text, and `menu`, where a plain letter is a choice. The leader then closes no action menu and no question. |
| Are more than one key, such as `F5 F6` or `F12 x` | The tables of controls that take [one key](#limits-of-control-tables), such as `native-preview` for the desktop preview |

Each entry left out is reported as advice, with the table and the reason. Write the
variable with `null` in that table, such as `Leader: null` under
`key-tables.list.bind`, and the advice stops.

| You write | What happens |
| --- | --- |
| A name the preset has | Your keys replace the preset's |
| A name the preset doesn't have | A new variable |
| A variable of yours that no key, title or other variable uses | Reported, so that a misspelled name shows up |
| A variable that uses itself, also through others | Reported and left out |
| A key with a variable nobody declared | That key is reported and left out |
| A modifier on a variable, such as `Ctrl-Leader` | Reported and left out |
| A variable of the preset whose new keys conflict with a key of the preset | Reported, and the preset's keys put back. The rest of the file loads. |
| A variable of the preset moved onto a key that a table of the preset binds alone, where the menu would be hidden | Reported, and the preset's keys put back, as when `Goto: '-'` meets `-` in a directory listing. This holds for the keys of the Vim preset and of a preset file too. |
| A key of yours that hides a menu its table inherits, such as `g: save` in `text-normal` | Your key is kept, as a table's own key wins over what it inherits, and the notification says which menu it hides, at the info level. |

### Menu titles

A `{ menu: TEXT }` entry gives a prefix its title. These are its rules:

| Rule | Limit |
| --- | --- |
| Length | 1 to 64 bytes |
| Characters | At least one character that shows. No control characters, such as a tab or a line break, no invisible format characters, such as a zero-width space or a right-to-left override, and no blanks, such as the Hangul filler. |
| Members | Only `menu`. It can't have a description or steps. `capability` belongs to the built-in presets. |
| Width | The key hints shorten a title that doesn't fit and end it with `…`. |
| Where | Any table: the modes and shared tables, the overlay lists' `list` and `session-manager`, and the control tables that take sequences |
| Key | A key that starts a key of its table, or of a table that inherits it, and runs nothing there |

A title that breaks a rule is reported in the `Key bindings` notification and left out.
The rest of the table loads. A title counts toward the limit on the number of keys.

`:keymap-export` and `:write-config` write each title as a `menu` entry in its table.

### Mode properties

Each mode has properties that decide how it behaves. You write them in its table, beside
`bind`, which holds the table's keys and is the first row below. The Runyte preset gives
Normal, Select, Insert and Replace the same properties you can use. `:help modes` shows
this table in the editor. `Space h m` (`:describe-mode`) shows the current mode's values
and where each comes from, and `Space h k` shows which mode supplied a key.

<!-- mode-schema:start -->
| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `bind` | Keys, each with what it runs or a menu title; null removes a key or a title | none | The table's own keys. They come before the keys of the tables it borrows from and inherits. `{ menu: TITLE }` on a prefix gives the menu its title, which follows the rules of `display-name`. |
| `inherits` | A table name, or null | none | Parent table searched after this table's own keys. |
| `use-bindings` | Up to 64 table names; null or [] imports none | none | Tables whose own keys are searched in order after this table's keys and before its parent. Does not import properties, parents or further imports. |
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
| `display-name` | 1–64 UTF-8 bytes with a visible character and no control or invisible format characters; null resets to the table name | the table name | Label shown in the status line. This property is not inherited. |
<!-- mode-schema:end -->

A short example:

```yaml
key-tables:
  text-normal:
    motions: move
    display-name: NAV
  text-select:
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
terminals, modes you make yourself, or a mode where you set `motions` yourself.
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
| `insert-exit-previous` | `Esc` leaves the caret on the last character you typed, and not after it. It never goes back to the line before. When you come back from a `temporary: command`, the caret only stays on its line. This works only in modes with `unbound-keys: pass-to-buffer`. | Insert |

<a id="counted-insertion"></a>
Vim also repeats what you type after a count, as in `3 i`. An action does that,
[`insert-counted`](actions-reference.md#insert-text-several-times).

### Programs

A **program** is what a key runs: one action, a list of actions, or a condition with
`then` and `else`. [Action sequences](key-binding-advanced.md#action-sequences)
shows how to write them. These are the rules. How long a program can be is under [Limits and
errors](#limits-and-errors).

#### Step options

| Option | Values | Meaning |
| --- | --- | --- |
| `count` | `inherit`, `none`, or a number from 1 to 999999 | Use the count typed before the key, no count, or this one. The action has to take a count. |
| `register` | `inherit`, `none`, or one character in quotes | Use the register typed before the key, the unnamed one, or this one. The action has to use a register. |
| `extend` | `true`, `false` | Select what the motion moves over, or only move the caret, for this step. The action has to be a motion that can select. |
| `exclusive` | `true`, `false`, `backward` | When a motion in text selects, leave out the end. See [`exclusive`](#exclusive). |
| `continue-on-failure` | `true`, `false` | Run the rest of the program even if this step fails. Works with every action. |

None of them changes the mode.

Without `count` and `register`, the first step that can use what you typed takes it. The
steps after it run without a count and use the unnamed register. A step with `inherit`,
`none` or a value of its own takes nothing away from the steps after it, and neither does
a branch that doesn't run. What is left at the end is dropped.

`register-select` in a program changes the register for the steps after it, but
`register: inherit` still means the one you typed before the key.

#### `continue-on-failure`

The steps after a failed one run, so they can put the selection or the mode back. The key
still counts as failed: its message stays, `.` doesn't repeat it, and
the mode's [`after-each`](#after-each-details) doesn't run after it.

The Vim preset uses it for `=`. If the lines can't be indented, you still get back to
Normal, with a caret and no selected rows:

```yaml
key-tables:
  reindent-pending:
    after-each:
      - {action: reindent, continue-on-failure: true}
      - selection-collapse-start
      - {action: mode-enter, arg: normal}
      - move-first-non-blank
```

#### `extend`

Without `extend`, the mode's [`motions`](#motions) property decides whether a motion
selects. With it, the step decides, also in a keymap that has no Select mode.

#### `exclusive`

Vim's operators leave out the end of a motion. `d w` deletes up to the next word, without
the first letter of that word. `exclusive: true` does this for one step:

| The motion goes | It leaves out |
| --- | --- |
| Forward | The character it lands on |
| Backward | The character it started on |

`exclusive: backward` does it only for motions that go backward. The actions that find a
character, such as `find-next-char`, take it, and so do their repeats.

Use it in modes that wait for a motion. Leave it out in a mode like Visual, where you see
what is selected.

- It applies once, after the whole count.
- A forward word motion at the end of the text has no next word, so it takes the last
  character too. The final line break stays.
- If the motion ends at the start of a later line, the line break before it is left out.
  If it also started in the indentation of its line, or on the first character after it,
  it takes whole lines instead. A cut then puts lines in the register, and a change
  leaves an empty line to type on.
- `move-left-on-line`, `move-right-on-line`, `move-line-start`,
  `move-first-non-whitespace` and `move-first-non-blank` select nothing when they can't
  move. That doesn't count as failed, so `after-each` still runs. A cut then deletes nothing
  and keeps the register, a copy empties the register, and a change still enters Insert.
- `find-till-next-char` and `find-till-previous-char` also succeed when the caret is
  already beside the character. Forward takes the character under the caret, and backward
  selects nothing.
- The next ordinary motion includes both ends again.
- Selections you make with the mouse or with syntax actions don't follow this rule.
- Images, PDFs, the directory tree and terminals don't support it.

#### Prompts in a program

A program can wait for [some prompts](key-binding-advanced.md#steps-after-a-prompt).
While it waits:

- The count, the register and the step options are kept, and everything is still one undo
  step.
- It stops if you cancel the prompt, if the pattern is invalid or finds nothing, or if
  you go to another pane or buffer. It also stops if the text or the selection changes, if
  a buffer it has edited is saved, and if you reload the configuration.
- With `continue-on-failure: true` on the step with the prompt, it goes on after a pattern
  that finds nothing. It never goes on after you cancel.
- It goes on waiting if you detach from a persistent session.

`.` and recorded macros type the same text again. A cursor search (`search-cursor-forward`
and `search-cursor-backward`) moves when you accept it, not while you type.

A key with only one of these actions, in a mode without `after-each`, works like
Runyte's own key for it. Accepting `selections-keep-matching`, for example, takes you back
to Normal, and `.` doesn't repeat it.

If a step opens a list or a popup, a later step that waits for a character can't run, and
the program stops there.

#### Undo in a program

- The edits of one key are one undo step in each buffer, also if the key waits for a
  character, is cancelled halfway, or has a count.
- `undo`, `redo` and `commit-undo-checkpoint` keep undo steps of their own. The blanks
  that a save removes belong to the program.
- A macro's keys are undone one by one. What `.` repeats is undone as one step.
- A program that only selects is one step in the history of selections.

<a id="options-in-shared-tables"></a>
#### Programs in shared tables

A table such as `modal` reaches many buffer types, and not every action works in all
of them. If a step can't run where you are, the program stops there, and `after-each`
doesn't run. If the first action can't run, the key isn't shown in help and key hints.

In a buffer type's own mode, the same mistake is reported when the configuration loads.

#### Programs for images and PDFs

`media-leave` shows the text of a PDF, or the directory an image is in. A step after it has
to work in both.

While no desktop window is attached to a persistent session, `media-at-fit` is true there
and `media-has-selection` is false.

#### How programs are checked

When the configuration loads, Runyte goes through every way a program can run. It works
out which mode each step can be in, and reports a step that isn't allowed there. The error
names the buffer type, the mode, the key and the step.

| What is wrong | What Runyte leaves out |
| --- | --- |
| A key | That key |
| A property in `key-tables`, or something under `buffer-types` | The properties of that table, or that buffer type, or all your properties and buffer types if it has to. Your keys that are still valid stay. |
| A key that enters a role your buffer type writes `null`, such as `R` in text with `replace: null` | That buffer type, which then keeps the preset's modes. Your tables stay, also one that inherits the key from `modal`, because the key works in the other buffer types. |

Three things are easy to miss:

- After a step with `continue-on-failure: true`, you can still be in the mode you started
  in.
- `selection-undo`, `selection-redo` and `syntax-shrink-selection` can take you back to an
  earlier mode. If the next step needs one mode, put a `mode-enter` before it.
- Whether a buffer is read-only, a terminal is running or a language server is there is
  checked only when you press the key.

### Submodes and after-each

[Submodes and completion programs](key-binding-advanced.md#submodes-and-completion-programs)
shows how to build a key that waits for another one. These are the rules.

<a id="what-makes-a-mode-a-submode"></a>

#### Submode details

For each of the four [roles](key-binding-syntax.md#what-a-role-is-for), a buffer
type has one mode that the role starts in. With `mode-enter` you can enter other modes
too. Most of them are submodes, which you leave after a key or two. In others, such as
`visual-line` in the Vim preset, you stay for as long as you like. These rules are for
both:

- It edits like the role mode it inherits from, or like Normal if it inherits from none.
  In the Vim preset, `delete-pending` inherits `operator-pending`, which inherits no role
  mode, so it edits as Normal. Properties such as `motions` come from the submode and then
  from the modes it inherits.
- If you have typed part of a key, a count or a character, the first `Esc` cancels that and
  the next one leaves. With `leave-on-failure: true`, one `Esc` does both. If you bind
  `Esc` in the submode, your key runs and you don't leave, but a half-typed key is still
  cancelled first.
- `leave-on-failure` is inherited, and `false` turns it off again. Runyte never repeats the
  key that failed. A motion that could only do part of its count hasn't failed.
- A count or register kept with `keep-count` or `keep-register` is dropped by `Esc`, by a
  key that fails, and when you go to another pane or buffer.
- After a reload you stay in the submode if it still has the same role. Otherwise you go
  to the buffer's mode for that role, or to Normal.

#### after-each details

- It runs once, when the whole key is done. It doesn't run between the steps of a
  program or after its own steps. The keys that a macro presses run it, but the macro
  itself doesn't.
- It shares the key's count, register and undo step, so one `u` undoes both. A count that
  the key didn't use goes to the first step of `after-each` that takes one, such as
  `indent`. Write [`count: none`](#step-options) on that step to keep it out.
- `keep-count` also works on `register-select`. With
  `'"': {action: register-select, keep-count: true}` in Normal, `3 " a d d` deletes three
  lines into `a`. Later steps of the key that keeps a count or register can't use it. The
  next key uses it up, even if it doesn't need it.
- It doesn't run after actions that work in the background, or after most prompts. After [a
  prompt a program can wait for](#prompts-in-a-program), such as
  `selections-keep-matching`, it runs when you accept the prompt, unless nothing was found
  or changed.
- It doesn't run after `search` and `search-regex`, because they enter Select.
- To open a prompt without it, leave the mode first:
  `[{action: mode-enter, arg: normal}, selections-keep-matching]`.

<a id="lists-and-merge-reviews"></a>
### Overlay lists and merge reviews

The keys of the overlay lists, such as the buffer list, are in the table `list`. The
session manager has the table `session-manager`, which inherits `list`. These are not
modes you can be in, and a list has actions of its own:

| Actions | What they do |
| --- | --- |
| `list-next`, `list-previous`, `list-page-down`, `list-page-up`, `list-first`, `list-last` | Move through the list |
| `list-accept` | Opens or runs the selected row |
| `list-close`, `list-close-target` | Close the list, or the thing in the selected row |
| `list-backspace`, `list-clear-filter` | Edit what you typed to filter the list |
| `list-toggle-preview` | Shows or hides the preview |
| `list-open-actions` | Opens the menu of other actions for the row |

A key here can be a sequence, and modifiers have to match exactly. The numbers that choose
a session, and the menus inside a list, have keys of their own. The question before
something is closed is in the table [`question`](#the-owners).

<a id="keys-in-lists"></a>
#### Keys in lists

What you type in a list filters it, so a key that types can't be part of a list key:

| Rule | What it means |
| --- | --- |
| Length | Up to 4 keys |
| A key that types, such as `x` or `Space` | Only alone, with [`when: input-empty`](key-binding-syntax.md#an-entry-that-is-there-only-sometimes), so that it works while the filter is empty. Never in a sequence. |
| The digits `1` to `9` | Not at all, because they choose a session |
| A character with Ctrl, Alt, Super, Meta or Hyper | Doesn't type, so you can bind it anywhere in a sequence |
| `Esc` and `Backspace` | Only as the first key |
| `Ctrl-n`, `Ctrl-p`, `Down` and `Up` | Anywhere, as in `Ctrl-g Ctrl-n: list-next`. In a list they don't scroll the key hints. |
| `{ menu: TEXT }` | Gives a prefix its title, as in the other tables |

While you type a sequence, the keys so far show on the message line under the name of
the table, with the prefix's title if it has one, and the key hints show what can follow:

| You press next | What happens |
| --- | --- |
| A key that goes on with the sequence | The sequence goes on, or runs |
| `Esc`, or another key that closes the list alone, such as the leader | The keys so far are dropped. The list stays open. |
| A key that types, or a paste | The keys so far are dropped, and the key does what it does alone. Text goes into the filter. In the session manager, while the filter is empty, a digit from `1` to `9` attaches to that numbered session. In a list without a filter, such as a report, it does nothing. |
| Any other key | The keys so far are dropped, and the message line says the sequence isn't bound |

A held key doesn't start a sequence. If the rows of the list change while you type, the
keys so far are dropped, so a key never acts on a row you didn't see. In the plugin
manager's menu of actions, `Esc` and the other keys that go back to the manager drop the
keys so far too. With no keys so far, they go back at once.

#### Programs in lists and merge reviews

A key in a list can run a program too:

```yaml
key-tables:
  list:
    bind:
      F6: { action: list-next, count: 5 }
      F7: { steps: [list-accept, view-align-center], description: Open and center }
      Esc: { if: list-filter-empty, then: [list-close], else: [list-clear-filter] }
```

`F6` goes five rows down. `F7` opens the row and puts its line in the middle of the pane.
`Esc` first empties the filter, and closes the list when there is none.

- You can't type a count before a key, because digits filter the list. `count` in the
  program works for the actions that move by a row or a page.
- The conditions are `list-filter-empty`, `recording-macro` and `register-empty`. There
  are no macros and no `mode-enter`.
- When a step closes the list, the rest run in the editor, as in `F7`. Runyte checks them
  for a text buffer in Normal when the configuration loads, and again when they run,
  because what opens may be an image or a terminal. A step that can't run there ends the
  program with a message such as `view-align-center is unavailable here`.
- A step that opens another list, a menu or a question is the last one to run. So is
  accepting a row that only starts something, such as a macro, a Git operation or a
  switch to another session. Allowing a language server in the list of permissions ends
  the program too, as approving does everywhere else. Keeping it off goes on.
- A step that fails ends the program, unless it has `continue-on-failure`.
- Steps in the list can't be undone, because they change nothing in the pane. Steps in
  the editor are one undo step and can wait for a prompt. `.` repeats neither.
- `key-tables.list.after-each` runs after a key whose steps all worked, if the list is still
  open. It doesn't run when you only change the filter. The editor's own `after-each`
  doesn't run after a key in a list.
- A step that approves something has to be the first one, so that the question was on
  screen when you pressed the key. In the list of language server permissions,
  `[list-next, list-accept]` moves to the next row and stops with `list-accept approves
  this choice and must be the binding's first step`.

#### Merge reviews

`git-merge-review`, `git-merge-detail` and `git-merge-input` run programs of
`git-review-*` actions in the same way. The review, its details and the field where you type
an answer belong together, so a program can go from one to another. Each step has to make sense in the part it is then in.

- `count` works for `git-review-next` and `git-review-previous`.
- The conditions are `recording-macro` and `register-empty`.
- `after-each` runs after a key that stays in its part.
- `git-review-approve` has to be the first step. `git-review-enter` approves a merge only as
  the first step.
- Keys from the tables they inherit, such as `common`, don't work in a review. Bind its keys
  in its own tables.

### Prompts, menus and other controls

Prompts, menus, popups, confirmations and the desktop window are **controls**. A
control isn't a mode: it reads keys while it is open or running, and has actions of
its own, such as `next` or `accept`. Each control reads its keys from a
**control table** under `key-tables`, and an entry there binds keys to an action of
that control:

```yaml
key-tables:
  completion:
    bind:
      Ctrl-j: next
      Ctrl-k: previous
      Ctrl-y: accept
      Any-Tab: null
```

The 38 control tables are built in. Their entries belong to the editor, not to a
preset, so they stay with `keys.preset: null`. Your entries add to them. An entry
for a new key adds that key. A `null` removes a key, so that it does nothing there,
or types where the control takes text. A control table has only `bind`. A
mistake leaves out only its entry, and Runyte names the entry, the control and the
reason.

| Rule | What it means |
| --- | --- |
| How a key matches | `Esc` matches only as written. `Any-Esc` matches whatever other modifiers you hold. `Shift` never counts on a character key, and `Shift-Tab` and `BackTab` are one key. |
| Sequences and steps | Up to 4 keys and 8 steps, as in `F5 F6: [next, next]`. The steps are actions of that control, and stop when it closes. |
| Conditions | `{ steps: [cancel], when: input-empty }` holds only while nothing is typed in the control. It is the only condition a control table takes. |
| Text | Where a control takes text, a key that types can't be in an entry, except alone with `when: input-empty` |
| Approving | An action that approves, such as `accept` in a confirmation, must be the first step |
| Menu titles | `{ menu: TEXT }` on a prefix titles it on the message line |
| Variables | Work as in every table, `Leader` included |
| Limits | Some controls take one key and one action per entry, and some keys stay input. See [Limits of control tables](#limits-of-control-tables). |

#### Which entry wins

Some tables are shared parents. An entry in `menu` works in every action menu and
question, because their tables inherit `menu`. When a control reads a key, the first
of these decides:

| Order | Entry |
| --- | --- |
| 1 | The control's own table before the tables it inherits, nearest first |
| 2 | In the same table, your entry before a built-in one |
| 3 | In the same table, an exact entry before an `Any-` entry for the same key |

A table's own entry hides what it inherits, built-in entries included. To keep a
parent's key out of one table, write `null` for it there. `prompt: {Tab: accept}`
doesn't reach the pickers, because `picker` has its own `Tab`. Runyte tells you so as
advice. Controls that share one table, such as the file picker and the Finder in
`picker`, share your entries too, so they can't give one key two meanings.

An entry whose action one control of a table doesn't have is skipped there. The search
goes on with the next entry of the same table that matches the key, and then with the
parents. A `null` stops the search.

Remapping a key never weakens the checks behind it. A remapped accept key
still needs a fresh press where the default did, still checks that the file,
branch or other target hasn't changed, and still can't skip typing an exact
name where one is asked for. Help and key hints show the keys you set.

<a id="the-owners"></a>
#### The control tables

| Table | Controls | Inherits | Actions |
| --- | --- | --- | --- |
| `navigation` | No control of its own: the moving keys of menus, pickers and the review of a directory edit | | `next`, `previous`, `page-up`, `page-down`, `first`, `last` |
| `menu` | No control of its own: the action menus | `navigation` | `next`, `previous`, `accept`, `cancel` |
| `context-actions` | Context action menus | `menu` | `next`, `previous`, `accept`, `cancel` |
| `path-actions` | The path action menu | `menu` | `next`, `previous`, `accept`, `cancel`, `copy-to-clipboard`, `copy-to-register` |
| `program-actions` | The "open with" action menu | `menu` | `next`, `previous`, `accept`, `cancel` |
| `list-actions` | Action menus inside the buffer, terminal and session lists | `menu` | `next`, `previous`, `accept`, `back`, `cancel` |
| `question` | The close confirmation in lists, and reloading a plugin's remote document | `menu` | `next`, `previous`, `accept`, `cancel` |
| `path` | The path popup | `menu` | `open-actions`, `cancel` |
| `plugin-manager-actions` | The plugin action list | | `cancel` |
| `prompt` | Text entry (search, rename, settings and others), the Finder path and the tree's Move | | See [Prompts](#prompts) |
| `command-prompt` | The command palette | `prompt` | See [Prompts](#prompts) |
| `program-prompt` | "Open with" | `prompt` | See [Prompts](#prompts) |
| `text-confirmation` | Switching or deleting a branch, removing a worktree | `prompt` | `accept`, `cancel`, `backspace`, `delete`, `move-left`, `move-right`, `move-start`, `move-end` |
| `plugin-form`, `plugin-choice` | Plugin forms, and their choice fields | `prompt`, `plugin-form` | See [Plugin input](#plugin-input) |
| `picker` | The file picker and the Finder | `navigation`, `prompt` | See [Pickers](#pickers) |
| `session-picker` | Session navigation | `picker` | `next`, `previous`, `page-up`, `page-down`, `first`, `last`, `accept`, `cancel`, `backspace`, and `enter-directory` in the directory list |
| `plugin-picker` | Plugin pickers | `picker` | `accept`, `cancel`, `next`, `previous`, `backspace` |
| `confirmation` | Reload, discard, stash and pull/rebase confirmations | | `accept`, `cancel` |
| `filesystem-confirmation` | The review of a directory edit before it is applied | `confirmation`, `navigation` | `accept`, `accept-permanent`, `cancel`, `next`, `previous`, `page-up`, `page-down`, `first`, `last` |
| `tree-destination` | The directory-tree destination question | `confirmation` | `accept`, `cancel`, `backspace` |
| `provider-overwrite` | Overwriting a plugin's remote document | `confirmation` | `accept`, `cancel` |
| `plugin-confirmation` | Plugin confirmations | | `accept`, `cancel` |
| `tree-delete` | The directory-tree delete question | | `yes`, `no`, `cancel` |
| `pane-preview`, `pane-merge` | The `:resize` and `:move` previews, and `:merge` | `pane-preview` for `pane-merge` | See [Pane previews](#pane-previews) |
| `completion` | The completion popup | | `next`, `previous`, `accept`, `cancel`, `cancel-or-continue`, `dismiss-and-continue` |
| `plugin-path-completion` | Path completion in plugin forms | | `accept`, `accept-or-continue`, `next`, `previous` |
| `context-review` | The permission review | | `next`, `previous`, `toggle-selection`, `accept`, `cancel`, `first`, `last`, `page-up`, `page-down`, `half-page-up`, `half-page-down`, `revoke`, `toggle-read`, `toggle-write`, `toggle-remember`, `next-identity` |
| `prefix` | An unfinished key sequence in Normal or Select, and scrolling the key hints | | `cancel`, `back` for the sequence, `next`, `previous` for the hints |
| `character-input` | Waiting for a character, as after `f` | | `cancel` |
| `macro-running` | A running macro | | `cancel` |
| `hover` | A long hover popup | | `accept` |
| `context-launcher` | The `Tab` action menu in Normal and Select | | `open-actions` |
| `merge-acknowledgment` | The acknowledgment field of a merge review | | `backspace`, `delete`, `move-left`, `move-right` |
| `merge-prefix` | An unfinished key sequence in a merge review | | `reset-and-continue` |
| `native-window` | The desktop window | | `font-increase`, `font-decrease`, `paste-text` |
| `native-preview` | Document previews in the desktop window | | `back`, `copy`, `keep-open-and-continue`, `forward-pane` |

`text-confirmation` covers both kinds of branch and worktree question: the one
where you type a name to confirm, and the one where `Enter` is enough.

#### Limits of control tables

A control table gives keys to one control while it reads keys. The control still needs
some keys for its own work, so control tables have limits that editing tables don't.
Runyte checks them when it loads the configuration, and reports an entry that breaks
one with the control and the reason. Only that entry is left out.

##### Controls that take one key and one action

Most controls take sequences of up to 4 keys and up to 8 steps. These take one key
and one action per entry:

| Table | Control | Why |
| --- | --- | --- |
| `prefix` | An unfinished key sequence in Normal or Select, and scrolling the key hints | It acts on the editor's own pending key sequence. Its keys are read while that sequence waits for its next key, so a sequence of its own would be a sequence inside a sequence. |
| `character-input` | Waiting for a character, as after `f` | It acts on the editor's own pending key sequence: the character you type finishes it. |
| `completion` | The completion popup while you type | It passes the keys it doesn't bind on to the editor, so that you can go on typing with the popup open. A prefix would hold back the key you type next. |
| `hover` | A long hover popup | It passes the keys it doesn't bind on to the editor, and closes |
| `context-launcher` | `Tab` in Normal and Select | It passes the keys it doesn't bind on to the editor: it is only the first key of the action menu, not a control on screen. |
| `macro-running` | A running macro | It is not a control on screen either. While a macro runs, a key you press only stops it or is ignored. |
| `merge-acknowledgment` | The field where you type an answer in a merge review | It works beside the merge review's own keys, whose sequences are in the review's tables |
| `merge-prefix` | An unfinished key sequence in a merge review | It works beside the merge review's own keys: its one action resets the review's pending keys |
| `native-window`, `native-preview` | The desktop window and its document previews | The desktop window reads these keys itself, before they reach the editor |

An entry with two keys or two steps there is reported with the reason:

```text
key-tables.completion.bind.F5 F6: this control reads one key and runs one action per entry: it passes the keys it does not bind on to the editor
```

The controls in this table take no `when:` conditions either, and neither does the
permission review's `context-review`.

Two more controls take one key and one action per entry, but do take `when:`:
`plugin-path-completion`, which is asked first for every key of a plugin form, before
the form's own sequences, and `plugin-manager-actions`, the return key of the plugin
action list. For them the report is `this control does not take sequences or several
steps`.

##### Steps are the control's own actions

Every step of a control binding is an action of that control, such as `next`, `cancel`
or `accept`. An editor action, such as `save`, and a plugin command can't be steps:

```text
key-tables.confirmation.bind.F7: "save" is no action of confirmation; its actions are accept, accept-permanent, backspace, cancel, first, last, next, page-down, page-up, previous
```

A control decides about one thing: a row, a file, a name you typed. Once it closes,
the pane under it may show something else, and a binding written for the control can't
know what. So the steps run while the same control still reads keys. Once it closes,
or another control opens over it, the rest of the steps are dropped.

The overlay lists are different, because `list` is an editing table: after a step
closes the list, the remaining steps run in the editor. See [Programs in lists and
merge reviews](#programs-in-lists-and-merge-reviews).

##### Approving takes the first step

Some actions approve something, such as `accept` in a confirmation or `yes` in the
tree's delete question. Such an action must be the first step of its binding, and the
binding ends after it. That way the question was on screen when you pressed the key:

```text
key-tables.confirmation.bind.F5: accept approves this choice and must be the binding's first step
```

An entry in a shared parent has to suit every control that reads it.
`F5 F6: [next, accept]` in `menu` is refused, because the close question in lists
inherits `menu`, and its `accept` approves:

```text
key-tables.menu.bind.F5 F6: in list-close, accept approves this choice and must be the binding's first step
```

A held key never completes a sequence that approves, and a key replayed by a macro
can't complete one in a plugin's or a remote document's question. The permission
review approves with exactly one key, and each of its entries runs one action.

##### Keys that stay input

Some keys are the control's input, not its commands. No entry can use them, also not
through a variable of yours:

| Input | Where | Notes |
| --- | --- | --- |
| Typed text | Prompts, pickers, session pickers, the branch and worktree questions, plugin forms and pickers, the plugin action list, the answer field of a merge review | A character key without `Ctrl`, `Alt`, `Super`, `Meta` or `Hyper` types itself. It can be an entry only alone and with `when: input-empty`, so that it acts while nothing is typed. With one of those modifiers it types nothing and can be bound anywhere. |
| The character after `f`, `t`, `r` or `m s` | `character-input` | Only keys that aren't characters, such as `Esc` or `F5`, can cancel. `Ctrl-x` and `Alt-x` count as characters here. |
| Counts | Normal and Select | `1` to `9` at the start of a key are a count, as under [Reserved keys](#reserved-keys). Plain digits can't be bound in `hover`, `context-launcher` and `native-preview` either, because they reach the editor as a count. |
| Jump labels | After `g w` | Nothing. The labels are letters you type, and no table reads them. |
| Pane numbers | The tree's question where to open a file | The digits pick a pane at once |
| Choice letters | The context action menu: every plain letter but `j` and `k` | Nothing. They can't be part of a sequence either. An entry in `menu` reaches the context action menu, so a sequence in `menu` can't use a plain letter. |
| A plugin's choices | Plugin pickers and choice fields | Nothing. They are the plugin's. |

The choice letters of the context action menus, such as `m` to merge a branch, come
from the built-in preset's `context-actions` list, which a configuration can't
change. A plugin's choices come from the plugin.

```text
key-tables.picker.bind.x: a key of this entry types text here; one key alone may, with when: input-empty
key-tables.context-actions.bind.m: a key of this entry is a choice or input here
```

##### Option keys are single keys

Option keys are entries, so you can move them:

| Table | Option keys |
| --- | --- |
| `tree-delete` | `y` and `Y` run `yes`, `n` and `N` run `no` |
| `filesystem-confirmation` | `P` runs `accept-permanent` |
| `path-actions` | `s` runs `copy-to-clipboard` and `r` runs `copy-to-register`, with any modifiers |
| `context-review` | `x` runs `revoke`, `1` runs `toggle-read`, `2` runs `toggle-write`, `r` runs `toggle-remember` and `n` runs `next-identity` |

To move one, write `null` for the old key and an entry for the new one. The review
and the path menu then show the new key.

An option key is always read alone. It can't be part of a sequence, and a key typed
after a prefix that it doesn't continue is read on its own:

```text
key-tables.tree-delete.bind.F2 y: a key of this entry is an option key here
```

In the permission review, an entry also can't run one of these actions as a later
step, or run them in a sequence. `revoke` decides, as `accept` does, so it must be the
first step, and it ends the binding. A key replayed from a macro, or pressed while one
records, never runs it.

```yaml
key-tables:
  context-review:
    bind:
      x: null
      F5: revoke
```

<a id="the-leader-in-menus"></a>
#### The leader in controls

The leader cancels through built-in `Leader` entries, written with the variable, so
they move when you move it:

| Table | Entry | Where it works |
| --- | --- | --- |
| `menu` | `Leader: cancel` | Every action menu and question |
| `confirmation` | `Leader: cancel` | Every confirmation that inherits it: reload, discard, stash, pull, the review of a directory edit, the tree's destination question and overwriting a plugin's document. It cancels also when a picker with a query or a list with a filter is open under the confirmation. |
| `tree-delete`, `plugin-confirmation` | `Leader: cancel` | The tree's delete question and plugin confirmations |
| `picker`, `plugin-manager-actions` | `Leader: { steps: [cancel], when: input-empty }` | While the filter is empty. After that, `Space` is filter text. `session-picker` and `plugin-picker` inherit it from `picker`. |
| `text-confirmation` | `Leader: { steps: [cancel], when: input-empty }` | The branch and worktree questions where `Enter` is enough. Where you type a name, `input-empty` never holds, so the leader is always text there. |
| `native-preview` | `Leader: keep-open-and-continue`, and `Window` the same | The leader and the window key reach the source while the preview stays open |

The prompts have no leader entry. `Leader: null` in one of your tables removes it
there.

When you move `Leader`, its keys can meet other entries:

| The leader's new keys | What happens |
| --- | --- |
| Keys that its own table, or a nearer table the control reads, gives to another action. For the menus these are `Enter`, `j`, `k` and `Tab`, for the path menu also `r` and `s`, for the tree's delete question `y` and `n`, and for the review of a directory edit `P`. | A conflict. Your `Leader` is refused, reported, and stays on `Space`. In the document preview, where the leader only keeps the preview open, its entry is left out there instead, with advice, and the preview's own action wins. |
| Keys of a farther table, such as a navigation key that `menu` inherits | The leader's entry wins there |
| Keys that break a limit of the control | The entry is left out of that table, with advice. The leader moves everywhere else. With `Leader: F12 x` the entry is left out of `list`, `menu`, `picker`, `plugin-manager-actions` and `text-confirmation`, where `x` is text or a choice, and of `native-preview`, which takes one key. The leader then closes no action menu and no question. |

In practice most keys you might give the leader already do something in Normal mode,
and that conflict is reported first.

```text
Leader in control table picker would be F12 x: a key of this entry types text here; one key alone may, with when: input-empty; the entry was left out. Write Leader: null in key-tables.picker.bind to leave it out yourself, or bind another key there
```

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

Every action menu moves with `Down`/`Ctrl-n`/`j` and
`Up`/`Ctrl-p`/`k`/`Shift-Tab`, and accepts with `Enter`.

Context, path and program actions cancel with `Tab`/`Esc`/`Ctrl-c`. Context
menus keep their plain letter choices other than `j` and `k`. In path actions,
`s` runs `copy-to-clipboard` and `r` runs `copy-to-register`, whatever other
modifiers you hold. Cancel in path actions returns to the path popup, and cancel
there closes it. The path popup has `open-actions` (`Tab`) and `cancel`
(`Esc`/`Ctrl-c`).

Buffer, terminal and session actions go back with `Tab` and cancel with
`Esc`/`Ctrl-c`. Back and cancel both close the menu. Back, like accept,
refuses a row that is out of date, while cancel always closes. Where a terminal or session action asks twice, the
accept key both arms and confirms it, and moving disarms it.

The plugin action list has one action, `cancel`, which returns to the plugin
manager with its filter and selection. It defaults to `Esc`, `Ctrl-c` and the
leader while the filter is empty. Other keys go to the table `list`. If you
write `null` for these keys, `Esc` runs `list-close` from `list` instead, and so
does the leader while the filter is empty.

The context menu's letter choices can't be remapped, and no entry can use them.

```yaml
key-tables:
  menu:
    bind:
      Ctrl-j: next
      Ctrl-k: previous
  path:
    bind:
      F9: open-actions
  program-actions:
    bind:
      F8: accept
      F9: cancel
```

#### Confirmations

| Table | Default keys |
| --- | --- |
| `confirmation`, also for the stash | `Enter` accepts. `Esc` and `Ctrl-c` cancel. |
| `text-confirmation` | `Enter` accepts. `Esc` and `Ctrl-c` cancel. Editing uses `Backspace`, `Delete`, `Left`/`Ctrl-b`, `Right`/`Ctrl-f`, `Home`/`Ctrl-a` and `End`/`Ctrl-e`. The other prompt keys, such as `Ctrl-h`, don't apply. |
| `filesystem-confirmation` | `Enter` applies the change, moving deleted files to the trash. `Esc` and `Ctrl-c` cancel. Moving uses `Down`/`Ctrl-n`, `Up`/`Ctrl-p`/`Shift-Tab`, `PageDown`/`Ctrl-d`, `PageUp`/`Ctrl-u`, `Home` and `End`. `P` runs `accept-permanent`, which deletes for good instead, however your terminal reports the `Shift`. |
| `tree-destination` | `Enter` accepts, and `Esc` and `Ctrl-c` cancel. Pane digits still pick a pane at once. |
| `tree-delete` | `Enter` or `Esc` cancels. `y`/`Y` run `yes` and `n`/`N` run `no`, only with no other modifier held. No `Ctrl-c`. |
| `question`, the close question in lists and reloading a plugin's document | `Enter` accepts, and `Esc`, `Ctrl-c` and the leader cancel. `Down`/`Tab`/`Ctrl-n`/`j` and `Up`/`Ctrl-p`/`k`/`Shift-Tab` move between the answers. |
| `provider-overwrite` | `Enter` accepts, and `Esc`, `Ctrl-c` and the leader cancel. |
| `context-review` | `Down`, `Up`, `Tab`/`Shift-Tab`/`BackTab` to toggle, `Enter` and `Esc`. It scrolls with its own keys: `PageUp`/`Ctrl-b`, `PageDown`/`Ctrl-f`, `Ctrl-u`, `Ctrl-d`, `g g`, `G`, `g e`, `Home`, `End`, and the page keys after `z` or `Z`. Your entries go over these keys, and `null` removes one. `x` revokes, `1` and `2` toggle read and write, `r` toggles remember and `n` picks the next identity. You can move these too: see [Option keys are single keys](#option-keys-are-single-keys). |

A held key never accepts these confirmations, whatever key accepts them. It
takes a new press. The same goes for approving a merge and for stopping or
restarting a plugin from its action list. A macro can still accept them, and a
held key can still cancel, move and type. In some terminals the first repeat
[counts as a press](configuration.md#held-key-speed) and can still accept.

#### Prompts

The prompt tables never take the leader, so spaces and every other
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
key-tables:
  command-prompt:
    bind:
      F9: accept
      Ctrl-Space: complete
  prompt:
    bind:
      F10: cancel
```

#### Pickers

`picker`, for the file picker and the Finder, has `accept`, `cancel`, `next`, `previous`,
`page-up`, `page-down`, `first`, `last`, `move-left`, `move-right`,
`move-start`, `move-end`, `backspace`, `delete-backward`, `delete`,
`delete-word-backward`, `delete-to-end`, `split-horizontal`, `split-vertical`
and `toggle-preview`. The Finder also has `toggle-mode` (`Tab`). In the file
picker, `Tab` is another `next`. In the Finder, `Tab` with a modifier, such as
`Ctrl-Tab`, is `next`. `Ctrl-s` and `Ctrl-v` open a file in a
horizontal or vertical split, but not a buffer or terminal row. The leader
cancels only while the filter is empty, and is ordinary input after that.

```yaml
key-tables:
  picker:
    bind:
      F8: accept
      F9: toggle-mode
      F10: toggle-preview
      Ctrl-F8: split-horizontal
      Alt-F8: split-vertical
```

#### Session navigation

`session-picker`, for the directory list and the session inventory, works
separately from the table `list`. In the directory list, `enter-directory` (`Tab`) browses
into a directory, while `Enter` opens it as a workspace. In the inventory, `Tab`
moves to the next session. Cancel in the inventory returns to the session list with its
selection kept. Cancel in the directory list returns to the editor. The leader cancels
while the filter is empty, as in the pickers.

#### Plugin input

Plugin form text and picker filters stay literal input. Forms use the prompt
keys `Ctrl-b`, `Ctrl-f`, `Ctrl-a` and `Ctrl-e` to move the cursor. Choice
fields change with `Left`/`Ctrl-b` and `Right`/`Ctrl-f`, and plain `Space` is
their `toggle-selection`. Text fields keep `Space` as text. In a plugin
picker, `Tab` moves to the next row, and the leader cancels while the filter is
empty. The leader cancels a plugin confirmation. Path completion takes keys only while it has
candidates. `accept` is `Tab`, and `accept-or-continue` is `Enter`, which
completes an unfinished path and otherwise lets the form have `Enter`.
`Shift-Enter` skips completion and submits the form, even with an unfinished
path.
`Up`/`Down` cycle candidates. Repeating `Tab` can complete a path, but a
repeated key can't submit a form.

#### Small controls

| Table and action | What it does |
| --- | --- |
| `macro-running`, `cancel` | Stops a running macro. Defaults to `Any-Esc` and `Ctrl-c`. With `null` for both, nothing stops it from the keyboard. Other keys are ignored while a macro runs. |
| `hover`, `accept` | `Enter` opens a long hover in a full buffer. `Enter: null` turns that off. |
| `character-input`, `cancel` | `Esc` cancels the wait for a character, such as after `f` or `m r`. Character keys can't be bound here. |
| `prefix`, `cancel` and `back` | While a key sequence is pending in Normal or Select, `Esc` cancels it and drops the count, and `Backspace` steps back and keeps the count. |
| `prefix`, `next` and `previous` | Scroll the key hints. Defaults to `Ctrl-n`/`Ctrl-p` and `Down`/`Up`. A key can't both scroll hints and control a key sequence. If they clash, your entries in `prefix` are left out. |
| `context-launcher`, `open-actions` | `Tab` opens the action menu in Normal and Select. `Tab: null` frees `Tab` for your tables. If there are no actions and a language server is ready, the key goes on to your keymap, so bind what you want there to the same key. |
| `merge-acknowledgment` | Edits the acknowledgment text in a merge review. |
| `merge-prefix`, `reset-and-continue` | `Esc` clears an unfinished review key sequence, then runs `Esc` as usual. `Any-Esc: null` lets you use `Esc` inside review key sequences. |

#### The desktop window

`native-window` has `font-increase`, `font-decrease` and `paste-text`. The
defaults are `Ctrl-+`/`Ctrl-=`, `Ctrl--` and `Ctrl-Shift-v` (also `Super-v` on
macOS). Plain characters can't be window shortcuts.

```yaml
key-tables:
  native-window:
    bind:
      F8: font-increase
      F7: font-decrease
      Alt-v: paste-text
```

Document previews in the desktop window use some of your keys in the table
`media-normal`: moving and scrolling, pages and half pages, start and end, zoom,
reset zoom, copy, and back to the source. Only a single action runs in the
preview, or the program `Esc` runs by default in `media-normal` or
`pdf-pages-normal`. Other keys go to the source buffer.

`native-preview` adds four actions:

| Action | Default |
| --- | --- |
| `back` | `Esc` |
| `copy` | The usual copy keys, `Ctrl` or `Super` with `c` |
| `keep-open-and-continue` | The leader, `:` and the window key, which reach the source while the preview stays open. The leader and the window key match only as they are, without other modifiers. If one is a key the preview uses itself, such as `Esc`, the preview's own action wins and Runyte tells you. |
| `forward-pane` | `Ctrl` with an arrow, and the fast pane keys |

An entry of yours for `back` or `copy`, or a `null` on one of their keys, also
drops the keys they take over from `media-normal`, except ones you bound in
`media-normal` yourself. If a source command
starts with a key the preview uses, that key returns to the source, so the
whole command reaches the editor.

#### Pane previews

The table `pane-preview` holds the keys of the keyboard resize preview, for
docked and floating panes alike, and of the move preview. The `resize` and
`move` commands open them.

| Action | Default keys |
| --- | --- |
| `next`, `previous` | `Tab`, `Shift-Tab` |
| `move-left`, `move-right`, `move-up`, `move-down` | `h`, `l`, `k`, `j` and the arrows |
| `extend-left`, `extend-right`, `extend-up`, `extend-down` | `H`, `L`, `K`, `J` and `Shift` with the arrows |
| `back` | `u` (undo) |
| `accept` | `Enter` |
| `cancel` | `Esc` |

`:move` uses the moves of the same table. `pane-merge` holds the keys of
`:merge` and inherits `pane-preview`. Its `extend-*` actions use `h`, `l`,
`k`, `j`, the arrows and their shifted forms, and `back` is `u` or
`Backspace`. None of these previews take the leader.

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

The top-level `pointer` changes what mouse gestures do. It has one
**pointer table** for each region of the screen, and each entry binds a
gesture to an action of that region. To move and resize panes by dragging:

```yaml
pointer:
  pane:
    Alt-Shift-LeftDrag: null
    Ctrl-Alt-LeftDrag: pane-extend
```

`Ctrl-Alt-LeftDrag` helps in terminals that keep `Shift` for their own text
selection. The terminal or window manager still has to pass the gesture on.

Your entries go over the built-in ones. An entry with the same spelling as a
built-in entry replaces it, `null` removes it, and every other entry adds a
gesture. The built-in entries belong to the editor, not to a preset, so they
stay with `keys.preset: null`. `pointer` sits beside `keys` at the top of the
file.

#### Pointer regions

Where you press decides which table reads the gesture.

| Region | Where | Actions | Built-in entries |
| --- | --- | --- | --- |
| `pane` | Anywhere in a pane, over text, a terminal, an image or a preview | `pane-move`, `pane-extend` | `Alt-LeftDrag: pane-move`, `Alt-Shift-LeftDrag: pane-extend` |
| `border` | A border between panes, and the border of a floating pane | `pane-resize` | `Any-LeftDrag: pane-resize` |
| `text` | The text of a pane, a terminal you review, and the selection | `select`, `extend`, `open-link`, `copy`, `scroll-up`, `scroll-down`, `scroll-left`, `scroll-right` | `Any-LeftDrag: select`, `Any-Shift-LeftDrag: extend`, `Ctrl-LeftClick: open-link` (`Super-LeftClick` on macOS), `Any-RightClick: copy`, `Any-WheelUp: scroll-up` and the other three wheel directions |
| `tree` | The directory tree, its rows and its right edge | `tree-select`, `tree-open`, `tree-resize` | `Any-LeftClick: tree-select`, `Any-LeftDoubleClick: tree-open`, `Any-LeftDrag: tree-resize` |
| `sessions` | The session strip | `session-activate` | `Any-LeftClick: session-activate` |
| `media` | An image or a PDF in the desktop window | `media-pan`, `media-region`, `media-auto-select`, `media-toggle-zoom`, `media-zoom`, `media-horizontal`, `media-scroll` | See below |
| `preview` | A document preview in the desktop window | `preview-select`, `preview-zoom`, `preview-horizontal`, `preview-scroll` | See below |
| `window` | The input-loss banner of the desktop window | `input-overflow-dismiss` | `Any-LeftClick: input-overflow-dismiss` |

The wheel in the tree moves its selection. It follows `scroll-up` and
`scroll-down` from the `text` table, so the `tree` table has no wheel entries.

The `media` and `preview` tables, as they are built in:

```yaml
pointer:
  media:
    Any-LeftDrag: media-auto-select
    Any-Shift-LeftDrag: media-region
    Any-Alt-LeftDrag: media-pan
    Any-Alt-Shift-LeftDrag: media-pan
    Any-MiddleDrag: media-pan
    Any-RightDrag: media-pan
    Any-LeftDoubleClick: media-toggle-zoom
    Any-Alt-LeftDoubleClick: ignore
    Any-Shift-LeftDoubleClick: ignore
    Any-Wheel: media-scroll
    Any-Shift-Wheel: media-horizontal
    Any-Ctrl-Wheel: media-zoom
    Any-Super-Wheel: media-zoom
    Any-Ctrl-Shift-Wheel: media-zoom
    Any-Super-Shift-Wheel: media-zoom
  preview:
    Any-LeftDrag: preview-select
    Any-Wheel: preview-scroll
    Any-Shift-Wheel: preview-horizontal
    Any-Ctrl-Wheel: preview-zoom
    Any-Super-Wheel: preview-zoom
    Any-Ctrl-Shift-Wheel: preview-zoom
    Any-Super-Shift-Wheel: preview-zoom
```

`media-auto-select` selects PDF text, a region where a PDF has no words, or
pans an image. `media-toggle-zoom` switches an image between fit and twice fit.
`media-scroll` pans, or turns PDF pages at fit size. `preview-select` selects
text, and gives an inactive preview focus first.

#### Writing a gesture

A gesture is a trigger with modifiers, such as `Alt-LeftDrag`.

| Part | What you write |
| --- | --- |
| Click | `LeftClick`, `MiddleClick`, `RightClick` |
| Drag | `LeftDrag`, `MiddleDrag`, `RightDrag` |
| Double click | `LeftDoubleClick`, `MiddleDoubleClick`, `RightDoubleClick` |
| Wheel steps | `WheelUp`, `WheelDown`, `WheelLeft`, `WheelRight` |
| Smooth wheel, desktop window only | `Wheel` |
| Modifiers | `Ctrl-`, `Alt-`, `Shift-`, `Super-` (or `Cmd-`), `Hyper-`, `Meta-`, in any order |
| `Any-` | First, once: the modifiers you write are required and others may be held too |
| Value | An action of the region, `ignore`, or `null` |

Without `Any-` a gesture matches only exactly its modifiers. `Any-LeftDrag`
matches every left drag, and `LeftDrag` only one with no modifiers. Each action
takes only its kind of trigger:

| Actions | Triggers |
| --- | --- |
| `select`, `extend`, `pane-move`, `pane-extend`, `pane-resize`, `tree-resize`, `media-pan`, `media-region`, `media-auto-select`, `preview-select` | Drags |
| `open-link`, `copy`, `tree-select`, `session-activate`, `input-overflow-dismiss` | Clicks |
| `tree-open`, `media-toggle-zoom` | Double clicks |
| `scroll-up`, `scroll-down`, `scroll-left`, `scroll-right` | Wheel steps |
| `media-zoom`, `media-horizontal`, `media-scroll`, `preview-zoom`, `preview-horizontal`, `preview-scroll` | `Wheel` |

`ignore` matches a gesture and does nothing. The built-in media table uses it
to keep the double-click zoom out of `Alt` and `Shift` double clicks, which
start a pan or a region.

<a id="gesture-groups"></a>

#### Which entry decides

For each gesture you make, one entry of the region's table decides:

| Order | Rule |
| --- | --- |
| 1 | An entry without `Any-` for exactly the modifiers you hold |
| 2 | Otherwise the `Any-` entry with the most required modifiers, all of them held |
| 3 | Two `Any-` entries for different actions that still tie are an error |

The order of the entries decides nothing. A tie is reported with the entry
that settles it, and your entries for that trigger in that region are left
out. For example, `Any-Ctrl-LeftDrag: select` ties with the built-in
`Any-Shift-LeftDrag: extend` when you hold both `Ctrl` and `Shift`. Write
`Any-Ctrl-Shift-LeftDrag` with the action you want as well. The built-in
tables do the same, which is why `media` has `Any-Alt-Shift-LeftDrag`.

```yaml
pointer:
  text:
    Any-LeftDrag: null
    Any-Shift-LeftDrag: null
    LeftDrag: select
    Ctrl-LeftDrag: extend
    Ctrl-LeftClick: null
    Super-LeftClick: null
    Alt-MiddleClick: open-link
  tree:
    Any-LeftDoubleClick: null
    MiddleDoubleClick: tree-open
```

`open-link` and `copy` are in one table, so they can't share a gesture. A
`null` that removes nothing is ignored. If you write `RightClick: null` where
the built-in entry is `Any-RightClick`, Runyte tells you the spelling to use.
An `ignore` must be for a trigger some action of its region takes.

`:keymap-export` writes the tables as they are now. It leaves out the
built-in link click while it is unchanged, because its spelling depends on the
platform, so the file loads the same on every platform. If you removed it, the
export writes `null` for both spellings.

A drag starts on button-down and keeps its button and target until you let
go, even if the modifiers or the configuration change meanwhile. A click acts
on button-down.

#### Which gesture wins

The tables decide within a region. Which region a press is in, and what
happens when a click entry and a drag entry use the same button, is decided
by the editor:

- Border resizing comes first, then pane gestures, then what is inside the
  pane. This holds for the gesture of `open-link` too, `Ctrl`-click by default
  (`Cmd`-click on macOS): on a border it resizes, and on the session strip it
  switches to the session.
- Inside a pane, opening a link comes before a terminal program's own mouse
  handling.
- Inside the selection, copying comes before selecting. Elsewhere the
  selection gesture can still place a caret. To always select with the right
  button, write `Any-RightDrag: select` together with `Any-RightClick: null`.
- Programs in terminals that read the mouse still get the real buttons,
  modifiers and wheel directions.

In the desktop window, wheel actions use smooth `Wheel` input, keeping
trackpad movement and the zoom point. A gesture you removed is swallowed, not
passed to the text underneath. In a preview, right-click copies the source
selection by default. Changing `preview-select` turns that off.

After a reload, clicks and wheel events from before the reload are ignored,
but a drag in progress finishes as it started. Contextual help shows the
gestures in effect by region, and removed ones as `unbound`.

| Limit | Value |
| --- | --- |
| Regions | The 8 above |
| Entries in one region's table, built-in ones included | 256 |
| Length of a gesture | 64 bytes |

A mistake leaves out only what it names: one entry, one region's table, or
all your entries when `pointer` is no mapping. The built-in entries stay.

### Limits and errors

| Limit | Value |
| --- | --- |
| Keys in `key-tables`, across all files | 65,536 |
| Keys per sequence | 8, with every variable replaced by its keys |
| Variables | 256, each name at most 32 bytes |
| Steps in a program | 16, and at least one action |
| Argument length | 4,096 bytes. `insert-text` allows LF, CR and tab, and other arguments allow no control characters. |
| Conditions inside conditions | 4 levels |
| A typed or written count | 999,999 |
| A counted binding with several actions, replayed by a macro | 128 times. A larger count stops the replay before it does anything. |
| A paste with a count | 64 MiB for all selections together, 1 MiB into a terminal |
| Tables | 256. Each can borrow from 64 others. |
| Inheritance | 64 levels |
| Table name | 1-64 letters, digits, hyphens or underscores |
| Entries in one control table | 256 |
| A key spelling in a control table | 128 bytes |
| A menu title or `display-name` | 1 to 64 bytes |

Problems in `keys`, `key-tables`, `buffer-types` and `pointer` never stop Runyte from
starting. Malformed sections, unknown fields, bad key spellings, overlong
sequences and conflicts are reported in a `Key bindings` notification. The
problem section or rule is dropped and the built-in behavior stays. One bad
rule doesn't cancel the good ones, and conflicting rules are rejected whatever
their order. YAML syntax errors, and invalid settings outside these sections, still
stop startup. The reports follow the order of your file.

A key written twice in one mapping of these sections, such as `F5` twice under one
`bind`, or one table name twice under `key-tables`, is reported with its lines, and
every copy is left out. Runyte doesn't guess which one you meant. A key inside a list,
such as an `after-each` step, is reported without a line. Until you remove one copy,
Runyte can't save settings to the file, and `:write-config` refuses to write it. A
whole section written twice, such as two `key-tables:` at the top of the file, still
stops startup.

Advice shows at the info level, in a notification of its own, and doesn't stop
`:write-config`. Runyte gives it for these:

| Advice | Example |
| --- | --- |
| A variable of yours that nothing uses | `Leadr: Ctrl-x`, a misspelled `Leader` |
| A key of yours that hides a menu its table inherits | `g: save` in `text-normal` hides the Goto menu there |
| A longer key of yours that hides a key its table inherits, or has from the Vim preset or a preset file | `x x: save` in `text-normal` hides `x` there |
| A key of yours that a preset entry hides in a table that inherits or borrows it | `Ctrl-u` in `typing`, where `text-typing` has its own |
| A preset entry that your variables leave out of one table | `Leader: F12 x` leaves out the `Leader` entry of `list` |
| A control table entry that a nearer table's built-in entry hides | `Tab` in `prompt`, which `picker` has too |
| A plugin command whose plugin isn't under `plugins` | `F12: plugin.case.uppercase` without a `case` plugin |
| A `tables` section | `tables` is not read. The section is `key-tables`. |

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

### The Runyte preset in full

These are all the keys of `keys.preset: runyte`, the default, written as you
would write them yourself:
[`docs/keymaps/runyte.yaml`](../keymaps/runyte.yaml). It is long because it
names every buffer type and every list. The Finder, prompts and menus have their
keys in [control tables](#prompts-menus-and-other-controls), which belong to
the editor and aren't in it.

To find a key you use in text, look in these tables:

| Table | Keys for |
| --- | --- |
| `modal` | Normal and Select, in text and almost everywhere else |
| `typing` | Typing anywhere, terminals included: the window menu, `Ctrl-\` to Normal and copy |
| `text-typing` | Typing text: `Enter`, `Backspace`, the arrows and the other editing keys |
| `terminal-typing` | Typing in a terminal: the window keys only a terminal has, such as `Ctrl-w Ctrl-w` |
| `directory-normal`, `git-log-normal`, `help-normal` and so on | One buffer type, on top of `modal` |
| `list` | The overlay lists: the buffer list and the other result lists |

As with the Vim preset, use it as a reference and write only your changes.

The website shows the whole file below. In the editor or on GitHub, follow the
link, or run [`:keymap-export`](key-binding-advanced.md#exporting-your-keymap) to write every key of
your own setup to a file.

<!-- file: docs/keymaps/runyte.yaml -->

### The Vim preset in full

This is the file behind `keys.preset: vim`:
[`resources/key-tables/presets/vim.yaml`](../../resources/key-tables/presets/vim.yaml). It builds on
the tables of [the Runyte
preset](#the-runyte-preset-in-full). Use it as a reference. To change a key, write
only that key in your own configuration, as [in the
examples](key-binding-advanced.md#complete-examples).

The website shows the whole file below. In the editor or on GitHub, follow the
link, or run [`:keymap-export`](key-binding-advanced.md#exporting-your-keymap) to write every key of
your own setup to a file.

<!-- file: resources/key-tables/presets/vim.yaml -->

<!-- navigation -->
[Contents](README.md) · [Previous: Advanced](key-binding-advanced.md) · [Next: Action reference](actions-reference.md)
