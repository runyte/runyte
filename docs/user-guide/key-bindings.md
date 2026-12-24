## Key bindings

Runyte is **selection-first**. You select some text, then say what to do with
it. Press `w` and the next word is selected. Press `d` and it is deleted. In
Vim you would type `d w`, the command first. In Runyte the order is the other
way round, so you see what is about to change before you change it.

A selection can be one character or the whole buffer, and you can have many
at once. A search selects every match, and the next edit changes all of them.
Most of editing is choosing the right selection. The edit itself is usually
one key.

The keys shown here are Runyte's defaults. You can change them in the `key-tables`
section of the configuration, see
[Custom key bindings](custom-key-bindings.md#custom-key-bindings). Help, key
hints, and messages always show the keys you actually have. Upgrading a
configuration from 0.5? See [Migrating to 0.6](migrating-to-0.6.md). Other chapters
cover the keys of their own buffer types, such as
[Files and buffers](files-and-buffers.md#files-and-buffers),
[Terminals](terminals.md#terminals), and [Git](git.md#git).

#### Try it

Open any text file. Nothing is saved until you press `Ctrl-s`.

1. Put the caret at the start of a word and press `w` `d`. The word and the
   space after it are gone.
2. Press `x` `d`. The whole line is gone.
3. Press `s`, type a word that appears a few times, and press `Enter`. Every
   match is selected. Press `c`, type a new word, and press `Esc`. Every match
   has changed.
4. Put the caret inside a pair of parentheses and press `m i (`. Everything
   between them is selected. Press `d` to delete it.
5. Press `u` a few times to undo all of it.

### Help and discovery

| Key | Action |
| --- | --- |
| `Space ?` | Open help for the current buffer type |
| `Space h k` | Describe a key sequence without running it (`:describe-key`) |
| `Space h a` | Browse every action and what it does (`:browse-actions`) |
| `Space h m` | Show the active mode's properties and where they come from (`:describe-mode`) |

`Space h` is the Help prefix. After looking up a binding, `:copy-key-binding`
copies its YAML configuration so you can paste it into your own.

### Editing

These keys work in Normal and Select modes. The table lists every one-key
binding in those modes, then the common prefixed keys. The explorer's own keys
are under [Directory buffers](files-and-buffers.md#directory-buffers), and
Insert-mode keys under [Insert and Replace modes](key-bindings.md#insert-and-replace-modes).

| Key | Action |
| --- | --- |
| `Shift-Left` / `Shift-Right` | Go to the previous / next running persistent session (`mux` only) |
| `h` / `j` / `k` / `l`; `Left` / `Down` / `Up` / `Right` | Move left, down, up, right |
| `w` / `b` / `e` | Next word / previous word / word end |
| `W` / `B` / `E` | The same for long words, which run up to whitespace |
| `f` | Find the next typed character in the buffer |
| `F` / `t` / `T` | Find backward, or move until a character forward / backward |
| `Home` / `0`; `^`; `End` / `$` | Start / first non-whitespace / end of line |
| `Ctrl-b` / `Ctrl-f`; `Ctrl-u` / `Ctrl-d` | Page up / down; half-page up / down |
| `PageUp` / `PageDown` | Page up / down |
| `gg` / `ge` or `G` | Start / end of file |
| `gf` | Open the file path or link under the cursor, or exactly the selected path. On a Markdown link to `#heading` or `file.md#heading`, go to that heading. See [Opening files and links](files-and-buffers.md#opening-files-and-links) |
| `gw` | Label the words on screen - one key for nearby words, two for farther ones - then type a label to jump there |
| `gt` / `gc` / `gb`; `H` / `M` / `L` | Move to the top / center / bottom of the visible window |
| `i` / `a` / `I` / `A` | Insert before / after the cursor, or at the start / end of the line |
| `o` / `O` | Open a line below / above |
| `r` / `R` / `~` | Replace one character / enter Replace mode / toggle case |
| `v` | Toggle Select mode |
| `x` / `X` | Grow the selection by whole lines below / above, never shrinking |
| `%` | Select the whole buffer |
| `C` / `Alt-C` | Add a cursor on the nearest line below / above that has a character at the cursor's column |
| `V` / `Alt-V` | Add a cursor on the next / previous line, padding short or empty lines with spaces to the same column |
| `;` / `Alt-;` | Collapse selections to carets / flip their direction |
| `,` / `Space s c` / `Alt-,` | Keep only the primary selection / drop the primary selection |
| `)` / `(` | Make the next / previous selection primary |
| `Alt-)` / `Alt-(` | Rotate the selections' contents forward / backward |
| `&` | Pad with spaces until every cursor is in the same column |
| `_` | Delete trailing whitespace from every selected line; `%` then `_` cleans the whole buffer |
| `Alt-_` | Shrink every selection to leave out whitespace at its ends, without changing the text |
| `Space p .` | Show or hide dim `·`, `→`, and `¬` markers for spaces, tabs, and line endings |
| `d` / `c` | Delete / change the selection, or the character under a bare caret, after yanking it. After `x`/`X`, `d` cuts whole lines. `delete-selection` and `delete-selection-for-change` do the same without yanking and have no default key |
| `y` / `p` / `P` | Yank the selection or the character under the caret / paste after the caret / paste before it. With a range selected, `p` and `P` replace it |
| `Y` | Yank every line the selection touches, as whole lines |
| `>` / `<` | Indent / unindent the selected lines by one `editor.tab_width`, or by a count of levels (`3>`), in the `editor.indent` style |
| `J` | Join the selected lines with a space, or pull the line below up |
| `Ctrl-c` | Comment or uncomment every line the selection touches; also works in Insert mode |
| `u` / `U` | Undo / redo |
| `.` | Repeat the last change at the current selections |
| `Alt-u` / `Alt-U`; `Space s u` / `Space s U` | Undo / redo selection changes, back to the last text edit |
| `s` / `/` | Search with an escaped literal, ignoring case / with a regular expression |
| `n` / `N` | Go to the next / previous match |
| `*` | Select every occurrence of the word or selection under the caret |
| `Ctrl-o` / `Ctrl-i`; `Alt-o` / `Alt-i` | Jump back / forward through every place you have been; jump back / forward to another buffer |
| `Tab` | Open actions for the selection or row under the caret |
| `Ctrl-s` | Save |
| `Ctrl-C` (Ctrl-Shift-c) | Copy the selection to the system clipboard |
| `Cmd-c` (macOS) | Copy the selection to the system clipboard |
| `Ctrl-v` / `Alt-v` | Paste from the system clipboard. An image is saved in the workspace and linked from the text. Also works in Insert mode |
| `:` | Open the command palette |
| `\|` | Reserved for shell pipes; use `:pipe <shell-command>` |
| `<n>` before a command | Repeat a motion or command `<n>` times |
| `<n>gg` / `<n>G` | Go to line `<n>` |
| `"` then a register | Use a named register for the next command; uppercase appends and `_` discards. Cancelling the command, or an unbound key, drops the register along with the count |
| `Space m …` | Record, replay, and list macros; see [Macros](key-bindings.md#macros) |
| `mm` | Jump to the matching bracket |
| `m i …` / `m a …` | Select inside / around a word, paragraph, pair of brackets or quotes, function, type, or argument; see [Text objects](key-bindings.md#text-objects) |
| `m s …` / `m r … …` / `m d …` | Add / replace / delete the pair around each selection; see [Surround editing](key-bindings.md#surround-editing) |
| `z…` / `Z…` | Align and scroll the view |
| `Esc` / `Ctrl-\` (`Ctrl-4` on legacy terminals) | Return to Normal mode |

`zj` and `zk` scroll by one row, and move the cursor only when it reaches the
edge of the scroll margin. `Z` stays in a scrolling mode, so you can keep
pressing `j` and `k`. `Esc` or `Enter` leaves it where you are.

#### Selecting motions

In Normal mode, `w`, `b`, `e`, `W`, `B`, `E`, `f`, `t`, `F`, and `T` select
the text they cross, as in Helix. Then the next key acts on it:

| Keys | Result |
| --- | --- |
| `w d` | Delete a word and the space after it |
| `e c` | Change to the end of the word |
| `w p` | Replace the word and the space after it with the register |

`w` selects through the space after the word, `e` to the end of the next word,
and `b` back to the start of the previous one. `f` selects through the
character it finds, and `t` up to it. These selections never cross a line
break. In Select mode motions extend the selection instead: `v w` takes `one `
from `one two`, as in Helix, whether or not `editor.selecting_motions` is on.

If you prefer motions that only move the caret, set
`editor.selecting_motions: false` and select with `v` first: `v e d` deletes to
the end of the word. An explicit `key-tables.text-normal.motions` setting takes priority,
see [Mode properties](key-binding-reference.md#mode-properties).

#### Selecting whole lines

`x` selects the current line, and each further press adds the line below. `X`
does the same upward. Neither drops a line already selected, so `x x X`
selects three lines.

| Key | Action | Effect |
| --- | --- | --- |
| `x` | `select-line` | Snap to whole lines, then grow downward |
| `X` | `extend-line-above` | Snap to whole lines, then grow upward |
| - | `extend-line-below` | Same as `select-line`, for your own bindings |
| - | `select-line-up` | The older upward behaviour, which walks the edge of the selection |

The selection is **linewise**: `d`, `y`, and `p` act on whole lines. Copying it
to the system clipboard includes the newline, so on a line containing `alpha`,
`x` then `Space c y` copies `"alpha\n"`, not just `"alpha"`. A motion makes it
an ordinary selection again.

#### Yank and paste

`y` copies the selection into a register and `p` pastes it. After `y`, the
selection collapses to a caret on the last character copied, so `y` then `p`
duplicates the text. `Y` copies whole lines. `Space c y` copies to the system
clipboard instead, and leaves the selection alone.

`p` and `P` depend on what is selected:

| Selection | `p` and `P` do |
| --- | --- |
| A bare caret | `p` pastes after the caret, `P` before it |
| A range holding text | Replace that text |
| A bare caret, linewise register (from `x y` or `Y`) | `p` pastes whole lines below, `P` above |
| A characterwise selection, linewise register | Replace exactly the span, without the register's final line ending |
| An `x`/`X` selection or a custom linewise mode, linewise register | Replace whole lines |

The pasted text stays selected and the register is not used up, so you can
paste over one range after another. After a search, `p` replaces every match.
`Space c p` and `Space c P` paste from the system clipboard in the same way.
In a terminal, `p` and `P` send the register to the program.

##### Actions for your own bindings

`y` and `Y` run `yank` or `yank-line`, then `selection-collapse` and `mode-enter
normal`, and `p` and `P` run `paste-after-or-replace` and
`paste-before-or-replace`, then enter Normal mode. The parts, and
`paste-after`, `paste-before`, `replace-with-register`, and `terminal-paste`,
can go into programs such as `[yank, indent]`, see
[Custom key bindings](custom-key-bindings.md#custom-key-bindings).

#### Repeating a change

`.` repeats your last change at the current selections. A change is everything
from Normal mode back to Normal mode: the selection, the command, and any text
typed up to `Esc`. A count before `.` replaces the original count. The repeat
is one undo step. Moving around, prompts, the mouse, and undo don't replace the
change to repeat. In the explorer, `.` shows hidden files instead.

#### Selection history

`Alt-u` (`selection-undo`) brings back a selection you lost to a motion, `Esc`,
or a collapse. `Alt-U` (`Alt-Shift-u`, `selection-redo`) goes forward again.
`Space s u` and `Space s U` do the same. The text never changes. History is
kept per pane and per buffer, and any text change starts a new one.

#### Pasting images

`Ctrl-v` and `Alt-v` paste from the system clipboard. In Insert and Replace
mode you can keep typing afterwards. In Normal and Select you are back in
Normal mode. The `clipboard-paste` action on its own leaves the mode alone.

When the clipboard holds an image, Runyte saves it under
`.runyte/cache/images/` in the workspace and writes a numbered Markdown link to
it, such as `[Image 1](.runyte/cache/images/1f0a2b3c4d5e6f70.png)`. This is
handy for writing a prompt for an AI agent. The number continues after the
highest `[Image N]` in the document, and `?` shows the link as **Image 1**. A
path with a space or a parenthesis is written in angle brackets,
`[Image 1](<My Notes/a (copy).png>)`.

If the clipboard holds no image, Runyte pastes text, exactly like `Space c p`.
A clipboard that offers text and a picture counts as text, because copying
spreadsheet cells, for example, attaches a picture of them. In Terminal Insert
both keys go to the program.

Note that `.runyte/` is not tracked by Git, and nothing promises to keep the
images. Move an image into the repository if a document should keep it. The
files are private to you (`0700` directories and `0600` files on Linux and
macOS). On Windows, images up to 64 MiB are read.

<a id="insert-mode"></a>

### Insert and Replace modes

| Mode | Entered with | Typing |
| --- | --- | --- |
| Insert | `i`, `a`, `I`, `A`, `o`, `O`, `c` | Adds text at every caret |
| Replace | `R` | Overwrites the character ahead of each caret |

`Esc` returns to Normal mode. After `a`, `A`, `o` or `O` the caret rests on
the last character you typed. After `i`, `I`, or `c` it rests on the character
the text went in front of. If you move the caret in Insert mode, it stays where
you put it.

Keys in Insert and Replace modes:

| Key | Action |
| --- | --- |
| `Shift-Left` / `Shift-Right` | Go to the previous / next running persistent session (`mux` only) |
| `Esc` / `Ctrl-\` (`Ctrl-4` on legacy terminals) | Return to Normal mode |
| `Backspace` / `Shift-Backspace`; `Delete` | Delete back to the previous indentation stop in leading whitespace, otherwise the previous character / delete the next character |
| `Alt-Backspace` / `Alt-Delete` | Delete the previous / next word |
| `Ctrl-u` / `Ctrl-k` | Delete to the start / end of the line |
| `Enter` / `Ctrl-j` | Insert a newline, keeping the indentation and adding a level where the syntax calls for it |
| `Tab` / `Shift-Tab` | Indent in the configured style / in the other style (`spaces` to the next tab stop, or one tab) |
| `Left` / `Down` / `Up` / `Right` | Move the caret |
| `Home` / `End`; `PageUp` / `PageDown` | Move to the start / end of the line; move by a page |
| `Ctrl-x` | Ask the language server for completions |
| `Ctrl-c` | Comment or uncomment the lines holding the carets |
| `Ctrl-s` | Save |
| `Ctrl-C` (Ctrl-Shift-c) | Copy the selection to the system clipboard |
| `Cmd-c` (macOS) | Copy the selection to the system clipboard |
| `Ctrl-v` / `Alt-v` | Paste from the system clipboard; an image is saved in the workspace and linked |
| `Ctrl-w` then a pane key | Move to another pane without leaving Insert or Replace mode |

`Shift-Backspace` deletes like `Backspace`, so you can keep Shift held while
fixing uppercase text. In Insert mode, `Alt-Backspace` (Option-Backspace on
macOS) removes all the indentation before the caret in one press.

#### Replace mode

`R` enters Replace mode. What you type overwrites the characters ahead of the
caret, one for one. At the end of a line it appends instead, and `Enter` adds
a new line break. `Backspace` brings back what you overwrote. The whole
Replace session is one undo step. Lowercase `r` replaces a single character
from Normal mode.

#### Commenting lines

`Ctrl-c` comments or uncomments every line the selection touches, using the
language's line comment.

| Marker | Languages |
| --- | --- |
| `//` | Rust, C, C++, C#, Go, Java, JavaScript, TypeScript, TSX, Kotlin, Swift, Zig, Protobuf, PHP, JSONC |
| `#` | Python, Bash, TOML, YAML, CMake, Make, Dockerfile, HCL, Ruby, Elixir |
| `--` | SQL, Lua |
| `;` | INI |
| none | CSS, HTML, JSON, XML, Markdown - the key says so and changes nothing |

The marker goes at the indentation of the least-indented line. Uncommenting
removes the marker and at most one space after it: `// x` and `//x` both
become `x`. A partly commented block becomes fully commented first, so a
second press always undoes the first. In Insert mode `Ctrl-c` acts on the line
of each caret.

#### Auto-closing pairs

`editor.auto_close` is off by default. Turn it on in the settings
(`Space o o`) to pair typed `()`, `[]`, `{}`, single quotes, and double quotes
in Insert mode. Typing the closing character moves past it, and `Backspace`
between an empty pair removes both. A quote after a letter stays single, so
apostrophes in words are left alone.

#### New lines and indentation

`editor.tab_width` and `editor.indent` set the indentation. You can override
them per language or file pattern, see
[Indentation overrides](configuration.md#indentation-overrides). In Insert
mode, `Tab` moves to the next tab stop, and `Backspace` in leading whitespace
goes back to the previous one.

| Key | Keeps | Adds |
| --- | --- | --- |
| `o` / `O` (Normal) | The line's exact indentation | Nothing |
| `Enter` (Insert) | The line's exact indentation | One level in the `editor.indent` style when the line opens a block: it ends with an opening bracket in a brace language, a Python header or YAML key ends with `:`, or it is a `case` label, a start tag, or a construct such as `else:` |

#### Markdown lists

Markdown lists continue on `Enter` while `editor.smart_newline` is on (the
default). Bullets keep their marker, numbered items count up, and `Enter` on an
empty item ends the list. `Enter` and `Backspace` renumber the items that
follow, unless the list is numbered `1.` throughout. A single `I.` or `V.`
counts as a letter unless the item before it uses Roman numerals. `Tab` on an
empty line below an item lines up with its text. This also works in the
scratch buffer while `editor.scratch_markdown` is on. With
`editor.smart_newline: false`, `Enter` keeps only the line's indentation.

### Search

Search has two flavours that behave the same way:

| Key | Flavour |
| --- | --- |
| `s` | Literal text, ignoring case. `foo(` and `a.b` find themselves, with no wildcards. |
| `/` | A regular expression, matching case unless the pattern says otherwise. Use it for wildcards or a case-sensitive search. |

When case matters, use `/` and escape any regex characters. To ignore case in
a `/` pattern, start it with `(?i)`.

#### How a search selects

Every search selects all its matches at once, with the cursor on the last
character of each.

| What you do next | Effect |
| --- | --- |
| Edit straight away | Changes every match |
| `n` / `N` | Selects only the next / previous match. More presses cycle through the results |
| Edit after `n` / `N` | Changes only the match you reached |
| A motion such as `e` | Turns the results into ordinary selections |

The primary match has its cursor in the Select colour. The status line shows
which match it is. `*` searches for the word or selection under the caret.
Bind `[search-set-from-selection, search-next]` to step to the next occurrence
without selecting all of them.

#### Preview while typing

While you type a pattern, every match is highlighted, and the pane scrolls to
the first one after the cursor. Nothing is selected until you press `Enter`.
`Esc` puts the pane back where it was.

#### Searching inside a selection

When at least two characters are selected - by `v` and a motion, `x`, `%`, or
an earlier search - the search looks only inside them, and `n`/`N` wrap
around inside them. So you can narrow step by step:

1. `x x x` selects three lines.
2. `s` finds the calls in them.
3. `/` picks out one argument.

Press `;` to collapse to a caret and search the whole buffer again.

#### Regular expressions

`/` hands the pattern to Rust's `regex` engine. The `/` key only opens the
prompt - it is not a delimiter, so there is no `/pattern/flags` form.

| Want | Write | Not |
| --- | --- | --- |
| Case-insensitive | `(?i)hello` | `/hello/i` |
| Case-sensitive | `Hello` (the default) | |
| Scoped flag | `(?i:hello) World` | |
| Across lines | `(?s)foo.*bar` or `foo\nbar` | |

| Inline flag | Meaning |
| --- | --- |
| `i` | Case-insensitive |
| `m` | `^` and `$` match at line boundaries |
| `s` | `.` also matches newline |
| `R` | CRLF-aware multiline boundaries |
| `U` | Swap greedy and lazy repetition |
| `u` | Unicode (on by default) |
| `x` | Verbose mode |

Character classes, alternation, groups, greedy and lazy repetition, anchors,
word boundaries, Unicode properties, `\d`, `\s`, and `\w` all work.
Look-around and backreferences do not. Capturing groups are accepted, but only
the whole match is selected. Buffer search can match across lines. Workspace
search works line by line, so `Space / /` cannot return a match that spans
lines. `:help regex` has more examples.

#### Search keys

`s` and `/` search this buffer. `Space / s` and `Space / /` do the same across
the whole project. `Space s` holds selection commands.

| Key | Action |
| --- | --- |
| `Space / s` | Search the workspace, ignoring case |
| `Space / /` | Search the workspace with a regular expression |
| `Space f` or `Space / f` | Open the Finder over files, buffers, and terminals by name or content. `Tab` switches between the two and `Ctrl-t` toggles the preview |
| `Space / a` | The same Finder over every file, including ignored ones |
| `Space / p` | The same Finder over every file below a path you type, inside the workspace or outside it |
| `Tab f` in a directory | The same Finder below the directory the explorer shows (`:directory-open-finder`) |
| `Space s c` | Keep only the primary selection |
| `Space s e` / `Space s b` | Put a cursor at the end / start of every selected line |
| `Space s a` or `&` | Pad with spaces until every cursor is in the same column |
| `Space s k` / `Space s r` | Keep / remove the selections matching a regular expression |

`:file-picker-directory` and `:fuzzy-grep-directory` search below the active
file or explorer directory. See also [The Finder](files-and-buffers.md#the-finder).

#### Workspace search

`Space / s` and `Space / /` search every file in the project and list the
results in a `[workspace search]` buffer, one `path:line:column` per row. Press
`Enter` on a row to open it. The results stay until the next search, so you
can visit as many as you like. The search runs in the background, and the
status line shows `Searching workspace` until it finishes.

Ignore files are not read, so a file Git ignores is still searched. `.git`,
`.runyte`, `target`, symlinks, and files larger than 4 MiB are skipped, and
`editor.show_hidden_files` applies.

### Layout and whitespace display

`Space p` holds the commands that change how text is shown, and the ones that
lay out the selected lines.

| Key | Action |
| --- | --- |
| `Space p .` | Show or hide whitespace markers for this session |
| `Space p s` | Turn soft wrap on or off for this session |
| `Space p w` | Hard-wrap each selection at `editor.hard_wrap_width` |
| `Space p r` | Reflow the selected prose at `editor.hard_wrap_width` |
| `Space p j` | Join the selected lines with text you type |
| `J` | Join the selected lines with a space |
| `Space p t` | Line up the columns of the selected table |

After an edit that adds or removes line breaks, the pane scrolls back to the
left edge if the caret still fits there.

#### Whitespace markers

`Space p .` shows:

| Character | Marker |
| --- | --- |
| Space | `·` |
| Tab | `→`, followed by enough cells to reach the same tab stop |
| LF or CRLF line ending | one `¬` |

A carriage return that is not part of a
[line ending](files-and-buffers.md#line-endings) is always drawn as `^M`. A
last line with no line ending has no marker. The markers are only drawn - the
text and the saved file don't change. The setting is
`editor.render_whitespace`.

#### Soft wrap

`Space p s` turns `editor.soft_wrap` on or off for this session. Long lines
then wrap at word boundaries at the edge of the pane, and the status line shows
`↪` before the cursor position. The text itself never changes.

Rendered Markdown pages always wrap, because
`editor.always_wrap_rendered_markdown` is `true` by default. Set it to `false`
to make them follow `Space p s` too. A line longer than 64,000,000 bytes is
never wrapped.

#### Hard wrap and reflow

| | `Space p w` (hard wrap) | `Space p r` (reflow) |
| --- | --- | --- |
| Width | `editor.hard_wrap_width` (80) | `editor.hard_wrap_width` (80) |
| Existing line breaks | Kept | Refilled; blank lines still separate paragraphs |
| Long words | Kept whole, unless one word is wider than the line | Kept whole |

In Markdown, reflow keeps headings, code blocks, quotes, tables, and separate
list items, and gives wrapped list items a hanging indent. In source files it
refills only `#` and `//` comment paragraphs, so it can't pull code into a
comment. The scratch buffer is reflowed as Markdown while
`editor.scratch_markdown` is on (the default).

#### Joining lines

`Space p j` is the opposite of `Space p w`. It removes the line breaks inside
the selection and asks what to put in their place.

| Typed | Result |
| --- | --- |
| `Space p j Enter` | Lines run together |
| `Space p j Space Enter` | Lines separated by a space |
| `Space p j`, any other text, `Enter` | That text, such as `, `, ` \| `, or a word, between the lines |

Select the lines first, with `x` for whole lines or `v` for part of them.
Whitespace around each removed break goes too, and the first line keeps its
indentation. One undo reverts the whole join.

`J` is the quick join from Vim and Helix. It joins the selected lines with one
space, or pulls the line below up when only one line is selected. A blank line
adds no extra space.

#### Formatting tables

`Space p t` pads every cell to the widest one in its column:

```
| Column 1 | Column 2 |
|---|---|
| Value | abc |
| Longer text | Very very long text |
```

becomes

```
| Column 1    | Column 2            |
|-------------|---------------------|
| Value       | abc                 |
| Longer text | Very very long text |
```

Select the rows first. A table needs rows that start with `|` and at least one
separator row of dashes. Otherwise nothing changes, and a notification says no
table was found. Blank lines in the selection are fine, and rows with fewer
cells are filled out. A `+---+---+` separator keeps its `+` signs, alignment
colons (`:---`, `:---:`, `---:`) set the alignment of the column, and an
escaped `\|` stays inside its cell.

### Text objects

`m i` selects inside a text object and `m a` around it, as in Helix. It works
at every cursor, and leaves you in Select mode, so `d`, `c`, `y`, and `p` act
on the result and a motion extends it.

| Key | Object |
| --- | --- |
| `m i w` / `m a w` | The word under the cursor / with the space beside it |
| `m i W` / `m a W` | The WORD, everything between whitespace / with the space beside it |
| `m i p` / `m a p` | The paragraph's lines / with the blank lines beside them |
| `m i (` / `m a (`, also `[`, `{`, `<`, `"`, `'`, `` ` `` | Inside / around the enclosing pair; closing brackets work too |
| `m i m` / `m a m` | Inside / around the closest enclosing pair of any of those kinds |
| `m i f` / `m a f` | Inside / around the enclosing function |
| `m i t` / `m a t` | Inside / around the enclosing type, such as a class or struct |
| `m i a` / `m a a` | Inside / around the enclosing argument or parameter |

For example:

| Keys | Result |
| --- | --- |
| `m i w c` | Change the word under the cursor |
| `m a ( d` | Delete a group in parentheses, with the parentheses |
| `m i p d` | Delete the paragraph's lines |
| `m i " y` | Yank the text inside the quotes |
| `m a f` | Select the enclosing function |

#### Words and paragraphs

Words and paragraphs are read from the text alone, so they work in every
buffer. A word is a run of letters, digits, and `_`, a run of punctuation, or a
run of whitespace. A WORD is everything between whitespace. Text written without spaces, and
emoji, form words of their own: `日本語はtextです` is four words, `日本語`,
`は`, `text` and `です`. Word motions, `*`, and `gw` read words the same way.

A paragraph is a run of lines with text, between blank lines, and is selected
as whole lines like `x`. Around adds the blank lines after it.

#### Brackets and quotes

Pairs are found through the syntax tree when there is one, so a bracket in a
string is told apart from one in code. Otherwise Runyte scans the text for a
balanced pair, up to 65,536 characters on each side. Quotes pair up within a
line. Asking again with a pair selected grows to the next pair out.

Functions, types, and arguments need the syntax tree. Without one, Runyte says
why and leaves the selection alone.

### Surround editing

`m s`, `m r`, and `m d` add, replace, and delete the quotes or brackets
around each selection, as in Helix.

| Keys | Action |
| --- | --- |
| `m s` then a character | Surround each selection with that pair |
| `m r` then two characters | Replace the pair named by the first with the pair named by the second |
| `m d` then a character | Delete the surrounding pair |

For example:

| Text and cursor | Keys | Result |
| --- | --- | --- |
| `name` with `name` selected | `m s "` | `"name"`, selected with its quotes |
| `(a, b)` with the cursor on `b` | `m r ( [` | `[a, b]` |
| `say("hi")` with the cursor on `h` | `m d "` | `say(hi)` |
| `[x, {y}]` with the cursor on `y` | `m d m` | `[x, y]` |
| `word` under the cursor | `m i w m s *` | `*word*` |

Either bracket names its pair: `(` and `)` both mean parentheses, and the same
goes for `[`/`]`, `{`/`}`, and `<`/`>`. Any other character is used on both
sides, so `m s *` and `m s |` work.

`m r` and `m d` find the pair the same way `m a` does, and know the same
pairs, with `m` for the closest one. With a pair selected, as `m a (` leaves
it, `m d (` deletes that pair and not the one outside it. If any cursor has no
surrounding pair, nothing changes and the status line says so.

### Structural syntax

These keys use the Tree-sitter syntax tree, so they understand the structure
of your code.

| Key | Action |
| --- | --- |
| `Space x e` / `Space x s` | Extend / shrink the selection by syntax |
| `Space x p` / `Space x c` | Select the syntax parent / first child |
| `Space x h` / `Space x l` | Select the previous / next syntax sibling |
| `Space x o` | Open the document outline |
| `Space x x` | Fold or unfold the syntax region at the cursor |
| `Space x f` / `Space x u` | Fold / unfold every syntax region in this pane |
| `Space x [ f/c/p` | Go to the previous function / class / parameter |
| `Space x ] f/c/p` | Go to the next function / class / parameter |

Folds belong to the pane, so two panes can fold different parts of the same
buffer. Any edit unfolds both. A folded line shows a `▸` beside the line number
and a `… N lines` count of the hidden lines.

`Space x` commands and `mm` are dimmed until the file has been parsed. See
[Syntax highlighting](language-support.md#syntax-highlighting).

### Macros

A **macro** records the keys you press and plays them back. Recorded macros
live under `Space m`. You can also write
[macros in your configuration](key-binding-basics.md#configured-macros) and
bind them to keys.

| Key | Action |
| --- | --- |
| `Space m m` | Start recording the default macro, or stop recording |
| `Space m M` then a register | Start recording a macro in that register |
| `Space m r` | Replay the default macro. Takes a count |
| `Space m R` then a register | Replay that macro. Takes a count |
| `Space m l` | List every recorded macro. `Enter` replays the selected one |

The default macro is register `@`. A replay sends the recorded keys through
the keymap exactly as you typed them. While a long replay runs, the
interaction line shows its progress, and `Esc` or `Ctrl-c` stops it. What
already ran is kept.

#### Try it

Add a semicolon to the end of several lines:

1. Press `Space m m` to start recording.
2. Press `A`, type `;`, press `Esc`, then `j`. That appends `;` and moves
   down.
3. Press `Space m m` to stop.
4. Press `Space m r` to replay on the next line.

A macro can't call itself, directly or through another macro. Macros can call
each other up to 16 levels deep, and one replay does at most 10,000 steps of
work - key presses, typed characters, and repetitions all count.

<!-- navigation -->
[Contents](README.md) · [Previous: The screen](the-screen.md) · [Next: The Vim-style preset](vim-preset.md)
