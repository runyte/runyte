# Helix keymap compatibility — V1

This register records the shipped Runyte preset, audited against the 0.5
implementation on 2026-11-28. Custom assignments do not change the default-key
comparison below. `key-tables.<table>.bind` overrides effective bindings through one
named inheritance chain; `buffer-types` selects each buffer type's role modes,
which are named after the buffer type and role, such as `text-normal` and
`directory-select`.
`modal` shares modal text bindings. `git-lists` has no default keys;
it sits between the Git browsers' modes and `modal`, or `vim-normal` in the
Vim-style preset, for keys a person wants in all of them. Typing keys sit in
`typing`, with text editing keys in `text-typing` and terminal-only keys in
`terminal-typing`. The 24 key variables under `keys.variables` move every key
the presets write with them; aliases remain configurable. The 38 control
tables of prompts, menus and other controls, and the pointer tables, belong
to the editor. `keys.preset: null` removes assignable global defaults while
retaining specialized defaults, the control and pointer tables, and
structural input; see the migration guides
[to 0.5](../../docs/user-guide/migrating-to-0.5.md) and
[to 0.6](../../docs/user-guide/migrating-to-0.6.md).

The retired Vim interpreter is absent. `editor.grammar` and `:grammar` accept
`runyte` and its `helix` alias; `vim` is rejected. The Vim-style and no-Select
presets under `tests/` validate expressiveness, not a shipped compatibility mode.
Half-open syntax and pointer selections remain supported.

Action descriptors drive discovery, admission and effect-derived continuation.
Programs advance after successful steps; character operands remain literal keys.
Escape cancels a pending binding. A paused binding is also cancelled when focus,
document/terminal-review identity, selection, mode or binding scope changes.

A binding's text edits now share one undo checkpoint per edited buffer, across
operand waits and cooperative counted replay. Ending in Insert or Replace
hands the checkpoint to typing until the mode is left; nonediting completion
requests preserve ordinary Insert grouping. Explicit undo, redo and checkpoint
actions keep their existing history meaning. Selection-only programs remain
one selection-history step, including completed movement before replay cancellation.

