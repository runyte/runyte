## Action reference

<a id="bindable-action-reference"></a>
This is the list of every action you can bind to a key: its name, the modes
it can be bound in, and the options a step can give it. Use it together with
[Custom key bindings](custom-key-bindings.md), which explains how to write
bindings. Inside the editor, `:help key-actions` shows the same tables, and
`Space h a` lets you search them.

The four option columns say what each [step
option](key-binding-advanced.md#options-for-one-step)
does for that action. Setting an option an action doesn't take is an error
when the configuration loads:

| Column | Field | Values in the table |
| --- | --- | --- |
| `count` | `count: inherit`, `none`, or 1–999999 | `repeats` runs the action that many times; `address or extent` reads the count as a line, position, or size; `—` accepts no count. |
| `register` | `register: inherit`, `none`, or a character | `yes` reads or writes the selected register; `—` uses none. |
| `extend` | `extend: true` or `false` | `yes` is a motion that can extend from the anchor or move a caret for this step; `—` cannot. |
| `arg` | `{action: name, arg: text}` | What the argument supplies: one or two operand characters, a search pattern, literal text, a delimiter, a path, a mode name, or palette text. `—` takes no argument. |

The `extend` column describes ordinary text buffers. In a directory tree and
the session manager, a binding can't use `extend`. In an image, it can use it
only for the arrow motions (`move-left`, `move-right`, `move-up`, `move-down`,
`media-move-up` and `media-move-down`).

`keep-count` applies only to `mode-enter` and `register-select`,
`keep-register` only to `mode-enter`, and `continue-on-failure` to any action.
See
[Step options](key-binding-reference.md#step-options)
for how a step consumes or reuses the pending prefix, and the
[Action contracts](#action-contracts) table below for each action's effects,
operands and buffer-type differences.

Some actions need more than a table row, such as the ones that work on a
rectangle of text. [More about some actions](#more-about-some-actions), at the
end of this chapter, explains them.

<!-- Regenerate the block below with `cargo run --example action_reference`. -->

<a id="mode-and-page-actions"></a>
<a id="insert-and-replace-mode-actions"></a>
<a id="text-object-actions"></a>
<a id="syntax-tree-actions"></a>
<a id="file-buffer-and-destination-actions"></a>
<a id="pane-actions"></a>
<a id="persistent-session-actions"></a>
<a id="language-server-actions"></a>
<a id="clipboard-register-and-macro-actions"></a>
<!-- action-reference:start -->

Use these names under `bind` in a table.
The Modes column lists the modes an action can be bound in. A key bound
in a mode also works in the modes that inherit it, such as Select from Normal in
the Runyte preset. Position is `any` when another
action may follow, `last` when none may, and last unless `arg` when an `arg` supplying the prompt input lifts that limit. Counts go to the first accepting step in every binding. If none accepts a count,
the count is dropped silently and the binding runs. A plugin command is bound by its full name
without the colon, such as `plugin.case.uppercase`, in Normal and Select; it is last.

### Application actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `mode-enter` | normal, select, insert, replace | — | — | — | required mode name | any | Enter a mode, preserving the selection |
| `open-command-palette` | normal, select | — | — | — | — | last | Open the command palette |

### Editing actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `insert-counted` | normal, select | address or extent | — | — | required insert position | any | Insert text with a repetition count |
| `block-cut` | normal, select | — | yes | — | — | any | Cut the visual block |
| `block-change` | normal, select | — | yes | — | — | any | Change the visual block |
| `block-yank` | normal, select | — | yes | — | — | any | Yank the visual block |
| `block-put` | normal, select | address or extent | yes | — | — | any | Replace the visual block with a register |
| `block-replace` | normal, select | — | — | — | one character | any | Replace every cell of the visual block |
| `block-insert` | normal, select | — | — | — | — | any | Insert before the visual block on every row |
| `block-append` | normal, select | — | — | — | — | any | Append after the visual block on every row |
| `block-lowercase` | normal, select | — | — | — | — | any | Lowercase the visual block |
| `block-uppercase` | normal, select | — | — | — | — | any | Uppercase the visual block |
| `block-toggle-case` | normal, select | — | — | — | — | any | Switch case of the visual block |
| `block-indent` | normal, select | address or extent | — | — | — | any | Shift text right from the block's left edge |
| `block-unindent` | normal, select | address or extent | — | — | — | any | Shift text left from the block's left edge |
| `number-increment` | normal, select | address or extent | — | — | — | any | Add the count to the number at the cursor |
| `number-decrement` | normal, select | address or extent | — | — | — | any | Subtract the count from the cursor's number |
| `number-increment-progressive` | normal, select | address or extent | — | — | — | any | Add rising multiples of the count to numbers |
| `number-decrement-progressive` | normal, select | address or extent | — | — | — | any | Subtract rising multiples of the count |
| `insert-at-last-insert` | normal, select | — | — | — | — | any | Insert where Insert last ended |
| `append-after` | normal, select | — | — | — | — | any | Insert after the selection |
| `insert-line-start` | normal, select | — | — | — | — | any | Insert at line start |
| `insert-line-end` | normal, select | — | — | — | — | any | Insert at line end |
| `open-line-below` | normal, select | — | — | — | — | any | Open a line below |
| `open-line-above` | normal, select | — | — | — | — | any | Open a line above |
| `replace-char` | normal, select | — | — | — | one character | any | Replace selection with a character |
| `surround-add` | normal, select | — | — | — | one character | any | Surround selections with a pair |
| `surround-replace` | normal, select | — | — | — | two characters | any | Replace the surrounding pair |
| `surround-delete` | normal, select | — | — | — | one character | any | Delete the surrounding pair |
| `lowercase` | normal, select | — | — | — | — | any | Lowercase the selection |
| `uppercase` | normal, select | — | — | — | — | any | Uppercase the selection |
| `toggle-case` | normal, select | — | — | — | — | any | Switch case of the selection |
| `cut-characters` | normal, select | address or extent | yes | — | — | any | Cut counted characters on this line |
| `cut-characters-for-change` | normal, select | address or extent | yes | — | — | any | Change counted characters on this line |
| `toggle-case-characters` | normal, select | address or extent | — | — | — | any | Toggle counted characters and advance |
| `replace-characters` | normal, select | address or extent | — | — | one character | any | Replace counted characters on this line |
| `yank-lines` | normal, select | address or extent | yes | — | — | any | Yank counted lines, keeping the caret |
| `undo` | normal, select | repeats | — | — | — | any | Undo the last change |
| `redo` | normal, select | repeats | — | — | — | any | Redo the last change |
| `yank` | normal, select | — | yes | — | — | any | Yank the selection or character |
| `yank-line` | normal, select | — | yes | — | — | any | Yank the lines the selection touches |
| `paste-after-or-replace` | normal, select | address or extent | yes | — | — | any | Replace the selection, or paste after the caret |
| `paste-after` | normal, select | address or extent | yes | — | — | any | Paste after the selection or caret |
| `replace-with-register` | normal, select | address or extent | yes | — | — | any | Replace the selection or character |
| `paste-before` | normal, select | address or extent | yes | — | — | any | Paste before the selection |
| `paste-before-or-replace` | normal, select | address or extent | yes | — | — | any | Replace the selection, or paste before the caret |
| `reindent` | normal, select | — | — | — | — | any | Reindent the selected lines |
| `indent` | normal, select, insert | address or extent | — | — | — | any | Indent the selected lines |
| `unindent` | normal, select, insert | address or extent | — | — | — | any | Unindent the selected lines |
| `toggle-comments` | normal, select, insert, replace | — | — | — | — | any | Comment or uncomment the selected lines |
| `cut-selection` | normal, select | — | yes | — | — | any | Yank, then delete the selection or character |
| `cut-selection-for-change` | normal, select | — | yes | — | — | any | Yank, then change the selection or character |
| `cut-selection-or-lines-for-change` | normal, select | — | yes | — | — | any | Yank, then change the selection, or its whole lines |
| `delete-selection` | normal, select | — | — | — | — | any | Delete the selection or character without yanking |
| `delete-selection-for-change` | normal, select | — | — | — | — | any | Delete without yanking, preserving the insertion seam and mode |
| `trim-trailing-whitespace` | normal, select | — | — | — | — | any | Delete trailing whitespace from every selected line |
| `hard-wrap` | normal, select | — | — | — | — | any | Hard-wrap the selection |
| `reflow` | normal, select | — | — | — | — | any | Reflow paragraphs in the selection |
| `insert-text` | normal, select, insert, replace | — | — | — | required text | any | Insert literal text at each caret |
| `join-selections` | normal, select | — | — | — | delimiter | any | Join the selected lines with a typed delimiter |
| `join-lines` | normal, select | — | — | — | — | any | Join the selected lines, or the line below, with a space |
| `join-lines-down` | normal, select | address or extent | — | — | — | any | Join the selected lines, or the counted lines, with a space |
| `format-table` | normal, select | — | — | — | — | any | Align the columns of the selected table |
| `delete-word-backward` | insert, replace | — | — | — | — | any | Delete the previous word |
| `delete-word-forward` | insert, replace | — | — | — | — | any | Delete the next word |
| `delete-to-line-start` | insert, replace | — | — | — | — | any | Delete to the start of the line |
| `delete-to-line-end` | insert, replace | — | — | — | — | any | Delete to the end of the line |
| `delete-char-backward` | insert, replace | — | — | — | — | any | Delete the previous character |
| `delete-char-forward` | insert, replace | — | — | — | — | any | Delete the next character |
| `insert-newline` | insert, replace | — | — | — | — | any | Insert a new line |
| `insert-indent` | insert, replace | — | — | — | — | any | Insert configured indentation |
| `insert-other-indent` | insert, replace | — | — | — | — | any | Insert the other indentation style |

### Movement actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `fit-selection-for-normal-mode` | normal, select, insert, replace | — | — | — | — | any | Fit selection for Normal mode |
| `move-left` | normal, select, insert, replace | repeats | — | yes | — | any | Move left |
| `move-right` | normal, select, insert, replace | repeats | — | yes | — | any | Move right |
| `move-left-on-line` | normal, select | repeats | — | yes | — | any | Move left within the line |
| `move-right-on-line` | normal, select | repeats | — | yes | — | any | Move right within the line |
| `move-up` | normal, select, insert, replace | repeats | — | yes | — | any | Move up |
| `move-down` | normal, select, insert, replace | repeats | — | yes | — | any | Move down |
| `move-line-start` | normal, select, insert, replace | — | — | yes | — | any | Move to line start |
| `move-line-end` | normal, select, insert, replace | — | — | yes | — | any | Move to line end |
| `move-line-end-down` | normal, select | address or extent | — | yes | — | any | Move to line end, or with a count to the end of a line below |
| `move-first-non-whitespace` | normal, select | — | — | yes | — | any | Move to first non-whitespace character |
| `move-first-non-blank` | normal, select | — | — | yes | — | any | As move-first-non-whitespace, but on a line of only blanks move to the last one |
| `move-first-non-blank-down` | normal, select | address or extent | — | yes | — | any | Move as move-first-non-blank, or with a count in a line below |
| `goto-counted-line` | normal, select | address or extent | — | yes | — | any | Go to the line the count names, in the same column, with one cursor |
| `extend-by-count` | normal, select | address or extent | — | — | — | any | Extend each selection by one less than the count: characters, or lines in a linewise mode |
| `move-to-pasted-text` | normal, select | — | — | — | — | any | Move to the text the last paste put in |
| `move-to-undone-change` | normal, select | — | — | — | — | any | Right after undo or redo, move to where the change began |
| `move-file-start` | normal, select | address or extent | — | yes | — | any | Move to file start |
| `move-file-end` | normal, select | address or extent | — | yes | — | any | Move to file end |
| `move-last-line` | normal, select | address or extent | — | yes | — | any | Move to the last document line |
| `move-word-forward` | normal, select | repeats | — | yes | — | any | Move to next word start |
| `move-word-backward` | normal, select | repeats | — | yes | — | any | Move to previous word start |
| `move-word-end` | normal, select | repeats | — | yes | — | any | Move to next word end |
| `move-long-word-forward` | normal, select | repeats | — | yes | — | any | Move to next WORD start |
| `move-long-word-backward` | normal, select | repeats | — | yes | — | any | Move to previous WORD start |
| `move-long-word-end` | normal, select | repeats | — | yes | — | any | Move to next WORD end |
| `move-word-or-empty-row-forward` | normal, select | repeats | — | yes | — | any | Move to the next word start or empty row |
| `move-word-or-empty-row-backward` | normal, select | repeats | — | yes | — | any | Move to the previous word start or empty row |
| `move-long-word-or-empty-row-forward` | normal, select | repeats | — | yes | — | any | Move to the next WORD start or empty row |
| `move-long-word-or-empty-row-backward` | normal, select | repeats | — | yes | — | any | Move to the previous WORD start or empty row |
| `move-word-end-forward` | normal, select | repeats | — | yes | — | any | Move to the next word end, reading words as Vim does |
| `move-long-word-end-forward` | normal, select | repeats | — | yes | — | any | Move to the next WORD end, reading words as Vim does |
| `goto-next-paragraph-boundary` | normal, select | repeats | — | yes | — | any | Go to the next blank paragraph boundary |
| `goto-previous-paragraph-boundary` | normal, select | repeats | — | yes | — | any | Go to the previous blank paragraph boundary |
| `goto-next-paragraph` | normal, select | repeats | — | yes | — | any | Go to the next paragraph |
| `goto-previous-paragraph` | normal, select | repeats | — | yes | — | any | Go to the previous paragraph |
| `find-next-char` | normal, select | — | — | yes | one character | any | Find next character |
| `find-previous-char` | normal, select | — | — | yes | one character | any | Find previous character |
| `find-till-next-char` | normal, select | — | — | yes | one character | any | Find before next character |
| `find-till-previous-char` | normal, select | — | — | yes | one character | any | Find after previous character |
| `find-next-char-on-line` | normal, select | address or extent | — | yes | one character | any | Find the next character on this line |
| `find-previous-char-on-line` | normal, select | address or extent | — | yes | one character | any | Find the previous character on this line |
| `find-till-next-char-on-line` | normal, select | address or extent | — | yes | one character | any | Find before the next character on this line |
| `find-till-previous-char-on-line` | normal, select | address or extent | — | yes | one character | any | Find after the previous character on this line |
| `repeat-find` | normal, select | address or extent | — | yes | — | any | Repeat the last character find |
| `repeat-find-reverse` | normal, select | address or extent | — | yes | — | any | Repeat the last character find in reverse |
| `view-page-up` | normal, select, insert, replace | repeats | — | yes | — | any | Move one page up |
| `view-page-down` | normal, select, insert, replace | repeats | — | yes | — | any | Move one page down |
| `view-page-up-half` | normal, select | repeats | — | yes | — | any | Move half a page up |
| `view-page-down-half` | normal, select | repeats | — | yes | — | any | Move half a page down |
| `move-word-end-backward` | normal, select | repeats | — | yes | — | any | Move to the previous word end |
| `move-long-word-end-backward` | normal, select | repeats | — | yes | — | any | Move to the previous long-word end |
| `goto-window-top` | normal, select | — | — | yes | — | any | Move to the top of the view |
| `goto-window-center` | normal, select | — | — | yes | — | any | Move to the center of the view |
| `goto-window-bottom` | normal, select | — | — | yes | — | any | Move to the bottom of the view |
| `goto-file` | normal, select | — | — | — | — | last | Open the file or web link under the cursor |
| `goto-word` | normal, select | — | — | — | — | last | Label visible words by proximity and jump to one |
| `jump-backward` | normal, select | — | — | — | — | any | Jump to the previous position |
| `jump-forward` | normal, select | — | — | — | — | any | Jump to the next position |
| `jump-backward-buffer` | normal, select | — | — | — | — | any | Jump to the previous buffer or terminal surface |
| `jump-forward-buffer` | normal, select | — | — | — | — | any | Jump to the next buffer or terminal surface |

### Selection actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `block-switch-corner` | normal, select | — | — | — | — | any | Move to the block's opposite corner |
| `block-switch-corner-horizontal` | normal, select | — | — | — | — | any | Move to the block's other column edge |
| `block-extend-line-end` | normal, select | — | — | — | — | any | Extend the block from its left edge to each row's end |
| `select-last-visual` | normal, select | — | — | — | — | any | Reselect this buffer's last Visual area |
| `selection-undo` | normal, select | repeats | — | — | — | any | Undo the last selection change |
| `selection-redo` | normal, select | repeats | — | — | — | any | Redo the last selection change |
| `select-line` | normal, select | repeats | — | — | — | any | Select the current line, then extend downward |
| `extend-line-above` | normal, select | repeats | — | — | — | any | Extend whole lines above |
| `extend-line-below` | normal, select | repeats | — | — | — | any | Extend whole lines below |
| `select-line-up` | normal, select | repeats | — | — | — | any | Select the current line, then extend upward |
| `select-all` | normal, select | — | — | — | — | any | Select all text |
| `selection-collapse-start` | normal, select, insert, replace | — | — | — | — | any | Collapse each range to its raw start offset |
| `selection-collapse-head` | normal, select, insert, replace | — | — | — | — | any | Collapse to the raw head without converting half-open endpoints |
| `selection-collapse` | normal, select | — | — | — | — | any | Collapse selection to the cursor |
| `selection-flip` | normal, select | — | — | — | — | any | Flip the selection anchor and cursor |
| `select-around-parentheses` | normal, select | — | — | — | — | any | Select around parentheses |
| `select-inside-parentheses` | normal, select | — | — | — | — | any | Select inside parentheses |
| `select-around-square-brackets` | normal, select | — | — | — | — | any | Select around square brackets |
| `select-inside-square-brackets` | normal, select | — | — | — | — | any | Select inside square brackets |
| `select-around-braces` | normal, select | — | — | — | — | any | Select around braces |
| `select-inside-braces` | normal, select | — | — | — | — | any | Select inside braces |
| `select-around-angle-brackets` | normal, select | — | — | — | — | any | Select around angle brackets |
| `select-inside-angle-brackets` | normal, select | — | — | — | — | any | Select inside angle brackets |
| `select-around-double-quotes` | normal, select | — | — | — | — | any | Select around double quotes |
| `select-inside-double-quotes` | normal, select | — | — | — | — | any | Select inside double quotes |
| `select-around-single-quotes` | normal, select | — | — | — | — | any | Select around single quotes |
| `select-inside-single-quotes` | normal, select | — | — | — | — | any | Select inside single quotes |
| `select-around-backticks` | normal, select | — | — | — | — | any | Select around backticks |
| `select-inside-backticks` | normal, select | — | — | — | — | any | Select inside backticks |
| `select-inside-tag` | normal, select | address or extent | — | — | — | any | Select inside the enclosing tag pair |
| `select-around-tag` | normal, select | address or extent | — | — | — | any | Select the enclosing tag pair |
| `select-word-for-change` | normal, select | address or extent | — | — | — | any | Select words or whitespace for a change |
| `select-long-word-for-change` | normal, select | address or extent | — | — | — | any | Select WORDs or whitespace for a change |
| `select-word-for-operator` | normal, select | address or extent | — | — | — | any | Select to the next word start for an operator |
| `select-long-word-for-operator` | normal, select | address or extent | — | — | — | any | Select to the next WORD start for an operator |
| `select-word-for-delete` | normal, select | address or extent | — | — | — | any | Select to the next word start for a delete |
| `select-long-word-for-delete` | normal, select | address or extent | — | — | — | any | Select to the next WORD start for a delete |
| `select-lines-for-operator` | normal, select | address or extent | — | — | — | any | Select the counted lines for a doubled operator |
| `select-lines-down-for-operator` | normal, select | address or extent | — | — | — | any | Select the current line and the counted lines below it for an operator |
| `select-lines-up-for-operator` | normal, select | address or extent | — | — | — | any | Select the current line and the counted lines above it for an operator |
| `select-lines-for-delete` | normal, select | — | — | — | — | any | Take whole lines for a delete over several that leaves only blanks on them |
| `select-inside-word` | normal, select | address or extent | — | — | — | any | Select the word under the cursor |
| `select-around-word` | normal, select | address or extent | — | — | — | any | Select the word under the cursor and the space beside it |
| `select-around-word-keep-indent` | normal, select | address or extent | — | — | — | any | Select the word under the cursor and the space beside it, but no indentation |
| `select-inside-long-word` | normal, select | address or extent | — | — | — | any | Select the WORD under the cursor |
| `select-around-long-word` | normal, select | address or extent | — | — | — | any | Select the WORD under the cursor and the space beside it |
| `select-around-long-word-keep-indent` | normal, select | address or extent | — | — | — | any | Select the WORD under the cursor and the space beside it, but no indentation |
| `select-inside-paragraph` | normal, select | — | — | — | — | any | Select the paragraph's lines |
| `select-around-paragraph` | normal, select | — | — | — | — | any | Select the paragraph's lines and the blank lines beside them |
| `select-around-closest-delimiter` | normal, select | — | — | — | — | any | Select around the closest delimiter pair |
| `select-inside-closest-delimiter` | normal, select | — | — | — | — | any | Select inside the closest delimiter pair |
| `selection-split-at-line-ends` | normal, select | — | — | — | — | any | Place a cursor at the end of every selected line |
| `selection-split-at-line-starts` | normal, select | — | — | — | — | any | Place a cursor at the start of every selected line |
| `selection-keep-primary` | normal, select | — | — | — | — | any | Drop every selection except the primary |
| `selection-remove-primary` | normal, select | — | — | — | — | any | Drop the primary selection |
| `selection-copy-down` | normal, select | — | — | — | — | any | Add a cursor on the line below |
| `selection-copy-up` | normal, select | — | — | — | — | any | Add a cursor on the line above |
| `selection-copy-down-padded` | normal, select | — | — | — | — | any | Add a cursor on the line below, padding it when needed |
| `selection-copy-up-padded` | normal, select | — | — | — | — | any | Add a cursor on the line above, padding it when needed |
| `selection-rotate-forward` | normal, select | — | — | — | — | any | Make the next selection primary |
| `selection-rotate-backward` | normal, select | — | — | — | — | any | Make the previous selection primary |
| `selection-rotate-contents-forward` | normal, select | — | — | — | — | any | Rotate selected text forward |
| `selection-rotate-contents-backward` | normal, select | — | — | — | — | any | Rotate selected text backward |
| `selections-keep-matching` | normal, select | — | — | — | pattern | any | Keep selections matching a regular expression |
| `selections-remove-matching` | normal, select | — | — | — | pattern | any | Remove selections matching a regular expression |
| `selections-align` | normal, select | — | — | — | — | any | Pad with spaces so every cursor shares the rightmost column |
| `selections-trim` | normal, select | — | — | — | — | any | Trim whitespace from every selection |

### Syntax actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `syntax-extend-selection` | normal, select | repeats | — | — | — | any | Extend to the enclosing syntax node |
| `syntax-shrink-selection` | normal, select | repeats | — | — | — | any | Shrink the syntax selection |
| `select-syntax-parent` | normal, select | repeats | — | — | — | any | Select the enclosing syntax node |
| `select-syntax-child` | normal, select | repeats | — | — | — | any | Select the first child syntax node |
| `select-previous-syntax-sibling` | normal, select | repeats | — | — | — | any | Select the previous sibling syntax node |
| `select-next-syntax-sibling` | normal, select | repeats | — | — | — | any | Select the next sibling syntax node |
| `select-syntax-function` | normal, select | — | — | — | — | any | Select the enclosing function |
| `select-inside-syntax-function` | normal, select | — | — | — | — | any | Select inside the enclosing function |
| `select-syntax-class` | normal, select | — | — | — | — | any | Select the enclosing class-like item |
| `select-inside-syntax-class` | normal, select | — | — | — | — | any | Select inside the enclosing class-like item |
| `select-syntax-parameter` | normal, select | — | — | — | — | any | Select the enclosing parameter |
| `select-inside-syntax-parameter` | normal, select | — | — | — | — | any | Select inside the enclosing parameter |
| `goto-previous-syntax-function` | normal, select | repeats | — | — | — | any | Go to the previous function |
| `goto-next-syntax-function` | normal, select | repeats | — | — | — | any | Go to the next function |
| `goto-previous-syntax-class` | normal, select | repeats | — | — | — | any | Go to the previous class-like item |
| `goto-next-syntax-class` | normal, select | repeats | — | — | — | any | Go to the next class-like item |
| `goto-previous-syntax-parameter` | normal, select | repeats | — | — | — | any | Go to the previous parameter |
| `goto-next-syntax-parameter` | normal, select | repeats | — | — | — | any | Go to the next parameter |
| `syntax-document-outline` | normal, select | — | — | — | — | any | Open the document outline |
| `syntax-toggle-fold` | normal, select | — | — | — | — | any | Toggle the syntax fold at the cursor |
| `syntax-fold-all` | normal, select | — | — | — | — | any | Fold every syntax region |
| `syntax-unfold-all` | normal, select | — | — | — | — | any | Unfold every syntax region |

### Search actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `search` | normal, select | — | — | — | pattern | any | Search for text, ignoring case |
| `search-regex` | normal, select | — | — | — | pattern | any | Search with a regular expression |
| `search-cursor-forward` | normal, select | address or extent | — | yes | pattern | any | Move to the next regular-expression match |
| `search-cursor-backward` | normal, select | address or extent | — | yes | pattern | any | Move to the previous regular-expression match |
| `search-cursor-word-forward` | normal, select | address or extent | — | yes | — | any | Search forward for the word at the primary caret |
| `search-cursor-word-backward` | normal, select | address or extent | — | yes | — | any | Search backward for the word at the primary caret |
| `search-cursor-repeat` | normal, select | address or extent | — | yes | — | any | Repeat cursor search in its remembered direction |
| `search-cursor-reverse` | normal, select | address or extent | — | yes | — | any | Repeat cursor search in the opposite direction |
| `search-next` | normal, select | — | — | — | — | any | Select only the next search match |
| `search-previous` | normal, select | — | — | — | — | any | Select only the previous search match |
| `search-extend-next` | normal, select | — | — | — | — | any | Add the next search match as the primary selection |
| `search-extend-previous` | normal, select | — | — | — | — | any | Add the previous search match as the primary selection |
| `search-select-all-matches` | normal, select | — | — | — | — | any | Select every match of the current search |
| `search-set-from-selection` | normal, select | — | — | — | — | any | Use the selection or word as the search |
| `search-workspace` | normal, select | — | — | — | pattern | last | Search the workspace, ignoring case |
| `search-workspace-regex` | normal, select | — | — | — | pattern | last | Search the workspace with a regular expression |

### View actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `view-align-center` | normal, select | — | — | — | — | any | Center the cursor line in the view |
| `view-align-top` | normal, select | — | — | — | — | any | Align the cursor line at the top |
| `view-align-bottom` | normal, select | — | — | — | — | any | Align the cursor line at the bottom |
| `view-align-middle` | normal, select | — | — | — | — | any | Center the cursor column in the view |
| `view-scroll-down` | normal, select | repeats | — | — | — | any | Scroll the view down |
| `view-scroll-up` | normal, select | repeats | — | — | — | any | Scroll the view up |
| `toggle-soft-wrap` | normal, select | — | — | — | — | any | Toggle soft wrapping |
| `toggle-whitespace` | normal, select | — | — | — | — | any | Toggle whitespace markers |
| `toggle-zen` | normal, select | — | — | — | — | any | Toggle the centred, maximized writing view |
| `toggle-zen-left` | normal, select | — | — | — | — | any | Toggle the left-aligned writing view |
| `toggle-zen-right` | normal, select | — | — | — | — | any | Toggle the right-aligned writing view |
| `agent-review` | normal, select, insert, replace | — | — | — | — | any | Switch between your panes and the review of changes |
| `agent-review-form` | normal, select | — | — | — | — | any | Switch the reviewed diff between side by side and unified |
| `agent-review-open-file` | normal, select | — | — | — | — | any | Open the reviewed file at this line |
| `agent-review-terminal` | normal, select | — | — | — | — | any | Choose the terminal below the reviewed diff |
| `agent-review-hide-terminal` | normal, select | — | — | — | — | any | Hide or show the terminal below the reviewed diff |
| `agent-review-compare` | normal, select | — | — | — | — | any | Choose what the changes tree compares |
| `agent-review-snapshot` | normal, select | — | — | — | — | last | Take a snapshot of the working tree to compare later changes with |
| `agent-review-worktree` | normal, select | — | — | — | — | any | Choose the worktree whose changes the agent review shows |
| `agent-feedback` | normal, select | — | — | — | — | any | Quote the selected lines into the feedback for a terminal |
| `agent-feedback-send` | normal, select | — | — | — | — | any | Paste the feedback into a terminal without pressing Enter |
| `agent-feedback-show` | normal, select | — | — | — | — | any | Show or hide the feedback for a terminal |
| `toggle-fullscreen` | normal, select | — | — | — | — | any | Toggle the active pane across the whole editor area |

### File actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `directory-open` | normal, select | — | — | — | — | last | Open file explorer in the active buffer's directory |
| `directory-tree-toggle` | normal, select | — | — | — | — | any | Show or hide the directory tree |
| `directory-tree-focus` | normal, select | — | — | — | — | any | Reveal the active file in the directory tree |
| `directory-open-working-directory` | normal, select | — | — | — | optional path | last | Open file explorer in the working directory |
| `open-file-picker` | normal, select | — | — | — | — | last | Open the finder over the project's files, buffers, and terminals |
| `open-all-files-picker` | normal, select | — | — | — | — | last | Open the finder over the project, including files Git ignores |
| `open-path-file-picker` | normal, select | — | — | — | optional path | last | Open the finder in a chosen path, including files Git ignores |
| `save` | normal, select, insert, replace | — | — | — | optional path | last | Write the active buffer |
| `new-buffer` | normal, select | — | — | — | — | any | Open a new scratch buffer |
| `open-navigator` | normal, select, insert, replace | — | — | — | — | any | Navigate open buffers and terminals |
| `previous-destination` | normal, select, insert, replace | — | — | — | — | any | Return to the previous destination in this pane |
| `session-previous` | normal, select, insert, replace | — | — | — | — | last | Return to the previously visited persistent session |
| `session-1` | normal, select | — | — | — | — | last | Attach to persistent session 1 |
| `session-2` | normal, select | — | — | — | — | last | Attach to persistent session 2 |
| `session-3` | normal, select | — | — | — | — | last | Attach to persistent session 3 |
| `session-4` | normal, select | — | — | — | — | last | Attach to persistent session 4 |
| `session-5` | normal, select | — | — | — | — | last | Attach to persistent session 5 |
| `session-6` | normal, select | — | — | — | — | last | Attach to persistent session 6 |
| `session-7` | normal, select | — | — | — | — | last | Attach to persistent session 7 |
| `session-8` | normal, select | — | — | — | — | last | Attach to persistent session 8 |
| `session-9` | normal, select | — | — | — | — | last | Attach to persistent session 9 |
| `session-next-running` | normal, select, insert, replace | — | — | — | — | last | Visit the next running persistent session |
| `session-previous-running` | normal, select, insert, replace | — | — | — | — | last | Visit the previous running persistent session |
| `open-buffer-picker` | normal, select | — | — | — | — | any | Open the buffer picker |

### Git actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `git-conflicts` | normal, select | — | — | — | — | last | Open unresolved Git conflicts |

### Window actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `pane-split-vertical` | normal, select | — | — | — | optional path | last | Create a side-by-side split |
| `pane-split-horizontal` | normal, select | — | — | — | optional path | last | Create a stacked split |
| `pane-focus-left` | normal, select, insert, replace | — | — | — | — | any | Focus the pane to the left |
| `pane-focus-down` | normal, select, insert, replace | — | — | — | — | any | Focus the pane below |
| `pane-focus-up` | normal, select, insert, replace | — | — | — | — | any | Focus the pane above |
| `pane-focus-right` | normal, select, insert, replace | — | — | — | — | any | Focus the pane to the right |
| `pane-floating-toggle` | normal, select, insert, replace | — | — | — | — | any | Toggle the last floating pane |
| `pane-floating-new` | normal, select, insert, replace | — | — | — | — | any | Create a floating scratch pane |
| `pane-floating-open` | normal, select, insert, replace | — | — | — | — | any | Open this buffer in a new floating pane |
| `pane-floating-toggle-all` | normal, select, insert, replace | — | — | — | — | any | Show or hide all floating panes |
| `pane-float` | normal, select, insert, replace | — | — | — | — | any | Float the active pane |
| `pane-dock` | normal, select, insert, replace | — | — | — | — | any | Dock the active floating pane |
| `pane-floating-hide` | normal, select, insert, replace | — | — | — | — | any | Hide the active floating pane |
| `pane-floating-hide-all` | normal, select, insert, replace | — | — | — | — | any | Hide all floating panes |
| `terminal-floating-toggle` | normal, select, insert, replace | — | — | — | — | last | Toggle the last floating terminal |
| `terminal-floating-new` | normal, select, insert, replace | — | — | — | — | last | Create a floating terminal |
| `terminal-floating-next` | normal, select, insert, replace | — | — | — | — | any | Focus the next floating terminal |
| `pane-move` | normal, select, insert, replace | — | — | — | — | last | Preview moving the active pane |
| `pane-merge` | normal, select, insert, replace | — | — | — | — | last | Preview merging neighbours into this pane |
| `pane-next` | normal, select, insert, replace | — | — | — | — | any | Focus the next pane |
| `pane-swap` | normal, select, insert, replace | — | — | — | — | any | Swap this pane's content with the previously focused pane |
| `pane-move-left` | normal, select, insert, replace | — | — | — | — | any | Move pane to the left edge, full height |
| `pane-move-down` | normal, select, insert, replace | — | — | — | — | any | Move pane to the bottom edge, full width |
| `pane-move-up` | normal, select, insert, replace | — | — | — | — | any | Move pane to the top edge, full width |
| `pane-move-right` | normal, select, insert, replace | — | — | — | — | any | Move pane to the right edge, full height |
| `pane-close` | normal, select | — | — | — | — | any | Close the active pane |
| `pane-only` | normal, select | — | — | — | — | any | Close every pane except the active pane |
| `pane-equalize` | normal, select | — | — | — | — | any | Equalize pane widths, then pane heights within each column |

### Language actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `goto-definition` | normal, select | — | — | — | — | last | Go to definition |
| `goto-declaration` | normal, select | — | — | — | — | last | Go to declaration |
| `goto-type-definition` | normal, select | — | — | — | — | last | Go to type definition |
| `goto-references` | normal, select | — | — | — | — | last | Go to references |
| `goto-implementation` | normal, select | — | — | — | — | last | Go to implementation |
| `show-documentation` | normal, select | — | — | — | — | last | Show documentation |
| `document-symbols` | normal, select | — | — | — | — | last | Open document symbols |
| `workspace-symbols` | normal, select | — | — | — | — | last | Open workspace symbols |
| `diagnostics` | normal, select | — | — | — | — | any | Open diagnostics |
| `trigger-completion` | normal, select, insert, replace | — | — | — | — | last | Ask the language server for completions |
| `rename-symbol` | normal, select | — | — | — | — | last | Rename symbol |
| `code-action` | normal, select | — | — | — | — | last | Apply a code action |
| `match-pair` | normal, select | — | — | yes | — | any | Go to the matching text delimiter |
| `match-bracket` | normal, select | — | — | yes | — | any | Go to the matching syntax bracket |

### Clipboard actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `clipboard-paste-after` | normal, select | address or extent | — | — | — | any | Paste from the system clipboard |
| `clipboard-paste-before` | normal, select | address or extent | — | — | — | any | Paste before from the system clipboard |
| `clipboard-yank` | normal, select, insert, replace | — | — | — | — | any | Yank to the system clipboard |
| `clipboard-paste` | normal, select, insert, replace | — | — | — | — | any | Paste an image or text from the clipboard |

### Register actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `insert-register` | insert, replace | — | — | — | one character | any | Insert a register literally at each caret |
| `register-select` | normal, select | — | — | — | one character | any | Select a register |
| `macro-record` | normal, select | — | — | — | one character | any | Record a macro named by the next key |
| `macro-record-default` | normal, select | — | — | — | — | any | Start recording the default macro |
| `macro-stop-recording` | normal, select | — | — | — | — | any | Stop recording the current macro |
| `macro-replay` | normal, select | repeats | — | — | one character | last | Replay the macro named by the next key |
| `macro-replay-or-last` | normal, select | repeats | — | — | one character | last | Replay a named macro, or the last replayed macro with @ |
| `macro-replay-last` | normal, select | repeats | — | — | — | last | Replay the last replayed macro |
| `repeat-last-change` | normal, select | repeats | yes | — | — | last | Repeat the last text change |
| `repeat-last-change-command` | normal, select | repeats | yes | — | — | last | Repeat the last change command, even one that changed nothing |
| `macro-replay-default` | normal, select | repeats | — | — | — | last | Replay the default macro |
| `macro-list` | normal, select | — | — | — | — | any | List the recorded macros |

### Configuration actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `open-settings` | normal, select | — | — | — | — | any | Open editor settings |
| `open-theme-settings` | normal, select | — | — | — | optional text | any | Choose and save the editor theme |

### Terminal actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `terminal-send-key` | insert, replace | — | — | — | optional key | any | Send a key to the program |
| `terminal-open` | normal, select, insert, replace | — | — | — | optional text | last | Start a terminal in this pane |
| `terminal-open-list` | normal, select | — | — | — | — | any | Show the running terminals |
| `terminal-rename` | normal, select | — | — | — | optional text | last unless `arg` | Name the active terminal session |
| `terminal-leave` | normal, select | — | — | — | — | any | Show this pane's buffer again |
| `terminal-copy-output` | normal, select | — | — | — | — | any | Open this terminal's output as a buffer |
| `terminal-send` | normal, select | — | — | — | optional text | any | Send the selection to a terminal |

### Help actions

| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `show-help` | normal, select | — | — | — | optional text | any | Open general or contextual Runyte help |

### Colon commands

Colon commands are the commands you type after `:` in the command palette,
such as `:open` or `:git-log`. You can bind them to keys like any other action,
in Normal and Select modes.

Many of them take arguments. In the palette you type the arguments after the
name, as in `:open src/main.rs`. In a binding you give them as `arg`, as in
`F5: { action: open, arg: src/main.rs }`.

The Arguments column shows what each command takes. A name in angle brackets,
such as `<path>`, must be given, in a binding as well as in the palette. One in
square brackets, such as `[path]`, may be left out. `—` means the command takes
none.

A command that can open a prompt or works in the background must be the last
step of a program, even when you give it `arg`.

| Command | Arguments | Description |
| --- | --- | --- |
| `describe-mode` | — | Inspect the current mode and its effective properties |
| `describe-key` | — | Inspect a key without executing it |
| `browse-actions` | — | Browse action descriptors and default keys |
| `copy-key-binding` | — | Copy the last inspected binding as YAML |
| `cd` | `[path]` | Change directory, moving to its workspace when it belongs to another |
| `init` | `[directory]` | Make a directory a workspace and move to it |
| `session-attach` | `<workspace>` | Attach to another workspace's persistent session |
| `session-list` | — | Session manager and native controls |
| `session-stop` | `[workspace]` | Stop a clean persistent session |
| `session-rename` | `<workspace> <name>` | Rename a persistent session |
| `session-clean` | — | Clean verified stopped session history |
| `diff-disk` | — | Compare the active file buffer with a fresh disk observation |
| `diff-remote` | — | Compare the active provider document with a fresh read-only remote snapshot |
| `diff-this` | — | Compare this buffer with the next one marked |
| `diff-off` | — | Close the comparison this buffer is part of |
| `format` | — | Format the active buffer with its language server |
| `grammar` | `[runyte]` | Report the active Runyte editing grammar |
| `pipe` | `<shell-command>` | Pipe each selection through a shell command |
| `pipe-cancel` | — | Cancel the workspace shell pipe |
| `plugins` | — | Inspect configured plugins and their state |
| `plugin-stop` | `<configured-id>` | Stop a plugin or cancel its pending restart |
| `plugin-restart` | `<configured-id>` | Restart a configured plugin after cleanup |
| `config-reload` | — | Re-read the loaded configuration file without restarting |
| `copy-macro` | `[name &#124; @register [name]]` | Copy a configured or recorded macro as YAML |
| `macro-save` | `<name> [@register]` | Save a recorded macro to a new macros.d file |
| `keymap-export` | `[path]` | Export the effective keymap to a new YAML configuration fragment |
| `write-config` | `[path]` | Write the effective configuration to a new file |
| `write-config!` | `[path]` | Write the effective configuration, replacing any existing file |
| `service-health` | — | Inspect optional editor service health |
| `log-open` | — | Open this process's diagnostic log |
| `notifications` | — | Open the retained notification history |
| `path` | — | Show the active buffer's absolute path |
| `close` | — | Close the active buffer without changing the pane layout |
| `close!` | — | Close the active buffer and discard its unsaved text |
| `git-compare` | — | Compare with this branch or worktree |
| `git-branches` | — | Open the local and remote branch list |
| `git-network` | — | Open or refresh the cached commit network |
| `git-network-head` | — | Restrict the commit network to current HEAD |
| `git-network-all` | — | Show all cached refs and HEAD in the commit network |
| `git-network-choose-ref` | — | Choose a captured full ref for the commit network |
| `git-network-ref` | `<full-ref>` | Restrict the commit network to an exact full ref |
| `git-log` | — | Open the Git log, or refresh it from its first page |
| `git-search-commits` | — | Fuzzy-search commits reachable from HEAD by message, object ID, author, or date |
| `git-blame` | — | Show attribution for the primary line using live buffer text |
| `git-blame-file` | — | Open full-file attribution using live buffer text |
| `git-worktrees` | — | Open or refresh the repository worktree list |
| `git-commit` | — | Write a message and commit what is staged |
| `git-diff` | — | Show the active file's unstaged diff |
| `git-diff-side-by-side` | — | Compare the two complete versions of the active file |
| `git-discard` | — | Throw away a file's uncommitted changes, after a confirmation |
| `git-index` | — | Review everything staged for the next commit |
| `git-cancel` | — | Stop the active Git operation and reconcile uncertain mutations |
| `git-status` | — | Open the changed-file list |
| `git-stashes` | — | Open or refresh the bounded stash list |
| `git-stash-tracked` | `<name>` | Confirm a tracked-worktree snapshot while keeping the index applied |
| `git-stash-all` | `<name>` | Confirm a named stash of tracked worktree and index changes |
| `git-stash-untracked` | `<name>` | Confirm a named stash including untracked files |
| `git-stash-apply` | — | Confirm applying the selected stash without dropping it |
| `git-stash-drop` | — | Confirm dropping the selected stash |
| `git-stage-hunk` | — | Stage the exact hunk under the cursor |
| `git-unstage-hunk` | — | Unstage the exact hunk under the cursor |
| `git-stage-lines` | — | Stage the supported saved source-line selection |
| `git-stage` | — | Stage the active file |
| `git-unstage` | — | Unstage the active file |
| `git-refresh` | — | Look for the repository again, then refresh Git state |
| `lsp-trust` | — | Choose LSP permission for this workspace |
| `agent-channel` | — | Show this workspace's agent channel |
| `mcp` | `[identity]` | Review MCP permissions and connected agents |
| `lsp-restart` | `[language]` | Restart stopped language servers |
| `lsp-status` | — | Report language server state |
| `open` | `<path>` | Open a file or directory in the active pane |
| `detach` | — | Detach the TUI from its persistent session |
| `quit` | — | Close the active pane and its unique buffer, or quit from the last pane |
| `quit!` | — | Discard a unique buffer and close its pane, or force quit from the last pane |
| `quit-all` | — | Quit if all buffers are saved and no terminal is running |
| `quit-all!` | — | Quit and discard unsaved buffers, but never terminate terminals |
| `quit-all!!` | — | Discard unsaved buffers, terminate this workspace's terminals and quit |
| `quit-here` | — | Quit and hand the active directory to the shell wrapper |
| `quit-here!` | — | Discard changes, quit, and hand the active directory to the shell wrapper |
| `reload` | — | Reload the active buffer |
| `resize` | — | Preview pane resizing and extension; Enter applies, Escape cancels |
| `write-quit` | — | Write the active buffer, then close its pane or quit if it is the last pane |
| `write-buffer-close` | — | Write and close the active buffer without changing the pane layout |

### Scoped actions

Use an action name or null in `key-tables.<table>.bind`. Named modes also support
the applicable shared actions above. These additional actions belong to the
indicated buffer owner; the keys of prompts, menus and other controls are
in their control tables.

#### global

- `list-accept`: list
- `list-backspace`: list
- `list-clear-filter`: list
- `list-close`: list
- `list-close-target`: list
- `list-first`: list
- `list-last`: list
- `list-next`: list
- `list-open-actions`: list
- `list-page-down`: list
- `list-page-up`: list
- `list-previous`: list
- `list-toggle-preview`: list

#### media

- `media-actual-size`: normal, select
- `media-back`: normal, select
- `media-copy-selection`: normal, select
- `media-fit`: normal, select
- `media-leave`: normal, select
- `media-move-down`: normal, select
- `media-move-up`: normal, select
- `media-pan-left`: normal, select
- `media-pan-right`: normal, select
- `media-select-all`: normal, select
- `media-selection-clear`: normal, select
- `media-zoom-in`: normal, select
- `media-zoom-out`: normal, select

#### pdf-pages

- `media-back`: normal, select
- `media-leave`: normal, select
- `media-show-page`: normal, select

#### directory

- `directory-choose-order`: normal, select
- `directory-open-entry`: normal, select
- `directory-open-finder`: normal, select
- `directory-open-parent`: normal, select
- `directory-open-system`: normal, select
- `directory-open-workspace`: normal, select
- `directory-paste`: normal, select
- `directory-toggle-details`: normal, select
- `directory-toggle-hidden-files`: normal, select
- `session-open-explorer`: normal, select
- `terminal-open-directory-root`: normal, select

#### directory-tree

- `directory-toggle-hidden-files`: normal, select
- `directory-tree-close`: normal, select
- `directory-tree-collapse`: normal, select
- `directory-tree-delete`: normal, select
- `directory-tree-down`: normal, select
- `directory-tree-expand`: normal, select
- `directory-tree-first`: normal, select
- `directory-tree-last`: normal, select
- `directory-tree-legend`: normal, select
- `directory-tree-move`: normal, select
- `directory-tree-new`: normal, select
- `directory-tree-open`: normal, select
- `directory-tree-open-horizontal`: normal, select
- `directory-tree-open-vertical`: normal, select
- `directory-tree-page-down`: normal, select
- `directory-tree-page-up`: normal, select
- `directory-tree-pane-1`: normal, select
- `directory-tree-pane-2`: normal, select
- `directory-tree-pane-3`: normal, select
- `directory-tree-pane-4`: normal, select
- `directory-tree-pane-5`: normal, select
- `directory-tree-pane-6`: normal, select
- `directory-tree-pane-7`: normal, select
- `directory-tree-pane-8`: normal, select
- `directory-tree-pane-9`: normal, select
- `directory-tree-refresh`: normal, select
- `directory-tree-rename`: normal, select
- `directory-tree-search`: normal, select
- `directory-tree-search-next`: normal, select
- `directory-tree-search-previous`: normal, select
- `directory-tree-select-first-child`: normal, select
- `directory-tree-select-parent`: normal, select
- `directory-tree-up`: normal, select

#### changes-tree

- `directory-tree-close`: normal, select
- `directory-tree-collapse`: normal, select
- `directory-tree-down`: normal, select
- `directory-tree-expand`: normal, select
- `directory-tree-first`: normal, select
- `directory-tree-last`: normal, select
- `directory-tree-open`: normal, select
- `directory-tree-page-down`: normal, select
- `directory-tree-page-up`: normal, select
- `directory-tree-refresh`: normal, select
- `directory-tree-search`: normal, select
- `directory-tree-search-next`: normal, select
- `directory-tree-search-previous`: normal, select
- `directory-tree-select-first-child`: normal, select
- `directory-tree-select-parent`: normal, select
- `directory-tree-up`: normal, select

#### settings

- `activate-setting`: normal, select
- `override-setting-language`: normal, select
- `override-setting-pattern`: normal, select
- `remove-setting-override`: normal, select

#### git-status

- `git-merge-abort`: normal, select
- `git-merge-continue`: normal, select
- `git-open-changed-file`: normal, select
- `git-pull-branch`: normal, select
- `git-push-branch`: normal, select
- `git-stage-all-changed-files`: normal, select

#### git-branches

- `git-checkout-branch`: normal, select
- `git-create-branch`: normal, select
- `git-create-worktree`: normal, select
- `git-delete-branch`: normal, select
- `git-fetch-branch`: normal, select
- `git-merge-branch`: normal, select
- `git-pull-branch`: normal, select
- `git-push-branch`: normal, select

#### git-conflicts

- `git-conflict-file-current`: normal, select
- `git-conflict-file-other`: normal, select
- `git-conflict-resolve`: normal, select
- `git-conflict-resolve-literal-markers`: normal, select
- `git-conflict-sides`: normal, select
- `git-merge-abort`: normal, select
- `git-merge-continue`: normal, select
- `git-open-conflict`: normal, select

#### git-conflict-file

- `git-conflict-file-current`: normal, select
- `git-conflict-file-other`: normal, select
- `git-conflict-keep-current`: normal, select
- `git-conflict-list`: normal, select
- `git-conflict-next`: normal, select
- `git-conflict-previous`: normal, select
- `git-conflict-resolve`: normal, select
- `git-conflict-resolve-literal-markers`: normal, select
- `git-conflict-sides`: normal, select
- `git-conflict-take-other`: normal, select

#### git-conflict-markdown

- `git-conflict-file-current`: normal, select
- `git-conflict-file-other`: normal, select
- `git-conflict-keep-current`: normal, select
- `git-conflict-list`: normal, select
- `git-conflict-next`: normal, select
- `git-conflict-previous`: normal, select
- `git-conflict-resolve`: normal, select
- `git-conflict-resolve-literal-markers`: normal, select
- `git-conflict-sides`: normal, select
- `git-conflict-take-other`: normal, select
- `toggle-markdown-render`: normal, select

#### git-merge-review

- `git-review-approve`: normal
- `git-review-cancel`: normal
- `git-review-enter`: normal
- `git-review-left`: normal
- `git-review-next`: normal
- `git-review-previous`: normal
- `git-review-right`: normal

#### git-merge-detail

- `git-review-back`: normal
- `git-review-cancel`: normal
- `git-review-enter`: normal
- `git-review-left`: normal
- `git-review-next`: normal
- `git-review-previous`: normal
- `git-review-right`: normal

#### git-merge-input

- `git-review-cancel`: normal
- `git-review-enter`: normal
- `git-review-left`: normal
- `git-review-next`: normal
- `git-review-previous`: normal
- `git-review-right`: normal

#### terminal

- `pane-split-horizontal`: insert
- `pane-split-vertical`: insert
- `terminal-clipboard-paste-text`: normal, select
- `terminal-enter-input`: normal, select
- `terminal-paste`: normal, select
- `terminal-search`: normal, select
- `terminal-search-next`: normal, select
- `terminal-search-previous`: normal, select
- `terminal-search-regex`: normal, select
- `terminal-undo-paste`: normal, select
- `toggle-fullscreen`: insert
- `toggle-zen`: insert
- `toggle-zen-left`: insert
- `toggle-zen-right`: insert

#### git-worktrees

- `git-create-new-worktree`: normal, select
- `git-open-worktree`: normal, select
- `git-remove-worktree`: normal, select
- `git-review-worktree`: normal, select

#### git-log

- `git-log-next-page`: normal, select
- `git-log-previous-page`: normal, select
- `git-open-commit`: normal, select

#### git-network

- `git-network-next-page`: normal, select
- `git-network-previous-page`: normal, select
- `git-open-commit`: normal, select

#### git-blame

- `git-open-commit`: normal, select

#### workspace-search

- `search-open-workspace-result`: normal, select

#### markdown

- `toggle-markdown-render`: normal, select

#### session-manager

- `list-accept`: list
- `list-backspace`: list
- `list-clear-filter`: list
- `list-close`: list
- `list-close-target`: list
- `list-first`: list
- `list-last`: list
- `list-next`: list
- `list-open-actions`: list
- `list-page-down`: list
- `list-page-up`: list
- `list-previous`: list
- `list-toggle-preview`: list
- `session-open-destinations`: list
- `session-open-directory`: list


### Action contracts

Generated from built-in descriptors. Effects include owned continuations and specialized buffer types; remaining prompt and background effects require the last step. Key-program arguments replace the listed operands or prompts; palette spellings remain separate.

| Action | Effects | Count | Uses register | Supports extend | Character operands | Palette argument | Key-program argument | Buffer-type differences | Classification |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `fit-selection-for-normal-mode` | selection, presentation | not accepted | false | false | none | none | palette argument, if any | terminal: Fit the live or captured review selection for Normal mode without entering it | atomic operation |
| `mode-enter` | mode, selection, presentation | not accepted | false | false | none | none | palette argument, if any | terminal: Select captures and focuses review output; Insert returns to live output; Replace is unavailable; media: Entering Select initializes selection of PDF text or an image region | mode action |
| `open-command-palette` | prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `move-left` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the cursor in captured output; media: Pan horizontally, or extend the media selection in Select mode | atomic operation |
| `move-right` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the cursor in captured output; media: Pan horizontally, or extend the media selection in Select mode | atomic operation |
| `move-left-on-line` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-right-on-line` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-up` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the cursor in captured output; media: Pan vertically, change PDF page at fit, or extend the media selection | atomic operation |
| `move-down` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the cursor in captured output; media: Pan vertically, change PDF page at fit, or extend the media selection | atomic operation |
| `move-line-start` | selection | not accepted | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-line-end` | selection | not accepted | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-line-end-down` | selection | interpreted as an address or extent | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-first-non-whitespace` | selection | not accepted | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-first-non-blank` | selection | not accepted | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-first-non-blank-down` | selection | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `goto-counted-line` | selection | interpreted as an address or extent | false | true | none | none | palette argument, if any | terminal: Go to the start of the captured line the count names; directory-tree: Do nothing; changes-tree: Do nothing | atomic operation |
| `extend-by-count` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any | terminal: Extend the selection of captured output; directory-tree: Do nothing; changes-tree: Do nothing | atomic operation |
| `move-to-pasted-text` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `move-to-undone-change` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `move-file-start` | selection, presentation | interpreted as an address or extent | false | true | none | none | palette argument, if any | terminal: Move to the captured output boundary; media: Select a PDF page by address or move to its first or last page | atomic operation |
| `move-file-end` | selection, presentation | interpreted as an address or extent | false | true | none | none | palette argument, if any | terminal: Move to the captured output boundary; media: Select a PDF page by address or move to its first or last page | atomic operation |
| `move-last-line` | selection, presentation | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `move-word-forward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-word-backward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-word-end` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-long-word-forward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-long-word-backward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-long-word-end` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-word-or-empty-row-forward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-word-or-empty-row-backward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-long-word-or-empty-row-forward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-long-word-or-empty-row-backward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-word-end-forward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `move-long-word-end-forward` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `goto-next-paragraph-boundary` | selection | repeats | false | true | none | none | palette argument, if any |  | atomic operation |
| `goto-previous-paragraph-boundary` | selection | repeats | false | true | none | none | palette argument, if any |  | atomic operation |
| `goto-next-paragraph` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `goto-previous-paragraph` | selection | repeats | false | true | none | none | palette argument, if any | terminal: Move or extend the review selection within captured output | atomic operation |
| `find-next-char` | character input, selection | not accepted | false | true | one character | none | one Unicode scalar; replaces the character operand | terminal: Find the supplied character within captured output | atomic operation |
| `find-previous-char` | character input, selection | not accepted | false | true | one character | none | one Unicode scalar; replaces the character operand | terminal: Find the supplied character within captured output | atomic operation |
| `find-till-next-char` | character input, selection | not accepted | false | true | one character | none | one Unicode scalar; replaces the character operand | terminal: Find the supplied character within captured output | atomic operation |
| `find-till-previous-char` | character input, selection | not accepted | false | true | one character | none | one Unicode scalar; replaces the character operand | terminal: Find the supplied character within captured output | atomic operation |
| `find-next-char-on-line` | character input, selection | interpreted as an address or extent | false | true | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `find-previous-char-on-line` | character input, selection | interpreted as an address or extent | false | true | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `find-till-next-char-on-line` | character input, selection | interpreted as an address or extent | false | true | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `find-till-previous-char-on-line` | character input, selection | interpreted as an address or extent | false | true | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `repeat-find` | selection | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `repeat-find-reverse` | selection | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `view-page-up` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move the review cursor by a page of captured output; media: Move to the previous or next PDF page | atomic operation |
| `view-page-down` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move the review cursor by a page of captured output; media: Move to the previous or next PDF page | atomic operation |
| `view-page-up-half` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move the review cursor by half a page of captured output; media: Move to the previous or next PDF page; directory-tree: Move the selected tree row by half a page; changes-tree: Move the selected tree row by half a page | atomic operation |
| `view-page-down-half` | selection, presentation | repeats | false | true | none | none | palette argument, if any | terminal: Move the review cursor by half a page of captured output; media: Move to the previous or next PDF page; directory-tree: Move the selected tree row by half a page; changes-tree: Move the selected tree row by half a page | atomic operation |
| `insert-counted` | text, mode, selection | interpreted as an address or extent | false | false | none | none | before, after, line-start, line-end, above or below |  | mode action |
| `block-switch-corner` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `block-switch-corner-horizontal` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `block-extend-line-end` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `block-cut` | register, text, selection, mode | not accepted | true | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-change` | register, text, selection, mode | not accepted | true | false | none | none | palette argument, if any |  | decision: Enters Insert on the block's top row and owns copying that row's insertion to the other rows when Insert ends. |
| `block-yank` | register, selection, mode | not accepted | true | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-put` | register, text, selection, mode | interpreted as an address or extent | true | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-replace` | character input, text, selection, mode | not accepted | false | false | one character | none | one Unicode scalar; replaces the character operand |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-insert` | text, selection, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Enters Insert on the block's top row and owns copying that row's insertion to the other rows when Insert ends. |
| `block-append` | text, selection, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Enters Insert on the block's top row and owns copying that row's insertion to the other rows when Insert ends. |
| `block-lowercase` | text, selection, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-uppercase` | text, selection, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-toggle-case` | text, selection, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-indent` | text, selection, mode | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `block-unindent` | text, selection, mode | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: Reads the rectangle rather than its projected ranges, then leaves the block for Normal at its top-left corner. |
| `number-increment` | text, selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: Finds a number at or after each caret, or starting inside each selected row, rather than editing the selection's own text. |
| `number-decrement` | text, selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: Finds a number at or after each caret, or starting inside each selected row, rather than editing the selection's own text. |
| `number-increment-progressive` | text, selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: Finds a number at or after each caret, or starting inside each selected row, rather than editing the selection's own text. |
| `number-decrement-progressive` | text, selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: Finds a number at or after each caret, or starting inside each selected row, rather than editing the selection's own text. |
| `select-last-visual` | selection, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Restores a remembered area and the mode that owned it, which no single selection or mode step expresses. |
| `insert-at-last-insert` | mode, selection | not accepted | false | false | none | none | palette argument, if any |  | mode action |
| `append-after` | mode, selection | not accepted | false | false | none | none | palette argument, if any |  | mode action |
| `insert-line-start` | mode, selection | not accepted | false | false | none | none | palette argument, if any |  | mode action |
| `insert-line-end` | mode, selection | not accepted | false | false | none | none | palette argument, if any |  | mode action |
| `open-line-below` | text, mode, selection | not accepted | false | false | none | none | palette argument, if any |  | mode action |
| `open-line-above` | text, mode, selection | not accepted | false | false | none | none | palette argument, if any |  | mode action |
| `replace-char` | character input, text | not accepted | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `surround-add` | character input, text | not accepted | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `surround-replace` | character input, text | not accepted | false | false | two characters | none | two Unicode scalars (old, new); replaces both operands |  | atomic operation |
| `surround-delete` | character input, text | not accepted | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `lowercase` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `uppercase` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `move-word-end-backward` | selection | repeats | false | true | none | none | palette argument, if any |  | atomic operation |
| `move-long-word-end-backward` | selection | repeats | false | true | none | none | palette argument, if any |  | atomic operation |
| `toggle-case` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `cut-characters` | text, selection, register | interpreted as an address or extent | true | false | none | none | palette argument, if any |  | atomic operation |
| `cut-characters-for-change` | text, selection, register | interpreted as an address or extent | true | false | none | none | palette argument, if any |  | atomic operation |
| `toggle-case-characters` | text, selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `replace-characters` | character input, text, selection | interpreted as an address or extent | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `yank-lines` | register | interpreted as an address or extent | true | false | none | none | palette argument, if any |  | atomic operation |
| `selection-undo` | selection, mode | repeats | false | false | none | none | palette argument, if any | terminal: Restore the previous or next terminal review selection | decision: Restores the selection and mode together from the chosen history entry. |
| `selection-redo` | selection, mode | repeats | false | false | none | none | palette argument, if any | terminal: Restore the previous or next terminal review selection | decision: Restores the selection and mode together from the chosen history entry. |
| `undo` | text | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `redo` | text | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `yank` | register | not accepted | true | false | none | none | palette argument, if any | terminal: Copy the review selection to the selected register and retain its selection and mode; directory: Copy selected entries and record a directory copy payload | atomic operation |
| `yank-line` | register | not accepted | true | false | none | none | palette argument, if any | terminal: Copy whole review rows to the selected register, preserving selection and mode; directory: Copy selected entry lines and record a directory copy payload | atomic operation |
| `paste-after-or-replace` | text, selection | interpreted as an address or extent | true | false | none | none | palette argument, if any |  | decision: Chooses insertion or replacement independently for each selection range. |
| `paste-after` | text, selection | interpreted as an address or extent | true | false | none | none | palette argument, if any | directory: Stage copies or moves from a directory register into the listing | atomic operation |
| `replace-with-register` | text | interpreted as an address or extent | true | false | none | none | palette argument, if any | directory: Replace listing text from a text register; directory move/copy payloads are refused because entries cannot replace a text selection | atomic operation |
| `paste-before` | text, selection | interpreted as an address or extent | true | false | none | none | palette argument, if any | directory: Stage copies or moves from a directory register into the listing | atomic operation |
| `paste-before-or-replace` | text, selection | interpreted as an address or extent | true | false | none | none | palette argument, if any | directory: Stage copies or moves from a directory register into the listing | decision: Chooses insertion or replacement independently for each selection range. |
| `reindent` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `indent` | text | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `unindent` | text | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `toggle-comments` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `cut-selection` | register, text, selection | not accepted | true | false | none | none | palette argument, if any | directory: Record selected entries as a move payload without removing files; delete or change the listing selection | decision: Chooses linewise register content or directory move payload and coordinates deletion; independent yank/delete steps cannot retain that ownership. |
| `cut-selection-for-change` | register, text, selection | not accepted | true | false | none | none | palette argument, if any | directory: Record selected entries as a move payload without removing files; delete or change the listing selection | decision: Chooses operative-span register content or directory move payload and coordinates deletion; independent yank/delete steps cannot retain that ownership. |
| `cut-selection-or-lines-for-change` | register, text, selection | not accepted | true | false | none | none | palette argument, if any | directory: Record selected entries as a move payload without removing files; delete or change the listing selection | decision: Chooses whole lines or operative-span register content, or a directory move payload, and coordinates deletion; independent yank/delete steps cannot retain that ownership. |
| `delete-selection` | text | not accepted | false | false | none | none | palette argument, if any |  | decision: Delete and change place the caret and treat whole rows differently. |
| `delete-selection-for-change` | text | not accepted | false | false | none | none | palette argument, if any |  | decision: Delete and change place the caret and treat whole rows differently. |
| `select-line` | selection | repeats | false | false | none | none | palette argument, if any | terminal: Select or extend captured output with whole-line extent, preserving mode | atomic operation |
| `extend-line-above` | selection | repeats | false | false | none | none | palette argument, if any | terminal: Select or extend captured output with whole-line extent, preserving mode | atomic operation |
| `extend-line-below` | selection | repeats | false | false | none | none | palette argument, if any | terminal: Select or extend captured output with whole-line extent, preserving mode | atomic operation |
| `select-line-up` | selection | repeats | false | false | none | none | palette argument, if any | terminal: Select or extend captured output with whole-line extent, preserving mode | atomic operation |
| `select-all` | selection | not accepted | false | false | none | none | palette argument, if any | terminal: Select all captured terminal output | atomic operation |
| `selection-collapse-start` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-collapse-head` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-collapse` | selection | not accepted | false | false | none | none | palette argument, if any | terminal: Collapse the review selection; media: Retain the native media selection; this surface has no document caret to collapse | atomic operation |
| `selection-flip` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `syntax-extend-selection` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `syntax-shrink-selection` | selection, mode | repeats | false | false | none | none | palette argument, if any |  | decision: Restores selection and mode from syntax selection history that is not visible between program steps. |
| `select-syntax-parent` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-syntax-child` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-previous-syntax-sibling` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-next-syntax-sibling` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-syntax-function` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-syntax-function` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-syntax-class` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-syntax-class` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-syntax-parameter` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-syntax-parameter` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-parentheses` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-parentheses` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-square-brackets` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-square-brackets` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-braces` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-braces` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-angle-brackets` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-angle-brackets` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-double-quotes` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-double-quotes` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-single-quotes` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-single-quotes` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-backticks` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-backticks` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-tag` | selection, mode | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: A tag's contents are characterwise, so a linewise Visual selection moves to the buffer type's characterwise Select role. |
| `select-around-tag` | selection, mode | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | decision: A tag's contents are characterwise, so a linewise Visual selection moves to the buffer type's characterwise Select role. |
| `select-word-for-change` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-long-word-for-change` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-word-for-operator` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-long-word-for-operator` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-word-for-delete` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-long-word-for-delete` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-lines-for-operator` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-lines-down-for-operator` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-lines-up-for-operator` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-lines-for-delete` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-word` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-word` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-word-keep-indent` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-long-word` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-long-word` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-long-word-keep-indent` | selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-paragraph` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-paragraph` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-around-closest-delimiter` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `select-inside-closest-delimiter` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-previous-syntax-function` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-next-syntax-function` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-previous-syntax-class` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-next-syntax-class` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-previous-syntax-parameter` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-next-syntax-parameter` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `syntax-document-outline` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `syntax-toggle-fold` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `syntax-fold-all` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `syntax-unfold-all` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-split-at-line-ends` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-split-at-line-starts` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-keep-primary` | selection | not accepted | false | false | none | none | palette argument, if any | terminal: Keep only the primary review selection | atomic operation |
| `selection-remove-primary` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-copy-down` | selection | not accepted | false | false | none | none | palette argument, if any | terminal: Copy the review cursor to the adjacent captured output line | atomic operation |
| `selection-copy-up` | selection | not accepted | false | false | none | none | palette argument, if any | terminal: Copy the review cursor to the adjacent captured output line | atomic operation |
| `selection-copy-down-padded` | text, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-copy-up-padded` | text, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-rotate-forward` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-rotate-backward` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-rotate-contents-forward` | text, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selection-rotate-contents-backward` | text, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selections-keep-matching` | prompt, selection | not accepted | false | false | none | none | nonempty pattern; replaces the prompt |  | atomic operation |
| `selections-remove-matching` | prompt, selection | not accepted | false | false | none | none | nonempty pattern; replaces the prompt |  | atomic operation |
| `selections-align` | text, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `selections-trim` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `trim-trailing-whitespace` | text, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `hard-wrap` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `reflow` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `insert-text` | text, selection | not accepted | false | false | none | none | nonempty literal text (up to 4096 bytes); inserts at each caret |  | atomic operation |
| `join-selections` | prompt, text | not accepted | false | false | none | none | literal delimiter (may be empty); replaces the prompt |  | atomic operation |
| `join-lines` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `join-lines-down` | text | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `format-table` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search` | prompt, search state, selection, mode | not accepted | false | false | none | none | nonempty pattern; replaces the prompt |  | decision: Owns the search prompt and enters Select only when its accepted search succeeds (decision 30). |
| `search-regex` | prompt, search state, selection, mode | not accepted | false | false | none | none | nonempty pattern; replaces the prompt |  | decision: Owns the regular-expression search prompt and its selection-mode completion (decision 30). |
| `search-cursor-forward` | prompt, search state, selection, presentation | interpreted as an address or extent | false | true | none | none | nonempty pattern; replaces the prompt |  | decision: Accepts a regular-expression prompt operand and resumes the motion in its captured mode. |
| `search-cursor-backward` | prompt, search state, selection, presentation | interpreted as an address or extent | false | true | none | none | nonempty pattern; replaces the prompt |  | decision: Accepts a regular-expression prompt operand and resumes the motion in its captured mode. |
| `search-cursor-word-forward` | search state, selection, presentation | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `search-cursor-word-backward` | search state, selection, presentation | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `search-cursor-repeat` | selection, presentation | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `search-cursor-reverse` | selection, presentation | interpreted as an address or extent | false | true | none | none | palette argument, if any |  | atomic operation |
| `search-next` | selection, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search-previous` | selection, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search-extend-next` | selection, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search-extend-previous` | selection, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search-select-all-matches` | selection, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search-set-from-selection` | search state | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-show-page` | presentation, mode, selection | not accepted | false | false | none | none | palette argument, if any | pdf-pages: Display the selected PDF page and enter Normal mode | decision: Chooses and presents a native media page with its corresponding selection and mode. |
| `media-zoom-in` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-zoom-out` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-fit` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-actual-size` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-pan-left` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-pan-right` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-move-up` | presentation, selection | repeats | false | true | none | none | palette argument, if any |  | decision: Pans zoomed or non-PDF media, but changes PDF pages at fit zoom; the zoom the window reports decides (decision 31). |
| `media-move-down` | presentation, selection | repeats | false | true | none | none | palette argument, if any |  | decision: Pans zoomed or non-PDF media, but changes PDF pages at fit zoom; the zoom the window reports decides (decision 31). |
| `media-copy-selection` | register | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-back` | presentation, mode, selection | not accepted | false | false | none | none | palette argument, if any | media: Enter Normal mode, then fit media, clear selection or leave preview; pdf-pages: Collapse a Select-mode page selection, otherwise open the parent explorer | decision: Fits zoomed media, otherwise clears native selection, otherwise leaves preview; the zoom and selection the window reports decide (decision 31). |
| `media-select-all` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-selection-clear` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `media-leave` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `view-align-center` | presentation | not accepted | false | false | none | none | palette argument, if any | media: Center the image or PDF in its pane | atomic operation |
| `view-align-top` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `view-align-bottom` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `view-align-middle` | presentation | not accepted | false | false | none | none | palette argument, if any | media: Center the image or PDF in its pane | atomic operation |
| `view-scroll-down` | presentation | repeats | false | false | none | none | palette argument, if any | terminal: Capture review and scroll its output; media: Pan the image or PDF vertically | atomic operation |
| `view-scroll-up` | presentation | repeats | false | false | none | none | palette argument, if any | terminal: Capture review and scroll its output; media: Pan the image or PDF vertically | atomic operation |
| `goto-window-top` | selection | not accepted | false | true | none | none | palette argument, if any | terminal: Move the review cursor within the visible captured output; directory-tree: Select the tree row at the top, middle or bottom of the view; changes-tree: Select the tree row at the top, middle or bottom of the view | atomic operation |
| `goto-window-center` | selection | not accepted | false | true | none | none | palette argument, if any | terminal: Move the review cursor within the visible captured output; directory-tree: Select the tree row at the top, middle or bottom of the view; changes-tree: Select the tree row at the top, middle or bottom of the view | atomic operation |
| `goto-window-bottom` | selection | not accepted | false | true | none | none | palette argument, if any | terminal: Move the review cursor within the visible captured output; directory-tree: Select the tree row at the top, middle or bottom of the view; changes-tree: Select the tree row at the top, middle or bottom of the view | atomic operation |
| `goto-file` | file, presentation, prompt, background work | not accepted | false | false | none | none | palette argument, if any | terminal: Open a path or URL inferred from the review selection and terminal directory | atomic operation |
| `goto-word` | prompt, selection | not accepted | false | false | none | none | palette argument, if any | terminal: Label visible captured output words and jump to one; directory-tree: Label visible tree entries and select one; changes-tree: Label visible tree entries and select one | atomic operation |
| `toggle-soft-wrap` | presentation, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `toggle-whitespace` | presentation, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `preview-document` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `toggle-markdown-render` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `toggle-focus` | presentation, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `toggle-zen` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Restores the previous editor mode when leaving directory-tree focus before changing the window presentation. |
| `toggle-zen-left` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Restores the previous editor mode when leaving directory-tree focus before changing the window presentation. |
| `toggle-zen-right` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Restores the previous editor mode when leaving directory-tree focus before changing the window presentation. |
| `agent-review` | pane, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-review-form` | pane, presentation | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-review-open-file` | pane, presentation | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-review-terminal` | pane, presentation | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-review-hide-terminal` | pane, presentation | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-review-compare` | pane, presentation | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-review-snapshot` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `agent-review-worktree` | pane, presentation | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-feedback` | pane, presentation, text | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-feedback-send` | terminal input, pane, presentation, text, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `agent-feedback-show` | pane, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `toggle-fullscreen` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Restores the previous editor mode when leaving directory-tree focus before changing the window presentation. |
| `directory-open` | file, presentation, prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-toggle` | pane, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-focus` | pane, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-up` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-down` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-collapse` | presentation, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-select-parent` | presentation, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-expand` | presentation, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-select-first-child` | presentation, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-paste` | text, selection | interpreted as an address or extent | true | false | none | none | palette argument, if any | directory: Stage copies or moves from a directory register into the listing | decision: Stages directory copy or move payloads beside entry rows, or pastes a text register using each range's insertion/replacement decision. |
| `directory-tree-search` | prompt, selection, presentation, search state | not accepted | false | false | none | none | nonempty pattern; replaces the prompt | directory-tree: Prompt to search visible tree entries; changes-tree: Prompt to search visible tree entries | atomic operation |
| `directory-tree-search-next` | selection, presentation | not accepted | false | false | none | none | palette argument, if any | directory-tree: Select the next or previous matching tree entry; changes-tree: Select the next or previous matching tree entry | atomic operation |
| `directory-tree-search-previous` | selection, presentation | not accepted | false | false | none | none | palette argument, if any | directory-tree: Select the next or previous matching tree entry; changes-tree: Select the next or previous matching tree entry | atomic operation |
| `directory-tree-first` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-last` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-page-up` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-page-down` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-open` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-close` | pane, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-refresh` | file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-legend` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-open-vertical` | file, presentation, mode, prompt, background work, pane | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-open-horizontal` | file, presentation, mode, prompt, background work, pane | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-1` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-2` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-3` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-4` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-5` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-6` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-7` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-8` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-pane-9` | file, presentation, mode, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-tree-new` | prompt, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-rename` | prompt, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-delete` | prompt, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-tree-move` | prompt, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-open-working-directory` | file, presentation, prompt | not accepted | false | false | none | explorer [path] | palette argument, if any |  | atomic operation |
| `open-file-picker` | presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `open-all-files-picker` | presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `open-path-file-picker` | prompt, presentation, background work | not accepted | false | false | none | file-picker-path [path] | palette argument, if any |  | atomic operation |
| `directory-open-file-picker` | presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search-open-fuzzy-grep` | presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-open-fuzzy-grep` | presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-open-entry` | file, presentation, mode, selection, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-open-parent` | file, presentation, mode, selection, prompt | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `directory-refresh` | file, presentation, prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-toggle-hidden-files` | presentation, configuration | not accepted | false | false | none | none | palette argument, if any | directory-tree: Show or hide hidden tree entries | atomic operation |
| `directory-toggle-details` | presentation, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-choose-order` | prompt, presentation, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-open-system` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-open-finder` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-open-changed-file` | background work, file, presentation, prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-stage-all-changed-files` | background work, file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-checkout-branch` | background work, file, presentation, prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-create-branch` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-delete-branch` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-merge-branch` | background work, file, presentation, prompt, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-conflicts` | background work, file, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-open-conflict` | background work, file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-merge-continue` | background work, file, presentation, prompt, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-merge-abort` | prompt, background work, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-conflict-next` | selection, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-conflict-previous` | selection, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-conflict-keep-current` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-conflict-take-other` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-conflict-sides` | background work, file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-conflict-resolve-literal-markers` | prompt, background work, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-conflict-resolve` | prompt, background work, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-conflict-list` | background work, file, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-conflict-file-current` | prompt, background work, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-conflict-file-other` | prompt, background work, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-review-approve` | presentation, background work, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-review-cancel` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-review-back` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-review-next` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-review-previous` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-review-left` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-review-right` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-review-enter` | presentation, background work, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-fetch-branch` | background work, file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-pull-branch` | background work, file, presentation, prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-push-branch` | background work, file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-open-worktree` | background work, file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-create-worktree` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-create-new-worktree` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-remove-worktree` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-review-worktree` | background work, pane, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-network-next-page` | background work, file, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-network-previous-page` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-log-next-page` | background work, file, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-log-previous-page` | background work, file, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `git-open-commit` | background work, file, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `search-open-workspace-result` | presentation, file, selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `override-setting-language` | prompt, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `override-setting-pattern` | prompt, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `remove-setting-override` | configuration, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `activate-setting` | prompt, configuration | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `open-settings` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `open-theme-settings` | configuration, presentation | not accepted | false | false | none | theme [name] | palette argument, if any |  | atomic operation |
| `pane-split-vertical` | pane, mode, file, prompt, background work | not accepted | false | false | none | vsplit [path] | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-split-horizontal` | pane, mode, file, prompt, background work | not accepted | false | false | none | hsplit [path] | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `save` | file, text, prompt, background work | not accepted | false | false | none | write [path] | palette argument, if any | directory: Review and apply edits to the directory listing as filesystem operations; commit-message: Review staged changes and submit the commit message | atomic operation |
| `force-save` | file, text, prompt, background work | not accepted | false | false | none | write! [path] | palette argument, if any | directory: Review and apply edits to the directory listing as filesystem operations; commit-message: Review staged changes and submit the commit message | atomic operation |
| `show-help` | presentation, mode | not accepted | false | false | none | help [topic] | palette argument, if any | directory-tree: Open directory-tree help; changes-tree: Open changes-tree help | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `show-about` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `show-tutorial` | presentation, pane, mode | not accepted | false | false | none | tutorial [reset&#124;sessions&#124;next] | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-focus-left` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-focus-down` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-focus-up` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-focus-right` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-floating-toggle` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-floating-new` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-floating-open` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-floating-toggle-all` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-float` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-dock` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-floating-hide` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-floating-hide-all` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-floating-toggle` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-floating-new` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-floating-next` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-move` | prompt, pane | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-merge` | prompt, pane | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-next` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-swap` | pane, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-move-left` | pane | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `pane-move-down` | pane | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `pane-move-up` | pane | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `pane-move-right` | pane | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `pane-close` | pane, mode | not accepted | false | false | none | none | palette argument, if any | directory-tree: Close the directory tree and restore pane focus; changes-tree: Close the changes tree and restore pane focus | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `pane-only` | pane | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `pane-equalize` | pane | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `terminal-undo-paste` | terminal input | repeats | false | false | none | none | palette argument, if any | terminal: Ask the child to erase the last text Runyte sent, if it has not been submitted | atomic operation |
| `terminal-enter-input` | mode, presentation | not accepted | false | false | none | none | palette argument, if any | terminal: Return to live output and send subsequent input to the child | mode action |
| `terminal-paste` | terminal input | interpreted as an address or extent | true | false | none | none | palette argument, if any | terminal: Send register text to the child without changing mode | atomic operation |
| `terminal-send-key` | terminal input | not accepted | false | false | none | none | one key spelled as in a binding; without it, the variable or key that ends the binding | terminal: Send the key to the child as typing it would, without changing mode | atomic operation |
| `terminal-clipboard-paste-text` | terminal input | interpreted as an address or extent | false | false | none | none | palette argument, if any | terminal: Send system clipboard text to the child without changing mode | atomic operation |
| `terminal-search` | prompt, search state, selection, presentation | not accepted | false | false | none | none | nonempty pattern; replaces the prompt | terminal: Prompt for a case-insensitive search of captured output | atomic operation |
| `terminal-search-regex` | prompt, search state, selection, presentation | not accepted | false | false | none | none | nonempty pattern; replaces the prompt | terminal: Prompt for a regular-expression search of captured output | atomic operation |
| `terminal-search-next` | selection, presentation | not accepted | false | false | none | none | palette argument, if any | terminal: Select the next or previous terminal review search match | atomic operation |
| `terminal-search-previous` | selection, presentation | not accepted | false | false | none | none | palette argument, if any | terminal: Select the next or previous terminal review search match | atomic operation |
| `terminal-open` | background work, presentation, mode | not accepted | false | false | none | terminal [command] | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-open-file-directory` | background work, presentation, mode | not accepted | false | false | none | terminal-file-directory [command] | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-open-directory-root` | background work, presentation, mode | not accepted | false | false | none | terminal-directory-root [command] | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-open-selected-directory` | background work, presentation, mode | not accepted | false | false | none | terminal-selected-directory [command] | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-open-session-directory` | background work, presentation, mode | not accepted | false | false | none | terminal-session-directory <number&#124;name> | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-open-list` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `terminal-show` | presentation, mode | not accepted | false | false | none | terminal-show <number&#124;name> | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-rename` | prompt, configuration | not accepted | false | false | none | terminal-rename <name> | palette argument, if any |  | atomic operation |
| `terminal-leave` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-copy-output` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `terminal-send` | terminal input | not accepted | false | false | none | terminal-send [number&#124;name] | palette argument, if any |  | atomic operation |
| `delete-word-backward` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `delete-word-forward` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `delete-to-line-start` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `delete-to-line-end` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `delete-char-backward` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `delete-char-forward` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `insert-newline` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `insert-indent` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `insert-other-indent` | text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `commit-undo-checkpoint` | history | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-definition` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-declaration` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-type-definition` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-references` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `goto-implementation` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `new-buffer` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `open-navigator` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `previous-destination` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `session-previous` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-1` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-2` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-3` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-4` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-5` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-6` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-7` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-8` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-9` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-next-running` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-previous-running` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-open-directory` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-open-explorer` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `directory-open-workspace` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `open-buffer-picker` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-accept` | presentation, prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-open-actions` | presentation, prompt | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-backspace` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-next` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-previous` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-page-down` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-page-up` | selection | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-first` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-last` | selection | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-toggle-preview` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-close-target` | presentation, prompt, background work, text, file, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Closes the captured target only after its guards or confirmation succeed and reconciles the surviving destination mode. |
| `list-clear-filter` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `list-close` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-open-destinations` | file, presentation, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `search-workspace` | prompt, background work, presentation, mode | not accepted | false | false | none | none | nonempty pattern; replaces the prompt |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `search-workspace-regex` | prompt, background work, presentation, mode | not accepted | false | false | none | none | nonempty pattern; replaces the prompt |  | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `show-documentation` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `document-symbols` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `workspace-symbols` | prompt, background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `diagnostics` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `trigger-completion` | background work, prompt, text, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Enters Insert only when a language server is available, then owns the completion request and later text acceptance. |
| `jump-backward` | presentation, selection, mode | not accepted | false | false | none | none | palette argument, if any | terminal: Navigate retained jump history through the ordinary pane workflow | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `jump-forward` | presentation, selection, mode | not accepted | false | false | none | none | palette argument, if any | terminal: Navigate retained jump history through the ordinary pane workflow | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `jump-backward-buffer` | presentation, selection, mode | not accepted | false | false | none | none | palette argument, if any | terminal: Navigate retained jump history through the ordinary pane workflow | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `jump-forward-buffer` | presentation, selection, mode | not accepted | false | false | none | none | palette argument, if any | terminal: Navigate retained jump history through the ordinary pane workflow | decision: Activates or restores a destination and its mode as one guarded workflow. |
| `rename-symbol` | background work, prompt, text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `code-action` | background work, prompt, text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `clipboard-paste-after` | text, selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `clipboard-paste-before` | text, selection | interpreted as an address or extent | false | false | none | none | palette argument, if any |  | atomic operation |
| `clipboard-yank` | register | not accepted | false | false | none | none | palette argument, if any | terminal: Copy the captured review selection to the system clipboard; media: Copy selected PDF text or an image region | atomic operation |
| `clipboard-paste` | text, selection | not accepted | false | false | none | none | palette argument, if any |  | decision: Chooses image insertion or text paste from clipboard content. |
| `insert-register` | character input, text, selection | not accepted | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `register-select` | character input, register | not accepted | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `macro-record` | character input, macro | not accepted | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `macro-record-default` | macro | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `macro-stop-recording` | macro | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `macro-replay` | character input, macro, text, background work | repeats | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `macro-replay-or-last` | character input, macro, text, background work | repeats | false | false | one character | none | one Unicode scalar; replaces the character operand |  | atomic operation |
| `macro-replay-last` | macro, text, background work | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `repeat-last-change` | macro, text, background work | repeats | true | false | none | none | palette argument, if any |  | atomic operation |
| `repeat-last-change-command` | macro, text, background work | repeats | true | false | none | none | palette argument, if any |  | atomic operation |
| `macro-replay-default` | macro, text, background work | repeats | false | false | none | none | palette argument, if any |  | atomic operation |
| `macro-list` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `shell-pipe` | prompt, background work, text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `match-pair` | selection | not accepted | false | true | none | none | palette argument, if any |  | atomic operation |
| `match-bracket` | selection | not accepted | false | true | none | none | palette argument, if any |  | atomic operation |
| `cd` | file, configuration, prompt, background work, presentation, application | not accepted | false | false | none | cd [path] | palette argument, if any |  | atomic operation |
| `init` | file, configuration, background work, presentation, application | not accepted | false | false | none | init [directory] | palette argument, if any |  | atomic operation |
| `close` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `diff-disk` | file, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `diff-remote` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `diff-off` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `diff-this` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `close!` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `format` | background work, text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-compare` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-branches` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-blame` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-blame-file` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-cancel` | background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-commit` | prompt, background work, file, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-diff` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-diff-side-by-side` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-discard` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-index` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-log` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-network` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-network-head` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-network-all` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-network-ref` | background work, presentation, mode | not accepted | false | false | none | git-network-ref <full-ref> | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-network-choose-ref` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-search-commits` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-refresh` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-stage` | background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-status` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-stashes` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `git-stash-tracked` | prompt, background work, file | not accepted | false | false | none | git-stash-tracked <name> | palette argument, if any |  | atomic operation |
| `git-stash-all` | prompt, background work, file | not accepted | false | false | none | git-stash-all <name> | palette argument, if any |  | atomic operation |
| `git-stash-untracked` | prompt, background work, file | not accepted | false | false | none | git-stash-untracked <name> | palette argument, if any |  | atomic operation |
| `git-stash-apply` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-stash-drop` | prompt, background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-stage-hunk` | background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-unstage-hunk` | background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-stage-lines` | background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-unstage` | background work, file | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `git-worktrees` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `config-reload` | configuration, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `keymap-export` | file | not accepted | false | false | none | keymap-export [path] | palette argument, if any |  | atomic operation |
| `macro-save` | file | not accepted | false | false | none | macro-save <name> [@register] | palette argument, if any |  | atomic operation |
| `write-config` | file | not accepted | false | false | none | write-config [path] | palette argument, if any |  | atomic operation |
| `write-config!` | file | not accepted | false | false | none | write-config! [path] | palette argument, if any |  | atomic operation |
| `grammar` | configuration, mode, selection | not accepted | false | false | none | grammar [runyte] | palette argument, if any |  | decision: Changes the editing grammar and reconciles its current mode and selection. |
| `lsp-trust` | prompt, configuration, background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `mcp` | prompt, configuration, background work | not accepted | false | false | none | mcp [identity] | palette argument, if any |  | atomic operation |
| `agent-channel` | background work, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `lsp-restart` | background work | not accepted | false | false | none | lsp-restart [language] | palette argument, if any |  | atomic operation |
| `log-open` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `lsp-status` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `notifications` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `open` | file, presentation, prompt, background work | not accepted | false | false | none | open <path> | palette argument, if any |  | atomic operation |
| `path` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `describe-key` | prompt, presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `describe-mode` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `browse-actions` | presentation, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Opens or updates a workflow destination with the mode belonging to that destination. |
| `copy-key-binding` | register | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `copy-macro` | register | not accepted | false | false | none | copy-macro [name &#124; @register [name]] | palette argument, if any |  | atomic operation |
| `detach` | application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `quit` | pane, presentation, application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `quit!` | pane, presentation, application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `quit-all` | application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `quit-all!` | application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `quit-all!!` | application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `quit-here` | application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `quit-here!` | application | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `reload` | prompt, background work, file, text | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `resize` | pane, prompt, mode | not accepted | false | false | none | none | palette argument, if any |  | decision: Owns the resize prompt and its mode transition. |
| `service-health` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `pipe` | background work, text | not accepted | false | false | none | pipe <shell-command> | palette argument, if any |  | atomic operation |
| `pipe-cancel` | background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `plugins` | presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `plugin-stop` | background work | not accepted | false | false | none | plugin-stop <configured-id> | palette argument, if any |  | atomic operation |
| `plugin-restart` | background work | not accepted | false | false | none | plugin-restart <configured-id> | palette argument, if any |  | atomic operation |
| `write-quit` | file, text, presentation, application, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Owns the save continuation; closes only after successful save and preserves commit-message or changed-buffer guards. |
| `write-buffer-close` | file, text, presentation, prompt, background work | not accepted | false | false | none | none | palette argument, if any |  | decision: Owns the save continuation; closes only after successful save and preserves commit-message or changed-buffer guards. |
| `session-attach` | background work, presentation | not accepted | false | false | none | session-attach <workspace> | palette argument, if any |  | atomic operation |
| `session-list` | background work, presentation | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |
| `session-stop` | background work | not accepted | false | false | none | session-stop [workspace] | palette argument, if any |  | atomic operation |
| `session-rename` | background work, configuration | not accepted | false | false | none | session-rename <workspace> <name> | palette argument, if any |  | atomic operation |
| `session-clean` | background work | not accepted | false | false | none | none | palette argument, if any |  | atomic operation |

### Condition contracts

| Condition | Meaning | Applicable buffer types |
| --- | --- | --- |
| `selection-has-text` | At least one range has different anchor and head offsets; a caret is false | Buffer types with ordinary text selections, including generated buffer types and terminal review; excludes media, directory-tree and UI owners |
| `multiple-selections` | Two or more selection ranges | Buffer types with ordinary text selections, including generated buffer types and terminal review; excludes media, directory-tree and UI owners |
| `selection-linewise` | The selection takes whole lines, because of the mode or of the action that made it; false without an ordinary text selection | Everywhere programs execute; excludes UI owners |
| `register-empty` | Pending selected register has no text or directory entries; after consumption, tests the unnamed register | Everywhere programs execute; lists test the unnamed register |
| `read-only` | The active buffer type's text cannot be edited, including terminal and media surfaces | Everywhere programs execute; excludes UI owners |
| `{mode: <name>}` | Role membership for normal/select/insert/replace; exact named mode otherwise | Everywhere programs execute; excludes UI owners |
| `{buffer-type: <type>}` | Exact buffer-types key; unknown names are rejected | Everywhere programs execute; excludes UI owners |
| `recording-macro` | A macro is currently being recorded | Everywhere programs execute |
| `list-filter-empty` | Nothing has been typed to filter the list | list and session-manager |
| `tree-entry-expanded` | The selected tree entry is expanded | directory-tree and changes-tree |
| `tree-entry-is-directory` | The selected tree entry is a directory | directory-tree and changes-tree |
| `tree-entry-is-root` | The selected tree entry is the tree root | directory-tree and changes-tree |
| `media-at-fit` | The image or PDF page is not zoomed beyond fitting its pane | media |
| `media-has-selection` | PDF text or an image region is selected | media |
<!-- action-reference:end -->

### More about some actions

The tables above give each action one line. This section has the details for
the actions that need more than that. Most of them were added for the
[Vim preset](vim-preset.md), so the Vim key is given where there is one. You
can bind them with the Runyte preset too.

<a id="notes-on-visual-block"></a>

#### Edit a rectangle of text

These actions work in a mode with
[`selection-extent: block`](key-binding-reference.md#selection-extent), such as
the one `Ctrl-v` enters in the Vim preset. In other modes they fail. The
rectangle is measured in columns on the screen, over one or more lines.

| Action | Vim key | What it does |
| --- | --- | --- |
| `block-insert`, `block-append` | `I`, `A` | You type on the top line, before or after the rectangle. When you leave Insert, Runyte copies the text to the other lines |
| `block-change` | `c` | Cuts the rectangle, and then works like `block-insert` |
| `block-cut`, `block-yank` | `d`, `y` | Cuts or copies the rectangle. `paste-after` and `paste-before` put it back as a rectangle |
| `block-put` | `p` | Replaces the rectangle with the register, and keeps the old text in the unnamed register |
| `block-replace` | `r` | Fills the rectangle with one character |
| `block-indent`, `block-unindent` | `>`, `<` | Moves the text from the left edge on by one indentation level, or by as many as the count |

For example, to comment out two lines with the Vim preset, put the caret at the
start of the first one and press `Ctrl-v j I`, type `# ` and press `Esc`:

```text
one            # one
two            # two
```

- Lines too short to reach the rectangle are skipped, except by `block-append`
  and `block-put`, which add spaces to them first. After `$`, `block-append`
  adds the text at the end of each line instead.
- `block-unindent` removes only blanks that start at the left edge.
- If you start a new line or move to another line while typing, nothing is
  copied to the other lines.
- A tab or a wide character that is only partly inside the rectangle becomes
  spaces when you cut it.
- What `block-put` does depends on the register. A rectangle goes in line by
  line, and text from within one line goes on every line. Text that spans
  several lines goes in at the top left corner, and whole lines go below the
  rectangle.

<a id="notes-on-editing-actions"></a>

#### Change a number

`number-increment` adds the count to the number at the caret, or to the next one
on the line. `number-decrement` subtracts it. In the Vim preset they are `Ctrl-a`
and `Ctrl-x`:

| Text | Keys | Result |
| --- | --- | --- |
| `port = 8080` | `Ctrl-a` | `port = 8081` |
| `x = 3` | `5 Ctrl-x` | `x = -2` |
| `007` | `Ctrl-a` | `008` |
| `0xff` | `Ctrl-a` | `0x100` |

They read decimal, hexadecimal (`0x`) and binary (`0b`) numbers. A `-` right
before a decimal number counts as its sign, so `Ctrl-a` on the `12` in
`2026-12-13` gives `2026-11-13`.

With a selection, they change the first number in each selected line. The
`-progressive` actions add the count on the first line, twice the count on the
second, and so on. With the Vim preset, `V 2 j g Ctrl-a` on three lines with `0`
gives `1`, `2` and `3`.

#### Insert text several times

`insert-counted` enters Insert. When you leave, the text you typed is there as
many times as the count. With the Vim preset, `3 i`, `-` and `Esc` insert `---`.
The argument says where to start:

| Argument | Vim key | Where you type |
| --- | --- | --- |
| `before`, `after` | `i`, `a` | Before or after the caret |
| `line-start`, `line-end` | `I`, `A` | Before the first character that isn't a blank, or at the end of the line |
| `below`, `above` | `o`, `O` | On a new line below or above |

The text is inserted only once if you move the caret, delete text that was
there before, or press `Ctrl-o`. In a large file, pressing a key such as `Enter`
or `Backspace` while you type can also stop the copies, see [Limits](#action-limits).
One undo removes all the copies.

`insert-register` asks for a register name and inserts its text while you stay
in Insert. In the Vim preset it is `Ctrl-r`.

#### Cut and copy without selecting

These actions work from the caret, and a count says how much to take:

| Action | Vim key | What it does |
| --- | --- | --- |
| `cut-characters` | `x` | Cuts as many characters as the count, but stops at the end of the line |
| `cut-characters-for-change` | `s` | The same, for a binding that then enters Insert |
| `replace-characters` | `r` | Replaces characters. Changes nothing if the line has fewer than the count |
| `toggle-case-characters` | `~` | Switches the case of characters and moves past them |
| `yank-lines` | `Y` | Copies whole lines, without moving the caret |
| `join-lines-down` | `J` | Joins lines as Vim does: no space before `)`, and blanks at the end of a line stay. The count includes the caret's own line |

Two actions cut the selection for a binding that then enters Insert. They
differ when whole lines are selected. Both leave an empty line to type on:

- `cut-selection-for-change` cuts the lines as ordinary text, so you can paste
  them inside another line. On an empty line it also removes the line break.
- `cut-selection-or-lines-for-change` cuts them as lines, so they paste as
  lines, like Vim's `cc`.

#### Indent

`indent` and `unindent` move the selected lines by one level, or by as many as
the count. They rewrite the whole indentation in your
[`editor.indent`](configuration.md#indentation-overrides) style, so mixed tabs
and spaces are cleaned up. Empty lines stay empty. In Insert they move the
current line to the next or previous level instead, and ignore the count. In
the Vim preset they are `>` and `<`, and `Ctrl-t` and `Ctrl-d` in Insert.

`reindent` works out the indentation from the code. It knows Rust, JSON and
Python, and keeps the indentation of lines it can't work out, such as those
with a syntax error. In the Vim preset it is `=`.

<a id="notes-on-motions"></a>

#### Move as Vim does

Runyte's own motions and Vim's differ in small ways, so there are actions for
both:

| Action | Vim key | How it differs from Runyte's action |
| --- | --- | --- |
| `move-left-on-line`, `move-right-on-line` | `h`, `l` | Stays on the line, where `move-left` and `move-right` cross to the line above or below |
| `move-word-or-empty-row-forward`, `move-word-or-empty-row-backward` | `w`, `b` | Also stops on empty lines, unlike `move-word-forward` and `move-word-backward` |
| `move-word-end-forward` | `e` | Reads words as Vim does, where `move-word-end` reads them Runyte's way |
| `move-first-non-blank` | `^` | On a line with only blanks it goes to the last one, where `move-first-non-whitespace` goes to the start |
| `move-last-line` | `G` | Goes to the first character that isn't a blank in the last line, or in the line the count names |
| `goto-next-paragraph-boundary`, `goto-previous-paragraph-boundary` | `}`, `{` | Goes to the empty line between paragraphs, where `goto-next-paragraph` goes to the start of one |

`W`, `B` and `E` run the `move-long-word-` actions, which work the same way on
WORDs. The [Vim preset](vim-preset.md#keys) chapter says
which characters make a word.

Some actions use a count, or the edit before them:

| Action | Vim key | Where it goes |
| --- | --- | --- |
| `move-line-end-down` | `$` | The end of the line. A count of 2 goes to the end of the next line |
| `move-first-non-blank-down` | `g U U` uses it | The same, for the first character that isn't a blank |
| `goto-counted-line` | `20 z z` uses it | The line the count names, in the same column. Does nothing without a count |
| `extend-by-count` | `3 v` uses it | Extends the selection to as many characters or lines as the count |
| `move-to-pasted-text` | `p` uses it | After a paste, to the text it put in |
| `move-to-undone-change` | `u` uses it | After undo or redo, to where the change began |

#### Find a character or a bracket

`find-next-char-on-line` and the other three `-on-line` actions stay on the
line, and a count picks which match to use. The `till` ones stop just before
the character. `repeat-find` repeats the last find, and `repeat-find-reverse`
repeats it the other way. If the character isn't there, nothing moves. In the
Vim preset these are `f`, `F`, `t`, `T`, `;` and `,`.

`match-pair` takes the first `()`, `[]` or `{}` bracket on the line, starting at
the caret, and goes to its partner. It reads only the text, so it works in any
file, but it also counts brackets inside strings. `match-bracket` uses the syntax tree and tells them apart.

<a id="notes-on-search"></a>

#### Search by moving the caret

Runyte's `search` selects what it finds. The `search-cursor-` actions move the
caret to the start of a match instead, and keep the mode you are in. In Select
they extend the selection.

| Action | Vim key | What it does |
| --- | --- | --- |
| `search-cursor-forward`, `search-cursor-backward` | `/`, `?` | Asks for a [regular expression](key-bindings.md#regular-expressions). Press `Enter` without typing to use the last one again |
| `search-cursor-word-forward`, `search-cursor-word-backward` | `*`, `#` | Searches for the word at the caret, or the next one on the line |
| `search-cursor-repeat`, `search-cursor-reverse` | `n`, `N` | Goes to the next match, in the same or the opposite direction |

They search the whole text and wrap around at the end. A count picks a later
match.

<a id="notes-on-selections-and-text-objects"></a>

#### Select text for an operator

An operator such as Vim's `d` waits for something to act on. These actions
select it, following Vim's rules for each operator:

| Action | Vim keys | What it selects |
| --- | --- | --- |
| `select-word-for-operator` | `y w`, `> w` | Up to the next word. The last word stops at the end of its line |
| `select-word-for-delete` | `d w` | The same. If that covers several lines and would leave only blanks on them, it takes those lines whole |
| `select-word-for-change` | `c w` | Up to the end of the word |
| `select-lines-for-operator` | `d d`, `y y` | As many whole lines as the count |
| `select-lines-down-for-operator`, `select-lines-up-for-operator` | `d j`, `d k` | The caret's line, and as many lines below or above as the count. Fails when there is none |
| `select-lines-for-delete` | `2 D` uses it | Extends a selection over several lines to whole lines, if only blanks would be left on them |
| `select-around-word-keep-indent` | `d a w` | The word and the space beside it, but not the line's indentation |

The `-long-word-` actions do the same for WORDs. The [Vim
preset](vim-preset.md#keys) chapter has examples of the rules.

#### Select an HTML or XML tag

`select-inside-tag` selects what is between an opening and a closing tag, and
`select-around-tag` takes the tags too. A count of 2 picks the tag around that
one. If you run `select-inside-tag` again, it adds the tags, and then goes on
to the tag around them. In the Vim preset these are `i t` and `a t`.

They read only the text, so they work in any file. Tags without a partner are
skipped. When there is nothing between the tags, `select-inside-tag` selects the
opening tag. Tag names can have only ASCII letters, digits and `:`, `_`, `.`, `-`.

#### Go back to the last selection or insert

`select-last-visual` selects again what you last selected in Select or Visual
mode in this buffer, and `insert-at-last-insert` enters Insert where you last
stopped typing. Both places
move along when you edit the text before them. Reloading the file forgets them.
In the Vim preset they are `g v` and `g i`.

<a id="notes-on-modes-macros-and-repeat"></a>

#### Repeat a change or a macro

There are two actions for [repeating a
change](key-bindings.md#repeating-a-change):

| | `repeat-last-change` | `repeat-last-change-command` |
| --- | --- | --- |
| Used for `.` in | The Runyte preset | The Vim preset |
| The last command changed nothing, such as a cut on an empty line | Repeats the change before it | Repeats that command |
| A count before `.` | Replaces the count you typed before the change | Also replaces a count typed in the middle, such as the 2 in `d 2 w` |
| A count before `.`, when the change started in Select or Visual | Goes to the first key of the change, such as the `x` in `x d` | Is ignored |

`macro-replay-or-last` asks for the macro's register, and `@` there means the
one you replayed last. `macro-replay-last` replays that one without asking.

<a id="action-limits"></a>

#### Limits

These keep one key from blocking the editor. Most actions that reach their
limit change nothing. `insert-counted` keeps the copies it has already made, the
`block-` actions that enter Insert keep what you typed on the top line, and the
`number-` actions leave out only the number that is too long.

| Action | Limit |
| --- | --- |
| `match-pair`, tags | 65,536 characters from the caret or selection |
| `number-` actions | Lines of 65,536 characters, and decimal numbers of 38 digits |
| `block-` actions | 4,096 lines, 65,536 columns, and about 262,000 characters in the lines of the rectangle |
| `reindent` | Files of 4 MiB, and 16,384 selected lines |
| `insert-counted` | A count of 10,000, and 1 MiB of text. With keys such as `Enter`, `Backspace` or `Tab` while you type, the limit depends on the size of the file and the count: `3 i` with one `Backspace` works up to about 10,000 characters |

<!-- navigation -->
[Contents](README.md) · [Previous: Key binding reference](key-binding-reference.md) · [Next: Themes](themes.md)
