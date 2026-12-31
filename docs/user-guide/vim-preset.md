## The Vim-style preset

If your hands know Vim, you don't have to learn Runyte's keys first. Runyte
ships a second **preset** - a complete set of modes and key bindings - that
gives you Vim's keys: `dd` deletes a line, `ciw` changes a word, `V` selects
lines, `q` records a macro, and so on.

To turn it on, open the settings page with `Space o o` and choose `vim` for
`keys.preset`. Or write it in your configuration file:

```yaml
keys:
  preset: vim
```

When you save it on the settings page, the keys change straight away. The page
updates `keys.preset` in your configuration file.

The preset is Vim-*style*, not Vim-compatible. Runyte is still a
selection-first editor underneath. The preset gives you Vim's keys and, in the
cases it covers, Vim's results, but the menus, pickers, and buffer types are
still Runyte's. The differences we accept are listed
[below](#accepted-differences).

### What the preset is

The preset is ordinary configuration, built into the editor: a `buffer-types`
section and a `key-tables` section. Your own configuration goes on top of it.

A table you write under `key-tables` merges its properties over the preset's table
of the same name, and an empty value (`~`) keeps the preset's value.

A key you bind to an action in a table replaces the preset's binding for that
key, however you spell it. It also removes the preset's keys that it is a prefix
of, or that are a prefix of it. For example, binding `Z` alone in `vim-normal`
removes the preset's `Z Z` and `Z Q`. The preset's other keys in that mode stay.

A longer key also takes the place of a key that Runyte binds in a table yours inherits.
This gives `x x` to undo, and `x` alone now waits for the next key. The `Key bindings`
notification says which keys yours hides:

```yaml
keys:
  preset: vim
key-tables:
  vim-normal:
    bind:
      x x: undo
```

Vim's operators are such keys too. With `d d` in `vim-normal`, `d` no longer waits for a
motion, so `d w` is gone.

A key that only [takes you out of a mode or opens the command
palette](key-binding-advanced.md#how-null-and-inheritance-combine) stays, such as `:`, or
`v` in Visual. Your longer key is reported and left out.

A shorter key can meet a longer one in a table that inherits yours. The directory tree and the
changes tree have a `g g` of their own, so `g` in `vim-normal` needs a `null` in both.
Their own `g` menus stay:

```yaml
keys:
  preset: vim
key-tables:
  vim-normal:
    bind:
      g: undo
  directory-tree-normal:
    bind:
      g: null
  changes-tree-normal:
    bind:
      g: null
```

Without the two `null` lines your `g` is left out, and the `Key bindings` notification
names the tables that need them.

A `null` removes only that exact key. `Z: null` in `vim-normal` keeps `Z Z` and
`Z Q`. To remove a menu, give each key in it `null`.

A mistake in your `key-tables` or `buffer-types` doesn't turn off the
Vim preset. Runyte leaves out the part with the mistake, which can be one key,
a table, or a whole section. If you bind one of the preset's keys and your
binding has a mistake, the key keeps the preset's binding. The `Key bindings`
notification says what was left out.

`keys.variables` and the other `keys` settings work as they do with the Runyte
preset, and all of the Runyte preset's
[variables](key-binding-reference.md#key-variables) are there. The Vim preset
declares none of its own: its `g`, `z`, `m`, `i` and `a` are written as Vim spells
them. Moving `Goto`, `Match` or `View` moves Runyte's keys under them and leaves
Vim's own keys where they are.

Your configuration file is never rewritten to include the preset. Help and
key hints show the same bindings the keys run, and the
[action reference](actions-reference.md) describes each action the preset
binds.

### What stays from Runyte

Normal and the Visual modes inherit Runyte's shared modal keys, so the
`Space` menu, the `Ctrl-w` window menu, `Alt-o`/`Alt-i`, `Ctrl-s` and the
multiple-cursor keys keep working wherever Vim does not use the key. In
Insert, `Ctrl-w` deletes the previous word instead of opening the window
menu. `:` opens the command palette.

In Normal mode, `Alt-c` adds a cursor below and `Alt-C` (`Alt-Shift-c`) adds
one above, at the same column, skipping lines too short to hold it. Repeat
the key to add more cursors, then press `i` and type to edit all of them.
`Esc` leaves Insert mode; another `Esc` in Normal keeps only the primary
cursor. `C` keeps its Vim meaning: change to the end of the line.

Specialized buffer types (directory listings, the directory tree, help,
settings, the Git pages, terminal review, rendered Markdown, comparisons)
keep their own preset mode, which inherits the Vim keys. A buffer type's
own keys, such as `Enter` or `-` in a directory listing, take precedence.
Media and PDF pages keep their Runyte keys, which already
follow Vim's: `h j k l`, `Ctrl-f Ctrl-b Ctrl-d Ctrl-u`, `gg`, `G`, and `q` or
`Esc` to go back.

### Keys

The modes are `NORMAL`, `VISUAL`, `V-LINE`, `V-BLOCK`, `INSERT` and `REPLACE`.

| Area | Keys |
| --- | --- |
| Motions | `h j k l` `w b e W B E ge gE` `0 ^ $` `gg G` (with counts) `f t F T ; ,` `% { }` `H M L` `Ctrl-d Ctrl-u Ctrl-f Ctrl-b` |
| Search | `/ ? n N * #` |
| Operators | `d c y = > < g~ gu gU`, doubled for whole lines (`dd`, `>>`, …), with counts and registers |
| Text objects | `iw aw iW aW ip ap it at` and the pair objects `( ) b { } B [ ] < > " ' `` ` `` |
| Edits | `x X s S D C Y r J ~ p P u Ctrl-r .` |
| Numbers | `Ctrl-a Ctrl-x`; in Visual also `g Ctrl-a g Ctrl-x` |
| Insert | `i a I A o O` with counts, `R`, `gi`; in Insert `Ctrl-w Ctrl-r Ctrl-t Ctrl-d Ctrl-n Ctrl-o` |
| Visual | `v V Ctrl-v gv o`; Visual-block adds `O I A c s C r d x D y p P ~ u U > < J =` |
| Registers and macros | `"x` before an operator, `q` to record, `@` to replay (`@@` replays the last) |
| View and jumps | `zz zt zb Ctrl-e Ctrl-y Ctrl-o gd gr` |
| Files | `ZZ ZQ` |

`h`, `l`, Left and Right stay within the row in Normal mode, in Visual mode
and after an operator, and a count that goes further stops at the row's edge.
`dl` on a row's last character deletes it. When the motion cannot move, the
operator runs on nothing, as in Vim: `dh` at a row's first column changes
nothing, and `ch` there, or `cl` on an empty row, enters Insert mode. The same
holds for `0` and `^`, and for `$`, `D` and `C` on an empty row.

A change of whole rows, such as `cc`, `S`, `cj`, `cip` or `Vc`, leaves one
empty row to type on and yanks the rows as lines. It also removes the first
row's indentation, as Vim does with `autoindent` off.

A final line break ends the last row, so in Normal mode, in Visual mode and
after an operator the cursor does not move onto the empty row shown after it:
`j` stops on the last row, and `dd` there leaves the cursor on the row above.

Cancelling `:`, or another prompt opened from Visual mode such as a rename,
returns to Normal mode with the cursor at the start of the selection, as in
Vim. `gv` selects the area again. A command run from the prompt still gets the
selection.

After an operator, `j`, `k`, Down and Up take whole rows. With no row to move to,
the command fails and changes nothing, as in Vim: `dj` on the last row, `dk` on
the first, or `2dd`, `2S` or `2Y` on the last. A count that can move at all stops
at the first or last row. With several cursors the command fails only when
none of them can move; otherwise those that cannot are removed.

`.` repeats the last change command, even one that changed nothing: after an
`x` on an empty row it repeats the `x`, not the change before it. A command
that failed, such as an operator whose motion found nothing, is not repeated,
and a repeat that fails does not type the change's text. A count on `.`
replaces the count the change was given, before the operator or before the
motion, and later repeats keep it: `d2w3..` deletes two, three and three words.
After a Visual change the count is ignored.

A count can come before a register or after it, and one in both places
multiplies: `2"add` and `"a2dd` delete two rows, and `2"a2dd` deletes four.
Escape, an unbound key or another command drops the register with the count, so
after `"a3` and Escape a `dd` leaves register `a` alone. Escape cancels an
operator with them, whatever it is waiting for: after `df`, `yi` or `2d3` and
Escape, `w` only moves.

The cursor ends where Vim leaves it. After an operator on whole rows that is the
first non-blank character: `dd` goes to the row that takes the deleted one's
place, and `>>` and `Vj>` to the first row they shift. `yy` does not move it. `p`
and `P` go to the pasted rows' first non-blank character or to the last character
of text pasted within a row, and `J` to where the last row was joined. `j` and `k`
return to the column they started from when they reach a row that has it, and
after `$` they stay at row ends. `u` and `Ctrl-r` go to where the change began, or
to the first row it changed when that is elsewhere.

A count on `$`, `D` and `C` goes to the end of the row that many rows down,
counting the cursor's own: `2D` deletes the rest of this row and the next row. On
the last row it fails. A count on `J` is the number of rows to join. `2diw` and
`2daw` take two objects, where `iw` counts the space between two words as one.
Visual `2p` pastes two copies. `3v` selects three characters, `3V` three rows, and
`20zz` goes to row 20 first, as `zt` and `zb` do. A count stops at 999999, and so
does the product of two.

`w`, `W`, `b` and `B` stop on empty rows, which Vim counts as words, and
cross rows that hold only spaces or tabs. In Visual mode they reach the same
place as in Normal mode, and the selection includes the character under the
cursor: `v w d` on `foo bar` leaves `ar`. A Visual selection that ends on an
empty row, whichever motion reached it, includes that row's line break when it
is deleted, changed, yanked or replaced. After an operator, `b` and `B` also
stop on empty rows: `db` from the start of a row onto an empty row deletes
that row, and `cb` there replaces it.

`e`, `E`, `ge` and `gE` reach the same place in Normal mode, in Visual mode
and after an operator, so `de` deletes through the word end even when it lies
on a later row. An operator's `e` or `E` with no word end left to reach still
takes the character under the cursor, so `de` on the last character of the
text deletes it and `ce` changes it; on an empty last row there is no
character to take, and the operator is cancelled. The word motions and the
operators' `w` read words as Vim does: a carriage return inside a row, a
vertical tab, a form feed and a next-line character (U+0085) are punctuation,
and a zero-width space is blank, where Runyte's preset reads the first four as
whitespace and the last as punctuation. The word objects `iw`, `aw`, `iW` and
`aW` still read words Runyte's way.

In every preset, ideographs, hiragana, katakana, hangul and emoji are separate
kinds of word, as in Vim, so `w` stops inside Chinese and Japanese text. `*` and
`#` end a word where its kind changes too: `*` on `日本` finds the one in
`日本は` and passes over `日本語`.

`cw` and `cW` change through the word end when started on a word. When
started on a space, a tab or an empty row, they change up to the next word,
leaving it intact. Counts apply to the word motion in either case. The
details follow Vim:

- From a space, a tab or an empty row, each empty row counts as a word, and
  the last counted word stops at the end of its row instead of reaching into
  the next one. From any other character, empty rows are skipped like other
  whitespace.
- A count that runs past the last word changes to the end of the last row,
  keeping the final line break.
- When the change starts in a row's indentation and would end at the start of
  a later row, it replaces the rows from the starting row's first column, as
  `cc` does. This matches Vim with `autoindent` off; with it on, as in
  Neovim by default, the indentation is kept.

The other operators (`dw`, `yw`, `>w`, `g~w` and so on, and their `W` forms)
take `w` as Vim does under an operator:

- The last counted word stops at the end of its row, so `dw` on a row's last
  word deletes to the end of the row and keeps the line break and the next
  row. Earlier counts cross rows, and each empty row counts as a word.
- `dw` on an empty row deletes the row, unless it is the last row.
- A `d` that spans rows, starts at or before the first non-blank of its row
  and leaves only blanks after it deletes the rows whole: `d2w` at the start
  of `foo` on rows `foo` and `bar` deletes both rows. `y2w` there yanks the
  same text as characters, as Vim does.

`>` and `<` shift rows as Vim does with `shiftwidth` equal to `tabstop`:
`editor.tab_width` is both, and `editor.indent` takes the place of `expandtab`.
Each row's indentation is measured in columns and rewritten whole in that style.
A count in Visual is the number of levels: `V3>` shifts three. An operator's
count goes to its motion or object, so `3>>` shifts three rows by one level.

#### Visual-block

`Ctrl-v` selects a rectangle of display columns. Runyte draws it as one
selection per row, so the rectangle stays visible on short rows, rows with
tabs and rows with wide characters. Motions move the active corner; `o` and
`O` switch corners; `$` makes the right edge follow each row's end. `I`, `A`
and `c` type on the top row and copy the insertion to the other rows when
Insert ends. A yank remembers that it was a block, so `p` and `P` paste it
back as a rectangle, padding short rows. In Visual-block, `p` and `P` replace
the block with the register and put the block in the unnamed register. Wide characters across the block's
edge become spaces when the block is cut, and move to the right of text
inserted or pasted at that edge; a tab across the edge is split.

### Accepted differences

These differences are deliberate. Each one is pinned by the acceptance suite
(`tests/vim_prototype.rs`), which checks every other case against Vim.

- **The cursor is a selection.** In Normal mode the cursor is a one-character
  selection, and the multiple-selection keys of the Runyte preset still work.
  Visual-block is shown as one selection per row.
- **`l` and `$` in Visual mode stop on the row's last character.** Vim's go one
  further, onto the line break, so there `v $ d`, or `v l d` on a row's last
  character, also joins the next row; here they leave the line break.
- **An empty last row needs its own line break.** In text with no final line
  break, such as a new buffer, Enter at the end opens an empty row, and deleting
  the last row's characters leaves one. The cursor can stay there, and Visual mode
  started there selects that row, but once the cursor or selection has left it, `j`
  and `G` stop on the row above, because the break before the empty row is now
  the text's final one. Vim still counts that row.
- **Down or a click in Insert mode reaches the empty row** shown after a final
  line break. After `Esc` the cursor is still there, and the row acts as an empty
  last row does in Vim: typing starts a new last row, and `dd` removes the final
  line break.
- **Symbols are read as Unicode reads them.** `×` is punctuation, and `²` and
  `ª` are part of a word. Vim's `iskeyword` default, a range of bytes, has them
  the other way about, and `iskeyword` cannot be changed here.
- **CJK words follow Vim's, with a few corrections.** A long vowel mark joins the
  kana before it, so `らーめん` is one word. `々` and `〇` are ideographs. The
  middle dot `・` separates katakana words. Halfwidth katakana, hangul jamo
  and the ideographs Vim's table omits are read as their script rather than as
  Latin letters. A keycap such as `1️⃣` is an emoji, and the cursor takes an
  emoji sequence such as `👩‍💻` as one character.
- **Undo of a doubled operator keeps the column.** After `dd`, `>>` or `==` and `u`,
  or a later `Ctrl-r`, the cursor is in the row and column it was in, and after `cc`
  in the row's first column. Vim's is on the row's first non-blank character.
- **A count on a text object stays small.** On `iw`, `aw`, `iW` and `aW` it stops
  at the row's end, where Vim goes on to the next row. `it` and `at` take a count as
  in Vim. The other objects ignore it.
- **A block starts from the cursor's own column.** `Ctrl-v` does not carry in the
  column `j` and `k` would return to, or row ends after `$`, so the block does not
  widen to them on a longer row.
- **A count on `v`, `V` or `Ctrl-v` is always a number** of characters, rows or
  columns. Vim multiplies the size of the last Visual area.
- **Yanking nothing keeps the register.** `yh` or `y0` at a row's first column,
  or `yl` or `y$` on an empty row, leaves the register alone; Vim empties it.
- **A count and a register on `.` replace the change's own.** `3"b.` repeats
  the change with a count of three, into `b`. Vim applies the count twice, as
  nine, and keeps a register that the change was given.
- **No ex command line.** `:` opens Runyte's command palette. Ex ranges,
  `:normal`, `:s` and `:g` are not available.
- **Search uses Runyte's regular expressions**, the syntax of the Rust
  `regex` crate, not Vim's magic patterns.
- **`=` reindents from syntax.** It uses syntax-tree indentation queries for
  Rust, JSON and Python. For other text it keeps each row's indentation rather
  than copying the previous row's. Where it cannot run, as in plain text, it
  fails with a message: the cursor goes to the first row, and `.` does not
  repeat it.
- **`%` and the pair objects use a bounded text scan** without a syntax tree:
  quoted delimiters count as delimiters and escaped delimiters are skipped.
  The `it`/`at` tag scanner is bounded too; its limits are listed in the
  [action reference](actions-reference.md#action-limits).
- **Most rows decide a file's line endings.** Vim reads a file as `dos` only
  when every row ends in CRLF. Runyte does so when
  [most rows](files-and-buffers.md#line-endings) do, so a single LF row does
  not show `^M` on all the others.
- **No named marks.** `'` and `` ` `` are not bound, and `m` keeps Runyte's
  match and surround menu (`m m` jumps to the matching bracket). `gv` and `gi` use
  positions the buffer keeps for them, which follow edits: an insert earlier
  on the same line moves the remembered Visual area, where Vim keeps its old
  columns.
- **`.` after a Visual-block edit replays its keys**, so a block made with a
  word motion is measured again against the current text; Vim repeats a
  block of the same size.
- **Number formats are fixed.** `Ctrl-a` and `Ctrl-x` read decimal, `0x`
  hexadecimal and `0b` binary numbers, as Vim does with `nrformats=bin,hex`.
  Decimal numbers beyond 38 digits are refused rather than clamped;
  hexadecimal and binary numbers wrap as unsigned 64-bit values.
- **Insert-mode completion** is Runyte's language-server completion on
  `Ctrl-n`, not Vim's keyword completion.

<!-- navigation -->
[Contents](README.md) · [Previous: Key bindings](key-bindings.md) · [Next: Files and buffers](files-and-buffers.md)