Target: [Helix master keymap](https://docs.helix-editor.com/master/keymap.html),
verified 2026-07-27.

Status meanings:

The Windows port retains this command inventory. Configured plugins, their
commands and their lifecycle controls, including managed helper processes, are
available on Windows. Direct `-a` attachment, the session strip, Explorer and
manager visits, and numbered and cyclic navigation are available in persistent
mode.
`:mcp` is available on Windows. Syntax
commands remain independent of LSP. Integrated Git is available when native
Git is installed;
missing Git disables its capabilities without starting a worker. Worktree
switching still requires persistent sessions. Guarded combined branch/worktree
deletion is available on Windows.
No default key spelling changes as part of these platform boundaries.
Private ide-mode diagnostic logs and `:log-open` are available on local NTFS.
Language services are available with an installed native server and workspace
approval; their commands, help and hints use the same capability checks as Unix.
Shell filters use Windows PowerShell through `:pipe` and `:|`; the bare `|` key
remains reserved, as on Unix.
Native Windows file/URL opening is available. Editor input remains responsive
while a launch is pending; explicit programs are remembered after accepted launch.
Parent-shell directory changes use `:quit-here` through the Windows PowerShell
5.1 wrapper, with private NTFS handoff storage and ordinary directory names.

- **Implemented** — registered and dispatched by Runyte.
- **Added** — a Runyte binding without a Helix equivalent.
- **Deviation** — implemented, but intentionally differs from Helix or retains
  an older Runyte shortcut.
- **Planned** — registered for discovery but requires a deferred subsystem.
- **Unsupported** — registered where useful, but excluded from V1.

V4 Phase 0 replaced the single-selection model with multi-range selections.
The rows below marked V4 were previously a single `Unsupported` entry reading
"V1 deliberately has one selection".

V4 Phase 2 added language servers. The goto, symbol, diagnostic, rename, and
code-action rows below were Planned with the reason "requires LSP" until it
landed. Their availability is now unconditional in the registry: a buffer with
no configured or reachable server reports why as a notification rather than
being unbound.

## Plugin command palette

`::` opens the plugin-only variant of the ordinary `:` palette (Added). The
first colon uses the existing command-mode binding; a leading colon in its text
selects plugin discovery. Commands declare optional short aliases independently
of their configured ID. Full `:plugin.<id>.<command>` spellings and plugin bindings
remain valid. Alias collisions disable only the shared spelling, and help and
hints use the resolved runtime registration. Backspace over the second colon
returns to ordinary command completion; no global letter binding is added.

## Single-letter bindings

A single letter in an **editable** buffer must be a Vim or Helix binding, or
carry a row below justifying itself as `Added`. Everything else takes a
namespace path, optionally advertising a short alias on its namespace row the
way `Space / f` advertises `Space f`.

Audited 2026-09-03, the editable-buffer surface holds to this: every active
single letter is standard in one or both editors, except the deviations `0`,
`$`, and `s` — which take standard letters and change their meaning rather
than claiming new ones — and the genuine addition `V`. `S` is unbound: the
regular-expression search it used to hold now spells itself `/`. `Y`, `H`, `M`,
`L`, and `R` are not Helix bindings but are Vim's, each with Vim's meaning.

A read-only buffer is marked `[RO]` in the pane title and the status line, and
`· Read-only` in its help title, so the three surfaces cannot disagree about
whether a buffer accepts edits.

Buffer-specific named modes may override inherited bindings. Contextual Git
operations also use `Tab`, whose menu owns input while open. Help binds `q`
in its own mode. Prompts, lists and confirmations retain separate UI owners.

## Normal and Select movement

| Sequence | Helix command | Runyte command | Status | Notes |
| --- | --- | --- | --- | --- |
| `h`, `Left` | `move_char_left` | `move-left` | Implemented | Extends the anchor in Select mode. |
| `j`, `Down` | `move_visual_line_down` | `move-down` | Implemented | Moves by screen row when `editor.soft_wrap` is enabled and by text line otherwise. Keeps the column it started from across shorter rows, as Helix does. |
| `k`, `Up` | `move_visual_line_up` | `move-up` | Implemented | Moves by screen row when `editor.soft_wrap` is enabled and by text line otherwise. Keeps the column it started from across shorter rows, as Helix does. |
| `l`, `Right` | `move_char_right` | `move-right` | Implemented | Extends the anchor in Select mode. |
| `w`, `b`, `e` | word start/back/end | matching word motions | Implemented · Deviation | Unicode-safe; words, punctuation, and whitespace are distinct classes, and a line break ends a word. Ideographs, hiragana, katakana, hangul, and emoji are each a class of their own, along the lines of Vim's `utf_class`, so these motions stop inside CJK text: `日本語はtextです` is four words, where Helix reads every letter as one class and crosses it as one word. `src/word_class.rs` is the one classifier; the word objects, Insert word deletion, `*`, `gw` and terminal review read it too. Unlike Helix, the cursor never rests on a line terminator or an empty row. In Normal mode they select the text crossed, as do `W`, `B`, `E`, and the find motions: `w` selects from the cursor through the whitespace after the word, `e` through the next word's end (taking the whitespace before it when starting from a word's end), and `b` back to the previous word's start, each press starting a fresh range and never containing a line break. The walk is Helix's own. Select mode keeps its anchor and extends to where that selection's head lands, as Helix does, so `v w` stops on the space before the next word rather than taking its first character, whatever `editor.selecting_motions` says. The deviation is Runyte's reading of the range left behind: `p` replaces it, `s` and `/` search inside it, and `*` searches for it, so `w p` replaces the selected word where Helix pastes after it. `editor.selecting_motions: false` makes these motions move a caret instead, so the Helix gesture `w d` deletes one character of the next word; Normal mode then hides a lone range, which it otherwise draws. A caret `w`, `W`, `e` or `E` with no word left to reach stops on the last row's last character, as Vim's does, or on that row when it is empty, but never on the empty row after a final line break; a selecting `w` on the document's last word selects to its end, and with nothing left to cross a further press leaves the range as it was. |
| `W`, `B`, `E` | long-WORD motions | matching long-word motions | Implemented | A WORD is a run of non-whitespace characters. |
| `f`; `F`, `t`, `T` + character | character-find motions | matching find/till motions | Implemented · Deviation | Searches across lines, like Helix. In Normal mode they select from the character under the caret through the found character, or up to it for `t` and `T`, as Helix does; `editor.selecting_motions: false` makes them move a caret instead. Counts are ignored either way. |
| `Home`, `End` | line start/end | matching line motions | Implemented | Empty-line boundaries are clamped safely. |
| `0`, `^`, `$` | not default Helix bindings | line start/first non-whitespace/line end | Deviation | Vim-style aliases retained alongside Home/End and goto mode. |
| `Ctrl-b`, `PageUp` | `page_up` | `view-page-up` | Implemented | Page size comes from the active pane. |
| `Ctrl-f`, `PageDown` | `page_down` | `view-page-down` | Implemented | Page size comes from the active pane. |
| `Ctrl-u`, `Ctrl-d` | half-page up/down | matching half-page motions | Implemented | Moves the cursor and lets rendering follow it. |
| counts, `<n>G`, `<n>gg` | counted motion | counted registry dispatch | Implemented | Counts repeat countable commands; numbered `G` and `gg` address a one-based line. |
| `Ctrl-o`, `Ctrl-i` | jumplist backward/forward | matching jumplist commands | Implemented | Unlike Helix, `n`/`N` deliberately do not record jumps, so repeating a search does not bury its origin. Unix terminals implementing Runyte's requested keyboard disambiguation distinguish `Ctrl-i` from `Tab`; legacy terminals and Windows do not, so forward jumping has no separate key there. On macOS Runyte requests disambiguation without the repeat/release event stream. |
| `Tab` | jumplist forward | contextual actions | Deviation | Opens the registry-backed actions for the selection or row under the caret. Git menus accept their displayed mnemonic only while open; an ordinary language-server buffer requests its code actions. This deliberate use of Tab costs the forward jumplist key on terminals that cannot distinguish it from `Ctrl-i`. |
| `Alt-o`, `Alt-i` | no Helix equivalent | `jump-backward-buffer` / `jump-forward-buffer` | Added | Step to the previous or next entry in a *different* buffer, skipping every position recorded within the current one. Reading a long document records a jump per section, so leaving it with `Ctrl-o` costs one press per section; these cost one. They share the same history as `Ctrl-o`/`Ctrl-i`, so a step lands on a real recorded position rather than the top of the file. Alt rather than Ctrl-Shift because terminals without a disambiguating keyboard protocol report `Ctrl-O` and `Ctrl-o` identically. |
| `Ctrl-s` | `save_selection` | `save` | Deviation | Retains Runyte's original global save shortcut; Helix's `save_selection` has no binding. |

## Changes and selection

| Sequence | Helix command | Runyte command | Status | Notes |
| --- | --- | --- | --- | --- |
| `i`, `a` | insert/append | `[{action: mode-enter, arg: insert}, selection-collapse-start]` / `append-after` | Implemented | Uses the ordered single selection. Escape after `i` leaves the caret on the character the text went in front of, and after `a` on the last inserted character, as Helix does. At a line end Helix rests on the terminator, which a Runyte caret never occupies, so `a`, `A`, `o`, and `O` all rest on the last inserted character there. The step back never crosses a row start, applies only while the carets are where the session's last edit left them, so an Insert-mode motion or click keeps the caret where it was put, and leaves a caret rather than a range. |
| `I`, `A` | insert at line start/end | matching insert commands | Implemented | `A` permits insertion after the last character. |
| `o`, `O` | open below/above | matching open-line commands | Implemented | Preserves the current row's exact leading spaces/tabs and enters Insert mode after them. |
| `r` + character | `replace` | `replace-char` | Implemented | Replaces each selected character except line breaks, which Helix also replaces, and leaves the replaced text selected. The argument is consumed literally, so `r Space` inserts a space without opening command hints; a subsequent Space starts the application command tree (`r Space Space`). Runyte remains in Normal mode while it waits and marks the replacement heads red rather than labelling this one-character argument as Insert mode. |
| `R` | `replace_with_yanked` | `[{action: mode-enter, arg: replace}, selection-collapse-head]` | Deviation | Uses Vim's sustained Replace mode instead of replacing from a register. Every range collapses to its active head; typed characters overwrite forward independently at every caret and append at line end. Backspace restores overwritten characters, Escape returns to Normal, and the complete session is one undo checkpoint. Lowercase `r` remains the one-character command above. |
| `~` | `switch_case` | `toggle-case` | Implemented | Unicode case mappings are supported. |
| `u`, `U` | undo/redo | undo/redo | Implemented | An Insert-mode action is one history checkpoint; selections follow the inverse transaction. |
| `y` | `yank` | `[yank, selection-collapse, mode-enter normal]` | Deviation | Helix's `yank` keeps the selection; Runyte's shared `yank` primitive matches it; the document `y` program adds collapse and Normal entry. Writes the unnamed register and a selected named register. A bare caret yanks the character under it, the same span `d` and `c` act on, rather than the whole line. A linewise selection, including one produced by `x`/`X` or a pure line/paragraph action, produces a linewise register; an explicit `v` selection remains characterwise even when it spans a whole line. Yanking always returns Select mode to Normal and collapses every range to a caret on the last character it copied, keeping one caret per selection. A range that outlived the yank could be invisible in Normal mode, which draws a lone range only while `editor.selecting_motions` is on, and `p` reads a range that holds text as something to replace, so `y` then `p` put the register back over the characters it had just been taken from. On the caret left behind, `p` pastes past the yanked text and the pair reads as a duplicate; `P` pastes before the caret rather than at the start of the range that is gone. A half-open syntax or pointer range becomes inclusive before it collapses, so `y y` leaves the caret on the yanked line rather than the one below it. In a directory buffer a bare caret yanks the whole entry on its row, because that is the identity `p` there transfers. |
| `Y` | not a Helix binding | `[yank-line, selection-collapse, mode-enter normal]` | Added | Yanks every row the selection touches as whole lines, writing the linewise register `x y` writes without walking the selection through line mode. Vim's `Y` in the shape Vim users expect, and the counterpart to Helix's characterwise `y`. Like `y` it leaves a caret on the last character copied rather than the range it copied, so the two spell the end of a gesture the same way. |
| — | `yank` | `yank` | Implemented | The Helix action without the collapse: writes the same register `y` writes and leaves the selection and mode alone. It has no standalone default key; it is the first step of the `y` program and is available in custom bindings. In a terminal it copies the review selection without leaving Select mode. |
| — | not a Helix action | `yank-line` | Added | `Y` without the collapse: writes every touched row as whole lines and leaves the selection and mode alone. No standalone default key; it is the first step of the `Y` program. |
| `p`, `P` | paste after/before | `paste-after-or-replace` / `paste-before-or-replace` | Implemented · Deviation | Reads the selected register, including linewise content. The deviation is either key on a range that holds text: it replaces that text rather than pasting beside it, because Helix's `replace_with_yanked` binding is spent here on Replace mode (see `R` above) and a selection-first editor still has to be able to say "put this there instead". A bare caret is unaffected: `p` still pastes after it and `P` before it, with linewise content inserted as whole lines, so nothing a Helix user does with them at a cursor changes. A characterwise range is replaced over the same span `d` and `c` act on, even for a linewise register; only its final line terminator is dropped. An `x`/`X` or custom linewise-mode selection replaces whole lines with the register's whole lines. The replacement is left selected and the register remains linewise for the next paste. `P` used to leave the selection and paste before it; since [#249](https://github.com/runyte/runyte/issues/249) it replaces too, as Vim's Visual `P` does, and `paste-before` keeps the old meaning for custom bindings. Neither reading applies to the range a yank used to leave behind, since `y` now collapses it. `Space c p`/`Space c P` follow the same rule from the system clipboard. |
| Directory `p` | no directory equivalent | `[directory-paste, mode-enter normal]` | Added | Stages directory copy/move payloads after the head row; text-only registers retain per-range replacement/insertion. The primitive preserves mode and transfer identity. Shared `paste-before`, `paste-before-or-replace` and `paste-after` retain their placement meanings; `paste-after-or-replace` refuses entry payloads. |
| — | `paste_after` | `paste-after` | Implemented · Deviation | The half of `p` that never replaces: pastes after every caret and after the last character of every range, linewise content after the last row the range touches. The deviation is the selection: Helix selects what it pasted, while this leaves the selection where it was, as `p` leaves a caret, and leaves the mode alone too. No default key; it exists for custom bindings and action sequences. |
| — | `replace_with_yanked` | `replace-with-register` | Implemented · Deviation | The other half of `p`: replaces every range with the selected register over the span `d` and `c` act on, so a bare caret's character is replaced too. The replacement is left selected and the register is kept. Helix returns Select mode to Normal and repeats the register a count's number of times; this leaves the mode alone. No default key, because `R` is Replace mode. In a directory buffer it refuses a register holding entries, which can be pasted but not replace a span. |
| `>`, `<` | indent/unindent | matching indentation commands | Implemented · Deviation | Each selected row's indentation becomes exactly one `tab_width` wider or narrower, measured in display columns and stopping at zero, and is rewritten whole in the buffer's effective `indent` style: spaces, or tabs followed by any spaces left over. Helix only inserts or removes indent characters at the row's start, so mixed indentation stays mixed there. A count is the number of levels, as in Helix (`indent` and `unindent` in `helix-term/src/commands.rs`). Empty rows stay empty. Runyte takes the style and width from its settings and overrides; Helix chooses indentation per language. |
| `Ctrl-c`, Insert `Ctrl-c` | `toggle_comments` | `toggle-comments` | Implemented · Deviation | Comments or uncomments every line the selection touches. The marker comes from a `line_comment` declared per language in `syntax::grammars` rather than from a text heuristic, so it is `//` for Rust, C, C++, Go, Java, JavaScript, TypeScript, TSX, Kotlin, and Swift, and `#` for Python, Bash, TOML, and YAML. CSS, HTML, JSON, Markdown, and a buffer with no detected language have no line comment and are reported as such rather than falling back to a block pair or to a borrowed marker; Helix's `toggle_block_comments` has no counterpart. The marker is inserted at the block's shared minimum indent rather than at each line's own, so relative indentation inside a nested block survives the round trip, and blank lines are skipped in both directions. A recognized first-line shebang is also skipped when it is an extensionless document's only language signal; changing it would discard the language and make the inverse press unavailable, while any other selected rows still toggle. Uncommenting consumes the marker and at most one following space, which means a marker that merely begins with the language's own is treated as a comment: under `//` a Rust doc comment `/// x` uncomments to `/ x`, as it does in Helix. A partly commented block commits to fully commented first, so a second press is always the inverse of the first. The Insert-mode binding is the deviation: Helix binds `Ctrl-c` only in Normal and Select. It joins the Insert `Ctrl-s`/`Ctrl-u`/`Ctrl-k` family and acts on each caret's own line, since entering Insert mode collapses every range to a point and a block can therefore only be chosen in Normal or Select mode. `Ctrl-c` keeps its unrelated cancel meaning in prompts and pickers and its pass-through in Terminal Insert, both of which are handled before the buffer keymap is consulted. |
| `d`, `c` | `delete_selection`/`change_selection` | `cut-selection → Normal`/`cut-selection-for-change → Insert` | Implemented | Applies to every selection. An empty range represents one character. Both write the selected register before removing the text, as Helix does. `d` after a transient `x`/`X` selection writes and removes whole lines, while an explicit `v` selection remains characterwise. In a directory buffer the register records the entries as a move, so `d` then `p` reviews as one move. `[yank, delete-selection]` is not a substitute in a directory buffer: `yank` leaves the selection for the delete to act on, but its register records the entries as a copy rather than a move. |
| `Alt-d`, `Alt-c` | `delete_selection_noyank`/`change_selection_noyank` | `delete-selection`/`delete-selection-for-change` | Deviation | Both delete without writing a register or changing mode. Delete clamps the caret and honors transient whole rows; change preserves the insertion seam and deletes operative spans. Append explicit Normal/Insert entry for delete/change programs. Neither key is bound by default; bind through `key-tables`. A register selected with `"` is consumed and left unwritten. |
| `v` | `select_mode` | Conditional Select entry / collapse and Normal entry | Implemented | Toggles Select mode; `{action: mode-enter, arg: select}` only enters Select. |
| `x` | `extend_line_below` | `select-line` | Implemented · Deviation | The first press snaps partial or empty ranges to whole lines, then grows the lower outer edge, per selection, and never shrinks it, whatever `X` did before; a non-empty selection whose text already spans whole lines grows on the first press, the same rule `X` uses; this deliberately differs from Helix, whose `x` also requires the line ending to be selected, under Runyte's full-row growth rule; explicit linewise extent is recorded separately from characterwise ranges. `X` follows the same rule. `select-line` and `extend-line-below` behave identically; only `select-line-up` walks the moving edge. The primitive preserves mode and sets linewise extent; the default program adds temporary Select entry, whose next command restores the prior mode unless it explicitly changes mode. |
| `X` | `extend_line_above` | `extend-line-above` | Implemented · Deviation | Snaps partial selections to whole lines, then grows at the upper outer edge without shrinking. `x x X` adds the line above. `extend-line-below` is available for custom bindings; `select-line-up` retains the old edge walk for custom bindings. Neither, nor `extend-line-above`, has a `:` spelling. The default program adds temporary Select entry; the primitive itself preserves mode and sets linewise extent. |
| `%` | `select_all` | `select-all` | Implemented | Selects the complete buffer. |
| `;` | `collapse_selection` | `selection-collapse` | Implemented | Collapses every range to its head. |
| `Alt-;` | `flip_selections` | `selection-flip` | Implemented | Swaps cursor and anchor. |
| `"` + register | `select_register` | `register-select` | Implemented | Uppercase register names append; `_` is the black-hole register. The register lasts as long as a pending count: the next command takes it, and Escape, an unbound key or a change of pane or buffer drops it. Backspace over a key sequence keeps it. |
| `q`, `Q` | macro replay/record | macro commands under `Space m` | Deviation | Both letters are unbound. `Q` and `q` say nothing about what they do, so macros moved to one namespace: `Space m m` starts the default recording and the same keys stop it, `Space m M` and `Space m R` name a register, `Space m r` replays the default, and `Space m l` lists recorded and configured macros, with copy and recorded-macro save actions. The default macro is the `@` register. The keys spelling the stop are staged rather than recorded, so they never end up inside the macro they finished. |
| shell keys such as `\|` | shell operations | `shell-pipe` | Deliberate difference | Bare `\|` remains reserved. Typed `:pipe <shell-command>` and `:\| <shell-command>` filter each selection asynchronously; `:pipe-cancel` cancels the workspace job. No editor-variable expansion. |
| `s` | `select_regex` | `search` | Deviation | Runyte spends `s` on its case-insensitive search. Searching with two or more characters selected matches only inside them, which is what `select_regex` was for, so the command was retired rather than rebound. |
| `S` | `split_selection` (regex) | — | Deviation | Unbound. Splitting moved to `Space s e` / `Space s b`, which leave a bare cursor at each line's end or start rather than a range per line, and the regular-expression search that held this key moved to `/`. |
| `,`, `Space s c` | `keep_primary_selection` | `selection-keep-primary` | Implemented | Keeps the primary range of any multi-selection. Search cycling already reduces its result to one match. |
| `Alt-,` | `remove_primary_selection` | `selection-remove-primary` | Implemented | Refuses to empty the selection. |
| `C`, `Alt-C` | `copy_selection_on_next_line` / previous | `selection-copy-down` / `-up` | Implemented | Adds the caret on the nearest row that holds a character at the caret's column, skipping the rows too short for it. A row ending exactly at the column does not hold it and is skipped too: landing there would slide the caret onto the row's last character, and that shifted column would then seed the next `C`. The column is therefore never approximated — `V` is the command that widens short rows instead. |
| `V`, `Alt-V` | not Helix default bindings | `selection-copy-down-padded` / `-up-padded` | Added | Adds a cursor on the immediately following or preceding row, padding short or empty rows with spaces so it reaches the same display column. `Alt-V` mirrors `V` upward exactly as `Alt-C` mirrors `C`; padding for several cursors landing on one short row is collected before any edit, so the row widens once and the whole gesture is a single undo step. |
| `)`, `(` | `rotate_selections_forward` / backward | `selection-rotate-forward` / `-backward` | Implemented | Moves the primary designation only. |
| `Alt-u`, `Alt-U`; `Space s u`, `Space s U` | no default Helix equivalent | `selection-undo` / `selection-redo` | Added | Restore pane-and-buffer-local selection states without changing text. Includes range direction, primary range, Normal/Select mode and transient whole-line behavior. Counts, accepted searches and mouse drags form one step each. Text revision changes end history; restoration never enters Insert/Replace; read-only buffers are supported. Terminal review keeps one history per terminal, keyed to its review snapshot; returning to live output ends it. Bounded to 128 states / 4,096 ranges per history, 32 buffers per pane and 32 terminals. |
| `Alt-k`, `Alt-j` | `keep_selections` / `remove_selections` | `selections-keep-matching` / `selections-remove-matching` | Deviation | On `Space s k` and `Space s r`; the Alt keys are unbound. Each opens its own `keep (regex):` or `remove (regex):` prompt, as Helix does. They do not borrow the search pattern: `s` escapes its input as a literal, while `/` accepts a regular expression but owns a separate search history rather than an implicit selection-filter pattern. A short-lived use of `Alt-j`/`Alt-k` for key-hint popup scrolling was retired in favour of the `Ctrl-n`/`Ctrl-p` convention shared with completion and list overlays. |
| `&` | `align_selections` | `selections-align` | Implemented | Pads to the rightmost selection display column, so a column of multicursors lines up across tabs and wide characters. Also on `Space s a`. Padding only inserts spaces, so the rightmost caret is necessarily the target; aligning to the leftmost would mean deleting text. |
| `Alt-_` | `trim_selections` | `selections-trim` | Deviation | On `Alt-_`; Helix binds it to `_`, which Runyte gives to `trim-trailing-whitespace` instead. The pairing follows `;`/`Alt-;` and `,`/`Alt-,`, where the plain key is the common gesture and the Alt key the neighbouring one. A range holding nothing but whitespace collapses to a caret at its start rather than staying as it was, so splitting on lines and trimming leaves a usable cursor on blank rows instead of a range Helix would have left untouched. |
| `_` | no Helix equivalent | `trim-trailing-whitespace` | Added | Deletes trailing spaces and tabs from every line the selection touches, so `%` then `_` strips the whole buffer. Selection-scoped by line rather than by range: what the ranges pick out is which lines to trim, not which characters to remove. Leading whitespace is left alone so indentation survives, which means a line holding only whitespace is emptied outright. Shares its trimmer with the `editor.trim_trailing_whitespace` save hook, so an on-demand trim and a save cannot disagree. |
| `Space p .` | no Helix equivalent | `toggle-whitespace` | Added · Primary | Toggles display-only whitespace markers for the session: `·` for a space, `→` in the first cell of a tab, and `¬` for either an LF or CRLF line ending. A carriage return that is a character rather than part of an ending is drawn as `^M` regardless. Tabs retain their configured display width and unterminated final lines receive no ending marker. |
| `Alt-(`, `Alt-)` | rotate selection *contents* | matching rotate-content commands | Implemented | Applies all replacements as one transaction. |
| `Alt-s` | `split_selection_on_newline` | — | Deviation | Unbound. Splitting a selection is `Space s e` / `Space s b`, and neither produces one range per line. |
| `Space s e`, `Space s b` | no Helix equivalent | `selection-split-at-line-ends` / `-line-starts` | Added | Leaves one collapsed cursor per selected line, at the line's end or first character, for the select-lines-then-type gesture. |
| `Space p w` | no Helix equivalent | `hard-wrap` | Added | Hard-wraps every selection at `editor.hard_wrap_width`. Words remain intact unless one word exceeds the limit. |
| `Space p r` | `:reflow [width]` | `reflow` | Added | Refills each selected paragraph at `editor.hard_wrap_width`. Unlike Helix's generic refill, preserves Markdown block structure and hanging list indentation, refills block quotes behind a repeated `>` leader; in source files only `#` and `//` comment paragraphs are changed, with their leaders repeated. The pathless scratch buffer names no language, so `editor.scratch_markdown`, on by default, refills it with the Markdown rules; `false` refills it as plain prose. The same option decides whether `?` renders the scratchpad, so reflow and rendering cannot disagree about what it is. |
| `Space p j` | `join_selections` | `join-selections` | Deviation | Removes every line break inside each selection, replacing it with text typed at a `join with (empty joins directly): ` prompt: empty runs the lines together, a space comes close to `J` below, and anything else is inserted literally. The prompt is why the command sits beside `Space p w`, whose inverse it is, rather than on `J`: a bare letter cannot announce that a delimiter is coming. Whitespace against a removed break goes with it, so the first line keeps its indentation and joined lines do not leave a run of spaces. Unlike Helix, a selection covering one line joins nothing rather than pulling up the line below, and the row after the selection is never drawn in — including when a pointer drag's half-open span ends at that row, whose terminator is held out of the change. A selected blank row is still a selected row and joins as an empty piece. |
| `J` | `join_selections` | `join-lines` | Implemented | Joins the rows each selection touches with a single space, without a prompt. A selection touching one row, a bare caret included, pulls up the row below it, as Helix and Vim do; a multi-row selection joins exactly the breaks `Space p j` followed by a space would. The whitespace against each removed break goes, and a blank row contributes neither text nor a space, so joining a line with an empty one below leaves no trailing space. The empty row after a file's final line terminator is never pulled up, so the final newline survives, including under `%`. Overlapping row runs from several cursors merge into one change, and the whole command is one undo step. |
| `Space p t` | no Helix equivalent | `format-table` | Added | Aligns the columns of the table the selection covers, padding every cell to the widest one in its column. A table is rows opening with `|`, cells divided by unescaped `|`, and at least one separator row of dashes among them. The separator is required — a run of pipe rows alone is as likely to be a closure or a diff hunk — but it is recognized wherever it falls rather than only as the second line, since the selection is a hand-picked run of rows that may open on the separator or close below a footer rule. The drawing is kept: a separator written `+---+---+` keeps its `+` signs, every boundary character stays where it was, and `:---`, `:---:`, `---:` colons survive and decide the column's content alignment. A tab inside a cell is expanded to spaces at `editor.tab_width` stops, because a tab's width is its distance to the next stop and the column it lands on is what the formatter is solving for. Alone among the `Space p` commands it widens each selection to whole rows, since a row is only a row from its opening `|` to its close, and folds together the selections that widening puts on the same or consecutive rows; it still never reaches past the last selected row. Blank lines inside the selection are left as written, rows disagreeing on cell count are squared up with empty cells, and all rows take the indentation of the first. A selection holding a line that is neither blank nor a row, or holding no separator, is refused with `no table detected in the selected lines` and nothing is edited. |
| `Space p s` | no Helix equivalent | `toggle-soft-wrap` | Added | Toggles pane-width soft wrapping for the session and shows `↪` before the status-line cursor position while enabled. Soft wrapping uses word boundaries and remains dynamic as the pane is resized. Rendered Markdown pages wrap independently by default (`editor.always_wrap_rendered_markdown: true`); set it to false to follow this toggle. The arrow always reports the general setting, and toggling in an overridden page explains why it stays wrapped. On rendered Markdown pages, table cells wrap independently with continued column separators and rules between entries; columns retain minimum widths and overflow horizontally when they cannot fit. |

## Search

Runyte's search deviates from Helix deliberately and as a whole, so the table
below is a summary of one design rather than a list of independent choices.

Two flavours share one behavior. `s` compiles the pattern as an escaped,
case-insensitive literal and `/` as a regular expression; both select **all**
matches at once, each as a forward range so the whole match is selected with the
caret on its last character, where an append or a motion continues from. Helix
instead moves to one match and keeps the
pattern in a register for `s`, `Alt-k`, and `Alt-*` to reinterpret. Escaping the
literal flavour is what makes `foo(` findable without knowing regular
expressions exist, and is why the pattern can no longer be shared with commands
that require one.

Case sensitivity is not a third flavour. The former case-sensitive literal
bindings were retired rather than respelled: `(?-i)` in a `/` regular
expression is the whole of what they offered.

Neither flavour takes a namespace spelling. One key is already the short
spelling, so `Space s s`, `Space s S`, and `Space s /` were retired with the
duplicates they were: `Space s` is selections only now. `Space /` widens the
two in-buffer flavours to the whole project without respelling either of them:
`Space / s` mirrors `s` and `Space / /` mirrors `/`. That is one rule per
sigil rather than two independent choices, so a reader who knows the buffer
key already knows the workspace one, and `/` keeps the meaning it has in Vim
and Helix.

The finder is `f` in every namespace it appears in — `Space / f`, its short
alias `Space f`, and `Space g f` over commits — rather than competing with a
sigil that now means search everywhere. `Space / a` and `Space / p` widen that
same finder rather than the search: `a` drops the ignore files the project
states, and `p` drops the project as the root as well. Because the namespace
reaches outside the workspace, its label is "Look past this buffer" rather
than "Search the whole project".

Pristine results render the primary range in the theme's primary selection
colour with one cursor in its Select colour; secondary ranges retain the
theme's secondary selection colour and hide their cursor blocks. A selection
motion ends that search-specific presentation and restores the ordinary
endpoint cursors because subsequent extension depends on them. `i`, `a`, and
`c` then show red Insert-mode cursors at their resulting insertion points; `r`
shows all heads in red while it waits for the replacement character.

Both prompts preview while the pattern is typed, as Helix's `/` does. Helix
previews by moving the selection to the next match and restoring it on Escape;
Runyte leaves the selection, jumplist, and committed query untouched and draws
every match Enter would select over the dimmed pane, primary included, while the
viewport follows the would-be primary. Escape restores the viewport. An invalid
regular expression keeps the last preview; an empty or unmatched pattern shows
none and returns the view. The preview is recomputed per frame from the prompt
text and buffer revision, so every prompt edit and paste reaches it by one path.
Selected text therefore keeps its foreground under any command-prompt dim.

A search is confined to the current selection when at least one range covers two
or more characters. A bare caret is a one-character range in this grammar, so
that threshold is what separates a selection from a cursor position. The spans
are remembered in `SearchQuery::region` and mapped through transactions
alongside pane selections, so `n` and `N` keep wrapping inside the region after
the text moves. Successive searches narrow, because the matches of one search
are the region of the next.

| Sequence | Helix command | Runyte command | Status | Notes |
| --- | --- | --- | --- | --- |
| `s` | — | `search` | Added | Escaped literal, case-insensitive. No namespace spelling: one key is already the short one. |
| `/` | `search` | `search-regex` | Deviation | Regular expression over the whole buffer text, so a pattern may span lines. Also the way to match case, with `(?-i)`. Helix and Vim both read `/` as search, and Runyte keeps that; the flavour is the deviation, not the key. `S` is unbound. |
| `?` | `rsearch` | — | Deviation | Not a search key. Search has no direction to choose once it selects every match; `n`/`N` supply the direction afterwards. The key is bound in the `Directory` and `Markdown` scopes only, and remains unbound in an ordinary document. |
| `n`, `N` | next/previous match | `search-next` / `search-previous` | Deviation | Select only the next or previous match, wrapping inside the remembered search region rather than at buffer boundaries. The initial search still selects every match for a direct batch edit; cycling changes the intent to a single-match edit. Both may continue an action sequence. |
| `*` | search current selection/word | `search-set-from-selection → search-select-all-matches → Select` | Deviation | Selects every occurrence of the word or selection under the caret, matched as a case-sensitive literal. This absorbs what `Alt-*` did. |
| — | `search_selection` | `search-set-from-selection` | Implemented · Deviation | The half of Runyte's `*` that Helix's `*` and `Alt-*` are: sets the search pattern and leaves the selection and mode alone. The pattern is the one Runyte's `*` uses, the word under a bare caret or the selection, as a case-sensitive literal; Helix's `*` adds word boundaries, and both Helix commands join every selection into one alternation where this reads the primary only. No default key; `[search-set-from-selection, search-next]` steps to the next occurrence. |
| `Alt-*` | unbounded selection search | — | Deviation | Unbound; `*` covers it. |
| `Space / f`, alias `Space f` | file picker | `open-file-picker` | Added | Opens the Finder in name mode over files, open buffers, and terminals. Tab switches to content mode over the same three source kinds without clearing the query. |
| `Space / s`, `Space / /` | — | `search-workspace`, `search-workspace-regex` | Added | The same two flavours across the workspace. Accepting the prompt queues a cancellable background traversal and returns to input; a newer request supersedes an older one. Completion opens a retained `[workspace search]` special buffer; Enter on a result is registry-backed and jumps to its typed source range, and the clean result remains available while it is among the eight most recently active special buffers. |
| `Space / a` | — | `open-all-files-picker` (`:file-picker-all`) | Added | The Finder with `.gitignore` and `.ignore` alone switched off. `.git`, `.runyte`, the workspace state directory, symlinks, and `editor.show_hidden_files` still apply. The scope belongs to the picker, so `Tab` into content mode and a content re-scan keep it. |
| `Space / p` | — | `open-path-file-picker` (`:file-picker-path [path]`) | Added | Prompts for a path, then opens that same unfiltered finder rooted there; the path may be outside the workspace. Its title reads `all files in <path>`, both facts of the scope being unordinary. The prompt completes entries as they are typed, expands `~`, resolves a relative path against the working directory, and takes `Tab` as accept; Enter accepts the selected row too until the typed path names an existing entry, as in every Runyte path prompt. A bare `:file-picker-path` opens the prompt rather than refusing. |
| — | — | `search-open-fuzzy-grep` | Added | Unbound; `:fuzzy-grep` opens the Finder directly in content mode. |
| — | file picker at working directory | `directory-open-file-picker`, `directory-open-fuzzy-grep` | Deviation | Unbound. The directory-scoped picker and grep keep only their colon spellings, `:file-picker-directory` and `:fuzzy-grep-directory`, having earned no key in practice. |

The prompt model supports Escape/Ctrl-c, character and word movement, Home/End,
Backspace/Delete, Ctrl-u, and Ctrl-k. Prompts are labelled by flavour —
`search: `, `search (regex): `, and the `workspace search…` variants.

## Goto and view modes

| Sequence | Helix command | Runyte command | Status | Notes |
| --- | --- | --- | --- | --- |
| `gg`, `ge` | file start/end | matching file motions | Implemented | Arbitrary key-sequence dispatch replaces the old pending enum. |
| `gh`, `gl` | line start/end | matching line motions | Implemented | Extends in Select mode. |
| `gs` | first non-whitespace | matching motion | Implemented | Local text operation. |
| `gt`, `gc`, `gb` | view top/center/bottom | matching view motions | Implemented | Uses the active pane viewport. |
| `H`, `M`, `L` | not Helix bindings | `goto-window-top` / `-center` / `-bottom` | Added | Vim's letters for the three positions `gt`, `gc`, and `gb` already reach, with Vim's meaning. Helix leaves all three unbound, so they claim no key another binding wanted. Kept distinct from the `z` family on purpose: these move the cursor within a stationary viewport, while `zt`/`zz`/`zb` scroll the viewport under a stationary cursor. Extends in Select mode, and works in terminal review, because it is the same command the `g` sequence runs; like that sequence it is not a counted motion. |
| `gp`, `gP` | next/previous paragraph | unbound in ordinary text | Deviation | Paragraph commands remain configurable, including counts and Select extension. Neither spelling has a default binding. |
| `gf` | goto file | `goto-file` | Implemented · Extended | Opens the selected path or web link exactly, or the complete target under a bare caret. Inferred file paths first resolve as written, then without trailing `.`, `,`, `:`, `;`, `!`, `?`, `)`, `]`, or `}` when no literal name exists; repeated punctuation is removed one character at a time. In Markdown source and rendered pages, a bare caret on an inline link or image label follows its destination; angle-bracketed destinations retain spaces and parentheses. A destination with a `#fragment` names a heading by its GitHub-style anchor (rendered heading text without link destinations, lowercased, punctuation other than `-` and `_` dropped, spaces as `-`, repeats numbered `-1`, `-2`; percent-encoding decoded): `#heading` moves within the current document and records a jump, `file.md#heading` opens the file and lands on the heading line, and a missing heading reports `heading not found`; when the file has several matches, the picker's choice still lands on the heading. A line is a heading exactly when the rendered page draws one, so headings in front matter, fenced or indented code, and underlines below a paragraph's continuation lines are ignored. No language server is involved, and `gd` keeps its LSP behavior. Rendered pages resolve paths beside their source document. Relative paths are resolved beside the active file or explorer and at the project root; multiple existing matches open a picker showing their absolute paths. A path that names nothing as written is retried percent-decoded, so `my%20notes.md` opens `my notes.md` while an existing `100%25.md` is still opened by its literal name. A directory opens as an editable explorer. Terminal Normal/review uses frozen review text and the terminal's validated current directory (falling back to its launch directory) plus the project root; opening a file leaves the child running. `https://`, `http://`, and `www.` links open the default browser, with HTTPS supplied for `www.` addresses, independently of the binary-file program cache. Inferred links exclude Markdown wrappers and trailing prose punctuation while retaining queries, fragments, and balanced parentheses. Inference stays within one buffer line; terminal review reconstructs web links across automatic wraps, from any part of the URL. Across an explicit newline it joins only a link a program broke inside indented text, as Codex and Claude Code do: the lower row must be indented (never at column 0), start at the column the upper row's text or its words after a short list or TUI marker start, and begin with a non-space; the upper row must end in part of a web link at the right edge its block wraps at (the widest nearby row of that block that the terminal did not wrap itself, and at least half the terminal width). A link ending short of that edge was followed by an ordinary space, so it is not joined; continuation-row indentation is left out of the link. Live width changes clear wrap provenance; frozen review retains it. |
| `gw` | `goto_word` | `goto-word` | Deviation | Dims the active pane and assigns prefix-free labels to eligible visible words by projected distance from the cursor: nearby targets use one red key and farther targets use two neon-cyan keys of one hue. A two-key prefix narrows to red suffixes at the target cells. Labels never cross a wrap or viewport edge. Extends in Select mode and records a jumplist entry. In the directory tree, labels replace visible entry markers and select the chosen path without opening it or changing buffer jump history. |
| `gd`, `gD`, `gy`, `gr`, `gi` | LSP goto operations | matching command identities | Implemented | One result moves the selection; several open the shared result picker. |
| `zz`, `zc` | align view center | `view-align-center` | Implemented | Updates presentation-neutral pane scroll state. |
| `zt`, `zb`, `zm` | top/bottom/horizontal middle | matching align commands | Implemented | Existing UI scroll margins can refine the final rendered offset during integration. |
| `zj`, `zk`, arrows | scroll view | matching scroll commands | Implemented | Keeps the primary caret inside the viewport scroll margin, moving it only when scrolling reaches that margin. Select mode retains its anchor; other selections are preserved. |
| `z` + page keys | page/half-page motions | matching page commands | Implemented | Same commands as Normal mode. |
| `Z` + view key | sticky view mode | matching view command | Implemented | The `Z` prefix remains pending until Escape or an unbound key. Exiting retains the scrolled position and caret. |
| `mm` | `match_brackets` | `match-bracket` | Implemented | Resolves through the syntax tree, so brackets inside strings and comments are ignored. Requires a current syntax tree; shares the temporary `Syntax is still parsing` availability of `Space x`. |
| `m i`/`m a` + `w`, `W` | `miw`, `maw`, `miW`, `maW` | `select-inside-word`, `select-around-word`, `select-inside-long-word`, `select-around-long-word` | Implemented · Deviation | Read from the text, never from syntax. Inside is the run of one class under the cursor — word characters, punctuation, or whitespace, with each CJK script and emoji apart as for `w` — and a WORD runs between whitespace. Around adds the whitespace after, or before when nothing follows on the line; around whitespace adds the neighbouring word. Never crosses a line break; a cursor on an empty line reports that there is no word. Leaves Select mode, as every `m` object does. |
| `m i`/`m a` + `p` | `mip`, `map` | `select-inside-paragraph`, `select-around-paragraph` | Implemented · Deviation | Read from the text: a paragraph is a run of lines holding text, and lines that are empty or hold only whitespace separate them. Around adds the blank lines after, or before at the end of the file; on a blank run, inside is the run and around adds the neighbouring paragraph. The deviation is the selection's kind: it is a whole-line selection, as `x` makes, so `mip d` removes the lines with their terminators and `x` extends it, where Helix leaves a characterwise range. |
| `m i`/`m a` + `(`, `[`, `{`, `<`, `"`, `'`, `` ` ``, closing-bracket aliases | `mi`/`ma` plus a surround character | `select-inside-parentheses` … `select-around-backticks` | Implemented · Deviation | Resolves through the syntax tree when there is one, so nested pairs remain structural. Without a tree, or where the tree finds no enclosing pair, a balanced scan of the text answers: brackets within 65,536 characters of the selection, quotes counted from the start of the line, backslash-escaped delimiters ignored. Ordinary Markdown prose scans within its enclosing Markdown node first. Repeating with a pair selected grows to the next pair out. The block cursor rests on the last included character, while edits retain the object's exact bounds; an empty inside stays an empty operative span. The deviation is the set of characters: Helix accepts any character as a surround pair, Runyte only these seven. Formerly `Space x a/i` plus the character, retired rather than kept as a compatibility spelling. |
| `m i`/`m a` + `m` | `mim`, `mam` | `select-inside-closest-delimiter`, `select-around-closest-delimiter` | Implemented | The smallest enclosing pair of any of the seven kinds, by the same syntax-then-text resolution. |
| `m i`/`m a` + `f`, `t`, `a` | `mif`/`maf`, `mit`/`mat`, `mia`/`maa` | `select-inside-syntax-function` … `select-syntax-parameter` | Implemented | Tree-sitter text objects: function, type (Runyte's class-like item), and argument (Runyte's parameter). They need a current syntax tree and report its unavailability reason otherwise, leaving the selection unchanged. Formerly `Space x a/i f/c/p`; the letters now follow Helix. |
| `ms` + character | `surround_add` | `surround-add → Normal` | Implemented | The next key is an operand, as with `r`. Either bracket of `()`, `[]`, `{}`, `<>` names that pair; any other character is placed on both sides. Each selection's operative span is wrapped, so a bare caret wraps the character under it, and the result is selected with its delimiters in Normal mode. |
| `mr` + two characters | `surround_replace` | `surround-replace → Normal` | Implemented · Deviation | Two character operands, the second read like `ms`'s. The pair is found as `m a` finds it, from the character under each caret, so a pair `m a` has just selected is the one replaced. The deviation is the first operand's set: the seven `m a` pairs, closing-bracket aliases, and `m` for the closest, not any character. A count does not select the nth enclosing pair. If any caret has no such pair nothing changes; carets inside one pair edit it once. |
| `md` + character | `surround_delete` | `surround-delete → Normal` | Implemented · Deviation | Same lookup, operand set, and refusal as `mr`. The selection is mapped through the deletion. |
| `m i`/`m a` + `c`, `T`, `g`, `x`, `e` | comment, test, change, element, entry objects | — | Deviation | Unbound. Comment and change are candidates for a later step (a comment query or line-comment runs; the Git tracker's hunks); test, element, and entry are not planned. |

## Window and Space modes

V7 adds an additive Runyte namespace without withdrawing the established
Helix-style surface. Registry role metadata calls canonical/default bindings
**Primary**, selected short `Space` paths **Fast**, and retained historical
aliases **Compatibility**. These roles do not duplicate command descriptions:
dispatch, help, and which-key hints still obtain the description from the
semantic command inventory. Menu rows, the labelled prefixes, are generated
from that same registry and are not executable exact bindings. A menu's title
is a `{ menu: TITLE }` entry on the prefix in a table, inherited along the
binding chain like a key; the built-in presets title every prefix they use,
and a configuration or preset of one's own can title, retitle or (with
`null`) drop the title of any prefix in its tables. A title is 1 to 64 bytes
with a visible character and no control or invisible format characters, and a
hint row shortens one wider than the row's 44 cells with `…`, keeping the
menu marker and any unavailability reason whole. Plugin and configured
bindings may still use a prefix nobody titled; when more than one binding lies
beyond that next key, and none is bound to the prefix itself, the hints fold
them into one row labelled by their shared command name, cut at a `-` or `.`
separator, or by count. That fold is a projection of the effective keymap, not
a title, so validation, dispatch, and help are unaffected.

An overflowing key-hint popup scrolls unconditionally with `Ctrl-n` and
`Ctrl-p`, without adding either key to the pending sequence. In Normal and
Select, Up and Down also scroll when the pending prefix does not claim that
arrow as a continuation. For `z` and `Z`, whose arrow continuations must still
reach the registry, `Ctrl-n` and `Ctrl-p` are the popup scroll keys. The arrows
are deliberately unbound under `Ctrl-w`, so its Normal and Select hint popups
scroll with Up and Down too. Insert and Replace, including Terminal Insert,
show a pending `Ctrl-w` on the interaction line rather than opening this
popup; an unbound continuation such as an arrow or `Alt-j`/`Alt-k` cancels the
prefix.

Key-hint rows use the command inventory's explanatory description when its
complete visible form fits 44 terminal cells. Longer rows use the same
command's semantic name as compact hint-specific wording; this remains a
projection of the registry rather than a second binding inventory. Namespace,
exact-binding, planned, unsupported, and active-capability markers all count
toward the same limit.

The `Space l` namespace is labelled **Language (LSP)** and `Space x` is
labelled **Syntax (Tree-sitter)**. Key hints dim either namespace with its
active-buffer unavailability reason when the corresponding service is not
ready. A dimmed namespace remains navigable: descendant rows carry their own
availability, so LSP manager commands such as status and restart can remain
available when document-specific commands are not.
Initial parsing and full-document reparsing do not block reading or editing.
`Space x` and `mm` require a current tree and report `Syntax is still parsing`
while one is pending; a refused action is never replayed on completion. The
rule belongs to command capability metadata, so remapped and colon invocations
behave the same way. Smart newline remains usable with its existing indentation
fallback until syntax can contribute.
The `Space g` **Git** namespace uses the same navigable dimmed state when the
Git executable is unavailable or the current project is not in a repository.
The `Space t` namespace is labelled **Terminals** and carries no capability:
its one command that needs a pane showing a terminal reports that itself, and
`Space t s` is meant to be reached from a pane that is showing a document.

Mouse input is grammar-independent application input. Its editor-owned actions
resolve through the pointer tables, the top-level `pointer` (one table per
region: `pane`, `border`, `text`, `tree`, `sessions`, `media`, `preview`,
`window`), which compile to one mask per action; the following describes the
built-in entries. Left click on a session-strip entry switches to that running
persistent session, including unnumbered sessions, through the same guarded
attachment path as keyboard navigation. Left click in a pane focuses/places, Shift-click extends, left drag
selects, wheel events scroll the pane under the pointer, and a drag on a shared
border resizes that split. Right click over any current selection runs the
system-clipboard yank for all current selections without moving them and
echoes `right mouse click (yanked to system clipboard)` on the interaction
line. A reviewed terminal is an immutable Runyte-owned surface, so its cells
accept the same left drag and right-click copy gestures; a live terminal keeps
forwarding requested SGR mouse input to its child. A click that focuses another
pane leaves Insert mode, while a following drag still selects and enters Select
mode. All document coordinates resolve through the prepared fold/wrap row
projection; keyboard overlays retain input ownership while open.

Alt-left-drag rearranges panes. Shift-Alt-left-drag extends the pane in place,
snapping the growing side to existing pane edges. Covered or fragmented
neighbours close like `:wc`; remaining neighbours resize to fill the editor.
The drop outline previews the final rectangle, and Escape cancels either gesture.
Shared borders retain ordinary resizing. Both gestures belong to the editor
even over a terminal requesting mouse reports or a native document preview.
`pointer.pane` entries bind `pane-move` and `pane-extend` over the built-in
`Alt-LeftDrag` and `Alt-Shift-LeftDrag`, which `null` removes; left, middle and
right drags are supported. The initiating button and action
remain captured across configuration reloads and modifier changes. Selection,
extension, pane/tree resizing, copying, native link opening, wheel directions,
tree row selection/opening and session-strip activation have effective pointer
actions in the same registry. Their hit-region precedence is preserved; live
terminal SGR reports stay raw. Config-only reload rejects old-frame presses and
wheel events while captured drags retain their semantic action and button.

Native media and document-preview pointer actions also resolve through the
`pointer.media` and `pointer.preview` tables: `media-pan`, `media-region`, `media-auto-select`,
`media-toggle-zoom`, `media-zoom`, `media-horizontal`, `media-scroll`,
`preview-select`, `preview-zoom`, `preview-horizontal`, and `preview-scroll`. The native input-loss
banner exposes `input-overflow-dismiss` (`pointer.window`). Their built-in
modifier precedence, now written as entries (exact first, then the `Any-` entry
with the most required modifiers, `ignore` for the double-click zoom's Alt and
Shift), and content-dependent selection remain unchanged. Native
wheel aliases use continuous `Wheel` deltas; host wheel directions remain
separate actions. Native captures include pane/page/source identity, and inactive
preview focus does not depend on the source editor's selection or link bindings.

| Sequence | Helix command | Runyte command | Status | Notes |
| --- | --- | --- | --- | --- |
| `:file-picker-directory` | file picker at current working directory | `directory-open-file-picker` | Added · Primary | Recursively fuzzy-finds below the active file's parent or explorer root; a pathless/generated buffer falls back to the working directory. Ancestor ignore rules remain active down from the project root, while Git and Runyte runtime state cannot become scan roots. This deliberately follows buffer context rather than Helix's process working directory. It held `Space s F` and `Space F` until the `Space /` rewiring and now has no key. |
| `Space r` | not a Helix binding | `reload` | Added · Primary | Reloads the active local or provider text document, or refreshes the active directory explorer or a supported Git list. Dirty local files and explorers require confirmation. Provider reload reads a fresh version; dirty or uncertain documents offer Reload remote text, Keep local edits and use remote baseline, or Cancel (default). Accepting requires physical Enter and the captured document and provider to remain current. |
| `Space d t`, `Space d d` | no Helix equivalent | `directory-tree-toggle`, `directory-tree-focus` | Added | Toggle the workspace-root directory tree sidebar, or refresh and expand the active file's ancestors, select it, and focus the tree. Files outside the workspace select the root. It is a separate navigation surface, not a buffer or split pane. |
| Tree `gg`, `ge`, `G`; `Ctrl-b/f/u/d`; `gt/gc/gb`, `H/M/L` | document/page/window motions | tree navigation | Added | Root/last visible entry, full/half tree pages, and viewport top/middle/bottom. Digits retain direct destination-pane actions, not motion counts. |
| Tree `.`, `/`, `Ctrl-n/p`, `N` | no tree equivalent | hidden-file toggle and tree search | Added | Dotfiles toggle locally to the tree. `/` searches visible entry names with a case-insensitive regular expression (`(?-i)` opts into case matching); Enter selects the next match, empty input repeats, Escape cancels, and Ctrl-n/p cycle with wrapping. `N` repeats backward as an ordinary tree binding. The three search actions are `directory-tree-search`, `directory-tree-search-next`, and `directory-tree-search-previous`, preserving mode and tree focus. Collapsed subtrees remain lazy. `n` still creates entries. |
| Tree `:q`, `:wc`, `:close` | no tree equivalent | close focused tree | Added | Hide the focused tree and restore the previous pane; long spellings and q!/close! agree. Buffers, panes and terminal sessions are retained; :qa remains workspace-wide. |
| Directory tree `j/k/h/l`, arrows, Home/End, PageUp/PageDown, Enter, Escape, `Space r` | no Helix tree scope | directory-tree navigation and refresh commands | Added | The tree owns navigation while focused. Enter toggles a directory or opens a file; with multiple panes it asks for a numbered destination. Escape returns focus. `Ctrl-w h/l` and configured `Ctrl-h/l` cross the tree boundary. |
| Directory tree `n/d/m/r`, `v/s`, `1`–`9`, Tab | no Helix tree scope | direct directory-tree actions, split/open destinations, legend | Added | New, rename, and move apply when their prompt is submitted; trailing `/` creates a directory. Delete uses an interaction-line `y/N` confirmation and trash-first application. `v/s` select which pane to split when multiple panes exist. Direct digits open in screen order starting at 1. Tab toggles the default-visible footer legend. |
| `Space Space`; `:session-list`, `:sl` | not a Helix binding | `session-list` | Added · Primary | Opens the persistent-session manager directly and initially selects the current session's row. This is one exact binding rather than a namespace; another bare Space closes the manager while its filter is empty, session actions remain behind Tab, and `Ctrl-t` toggles the preview. Non-selectable `No.`, `Name`, `Branch`, `Path`, `Last active`, and `Status` headings label the six row columns — number, session name, branch, workspace directory, last-active age, and terminal-output status — which are padded to the widest value or heading in the list. Activity is a rounded-up single unit (`5min ago`, `3h ago`, `5days ago`) that advances while the manager remains open. `Status` is `QUIET` only when a compatible running host owns at least one live terminal and every such terminal has completed no presentation line for two minutes; stopped, incompatible, terminal-free, and exited-only sessions leave it empty. The owning host tracks creation/completed-line baselines semantically, excluding partial rows, carriage-return rewrites, private scroll regions, alternate-screen repaints, cursor motion, and resize, and the open manager polls the bounded health scalar at most once every five seconds without reading terminal content or previews. `Last active` and `Status` share the pinned final run so both remain visible when an overlong identity is clipped beside the preview. The preview begins with the same activity value as `Active: …` before its fixed session fields (status, panes, terminals, buffers, unsaved, waiting, attached, branch, directory, worktree, repo), rather than showing snippets of buffers and terminals. On Unix, the manager controls require `SessionControls`, available only in mux mode, so in ide mode `Space Space` greys out in the hint popup exactly as `Space l` and `Space x` do without their services, and `:session-list` is left out of the contextual palette. Inside the manager, `1`-`9` attach to the session holding that number while the filter is empty, and are ordinary filter text once anything has been typed. Only running sessions hold a number; a stopped row shows none, retains no numbering state, and its menu offers no Renumber. Automatic assignments fill the lowest available digits in order, while an explicit Renumber pins its chosen digit until that session stops. Accepting or cancelling the Renumber prompt returns to the manager; an empty answer keeps a running session unnumbered until it stops or is numbered by hand. Numbered sessions lead the list in digit order, and the rest follow by `Last active`, least recently visited first with never-visited rows last. The digits belong to the manager overlay, not to the keymap: `Space Space` remains a complete binding with no prefix timeout. It held `Space W` until that shifted binding was retired as needlessly strenuous for the most-reached-for entry in the Space tree; `Space W` is now unbound. |
| `:session-attach WORKSPACE`, `:attach WORKSPACE` | no Helix equivalent | `session-attach` | Added · Primary | Attaches the persistent TUI to a workspace selected by ID, unambiguous ID prefix, persistent name, known path, or any existing directory. An ordinary directory is initialized as that exact workspace root, using the configured state directory, before its persistent session starts. Relative paths resolve from the editor working directory. |
| `Space :` | not a Helix namespace | — | Removed | Bare `:` is the single command-palette binding. |
| `Ctrl-v`, `Alt-v` | not Helix default bindings | `clipboard-paste` | Added · Primary | The paste keys an image arrives on, bound in Normal, Select, Insert, and Replace. It asks the system clipboard for an image first and pastes text when there is none, so either key covers both and nothing has to be chosen before knowing what was copied. A clipboard offering a text target (`text/plain`, `UTF8_STRING`, `STRING`, `TEXT`, `COMPOUND_TEXT`, with or without parameters) alongside a picture is treated as carrying text: copying spreadsheet cells or a formatted passage attaches a rendered bitmap so that a "paste as picture" command has something to use, and taking it would leave these keys unable to paste the text that was actually selected. An image target with no text beside it, or with `text/html` only, is a copied picture. An image is stored under `cache/images/` in the workspace state directory and the document receives a numbered Markdown link to it, `[Image 1](.runyte/cache/images/1f0a2b3c4d5e6f70.png)`; the file is named by the first sixteen hexadecimal characters of the SHA-256 of its own bytes, so an identical paste reuses the file rather than copying it, and the number continues past the highest `[Image N](` the document already holds rather than counting how many it has. The link target is project-relative because a scratchpad has no directory of its own and these documents are handed to tools that resolve from the workspace root. In Insert and Replace the reference lands at the caret; in Normal and Select it goes through the same register paste as `Space c p`, so a bare caret pastes after itself and a selection is replaced. Refusals — a read-only view, a directory listing, bytes in no recognised format — happen before anything is written, so a refused paste leaves no orphan file. A destination holding a space or a parenthesis is written in angle brackets, `[Image 1](<My Notes/a (copy).png>)`, which the renderer reads back as one destination; a picture whose description is empty renders as its file name rather than as nothing at all. Images are read through `wl-paste --list-types` then `wl-paste --type`, or `xclip -t TARGETS` then `xclip -t`, on Unix; `osascript` on macOS saves the picture to a scratch file that is read back and removed. Windows reads native Unicode text or registered PNG/DIB images, with text taking precedence; bitmap conversion and cached image sizes are bounded, and clipboard requests use the existing one-worker, one-second wait. `xsel` speaks only text and is not consulted. For Unix helpers, asking what the clipboard holds is a probe every press pays, including the presses that only wanted text, so it carries a shorter 1.5-second deadline and reports nothing at all: a missing helper, a non-zero exit, and a wedged display server all read as a clipboard holding no image, and the text paste that follows reports whatever is really wrong in its own words. `wl-paste` exits non-zero on an empty selection, so any other policy would turn an ordinary empty clipboard into an error. Once the probe has said an image is there, a failure to fetch it is reported rather than silently replaced by a text paste. Both are deliberately unbound in Terminal Insert. Windows Terminal reserves `Ctrl-v` for paste. An empty bracketed paste from an image-only clipboard invokes this command in an editor buffer; where the terminal sends no event, `Alt-v` is the alternate key that reaches Runyte. |
| `Space c y/p/P` | not a Helix namespace | clipboard yank / paste after / paste before | Added · Primary | These use the system clipboard; bare `y/p/P` continue to use Runyte registers. `Space c y` does not collapse the selection the way `y` does, because the same command is what a right click runs and a copy made with the mouse must not destroy the selection it copied. `Space c p` over that retained selection therefore still replaces it. |
| `Space l h/c/s/S/d/r/a` | not a Helix namespace | hover / completion / document symbols / workspace symbols / diagnostics / rename / code action | Added · Primary | `Space l c` enters Insert mode and requests completion; its hint advertises Helix's Insert `Ctrl-x` as a mode-qualified alias. The redundant short Space aliases were removed. |
| `Space l f/R/?` | not a Helix namespace | `format` / `lsp-restart` / `lsp-status` | Added · Primary | These bindings target the existing colon identities directly; they do not parse command text or create duplicate editor identities. |
| `Space g B/b/d/D/f/g/l/n/r/t/w` | not a Helix namespace | `git-blame-file` / `git-branches` / `git-diff` / `git-diff-side-by-side` / `git-search-commits` / `git-status` / `git-log` / `git-network` / `git-refresh` / `git-stashes` / `git-worktrees` | Added · Primary | Helix has no Space-g namespace, so this claims a free prefix for Git navigation and refresh only. `B` opens full-file attribution, `b` opens local and cached remote branches, `d` opens the active file's patch, `D` compares its complete versions side by side, `f` fuzzy-searches the newest 5,000 commits reachable from `HEAD`, ranking rows with the finder's line matcher and taking spaces as term separators once its filter has text — the letter is the one the Finder takes in every namespace it appears in, and commits are the only Git corpus large enough to need a finder of their own — `g` lists changed files, `l` opens history in pages of up to 10,000 commits, `n` opens the cached commit network, `r` refreshes, `t` lists stashes, and `w` opens the repository worktree list. Both diff views use index-to-working-tree outside the changed-file list and follow the selected staged or unstaged row inside it; an absent side of an added or removed file is hatched filler. The `D` view is a temporary paired split: closing either read-only side or running `:diff-off` collapses the pair and restores the buffer it replaced, or the workspace explorer if that buffer was closed. Mutations and commit preparation live in the changed-file list's Tab menu; single-line blame remains available only as `:git-blame`. The namespace itself holds no network command; branch views never fetch implicitly, pull and push are bound in the branch and changed-file views, and single-branch fetch is bound only in the branch list. |
| `Enter` / `Tab d/n/w/D` in the branch list | not a Helix scope | git-checkout-branch / git-create-branch / git-create-worktree / git-delete-branch | Added · Primary | Local rows precede remote rows. Remote rows name every exact local upstream or say they are not tracked locally. Enter checks out a local row; on a remote it uses the one local tracker, asks among several, or atomically creates a same-named tracking branch. The Tab menu creates a branch with `n`, creates a worktree for the row with `w`, and deletes local branches with `D`. Checkout and in-place creation require the exact target branch name while any workspace terminal child is live, regardless of pane visibility. Worktree creation refuses a local branch already checked out and names its path rather than forcing a duplicate. Deletion uses Enter when an upstream or another local branch retains the reviewed tip and exact-name confirmation otherwise. A branch checked out in a registered worktree takes that worktree, and the persistent session on it, down with it: one confirmation names all three levels and always requires the exact branch name. A branch reported as checked out in more than one worktree, or at the current Runyte root, is still refused before review. Registered worktree annotations and all dirty-state refusals remain attached to the row's stable branch identity. |
| `Enter` / `Tab d/n/D` in the worktree list | not a Helix scope | git-open-worktree / git-create-new-worktree / git-remove-worktree | Added · Primary | In mux mode, Enter attaches to the selected root's session and starts it when necessary; `n` names a new branch at that checkout's tip, creates its worktree, and immediately attaches. Creating a worktree for an existing branch moved to that branch row's `Tab w` action because an ordinary worktree row already has its branch checked out. Standalone mode keeps creation and removal as Git-only actions but refuses attachment. Removal refuses Git or persistent-session unsaved work and requires exact text for unpublished tracked or unretained detached history. A clean session on the worktree is stopped and forgotten rather than refusing the removal: the confirmation names it and requires exact text for that reason alone. The session is stopped before Git is asked to remove the directory it owns, and the removal must report success before its record is forgotten; a failure at either point leaves everything below it alone. That teardown is not a mux-mode feature — an ide-mode editor cannot attach to a session but still stops one standing on a worktree it removes, because that stop is part of the removal rather than a `session` command. Global search and replace keys remain available, and `Space g r` refreshes the view. |
| `Tab d` in the branch and worktree lists | not a Helix scope | `git-compare` | Added · Primary | Opens a read-only file list comparing the current committed tip on the left with the selected local/cached remote branch or worktree HEAD on the right. Detached worktrees use their commit ID. Both tips are captured until explicit refresh; local edits are excluded and no checkout or fetch occurs. |
| `Enter` / `Tab d` in the committed comparison list | not a Helix scope | `git-diff` / `git-diff-side-by-side` | Added · Primary | Opens the selected file's captured patch or complete versions. Closing the patch or either temporary split side restores the list's file and scroll position; `:diff-off` also collapses the split. `Space g r` captures fresh tips and retains the selected file where possible. Committed diffs have their own read-only scope without staging actions. |
| `Enter`/`Ctrl-n`/`Ctrl-p` in the Git network | not a Helix scope | git-open-commit / git-network-next-page / git-network-previous-page | Added · Primary | Each commit occupies one rectangular ASCII row; captured roots, branch labels, and path colors remain stable. Enter reuses commit detail through the full object ID; displayed hashes use six characters. Closing detail restores graph position. Paging retains up to 50 pages of 200 commits. Tab a/h/r selects all refs, HEAD, or a captured full ref. Graph paths always use ASCII characters. Ordinary letter motions, copying, search and splits retain their meaning. Exact-ref scope is also available as `:git-network-ref <full-ref>`. |
| `Enter`/`Ctrl-n`/`Ctrl-p` in the Git log | not a Helix scope | git-open-commit / git-log-next-page / git-log-previous-page | Added · Primary | The log is an object-identified, paged application view. Enter opens the selected commit's bounded detail and patch. Paging sits on `Ctrl-n` and `Ctrl-p` so every motion key keeps its meaning in this view; `Space g r` refreshes it. |
| `Tab a/D` in the stash list | not a Helix scope | `git-stash-apply` / `git-stash-drop` | Added · Primary | The Tab menu applies or separately confirms dropping the stable stash row. `Space g r` refreshes; named creation remains in the three explicit colon commands. |
| `Tab s/u` in a per-file Git diff | not a Helix scope | `git-stage-hunk` / `git-unstage-hunk` | Added · Primary | Applies the exact bounded patch under the cursor only after Git's `--check` and repository, HEAD/index, disk, and buffer preconditions still match. The menu mnemonics do not take global search or undo. |
| `Enter` in the blame view | not a Helix scope | git-open-commit | Added · Primary | Blame is computed from the originating buffer's live text and revision. Enter shares the same typed commit-navigation command as the log; an uncommitted row refuses because it has no commit identity. |
| `Tab m` in the branch list | not a Helix scope | `git-merge-branch` | Added · Primary | Opens a native merge review for the selected local or cached remote tip into Current. Cancel is initially selected, root-only approval shortcuts and registry-driven details/back navigation preserve explicit ownership. Approval applies a guarded merge without creating its merge commit; Continue and explicit message save are separate. Live terminals require the exact destination branch acknowledgment. |
| `Space g c` | not a Helix command | `git-conflicts` | Added · Primary | Opens the read-only index-stage conflict inventory for native or CLI merges, with operation-specific identities and empty pending-merge state. Ordinary motions/search/copy/splits remain unchanged. Enter opens the ordinary file. |
| Conflict `Tab n/p/o/t/d/r/R/l/O/T` | not a Helix scope | conflict navigation / region choices / sides / saved resolution / literal-marker override / list / complete-side choices | Added · Primary | Only contextual actions differ for ordinary unresolved files. Region edits are undoable transactions; saving does not stage. Resolution reviews the entire saved file or deletion, uses a separate explicit marker override, and retains undo history after saved-file staging. Related structural paths and unsupported submodules refuse unsafe whole-side choices. The conflict list also offers sides, saved deletion, and complete-side review for absent working paths. |
| Conflict list `Tab c/A`; Git status `Tab C/A` | not a Helix scope | `git-merge-continue` / `git-merge-abort` | Added · Primary | Continue reviews refreshed index and operation state, refuses unmerged entries, opens a separately owned seeded message, and commits only on explicit save. Abort is a separate guarded Cancel-default review. Known fast-forward/idle and non-merge operations carry disabled reasons. |
| `Tab f` in the branch list | not a Helix scope | `git-fetch-branch` | Added · Primary | Fetches the selected cached remote branch or local branch's configured remote upstream, including a different server branch name. Explicit refspecs and an empty refmap constrain updates to one ordinary `refs/remotes/` destination; no tags, pruning, local branch changes, checkout, merge, or rebase occur. A missing upstream, local `.` upstream, excluded or ambiguous mapping, unsafe remote name, or symbolic destination is refused. Force-pushed upstreams can update their cached ref and are reported. Bounded asynchronous network execution retains credentials, progress, cancellation, and ref reconciliation. No whole-remote fetch or branch-discovery action is bound. |
| `Tab p/P` in both Git views | not a Helix scope | git-pull-branch / git-push-branch | Added · Primary | The two network mnemonics are identical in the branch-list and changed-file action menus without taking the global paste pair. Pull remains fast-forward-only with the existing confirmed rebase offer; push sets an upstream on first publication and never forces. Both retain their bounded asynchronous, no-autostash, no-prompt, and cancellation behavior. |
| `Enter` / `Tab d/s/u/D/o/S/c/i/p/P` in the changed-file list | not a Helix scope | `git-diff` / `git-stage` / `git-unstage` / `git-discard` / git-open-changed-file / git-stage-all-changed-files / `git-commit` / `git-index` / git-pull-branch / git-push-branch | Added · Primary | Enter diffs the selected row; `Tab d` opens its complete versions in the existing temporary paired split, preserving the row's staged or unstaged scope. The Tab menu lists row-scoped stage, unstage, discard, and open actions first. Buffer-wide `S` stages every unstaged or untracked row, `c` opens a commit message, `i` reviews the index, and `p`/`P` pull and push. `Space g r` remains the global refresh command. Every ordinary letter binding remains unchanged in the read-only list. |
| `Space m m/M/r/R/l` | not a Helix namespace | record default / record named / replay default / replay named / list macros | Added · Primary | `Space m m` is the whole start-and-stop gesture for the default `@` macro, so no second binding has to be remembered to finish a recording. `Space m M` and `Space m R` take the register as the next key. Starting a second recording while one is open is refused. Replay is cooperative and cancellable with `Escape` or `Ctrl-c`; direct and mutual recursion are refused, distinct calls may nest up to 16 levels, and raw events, literal-text characters, counted commands, and nested macros share one 10,000-unit root budget. Counted grammar-level ranges that cannot be split are refused above 128 repetitions per recorded input. |
| `Space l g d/D/y/r/i` | not a Helix namespace | definition / declaration / type definition / references / implementation | Added · Primary | `gd/gD/gy/gr/gi` remain Primary established modal bindings. |
| `Space x e/s/p/c/h/l` | not a Helix namespace | syntax extend / shrink / parent / child / previous sibling / next sibling | Added · Primary | Presentation-neutral structural commands; no syntax implementation is duplicated in the grammar. Extend retains Tree-sitter's half-open bounds and shrink restores the prior coordinate semantics. Parent, child, and sibling selections put the block cursor on the last included character while retaining exact syntax bounds for edits and repeated navigation. |
| `Space x o` | not a Helix namespace | `outline` / `syntax-document-outline` | Added · Primary | Opens the immediate Tree-sitter outline without requiring an LSP server; Enter resolves a revision-safe syntax target. |
| `Space x x/f/u` | not a Helix namespace | toggle / fold all / unfold all syntax regions | Added · Primary | Folds are pane-local. The repeated `x` toggles the region at the cursor; the mnemonic `f` folds every region and `u` unfolds them. The former shifted `Space x F` spelling is unbound. |
| `Space x [ f/c/p`, `Space x ] f/c/p` | not a Helix namespace | previous / next function, class, or parameter | Added · Primary | Bracket rows remain explorable prefixes with no exact-prefix ambiguity. |
| `Space w x`; `Ctrl-w x` | no Helix binding; Vim uses `Ctrl-w x` | `pane-swap` | Added · Primary / Compatibility | Exchanges the active pane's complete content with the previously focused pane and follows that content to its new position. The split tree stays fixed, so unlike Vim the panes' positions are not exchanged; `Ctrl-w x` also works from Insert and Terminal Insert. |
| `Space w w` | rotate view | `pane-next` | Implemented · Primary · Deviation | Cycles layout order, then visible floats. The Vim `Ctrl-w w` and `Ctrl-w Ctrl-w` spellings were removed to shrink the `Ctrl-w` window namespace; `pane-next` remains bindable there under `keys`. |
| `Ctrl-w v`, `Ctrl-w Ctrl-v` | vertical split | `pane-split-vertical` | Implemented · Compatibility | Side-by-side panes. |
| `Ctrl-w s`, `Ctrl-w Ctrl-s` | horizontal split | `pane-split-horizontal` | Implemented · Compatibility | Stacked panes. |
| `Ctrl-w h/j/k/l` | directional focus | matching focus commands | Implemented · Compatibility | Ctrl-key suffix aliases are also registered. Arrow suffixes remain unbound so Up and Down can scroll the modal `Ctrl-w` hint popup in Normal and Select. Refused while a pane is maximized by `:zen` or `:fullscreen`, as `next-window` already was: the maximized pane is the only pane keys can reach, so the refusal is stated rather than left to fall out of the frame's geometry. |
| `Ctrl-w H/J/K/L`, `Space w H/J/K/L` | `swap_view_left/down/up/right` | `pane-move-left/down/up/right` | Added · Deviation | Follows Vim's move-to-edge behavior: moves the active pane to the left/bottom/top/right of the entire layout at full height or width, preserving pane identity and content. It does not swap with a directional neighbor as Helix does. Refused while maximized; an already positioned or lone pane is unchanged. `Ctrl-w` spellings also work in Insert, Replace, and Terminal Insert without leaving the current mode. |
| `Ctrl-w p`, `Ctrl-w P` | not Helix bindings; Vim uses them for previous window and preview window | `pane-floating-toggle-all`; `pane-floating-new` | Added · Compatibility · Deviation | `Ctrl-w p` hides every visible floating pane, or shows the group last hidden together, or creates a scratch float. `Ctrl-w P` always opens a new scratch buffer in a new float. Both work in Insert, Replace and Terminal Insert. Vim's meanings are not provided; `previous-destination` remains bindable. |
| `Ctrl-w c` | close window | `pane-close` | Implemented · Compatibility | Quit-shaped `Ctrl-w q`, `Ctrl-w Ctrl-q`, and `Space w q` aliases were removed; `Space w c` remains canonical and `:window-close` / `:wc` is its typed spelling. |
| `Ctrl-w o` | only window | `pane-only` | Implemented · Compatibility | Keeps buffers but removes other panes. |
| `Space w =` | not a Helix binding | `pane-equalize` | Added · Primary | Levels the split tree without rearranging it: every pane is given the same width, and then every pane sharing a column the same height. Each boundary is placed by how many pane-wide slots lie on either side of it along its own axis, so one pane beside a stack of two lands a third of the way along. A pane spanning the full width of the editor keeps spanning it, because equalizing moves boundaries rather than panes. Vim's `Ctrl-w =` is the spelling it borrows; no `Ctrl-w` compatibility alias is registered. Normal and Select only, and not a typed command. |
| `Space w f`, compatibility `Ctrl-w f` | not a Helix binding | `toggle-fullscreen` | Added · Primary | Toggles the active pane across the whole editor area with its ordinary content layout; the split tree stays intact underneath. With only one pane, leaves the current view unchanged and reports `only one pane`, keeping splitting available unless Zen was already active. `Space w f` remains Normal and Select only; `Ctrl-w f` is additionally available from terminal Insert and preserves live Normal, review, and Select state. Typed as `:fullscreen`. |
| `Space w z`, compatibility `Ctrl-w z` | not a Helix binding | `toggle-zen` | Added · Primary | Keystroke spelling of `:zen`, which until now existed only as a typed command. It shares one state with `toggle-fullscreen`: asking for the other maximized view while one is showing switches to it rather than stacking a second maximization, and only the view showing toggles off. |
| `:zen-left`, `:zen-right` | not Helix bindings | `toggle-zen-left`, `toggle-zen-right` | Added | Zen with the `editor.zen_width` text column against the left or the right side of the pane instead of in its centre; the gutter stays at the pane's left edge and a terminal's screen is placed the same way. Each is a toggle and shares the one maximized state with `toggle-zen` and `toggle-fullscreen`, so asking for another view switches to it. Pane titles read `[zen-left]` and `[zen-right]`. No default key: the actions bind in Normal and Select, and in terminal Insert and Replace, where they are admitted by name because no default key there reaches them. |
| `Space a r`, compatibility `Ctrl-w r` | `Space a` runs code actions in Helix; `Ctrl-w r` is not a Helix binding | `agent-review` (`:agent-review`, `:review`) | Added · Primary | Goes to the agent review and back. `Space a` opens the Agent menu in document and terminal review modes. `Ctrl-w r` also works while typing in a terminal. |
| `Space a d` | not a Helix binding | `agent-review-form` | Added · Primary | Switches the reviewed diff between side by side and unified at the same line. The choice stays until the session ends. |
| `Space a e` | not a Helix binding | `agent-review-open-file` | Added · Primary | Opens the reviewed file in place of its diff, at the line under the caret. `Ctrl-o` opens the diff again. |
| `Space a t` | not a Helix binding | `agent-review-terminal` | Added · Primary | Lists the running terminals and shows the chosen one below the diff. |
| `Space a h` | not a Helix binding | `agent-review-hide-terminal` | Added · Primary | Hides the terminal below the diff, or shows it again. Its program keeps running. |
| Changes tree `h`/`l`, `Left`/`Right`, `Enter` | no Helix tree scope | `directory-tree-collapse`, `directory-tree-select-parent`, `directory-tree-expand`, `directory-tree-select-first-child`, `directory-tree-open` | Added | The directory tree's actions in the `changes-tree-normal` table. `l` expands the selected row or, if it is expanded, selects the first row below it: a directory shows what is in it and a file lists its hunks. `h` collapses an expanded row and otherwise selects the parent, which for a hunk is its file. `Enter` toggles a directory and opens the diff of a file, at the selected hunk if one is. No action is added for hunks. |
| Changes tree `c` | no Helix tree scope | `agent-review-compare` | Added | Lists what the changes tree compares: uncommitted changes, staged changes, everything since the current branch left another one, or one commit and its parent. The title of the tree names the choice, which stays until the session ends. Bound in the `changes-tree-normal` table only, also under the Vim preset. Not a typed command. |
| `Space a c` | not a Helix binding | `agent-feedback` | Added · Primary | Quotes the selected lines, with their file and line numbers, into the feedback buffer and goes to the empty line below them. Works in a reviewed diff and in a file. Elsewhere it only goes to the buffer. |
| `Space a s` | not a Helix binding | `agent-feedback-send` | Added · Primary | Pastes the feedback into the terminal its title names, or into one chosen from a list, and does not press Enter. Feedback of more than one line is refused for a program without bracketed paste. |
| `Space a f` | not a Helix binding | `agent-feedback-show` | Added · Primary | Shows the feedback buffer without quoting anything, with the caret on its last line, where `agent-feedback` shows it. In the feedback buffer it puts the buffer away and keeps its text: a covered terminal comes back, a pane that was made for the buffer closes, and any other pane jumps back to what it showed before. Not a typed command. |
| `Space a p` | not a Helix binding | `agent-review-snapshot` | Added · Primary | Takes a snapshot of the working tree while the agent review is open, for the changes tree to compare later work with. The snapshot is a tree object that no reference names. What the tree compares stays as it is, and `agent-review-compare` then offers the snapshot. Not a typed command. |
| `Space a w` | not a Helix binding | `agent-review-worktree` | Added · Primary | Lists the worktrees of the repository and makes the agent review read the chosen one in place of the project's own, which is in the list as the way back. Opens the review if it is closed. The last row of the list of `agent-review-compare` opens the same list. Not a typed command. |
| `Tab r` in the worktree list | not a Helix scope | `git-review-worktree` | Added | Shows the changes of the worktree on the selected row in the agent review. A row action like `Tab d`, `Tab n` and `Tab D`, declared once for every preset. Not a typed command. |
| `Space w` + window key | window mode | matching window commands | Implemented · Primary | Three-key registry sequences; no hard-coded submode. |
| `Ctrl-h/j/k/l` | not a Helix binding | matching focus commands | Added · Fast | Off unless `editor.fast_pane_keys` is `true`, in which case the four keys reach the same focus commands as their `Ctrl-w` prefixed spellings, in Normal, Select, Insert, Replace, and Terminal Insert alike. Both spellings focus the destination in the same keystroke without capturing or discarding review: a live Normal terminal destination starts Insert, a reviewed terminal stays in Normal/review, and a document reached from Terminal Insert starts Normal. It is a whole second registry rather than a dispatch exception, so key execution, help, and hints agree about what the keys do. Turning it on shadows Insert/Replace `Ctrl-j` (`insert-newline`) and `Ctrl-k` (`delete-to-line-end`), which leave the registry rather than merely losing dispatch, and removes all four keys from a terminal child. Both prefixed spellings are unaffected. |
| `:resize` | not a Helix binding | pane resize preview | Added | Tab/Shift-Tab selects a movable edge; hjkl/arrows move it in cells. HJKL/Shift-arrows extends directionally using Shift-Alt-drag geometry. u undoes draft changes, Enter applies, Esc cancels. Replaces the four directional resize commands. UI actions and effective legends share `ui.pane-resize`. |
| `:merge` | not a Helix binding | `pane-merge` | Added | Keyboard form of Shift-Alt-drag in the resize preview's merge-only variant: plain hjkl/arrows (and their shifted forms) absorb the neighbour on that side, repeated presses reach further, u or Backspace undoes a step, Enter applies, Esc cancels. Docked panes only; refused in a float, under fullscreen/Zen, from the directory tree and with one pane. UI actions share `ui.pane-merge`. No default key. |
| `:path` | not a Helix binding | `path` | Added | Opens a read-only popup with the active buffer's absolute path, wrapped, for both file and directory buffers. `Tab` opens a nested mnemonic menu offering `s` (copy to the system clipboard) or `r` (copy to the unnamed Runyte register); `j`/`k`/arrows/Shift-Tab move the highlight and Enter runs it. Escape backs out one level at a time: out of the action menu first, then out of the popup. |
| `Space e` | explorer | `directory-open` | Implemented · Fast | Opens the active buffer's directory as an editable directory buffer. From a file buffer it selects that file, so Enter returns to the same buffer. A rendered Markdown page uses its source document’s directory and selects the source file. A directory buffer uses its own directory; a pathless buffer falls back to the working directory. |
| `Space E` | explorer | `directory-open-working-directory` | Added · Fast | Opens the editor working directory as an editable directory buffer. `:cd` changes that directory and retargets an active explorer, moving to the directory's workspace when discovery finds a different one. |
| `Space / a` | not a Helix binding | `open-all-files-picker` | Added · Primary | The same Finder, scanning every file the project holds. Only the ignore files are dropped; see [Search](#search). |
| `Space / p` | not a Helix binding | `open-path-file-picker` | Added · Primary | The same unfiltered Finder, rooted at a typed path that need not be inside the workspace; see [Search](#search). |
| `Space / f`, alias `Space f` | project finder | `open-file-picker` | Changed · Primary | Opens the Finder in name mode at Runyte's stable project root. Files from the ignore-aware scanner, open buffers, and terminals share one score-merged list; a file-backed open buffer appears once and contributes its richer live-buffer identity. Tab switches to content mode without clearing the query, where file lines, authoritative open-buffer text including pathless buffers, and decoded retained terminal rows share the list. Both modes retain highlighting, preview, `Ctrl-t`, and typed activation; terminal content activation enters review at the retained row. Name fields cover structural names and paths, terminal program/title, a running terminal's number, and current/initial directories, with absolute, project-relative, `~/`, and basename path spellings. `file`, `terminal`/`term`, and `buffer` softly rank that type first rather than filtering the rest. The existing buffer and terminal managers remain separate action surfaces. |
| `:fuzzy-grep`, `:fuzzy-grep-directory` | — | `search-open-fuzzy-grep`, `directory-open-fuzzy-grep` | Added · Primary | `:fuzzy-grep` opens the unified Finder directly in content mode. The directory command stays files-only below the active directory. Both use native asynchronous, ignore-aware file scanning, fuzzy-rank non-empty UTF-8 lines, prefer authoritative unsaved buffer text over disk, display source and line identities, and open the selected match without invoking an external grep or finder. Ranked candidates are bounded at 50,000 lines and files over 4 MiB are skipped. |
| Directory Enter | open entry | `directory-open-entry` | Implemented | Enter is the only opening key; `e` was withdrawn so a directory buffer keeps the word-end motion every other buffer has. |
| Directory `Tab t` | no Helix equivalent | `terminal-open-directory-root` | Added | Opens an integrated terminal in the same pane at the directory the explorer currently shows, independent of the selected row. The explorer and any unsaved edits remain behind the terminal. |
| Directory `Tab c` | no Helix equivalent | `directory-open-workspace` | Added | Goes where `:cd` to the shown directory would, and additionally makes it a workspace when discovery finds none, refusing what an ide launch would not adopt. The letter is the one `:cd` starts with. Editor mode offers no workspace, so it is unavailable there. |
| `:cd [path]`, `:init [directory]` | `:cd` changes the process working directory | `cd`, `init` | Changed · Deviation | `:cd` follows ordinary workspace discovery: within the open workspace it moves the working directory, into a different one it attaches a persistent session or replaces an ide editor, and where none exists it moves without creating state. A bare `:cd` uses the active explorer or terminal. `:init` makes the exact directory a workspace and moves there, mirroring `--init`. An ide move is refused by unsaved buffers, active plugin work, or live terminals. |
| Directory `Tab e` | no Helix equivalent | `directory-open-system` | Added | Opens the directory the explorer shows in the system file manager using `xdg-open` on Linux and `open` on macOS, independent of the selected row. Preserves unapplied edits. Refused outside a directory buffer. |
| Directory `Tab f` | no Helix equivalent | `directory-open-finder` (`:directory-open-finder`) | Added | Opens the unified Finder rooted at the directory the explorer currently shows, independent of the selected row, so the same letter the Finder takes in every namespace reaches it here. It takes the project's ignore-aware scope rather than the unfiltered one `Space / p` uses for a typed path: an explorer inside the project inherits the ignore rules from the project root down, and one outside it reads them from its own directory down. The hidden-file rule is `editor.show_hidden_files` either way, so a listing showing dotfiles opens a finder that offers them. An explorer below or outside the project root is a scope of its own, so the Finder title names that root; an explorer at the project root opens the ordinary project Finder and its title says nothing. Refused with `the active view is not a directory buffer` outside the explorer. |
| Help `q` | no Helix equivalent | `close` | Added | Scoped to the read-only general `[help]` manual and contextual `[view help]` buffer. `q` and `Q` stay unbound everywhere else, as the macro row below records; help is read-only and row-oriented, so the letter costs nothing here and matches what Vim and Helix bind in their own help. |
| `Space ?`; `:help [topic]`, `:? [topic]` | no Helix equivalent | `help` | Deviation | `Space ?` opens contextual read-only help for the active buffer type, with scoped bindings, prefixes, and direct keys generated from the keymap registry plus prose for application-level mouse actions that have no binding row. `:help` / `:?` opens the separate general `[help]` manual, and an optional topic such as `regex` or `mouse` positions that retained special buffer at its section; `:help lsp` includes the complete language-server setup shape and lifecycle commands. Both scroll, search, split, close, and remain jumpable while they are among the eight most recently active clean special buffers. Contextual help remains one document per buffer type rather than per mode; `normal_and_select_bind_the_same_sequences` in `keymap.rs` fails if that assumption stops holding. |
| `:tutorial [reset\|sessions\|next]` | no Helix equivalent | `tutorial` | Added | Opens ordinary read-only instructions beside disposable scratch text and detects exercise completion by observing editor semantics. Completed exercises remain visible until `:tutorial next`; this continuation does not skip unfinished exercises. Its initial picker chooses whether lesson prose shows Vim-like motion spellings, Helix-like motion spellings, or both; this changes neither Runyte's keymap nor its selection behavior. The curriculum includes Runyte's deliberate `x`/`X` line-selection behavior and hands-on transitions from scratch text to an editable explorer and back, then from the underlying buffer to a terminal pane surface whose child is explicitly closed through the terminal manager. In mux mode the final lesson verifies a real detach and later client attachment; ide mode explains the boundary and points to `:tutorial sessions` after a mux launch. Both endings direct the reader to `:help` and contextual `Space ?`. |
| Directory `-`, Backspace | parent directory | `directory-open-parent` | Implemented | Retargets the pane's one explorer and selects the child directory just left, so Enter immediately returns to it. If that child is filtered from the parent listing, the parent's saved view remains intact. |
| Directory `Space r` | refresh directory | `reload` | Added · Primary | Refreshes the active explorer through the shared reload binding and requires confirmation before discarding dirty directory edits. Bare `r` remains the normal-buffer replace-character command. |
| Directory `.` | not a Helix binding | `directory-toggle-hidden-files` | Added | Shows or hides dotfiles in every clean explorer by setting `editor.show_hidden_files`, which is written to `config.yaml` and therefore survives the session. A hidden entry is absent from the baseline as well as the listing, so it is neither planned as a deletion nor reported as a change; a dirty explorer refuses the toggle, since re-reading would discard edits that never reached a write plan. A value that cannot be saved still applies to the session, with the reason on the status line. Because the setting is also read by the Finder, path completion, and workspace search, this key changes their scope too. |
| Directory `?` | not a Helix binding | `directory-toggle-details` | Added | Toggles an `ls -l`-style read-only prefix with permissions, owner, group, human-readable size, and modification time by setting `editor.explorer_details`. The filename remains the row's only editable text, and a symlink's read-only target hint remains after it. The setting reaches every open explorer and is written to `config.yaml`. Unlike the other two explorer settings it is available on a modified explorer, because a prefix over the rows already listed re-reads nothing. |
| Directory `Tab h/d/o` | not a Helix scope | `directory-toggle-hidden-files` / `directory-toggle-details` / `directory-choose-order` | Added · Primary | The explorer's Tab menu holds the three settings that decide how it shows a directory: `h` and `d` toggle dotfiles and details outright, and `o` opens the six listing orders as a flat list marking the one in use. Every order groups directories before files. `name`/`name_descending` sort A to Z and Z to A, `modified`/`modified_descending` oldest and newest first, `size`/`size_descending` smallest and largest first; a directory's length is its own bookkeeping rather than what it holds, so a size order leaves directories in name order. Entries sharing a key keep their name order. The order is `editor.explorer_sort` and applies to the explorer alone — the Finder and workspace search keep ranking by relevance. |
| Markdown `?`; `:render`, `:markdown` | no Helix equivalent | `toggle-markdown-render` | Added | Renders the active Markdown document into a generated read-only page and returns from that page to its source. Both directions carry the cursor to the corresponding text; removed markup and generated decoration use the nearest mapped character, and an immediate round trip restores the exact source position even on removed markup. Emphasis, headings, lists, quotes, tables, links, and fenced code are rendered rather than concealed: the markers are absent from the page because they were never written into it, so no offset in the document moves and the source keeps every editing key. The page is generated from the buffer rather than the file, so it shows unsaved work, and re-rendering reuses the one page per document. Each pane remembers which of the two it last showed: opening the document by name (`:open`, `:split`/`:vsplit` with a path, Finder name rows, including the buffer row an open document is listed as, the directory tree, explorer entries, Git changed-file rows, `gf`, native launch targets without a position, and `file.md#heading`, which lands on the page heading) returns to the page when the pane left it there, while positional requests (Finder content matches, diagnostics, definitions, references, native launch targets with a position, and all host/`--wait` opens) open the source. A split inherits its parent's memory. Returning to a page from jump history, the buffer list, or the previous destination regenerates it when the source changed. The page closes with its document, is exempt from detached special-buffer retention while the document is open, and closing the page returns the document to opening as source. The scope covers a Markdown document and its page alike, which is what lets one key open the page and leave it; it is not a special-buffer scope. The pathless scratch buffer names no language, so `editor.scratch_markdown`, on by default, puts it in the scope too and renders it as `[rendered scratch]`; the option decides reflow and rendering together, and `false` leaves the scratchpad plain text with no `?` binding. |
| Directory `x y` / `x d`, then `p` | Helix selection, yank/delete, paste | existing modal commands | Implemented | The register retains file identities across explorer navigation and panes, so `:w` reviews a copy or move rather than creating an empty file. No Oil-specific binding is added. |
| Directory `Ctrl-w v/s`, `Space w v/s` | split-open entry | `pane-split-vertical` / `pane-split-horizontal` | Changed | The directory scope no longer shadows the split sequences. Splitting an explorer shows the same listing in both panes, exactly as splitting a file shows the same text, and it no longer depends on a row having an entry on it. The new pane still takes an explorer of its own as soon as it navigates, which is what keeps a copy across two explorers possible. |
| `Space v` | a different Helix action | — | Removed | Vertical split remains under `Space w v` and compatibility `Ctrl-w v`. |
| `Space h` | a different Helix action | Help prefix | Deviation | `Space h k` describes a key without executing it; `Space h a` browses actions; `Space h m` describes the active mode. Documentation remains under `Space l h`; horizontal split remains under `Space w s` and compatibility `Ctrl-w s`. |
| `Space q`, `Ctrl-q` | not Helix defaults | — | Changed | V0 quit shortcuts removed in every mode, including prompts. Leaving the editor is a typed decision: `:q[!]` closes the active pane and a buffer displayed only there, and leaves only from the last pane, while `:qa[!]` always requests an editor exit. In mux mode that exit stops the session; `:detach` is the distinct leave-it-running operation and preserves every pane, buffer, edit, and terminal without a force form. Ordinary quit spellings, including `:qa!`, refuse while terminal children run. `:quit-all!!` (`:qa!!`) explicitly discards unsaved buffers and terminates the current workspace’s terminals before quitting or stopping its persistent session; other protected host work still blocks it. |
| `Space ?` | command palette | `show-help` | Deviation | Retains Runyte's contextual view help; `:` opens its command palette. The palette spelling `:? [topic]` is an alias of `:help [topic]` and opens the separate general manual. |
| `Space w` save | not a Helix default | — | Changed | V0 shortcut removed because `Space w` is now window mode. Use `Ctrl-s`, `:write`, or `:save`. `:save` and `:save!` are Runyte aliases of `:write` and `:write!` with no Helix counterpart, for people who reach for the verb rather than Vim's spelling; `:w` and `:w!` are unchanged. |
| `Space b b` | buffer picker | `open-buffer-picker` | Implemented · Primary | Shows the buffer scope of the Navigator: recent-activation order, fuzzy name/path filtering, and `*`, TYPE, NAME and STATE columns. Enter visits an already-visible pane or shows the buffer in the active pane; **Bring into active pane** is available in Tab actions. The bounded authoritative in-memory preview starts shown and `Ctrl-t` toggles it; a pinned registry-backed legend names the list keys. Its Tab menu offers **Close hidden buffers** across the workspace, preserving buffers visible in any pane, unsaved edits and pending saves. TYPE uses the pane-title kind; NAME holds a project-relative path (normally `.` for the root explorer), a home-abbreviated or absolute outside path, or the structural name. Overlong names shorten in the middle; STATE collects `[+]`, `[STALE]` and `[RO]`. The eight most recently active clean special buffers remain discoverable and jumpable; activating a ninth retires the least recent detached one. Dirty special buffers remain discoverable, while empty clean scratch buffers retire when no pane displays them. Helix reaches it at `Space b`; Runyte made `Space b` the Buffers namespace and doubled the letter, as `Space m m` does. |
| `Space b c` | not a Helix binding | `close` (alias `c`) | Added · Primary | Safely closes the active buffer without changing the pane layout. Each affected pane uses its own most-recent-buffer history, then any other live buffer, or receives a scratch buffer when none remains. Unsaved text is refused; typed `:close!` / `:c!` is the explicit discard path. `:buffer-close`, `:bc`, `:close-buffer`, and `:cb` remain compatibility aliases. A terminal is not a buffer and is explicitly refused. |
| `Space b d` | not a Helix binding | `diff-disk` | Added · Primary | Reads one complete current disk revision and compares its read-only `[disk] path` snapshot on the left with the authoritative editable Runyte buffer on the right. Binary, deleted, unreadable, and oversized disk revisions are refused without changing the pane layout or source. |
| `Space b n` | no Helix binding | `new-buffer` (`:buffer-new`, alias `new`) | Added · Primary | Opens a fresh pathless scratch buffer in the current pane and records the previous buffer in that pane's history and jumplist. Helix's `:new` is kept as the alias, but its `:n` short form is not, because a single letter is too cheap for a command that discards nothing. |
| `Space / /` | global search | `search-workspace-regex` | Implemented · Primary | Searches UTF-8 workspace files and authoritative unsaved open buffers. The literal flavour is `Space / s`; see [Search](#search). |
| `Space /`, `Space s` | — | namespaces | Added | "Look past this buffer" and "Selections". `Space /` replaced the `Space s w` namespace and the bare `Space /` alias it carried; its own short spelling is now `Space f`, which reaches the Finder rather than the prefix. Its label stopped naming the project when `Space / p` gained the ability to root a finder outside the workspace. |
| `Space m` | — | namespace | Added | "Macros". |
| `Space t` | — | namespace | Added | "Terminals". Helix has no terminal, so nothing is displaced. Every command under it is Runyte's own. |
| `Space t n`; `:terminal [command]`, `:term`, `:t` | `Ctrl-w t` focuses the topmost window | `terminal-open` | Added · Primary / Deviation | Runs a program on a pseudoterminal in the active pane. With no argument it runs `$SHELL` on Unix or `%COMSPEC%` (falling back to `cmd.exe`) on Windows. Explicit arguments use shell-style splitting on Unix and Windows command-line quoting on Windows. `Ctrl-w t` instead toggles a floating terminal, including in Terminal Insert; `terminal-open` remains rebindable there. Native Windows terminals use ConPTY; the user guide records executable, quoting and working-directory limits. |
| `:terminal-file-directory`, `:terminal-directory-root`, `:terminal-selected-directory`, `:terminal-session-directory <number\|name>` | no Helix equivalent | contextual terminal creation | Added | Explicitly chooses the active file parent, explorer root, selected directory entry, or another terminal's validated OSC 7 directory without changing bare `:terminal` semantics. |
| `Space t t`; `:terminals` | no Helix equivalent | `terminal-open-list` | Added · Primary | Opens the terminal scope of the Navigator, including dimmed exited terminals retained with `editor.auto_close_terminal: false`, with the same columns, fuzzy filtering, preview-on default and pinned key legend. Running terminals precede exited ones, each group in recent-activation order; the opening order stays fixed. STATE holds exited, unread and bell flags; the preview shows the live styled screen, or the final screen for an exited terminal. A running terminal's number remains searchable as `3` or `#3`; an exited terminal holds no number and is found by name. A child exit reveals that pane's most recent buffer, or a scratch buffer, without closing the pane; by default, its session and output are forgotten. With `editor.auto_close_terminal: false`, future exited sessions remain listed and their bounded output remains searchable and reviewable until explicit Close removes both. Changing the setting does not discard already retained sessions. Enter visits a terminal, focusing its existing pane when visible and otherwise showing it in the active pane; an exited terminal opens in Normal/review mode. **Bring into active pane** explicitly moves its single view here and reveals the old pane's buffer, so two rectangles never race to resize one PTY. Pane titles carry a `[terminal #<number>]` prefix while the terminal runs, the number being the lowest no running terminal holds and released on exit or close, and `[terminal]` once it has exited, and the active pane title adds `[insert]` while keys reach the child, NORMAL being unmarked; those decorations are not part of the name accepted by typed commands. `:terminal-show <number\|name>` and `:terminal-rename <name>` complete the typed surface. Close in the manager's Tab menu terminates a live child or removes an exited session and its retained output. Force kill in the same menu always requires a second Enter in a confirmation naming the terminal (Escape cancels), including for visible terminals, then kills its process group and removes its retained output; it is unavailable for exited terminals. Both actions use the existing SIGHUP/SIGKILL teardown; `:close[!]` and ordinary quit spellings refuse to do either; `:qa!!` explicitly terminates this workspace’s terminals and quits. Terminals are not buffers and remain absent from `Space b b`. |
| `Space t r`; `:terminal-rename <name>` | no Helix equivalent | `terminal-rename` | Added · Primary | Opens the active terminal's rename prompt; the terminal manager exposes the same action through Tab. |
| `Space t q` | no Helix equivalent | `terminal-leave` | Added · Primary | Shows the pane's buffer again and leaves the program running. No colon spelling: it is a property of a view rather than an action on the editor, and every other way of pointing a pane at a document does the same thing. |
| `Space t y`; `:terminal-output` | no Helix equivalent | `terminal-copy-output` | Added · Primary | Freezes the session's screen and history into an ordinary read-only generated buffer, where search, multiple selections, and yank work on real text. This is the honest answer to what Normal mode over a live terminal cannot offer: the cells are a picture of the child's text, not the text. Under the alternate screen there is no history behind the visible screen, and the status line says so. |
| `Space t s`; `:terminal-send [number\|name]` | no Helix equivalent | `terminal-send` | Added · Primary | Sends the selection — or the whole buffer when nothing is selected — as one bracketed paste. Without a target it chooses the only live terminal visible in another pane, else the most recently focused live terminal, else the only live terminal; exited programs are never chosen implicitly, while a running terminal's number or an unambiguous name makes targeting deterministic. |
| Terminal Insert, ordinary keys | — | sent to the child | Added | `Escape`, `Ctrl-c`, `Ctrl-o`, `Space`, text, and ordinary control keys reach the program unchanged. The deliberate exceptions are the staged Normal/review key `Ctrl-\` and the restricted `Ctrl-w` window prefix, joined by `Ctrl-h/j/k/l` while `editor.fast_pane_keys` is on. |
| Terminal Insert `Ctrl-w h/j/k/l`, control-key suffixes, `w`/`Ctrl-w`, `x`, `H/J/K/L`, `v`/`Ctrl-v`, `s`/`Ctrl-s`, `f`, `z` | — | direct pane navigation, swapping, splitting, and maximization | Deviation | `Ctrl-w` begins a restricted declarative namespace without sending a byte or changing mode. Directional focus and `w` move immediately: a live Normal terminal destination starts Insert, a reviewed terminal stays in Normal/review, and a document destination starts Normal. Arrow suffixes are unbound; after one cancels the prefix, the source terminal remains in Insert. `H/J/K/L` move the pane to a whole layout edge without changing its terminal state. `x` moves the terminal together with its live/review state and does not restart its child. `v`/`s` create a side-by-side/stacked document pane while the child stays live in its original pane. `f`/`z` toggle full-screen/zen presentation while preserving terminal Insert; the modal bindings preserve live Normal, Normal/review, and Select the same way. These window actions never capture or discard terminal review. Canceling any other unbound continuation likewise leaves the source terminal Insert. Close and only-window continuations remain unavailable here. |
| Terminal `Ctrl-\` | — | leave terminal input / enter review | Added | From INSERT the first press returns to live NORMAL without freezing output; from live NORMAL the second press captures the bounded review snapshot. Further presses remain in review, and `i` returns to input. `Escape` cannot be the exit because full-screen programs and agents need it. **Two spellings.** A terminal implementing the kitty keyboard protocol reports the character; a legacy one has only the control byte `0x1c`, which Crossterm decodes as `Ctrl-4` from the historical table. Runyte requests disambiguated Ctrl keys on macOS while deliberately leaving repeat/release reports off there; terminals without the protocol retain the legacy spelling. Both spellings therefore reach this command. This joins `Ctrl-i`/`Tab` in the list of ambiguities the outer protocol was meant to fix but cannot require every terminal to resolve. |
| Terminal `i`, `a`, `I`, `A`, `o`, `O` | — | `terminal-enter-input` | Deviation | All six type again rather than opening a line or moving first, and all six return the view to the live screen. There is no offset to open a line at. |
| Terminal Normal motions; `v`; `%`; `x`/`X`; `C`/`Alt-C` | — | terminal review navigation and selection | Added | A second `Ctrl-\`, or the first review operation from live Normal, captures bounded immutable retained output. Character-find, word, line, vertical, paragraph, full-page, and half-page motions move every visible caret and keep the primary one inside `editor.scroll_offset`; `v` enters Select mode and the same motions extend every selection inclusively through both the anchor character and the character they land on, in either direction, while `%` selects all retained review text. `gg`/`ge` address the oldest/newest captured rows, and `gw` applies the ordinary visible-word labels to terminal cells. `x`/`X` use Runyte's transient whole-line selection, and `C`/`Alt-C` add carets below/above at the same occupied terminal-cell column while skipping short rows. `Escape` collapses every review selection to a caret and returns to Normal, whichever key made it, as it does over a file. The alternate screen contains only its captured visible screen. |
| Terminal `s`, `/`, `n`, `N`, `)`, `(` | — | terminal review search | Added | Searches the Normal-mode snapshot literal case-insensitively on `s` or by regular expression on `/`, and moves stable highlighted matches while live output continues behind it. The terminal modes bind separate terminal-search actions; remapping document `normal` does not move these keys; `Space f` opens the Finder here as it does over a document. |
| Terminal `y`, `Space c y`, `p`, `P`, `Space c p`, `Space c P` | — | register/system copy and terminal paste | Deviation | `y` copies the caret character or all current review selections, newline-separated, to the selected Runyte register; `Space c y` is the explicit system-clipboard copy. Line selections retain their terminating newline. `p`/`P` send the selected Runyte register and enter Insert so the next key reaches the child. `Space c p`/`Space c P` send the system clipboard and stay Normal. Both discard review and paste at the live child's real cursor; before/after has no terminal meaning. Buffer `p`/`P` retain their ordinary Normal-mode behavior. |
| Terminal `u` | `undo` | terminal paste undo | Deviation | A terminal has no transaction log to roll back, so `u` does the only thing an editor can honestly do about text that is already the child's: it sends one delete per character last sent, which a line editor at a prompt answers by erasing exactly the paste. It is offered only while that paste is still the child's last input — any key typed into the terminal ends it, and one undo per paste — and it is refused for an unbracketed paste that carried a line break, since the line discipline has already run what it saw. `U` (`redo`) has no terminal meaning and stays refused. |
| Terminal, everything else editing-shaped | — | refused | Added | Commands that would transact against the hidden document remain refused. Project-wide search, windows, splits, pickers, Git, help, and colon commands are unaffected. |

## Insert, picker, and prompt

The `:` command palette lists only commands that can run in the active view:
platform, mode and frontend restrictions, service capabilities, and the target
the view must supply (`CommandContext` in `src/command.rs`) all hide a command
rather than dimming it (Deviation). Every registered spelling still resolves,
and Enter on a hidden one reports its reason without running or substituting
another command. Key hints and help keep their capability-dimmed presentation.
Among the commands offered, the palette ranks exact canonical names and aliases
equally, ahead of name or alias prefixes and then metadata matches. Thus `:t`
and `:term` offer `:terminal` first, while `:tu` offers `:tutorial`. Each
command appears once; a matching canonical prefix keeps its canonical display
spelling, and a prefix matching only an alias displays that alias.

| Sequence | Helix command | Runyte command | Status | Notes |
| --- | --- | --- | --- | --- |
| Insert `Escape` | normal mode | `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]` | Implemented | Commits the Insert action as one undo checkpoint and clamps the cursor to Normal semantics. An Insert session opened by `a` first steps each caret back onto the last inserted character; see `i`, `a`. |
| Insert `Ctrl-\` | no Helix default | `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]` | Added | Leaves Insert for Normal in both buffer and terminal panes. Legacy terminals report `Ctrl-\` as `Ctrl-4`, which is accepted as a compatibility spelling. Repeating it is idempotent over a buffer; over a live Normal terminal it explicitly enters review. |
| Insert `Ctrl-w` + pane suffix | no Helix default | matching window command | Added | Begins a restricted window namespace without first leaving Insert. Directional, next-pane, swap and move-to-edge continuations are available in every Insert view; terminal panes additionally allow vertical/horizontal splits and full-screen/zen toggles. Bare `Ctrl-w` keeps Insert. Close and only-window remain Normal-only. |
| Insert `Alt-Backspace` | delete previous word | `delete-word-backward` | Implemented · Primary | Unicode-safe. Clears leading indentation before the caret in one press, stopping at the current line's start; can join lines when invoked at column zero. |
| Insert `Alt-Delete` | delete next word | `delete-word-forward` | Added · Primary | Deletes the current word, or intervening whitespace plus the next word. |
| Insert `Ctrl-u`, `Ctrl-k` | delete to line start/end | matching delete commands | Implemented | Half-open buffer range edits. |
| Insert Backspace, `Shift-Backspace` | delete previous character | `delete-char-backward` | Implemented · Deviation | Shift-Backspace aliases Backspace. With smart newline enabled in Markdown, Backspace after an empty list marker replaces it with its content alignment; the next Backspace removes that alignment in one press. Leading spaces/tabs delete to the previous visual tab stop using the buffer’s effective width; text and line boundaries retain ordinary deletion. |
| Insert Delete | delete next character | `delete-char-forward` | Implemented | Joins the next line at line end. |
| Insert `Ctrl-j`, Enter | insert newline | `insert-newline` | Deviation | Always preserves the row's exact leading indentation. With `editor.smart_newline` enabled, it uses syntax indentation where available and continues Markdown bullets, numbered and lettered items, canonical uppercase Roman numerals, and unchecked task items. Enter on an empty item ends its list. In other file types, recognized list items retain their hanging indent. Smart newline is enabled by default. |
| Insert `Tab` | smart tab | `insert-indent` | Deviation | With smart newline enabled in Markdown files or Markdown scratchpads, Tab at the end of a whitespace-only line aligns with the preceding list item’s content, including nested lists and continuation lines. Alignment uses spaces to reach the exact column; once aligned, or outside that context, inserts the buffer’s effective indent style: spaces to the next visual tab stop or one tab. Runyte resolves global defaults, explicit language overrides and ordered workspace-relative file patterns; it does not detect indentation from content. |
| Insert `Shift-Tab` | insert tab | `insert-other-indent` | Deviation | Inserts the other style: one tab with effective `indent: spaces`, or spaces to the next configured tab stop with effective `indent: tabs`. |
| Insert `Ctrl-x` | `completion` | `trigger-completion` | Implemented | Alias advertised by `Space l c`. The explicit session filters the server response by the identifier already before the caret, honors LSP `filterText`/`sortText`, and remains authoritative through further typing and Backspace/Delete until space, newline, acceptance, dismissal, caret movement, or another editing command. Zero matches hide the popup without allowing Word or Path to take over; `.`/`:` refresh the LSP context. Language completion is also requested automatically after `.` and `:` without creating this pinned session. Typing `/` outside an explicit session opens automatic path completion for a valid filesystem directory. Word completion has no trigger key: once a prefix reaches `editor.word_completion_minimum` characters (3 by default), it offers words from open buffers, but never overrides Language or Path. Not a Helix concept. |
| `:` path arguments | Helix command-line completion | command palette path hints | Implemented · Deviation | After a path-valued command and its separating space, the palette lists bounded filesystem matches from the editor working directory or the absolute path being typed. Directories sort first and retain a trailing separator so Tab can descend; `:open` opens a selected directory as Runyte's editable explorer. `~` expands to the user's home directory, and typing a dot prefix reveals matching dotfiles. Where Helix's Enter always runs the typed line, Runyte's Enter accepts the selected hint as Tab does while the typed path names no existing entry, and runs the command once it does; Left then Enter submits a missing path as typed. The finder path prompt and plugin local-path fields follow the same rule. |
| Insert arrows/Home/End/Page | movement | matching motions | Implemented · Primary | Direct Insert-mode movement bindings. |
| Insert `Ctrl-s` | undo checkpoint | `save` | Deviation | Retains Runyte’s global save shortcut. |
| Config `Tab` | — | `override-setting-language`, `override-setting-pattern`, `remove-setting-override` | Added | On width/style rows, offers language and file-pattern overrides. On a saved override, offers removal. Enter edits global and scoped rows through the same typed/choice surfaces. |
| `Space o o`, `Space o t`, `Space o s` | configuration menu | `open-settings`, `open-theme-settings`, `service-health` | Added · Primary | Settings open as the searchable read-only `[config]` buffer; Enter opens a typed or finite-choice popup and persists only on Enter. The read-only health picker reports syntax, LSP, Git discovery, and diagnostic-log state without requiring those services. |
| `:log-open` | `:log-open` | `log-open` | Implemented · Deviation | Named after Helix's command and, like it, opens the editor's own log as a read-only buffer. It differs in what it opens: Helix shows one per-user log file, while Runyte opens the log of the process that owns the workspace — an ide-mode editor's `standalone-<pid>.log` or a persistent host's `host.log`, both under the workspace state directory. Editor mode keeps no log unless started with `--log PATH`, and then opens that file. It never opens or aggregates a client-side trace, and Runyte has no `:log-truncate`. Unbound, as in Helix. |
| Picker `Ctrl-p`, `Shift-Tab` | previous entry | direct picker action | Implemented | Up remains an alias; printable `k` filters. Shift-Tab retains previous-entry navigation in the Finder while Tab switches between name and content modes. |
| Picker `Ctrl-n`; directory/content picker `Tab` | next entry | direct picker action | Implemented | Down remains an alias; printable `j` filters like other text. Tab instead switches unified project-finder modes. |
| Picker page/Home/End | navigation | direct picker action | Implemented | Paging is clamped. |
| Picker `Ctrl-s`, `Ctrl-v` | horizontal/vertical open | split and open | Implemented | The Finder applies these actions directly to its selected file. |
| Preview picker `Ctrl-t` | toggle preview | direct picker action | Added | File previews read at most the first 64 KiB (including for large files). Buffer-manager and combined-finder previews use bounded authoritative in-memory buffer text; terminal previews in the Navigator, terminal manager and name-mode Finder show the live styled screen without focusing or resizing the child. Content-mode Finder keeps static numbered match snippets. Every preview is hidden automatically on narrow terminals. |
| Picker Space, Escape, `Ctrl-c` | close picker | close picker | Implemented · Deviation | An initial bare Space closes a picker or modal result list symmetrically with the Space binding that opened it. After a project/content finder query, or a result list's filter, contains text, Space remains its term separator; a report has no filter and always closes. A filterable list ranks its rows with the finder's line matcher, so `/` in a row is an ordinary character. Exact-text confirmations and interaction-line prompts retain literal spaces. Printable `q` is ordinary fuzzy-filter text. |
| Session manager Up/Down, `Ctrl-p`/`Ctrl-n`, Shift-Tab, paging, Home/End | contextual picker navigation | `list-next`, `list-previous`, `list-page-down`, `list-page-up`, `list-first`, `list-last` | Implemented | Moves through filtered session rows or the open action menu. `Ctrl-d`/`Ctrl-u` page and Home/End jump to the ends, as in every other list picker. These are `Mode::List` registry bindings shared by every list; the chords are their primary spellings, named by the manager's key legend, and the arrow and paging keys are platform spellings of the same commands. |
| Session manager Tab, Enter | contextual actions/open | direct session-manager action | Implemented | Enter attaches to the selected workspace's session, starting a stopped one. Tab opens the one manager menu, listing only the actions that row's own state can answer: Open, Rename, Renumber, Close, and Force close for a running session; Open, Rename, and Forget for a stopped one. Force close opens a confirmation on its first Enter and acts on the second. Rename and Renumber each open their own prompt; Renumber returns to the manager with the same row selected whether it is submitted or abandoned, while Rename leaves the manager closed. |
| Session manager `1`-`9`, `Ctrl-t`, Escape, `Ctrl-c`, bare Space | attach/preview/close | digits and Space: direct session-manager action; `list-toggle-preview`, `list-close` | Implemented | A digit attaches to the session holding it while the filter is empty, and is ordinary filter text once anything has been typed. `Ctrl-t` toggles the preview column for the lifetime of the open manager; moving between rows and refreshing rows or preview data preserves that choice. Escape, `Ctrl-c`, and an initial bare Space all close the manager. There is no all-workspaces scope toggle and no refresh key: the listing is the per-user visited-history catalog rather than a filtered view over something wider, and each row's health is requested for the selection as it moves. |
| Result picker Up/Down, `Ctrl-p`/`Ctrl-n`, Tab | navigation | `list-next`/`list-previous`; Tab: direct picker action | Implemented | Tab advances in symbol, reference, diagnostic, and code-action pickers; in buffer and workspace lists it opens contextual actions; in the theme choice list it cycles the shown group between every theme, the dark ones, and the light ones. |
| Result picker Enter, Escape, printable keys | select/close/filter | direct picker action | Implemented | Typing filters; Enter jumps to a location or runs an action. |
| Config buffer Enter | choose or type a value | `activate-setting` | Added | Each setting has one logical row; normal `Space p s` soft wrapping preserves its identity on visual continuations. Finite values use a list popup; numeric and unbounded string values use a typed popup. Restart-required values are saved without pretending the running service changed. |
| Buffer picker Enter, Tab | open/contextual actions | direct buffer picker action | Added | Enter opens. Tab offers only valid Save, Discard, or Close actions; explorer buffers expose none. Discard requires confirmation and Close never discards dirty text. |
| Completion `Ctrl-n`/`Ctrl-p`, arrows, Tab, Escape | navigate/accept/dismiss | direct popup action | Implemented · Deviation | Overlay handler, like the file picker and text prompts. Only Tab accepts, for every source: a completion popup can open on its own (Language after `.`/`:`, Path after `/`, Word for any three-character prefix), so Enter is kept a plain newline everywhere rather than risk swallowing one. Escape dismisses an automatic Word popup and returns to Normal mode in the same press; Language and Path popups retain dismiss-only behavior outside the explorer. The popup titles itself "LSP Complete" for a language-server response and "Complete" otherwise. |

The Unix manager behavior in the table above requires mux mode. On
Windows, `Space Space` and `:session-list` open the native catalog manager
when its owned service is available. Rows for different live publications of
one project remain distinct. In a persistent editor, Enter or Tab > Open
visits the selected compatible running publication or starts the selected
stopped row; a fresh catalog refuses a replaced publication or changed record.
An ide-mode editor keeps a control-only manager. Tab offers Open, Rename,
Renumber, Close, and confirmed Force close for a compatible running row; Open,
Rename, and Forget for a stopped row; and Force close for an incompatible
running row. The manager marks the exact current publication and accepts
`1`–`9` for numbered running sessions while its filter is empty. The persistent
editor's strip uses exact live-publication identities and
can visit a running entry by click. Explorer `Tab s`, the manager Ctrl-o
directory chooser, a terminal's validated reported directory, and Git
worktree open/create visit or start the selected exact directory's session
through the native catalog. `Space 1`–`Space 9` and `Shift-Left`/`Shift-Right` visit running sessions by number
or cycle order. `:session-stop` requires
an explicit unambiguous selector on Windows, and `:session-clean` cleans
verified stopped history globally. The control commands use the
`SessionControls` capability; visiting a selected live session requires
`PersistentSession`.

The session manager is reached by `Space Space` and by `:session-list`
(`:sl`); see its row above. Runyte also adds `Space 1` through `Space 9` to
attach to the same numbered running sessions without opening the manager.
These Normal/Select bindings share its digit lookup, require mux mode,
follow the configured leader, and have remappable `session-1` through
`session-9` identities. Missing numbers report an error. Numbered shortcuts
never restart stopped sessions or take over an occupied attachment.

## Architectural notes

- Normal, Select, and Insert modal execution queries `Keymap`; sequences are
  not duplicated in `App`.
- A pending key sequence is `KeySequence` data of arbitrary length.
- Exact, prefix, exact-and-prefix, invalid, Escape, and Backspace states are
  deterministic.
- A table's own key wins over what the table inherits, in both directions: a
  shorter key hides the longer ones it begins, and a longer key of the
  configuration hides the shorter action it begins with, in every preset,
  and advice says which. The same holds for a layered preset's own shorter key
  in that table. A key that opens the command palette, that only goes back
  to Normal, or that runs what `Esc` runs there is not hidden: the longer key
  is refused alone. Macros are not looked into. Any other two such keys in one
  table are a conflict.
- Planned and unsupported bindings use the same registry and command metadata
  as implemented bindings.
- Pickers, prompts, menus, confirmations and the other controls are not
  editor `Mode` values. Their entry points are registry commands; their keys
  are resolved against their control tables by the control input router
  (`src/app/control_input.rs`), which also owns pending prefixes and steps.
- A terminal is a pane content type, not a `BufferKind`. `Pane::terminal`
  names the live session a pane shows *instead of* its buffer, and `buffer`
  keeps its ordinary meaning as the document that pane returns to. Nothing in
  `src/terminal/` is a rope, a transaction, or an undo group, because a
  terminal has no answer to what any of them ask.
- Terminal Insert sends keys directly except for the keys its typing tables
  (`terminal-insert`, `terminal-typing`, `typing`) bind. In the Runyte preset
  these are `Ctrl-\` (and `Ctrl-4`), the window key's menu, `Ctrl-C` copy and,
  in a persistent session, `Shift-Left`/`Shift-Right`, plus `Ctrl-h/j/k/l`
  while `editor.fast_pane_keys` is on.
  `Ctrl-\` reaches `[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]`; `Ctrl-w` enters the restricted window
  grammar used by buffers. The terminal input mode declares its terminal-safe
  continuations, keeping execution, help, and hints in one source of truth.
- The rename prompt is a fourth `PromptKind` reusing the search prompt's
  editing model rather than a new text-entry surface. The search, workspace
  search, and selection-filter prompts carry their flavour in the `PromptKind`
  variant, so the label follows the command that opened it without a second
  piece of state to keep in step.

## Git discovery recovery

`:git-refresh` remains an added Git command with its existing bindings. Every
use starts one asynchronous discovery attempt before anything is read: after
discovery failed, after it found the project outside Git, which may since have
become a repository (#208), and with a repository attached, which may since
have been deleted or replaced by a nearer one (#211). An unchanged answer
refreshes the attached repository; no answer detaches it, leaving the project
as one found outside Git; a different answer switches to it. Either change
closes the old repository's views. A failed attempt detaches the repository
and latches its diagnostic; one that `:git-cancel` stops, or that the queue
refuses, leaves the attached repository as it was. `:reload` in the
changed-file list runs the same refresh. Automatic refresh never switches
repositories. The shared registry keeps it unavailable only while discovery
runs. Other Git commands
keep their repository requirement and expose the retained failure, or the
repository absence, with a `:git-refresh` hint; key-driven refusals carry it
as well as the palette. A failed discovery is never retried automatically or
on persistent session reattachment. After a clean absence, and while automatic
Git refresh is on, the Git monitor watches the project root, and the `.git`
directory once it exists, non-recursively. A change there starts a discovery
whose result is not announced; a failure of that discovery counts as absence,
and a change seen while a repeat discovery runs gets one more attempt. Five
automatic misses in a row stop automatic discovery until `:git-refresh`. The
service-health report includes Git discovery state.

## Configuration reload

`:config-reload` is Implemented, a command-only identity in the Configuration
category with no default binding. Helix spells the same command the same way,
so the name matches rather than being a Runyte addition; what it covers is
wider, because Runyte's configuration also describes language servers and
configured plugins. It re-reads the configuration file the running editor
loaded, including an explicit `--config PATH`, and is the supported path for
edits made outside the registry-backed `[config]` page. There is no file
watching and no idle poll: the reload happens when the command runs, and only
in the workspace it was run in.

Runyte has no `:config-open`. `:config` and its `settings` alias open the
registry-backed settings page rather than the YAML file, which is a Deviation
recorded here because the two editors give the same word different subjects.

The `keys`, `key-tables`, `buffer-types` and `pointer` sections are recompiled
by the same code startup uses, so dispatch, help, and key hints continue to
read one registry after a reload; rejected entries are counted in the result
exactly as they are at startup, and the key table rules recorded above are
unchanged by reloading. A replacement that
cannot be parsed or validated leaves the compiled keymap, and the rest of the
running configuration, untouched. The compiled maps also carry the keys of
every plugin running at the time, which are laid back over the reloaded
section; a section that collides with one of them is refused on its own and
the bindings in use are left alone.

`editor.mouse`, `lsp.enable`, `mode`, and `workspace.state` are read
before the editor exists. A reload keeps their running values and names them as
requiring a restart; the file's values still become the saved ones the settings
page offers.

## Configuration write

`:write-config [path]` and `:write-config! [path]` are Implemented,
command-only identities in the Configuration category with no default binding.
Helix has no counterpart, so both are deliberate Runyte additions. They write
the saved configuration and language servers to the per-user configuration file
when no path is given, even when `--config` loaded another file. The `keys`,
`key-tables`, `buffer-types` and `pointer` sections are written inline with
the explicit assignments only; built-in bindings and built-in control and
pointer entries are not written. Custom themes go into `themes.d` beside it, and a
preset of the person's own is copied into `presets.d`. `keybinds.d` is no
longer written or read. The 65,536-assignment bound counts active `bind`
entries. Export validates the prospective files, including retained theme,
macro and preset files, both keymap variants and directory counts before
writing. The plain form refuses to replace an
existing file or link; the `!` form replaces it, following a symlink to its
target, the same pairing as `:write` and `:write!`.

## Workspace LSP permission

`:lsp-trust` is an added, command-only identity in the Language category. It
opens the same choice overlay shown on first opening an undecided workspace:
Keep LSP disabled, Allow LSP once, and Always allow LSP. Enter applies the
selected row; Escape and the effective leader dismiss without granting new
permission. The initial selection is Keep LSP disabled.
When permission storage is unavailable, the same keys operate the temporary
choices Keep LSP disabled for now and Allow LSP once; a storage failure stays
visible inside the overlay. Existing LSP bindings retain their identities and
report missing workspace permission through the shared availability registry.
No new default keybinding is assigned.

## Session and destination navigation

The Navigator (`Space n`), buffer list (`Space b b`) and terminal list
(`Space t t`) share one destination list: `*` marks a destination a docked pane
shows and `f` one held only by floating panes (a docked presentation wins),
TYPE names and colours the kind, NAME holds the path or name with middle
elision, and STATE collects all applicable flags. All use recent activation
order, fuzzy name/path filtering, Enter to visit, and a bounded contents
preview shown by default. `Ctrl-t` toggles it. A pinned legend reads movement,
paging, first/last, preview and close-target keys from the list keymap scope;
Tab retains the selected resource's actions. The terminal list includes
exited terminals after running ones; the Navigator includes only running ones.
Runyte adds `Space n` as a complete Navigator binding, with `Ctrl-w n` in all
editor modes and Terminal Insert. Both read the shared registry; the `Leader`
and `Window` variables under `keys.variables` change dispatch, help and hints together. `Ctrl-w p` shows or hides all floating panes. The rebindable `previous-destination` action returns
to the previous open buffer/terminal in the active pane. `Ctrl-w a` returns to
the previously visited persistent session. These are deliberate Runyte additions.

Shift-Left/Right cycle running persistent sessions in manager order in
Normal/Select and Insert/Replace, including Terminal Insert. Persistent-mode
capability gates them; their remapped exact bindings are terminal-forwarding
exceptions. Overlays and confirmations still own input first. `Space n` stays
literal child input in Terminal Insert. An outer tmux binding can consume these
arrows before Runyte sees them and must be released or changed separately.

The session manager reserves Ctrl-o for directory opening, Ctrl-e for the
selected session's on-demand inventory, and Ctrl-g for Git worktree management.
They are `Mode::List` bindings in the manager's own registry scope
(`session-open-directory`, `session-open-destinations`, `git-worktrees`), so its
key legend and the **Manager** section of its Tab menu name them from the same
registry that dispatches them. `Ctrl-o` means jump-backward only in buffers; a
list owns its input first, so no jump is lost. Printable characters remain
filter input. Explorer Tab includes the buffer-wide
`Open persistent session here` action, independent of selected rows.

Closing the last pane with `:q` stops a clean persistent session and returns
the TUI to the previous available running session. `:qa` uses the same return
regardless of pane count; `:wq` inherits it for ordinary files. Unsaved-buffer,
live-terminal, and pending-wait guards remain in force. Successful attachment
history takes priority over catalog activity; stopped, incompatible, and
occupied sessions are skipped. With no available destination, the TUI exits.
`:detach` and shell-directory handoff through `:qh` always return to the shell.

## Experimental plugin commands

Enabled process plugins register namespaced `plugin.<id>.<command>` commands.
Their optional physical bindings enter the same keymap in Normal and Select
modes and appear in contextual help and key hints. Effective-scope validation rejects
collisions in both fast-pane variants; built-in keys are unchanged. A key table
binds a plugin command by its full name without the colon, looked up when the
key is pressed; while the plugin is not running the key reports why, runs no
step and reaches no other binding, and hints and help mark it. Such an entry
turns off the command's negotiated default key and primary Enter.
`plugins[].bindings` remains; key variables move only the built-in keys the
presets write with them. `plugin.<id>.stop` removes the runtime commands and
their registered keys. These are Runyte extension commands, not Helix bindings.
The wire and lifecycle contract is [the plugin guide](../../docs/plugins.md).

The host's `:plugins` manager and `:plugin-stop <id>` / `:plugin-restart <id>`
commands remain available after runtime commands disappear. The manager uses
the existing filterable list keys; Enter opens explicit lifecycle choices.
These colon commands add no default physical binding.

Epoch 2 view commands use a validated dynamic application scope. One declared
primary action defaults to Enter; Tab lists registered view actions. Stable
`runyte-1` feature `view-row-actions` can restrict this list by selected data
rows, intersecting availability across multiple rows. The same restriction gates
Enter, configured bindings and colon commands; no new physical binding is added.
Negotiated `view-action-presentation` supplies readable labels for menu, help
and hints, and non-selectable Tab group headings. A hidden primary callback
keeps Enter and direct invocation; command IDs and physical spellings do not
change. Complete `view-document` bodies use normal whole-buffer search/copy.
Normal movement, selection, copying, search and host prefixes retain their registry
bindings. Refreshes cannot accept an action against an unseen model revision.
Typed plugin command arguments are parsed as quoted positional values without
shell evaluation. Choosing a view action with required arguments from Tab opens
the command palette with its name filled in; Enter submits the supplied arguments
and Escape cancels. Argumentless actions invoke directly. These application
commands remain deliberate Runyte additions.

Stable application forms use the same overlay-specific input boundary as other
prompts: Tab/Shift-Tab and Up/Down change fields, Left/Right/Space change a choice
or boolean, Enter submits valid fields and Escape/Ctrl-c cancels. For fields
opting into asynchronous validation, physical unmodified Enter starts the check;
success submits only if no subsequent input or context change invalidates that
intent. Typing never triggers validation. Text fields
retain character movement, Home/End, Backspace/Delete and literal paste. Application
pickers use typed filtering, Up/Down, Enter and Escape. These keys belong to the
transient surface and do not add a second editor command registry.
Negotiated `input-path-completion` fields show local path candidates while typing:
Up/Down selects and Tab completes while candidates are visible; Shift-Tab changes
fields. With no candidates, ordinary field navigation applies. Enter still
submits the form and Escape cancels; completion alone never submits or opens a
file. Paths are literal and relative to the workspace root unless absolute.

### Agent context permission command

`:mcp [identity]` is Runyte-specific and opens native workspace
permissions for MCP access. `:agent-channel` is Runyte-specific too and opens
the read-only `[agent channel]` page; it has no default binding either. `:context-access` remains an alias. It adds no
default editor key binding. Grant confirmation keys are owned by their overlay,
as described in the UI vocabulary; they do not change the Helix-derived
selection-first editing keys.

Plugin view commands may supply a physical default binding through negotiated
`view-default-bindings`. Configured bindings override it; scope, collisions, help
and hints continue to use the shared registry. No global defaults are added.

`Space ?` in a plugin view keeps its binding and opens the shared contextual help
buffer. Negotiated `view-help` replaces only that page's overview prose with a
plugin-authored topic. Its action list and key tables still come from the
registry that Tab, dispatch and hints read. No binding is added.

## Experimental native window

Ctrl-left-click (Cmd-left-click on macOS) is a native pointer gesture for the
same target resolution as `gf`. It uses the clicked character in documents,
rendered Markdown and terminal panes, including live terminal input mode.
It does not use an unrelated selection, enter terminal review, or forward the
gesture to a mouse-reporting terminal child. Review clicks use frozen output;
live clicks infer from current output with the same wrapped-URL rules.
Overlays retain input ownership and extra modifiers do not match the gesture.
The keyboard binding and its explicit-selection behavior are unchanged.

`--window` (the optional `native` feature) forwards keys through the existing
frontend input boundary and registry. Native window close requests `:qa`; it
does not bypass dirty-buffer or running-terminal protection.

In Normal mode, the native media scope maps PDF `j`/`k` and vertical arrows to
`media-move-down`/`media-move-up`: they pan a zoomed-in page and change pages at
fit size (or below). Counts repeat that motion. Images always pan.
Ctrl-f/Ctrl-d/Ctrl-n/PageDown and Ctrl-b/Ctrl-u/Ctrl-p/PageUp move to the next
and previous PDF page at any zoom. `42gg` goes to page 42; `gg` and `ge`/`G`
retain first and last page motions.

Escape first dismisses an overlay or pending key sequence, then resets a
zoomed-in image or PDF to fit size in one press while preserving its selection. Further
presses clear the selection and leave the displayed PDF page for the PDF's
read-only page buffer. This uses ordinary buffer motions, counts and search;
Enter displays the page at the cursor, while Escape or `q` opens its source
directory. In Select mode, either key first clears the selection and returns
to Normal mode.
Images follow the same fit-then-clear sequence and open their source directory;
they have no page buffer.
`q` follows the same steps as Escape in the Media and PdfPages scopes in Normal
and Select mode. In Media both run one program that tests `media-at-fit` and
`media-has-selection`; in PdfPages both run one that tests for Select mode.
Neither changes bindings in overlays or pending sequences.
`Space e` opens the media source directory directly and selects the source file.
`Space E` continues to open the editor working directory.

There is no page-picker binding: `g p` and `g P` are unbound by default. The
paragraph commands remain configurable. `+`/`=` and `-` zoom; `z f` fits;
`z 1` uses actual raster pixels; `z h/j/k/l` pans and `z z` centers. `y`/Ctrl-c
copy PDF text or a selected image region; `%` selects all.

In media Select mode (`v`), `h/l` extend by PDF words and `j/k` by PDF text
lines; images extend a rectangular selection corner. `v` stops extending and
Escape restores Normal mode and follows the same fit-then-clear ordering for
images and PDFs. View commands
under `z` continue panning in either mode. These scoped commands, hints and help
share the registry. Native mouse mappings are documented in the user guide.

Native window font controls use `keymap::native_window`: Ctrl-plus/Ctrl-equals
increase and Ctrl-minus decreases the window-local font size. Ctrl-Shift-v
pastes system clipboard text as literal frontend input. These window controls
are shared configurable UI actions in the control table `native-window`, and their help
and execution read the same effective registry. Factory controls retain their
precedence while overlays or terminals own input; authored character chords yield
to structural operands and text owners. Painted input captures its binding map,
while current structural eligibility is checked after preceding host input. Ctrl-Shift-c (`Ctrl-C` in configured key spellings) is a shared registry
binding for clipboard yank in Normal/Select/Insert/Replace and Terminal Insert;
media scopes copy the native selection. Ordinary Ctrl-c stays child input.
On macOS, Cmd-c (`Cmd-c` or `Super-c` in configuration) is also bound to clipboard yank in text and
terminal review, and to native selection copy in media. Cmd-v (`Cmd-v` or `Super-v`) is
an additional native-window literal-paste shortcut; Ctrl-Shift-v remains
available. These Command aliases do not change other Command keys.

Native document previews project the supported single semantic navigation actions
from effective Media Normal bindings. Source mode/scope owns forwarded commands;
chains and unsupported Media-only commands never execute partially in the preview.
The control table `native-preview` configures native Back, Copy, keep-open forwarding and
compatibility pane bypasses. Current source/pane/generation eligibility is separate
from captured bindings. Back and intentional dismissal preserve queued same-source
typing; unrelated replacement targets do not inherit it. Prefix state belongs to
its captured map. Bounded projections report an oversized map and return input to
source atomically. See [custom bindings](../../docs/user-guide/custom-key-bindings.md).

Key labels use `Cmd` for the Command modifier on macOS and `Super` elsewhere.
Both modifier spellings parse on every platform, including in configured
bindings; they identify the same key and never translate ordinary Control keys.
Native paste help lists Cmd-v first on macOS, followed by Ctrl-Shift-v.


## Desktop document preview

`:preview` is a Runyte-only colon command (`preview-document`), with no new
editor key binding or alias. It captures explicit selections, or the whole
buffer for bare carets. Existing `?`, `:render` and `:markdown` keep their
rendered-text behavior. The preview’s frontend-local Escape returns to the
source; editor overlays retain precedence. Built-in PDF/media navigation is
looked up through the existing Media registry: movement, pages, half-pages,
`gg`/`ge`, zoom/reset, copy and back. Supported `g`/`z` prefix hints are derived
from those same entries. Effective configured Media bindings are projected
when they contain one supported semantic action. Programs and source commands
are forwarded through the source mode; unsupported Media-only actions are
omitted. Plain count digits remain structural. Native copy and window-size controls
also apply while the document is visible. Ctrl-arrow shortcuts pass through to
the editor’s configured keymap without dismissing the preview. Ctrl-h/j/k/l
also pass through, with pane focus controlled by `editor.fast_pane_keys`; no new default
binding is introduced. See
[preview controls and limits](../../crates/runyte-preview/README.md).

## Horizontal view after line breaks and wrapping

**Deviation:** successful local edits that insert or remove line breaks request
column zero in the editing pane, without changing the resulting caret position.
This includes Enter, hard-wrap (`Space p w`), reflow (`Space p r`), `o`/`O`,
multiline paste and joining lines. Rejected edits and no-op wraps keep the view.
Helix instead retains the horizontal offset while keeping the caret within its
scroll margins; see its [view scrolling implementation](https://github.com/helix-editor/helix/blob/master/helix-view/src/view.rs).

Changes to effective soft wrapping, whether through `Space p s` or configuration,
reset each affected pane before interpreting its new layout. Diff panes stay
unwrapped and do not reset just because the setting changed.

If the caret cannot fit, the pane uses the smallest horizontal scroll that
shows it in the available text width. Tabs and grapheme display widths determine
visibility. A scan is limited to max(text width, 4096) characters before the
caret, plus bounded grapheme lookaround: exceptionally long zero-width runs may
use a later origin rather than finding the global left edge. Unchanged viewport
checks are cached. Ordinary motions retain the current horizontal scroll while
the caret fits; vertical scrolling is unchanged.

### MCP permission review

By default, the native MCP permission review uses Up/Down and Tab/Shift-Tab for the
Reject/Apply permissions choices regardless of content length. It scrolls with
the keys of its own control table, not the Normal table: `PageUp`/`Ctrl-b`,
`PageDown`/`Ctrl-f`, `Ctrl-u`, `Ctrl-d`, `g g`, `G`, `g e`, `Home`, `End`, and
the page keys of the `z` and `Z` view menus (`z Ctrl-d` and so on), so a
rebound Normal motion does not move it. A key that does not continue a pending
prefix only spends it. No sequence reaches the accept key or the option keys
`x r n 1 2`. These run `revoke`, `toggle-remember`, `next-identity`,
`toggle-read` and `toggle-write`. They are entries a person can move, but never
use in a sequence. `revoke` decides, so it is only ever a binding's first step.
A replayed or recording macro never runs it. Pointer input
neither scrolls nor approves. Enter applies the selected choice only through the
existing native presentation checks; Escape closes without applying. The control
table `context-review` can rebind these review actions; its footer and dispatch use
the effective bindings of that table.

## Focus fading

`:focus` is a Runyte-only command (`toggle-focus`) in the View category, with
no default keybinding. It toggles workspace-wide spatial color fading around
the active pane's cursor. YAML `focus` settings tune display-row distances and
opacity; `:config-reload` applies them without changing the toggle.

## List close targets

Delete (`Fn-Delete` on compact Mac keyboards) invokes `list-close-target` in
buffer, terminal and persistent-session lists, including the Navigator's local
destinations. This Runyte-specific action is configurable through `key-tables.list.bind` and `key-tables.session-manager.bind`.
`list-clear-filter` remains configurable but unbound; Backspace only edits the
filter. Buffer and persistent-session requests capture their target and require
confirmation, with Cancel initially selected. Dirty buffers offer saving or
explicit discard before close. Terminal Close and Delete share the same policy:
exited or established idle terminals close immediately, running or unknown jobs
ask. Linux idle detection requires cooperative OSC 133 B plus bounded process
checks; other platforms ask. See the terminal guide for limitations.
The control table `question` owns next/previous/accept/cancel and supplies the choice
legend. Repeated opening keys and repeated approval cannot accept a confirmation.

Once any input has been submitted to a terminal, live close requires confirmation
for the remainder of its lifetime: queued prompt reports cannot prove freshness.
Immediate idle close is limited to newly started, untouched shells with the
Linux evidence described above. Exited terminals still remove immediately.

The 2026-11-26 discovery decision adds `describe-key` on `Space h k` and
`browse-actions` on `Space h a`, grouped under the Help prefix `Space h`.
`describe-mode` on `Space h m` shows effective mode properties, inheritance and sources.
`Space ?` remains contextual `show-help`; `copy-key-binding` copies an inspected
binding. `:keymap-export` has no default key and exports the effective modes,
role maps, bindings and configured macros as reloadable YAML.

### Program continuation

Configured action lists now derive continuation from descriptor effects.
Synchronous mode, presentation and pane actions can precede another step; character
operands resume the remaining steps after input, and so do the search prompts and
the prompts that filter or join selections. Other prompts, background work and
plugin commands remain last-only. A prompt-replacing argument removes only the
prompt effect. Mixed-effect actions retain all their constraints, including
path-taking splits; queued macro replay is background work. Built-in bindings use the same program executor as configured bindings.

Counted paste interprets N as copies in one transaction rather than repeated
commands. Replacement ranges cover all N copies; the per-range decision does
not change after the first copy. Paste and search primitives preserve mode; default programs spell out their
mode transitions, with distinct terminal and directory actions where needed.
Unbound `search-extend-next` and
`search-extend-previous` add a match and make it primary while retaining the
existing selections.

The composable selection actions for words, delimiters, syntax objects and
syntax extension and relations, selection flipping, and line-edge splitting preserve mode.
Their default programs enter Select explicitly, or Normal for line-edge splits.
No-result selection steps retain their informational status and stop the program;
a count that produced a selection before exhausting navigation still completes
its mode step. Syntax shrink restores the selection, coordinate semantics and
mode captured when extending. Paragraph actions set linewise extent without changing mode; their default
programs explicitly enter temporary Select.

Stage 4c of #132 gives terminal `Y` the shared whole-row yank meaning; it was
previously refused. Terminal `y` retains its review selection. Terminal paste
and review search now have separate action identities, with explicit default
mode tails; their key spellings are unchanged.

Stage 4c2 retains terminal key spellings while separating their meanings:
`u` is `terminal-undo-paste`, and `i`/`a`/`I`/`A`/`o`/`O` are
`terminal-enter-input`. The latter enters live child input without document
caret movement or line insertion. Normal and Select entry remain shared mode
actions. Document undo, insertion, append, open-line and Replace actions are
not terminal aliases. Terminal undo preserves the current mode and consumes a
temporary line-selection gesture without restoring its previous mode.


## Repeat last change

**Deviation:** Helix `.` repeats the last insert. Runyte `.` repeats the last
text-changing key gesture from Normal back to Normal, including Select, a
submode and an Insert or Replace session,
through the live keymap at the current selections. A supplied count replaces the
recorded leading count; otherwise that count is reused. The recorded register
is reused unless a new prefix overrides it. Replay is one undo step and shares
macro work and recursion limits. Directory buffer/tree `.` still toggles hidden
files. See [Repeating a change](../../docs/user-guide/key-bindings.md#repeating-a-change).

## Floating panes (issue #193)

Floating panes are available for every buffer type and always use full frames.
`Ctrl-w p` runs `pane-floating-toggle-all`: it hides every visible float, or
shows the set last hidden together (every hidden float when none was), or
creates a scratch float when none exists. `Ctrl-w P` runs `pane-floating-new`
and always opens a new scratch float.
`Ctrl-w c` hides one float. The earlier `pane-floating-toggle` (`:floating`)
and `previous-destination` actions remain available for rebinding. `Ctrl-w t` and `Space t f` run
`terminal-floating-toggle`; `Space t N` creates a new floating terminal and
`Space t c` cycles floating terminals, including hidden presentations.
`Space t n`, `:terminal`, and `terminal-open` preserve current-pane creation.
Terminal Insert admits the floating toggles through the normal registry.
`Space w w` cycles visible docked panes in layout order, then visible floats in
creation order, independently of raising/z-order; `Ctrl-w w` is unbound. Floats work above docked
fullscreen/Zen. `:move` uses `ui.pane-move`; `:resize` retains `ui.pane-resize`;
`:merge` uses `ui.pane-merge`.
These are Runyte additions, not Helix compatibility claims.
