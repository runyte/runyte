# Vim-style preset

Tracking: [#182](https://github.com/runyte/runyte/issues/182).
Delivery: [PR #207](https://github.com/runyte/runyte/pull/207), targeting `dev`.
Status: implementation completed 2026-12-05; archived 2026-12-06.

The startup and construction cost of the shipped preset is recorded for Linux
x86-64 and ARM64 in the
[performance register](../../reference/startup-performance.md) (2026-12-05).
Configuration reload timing with the preset, listed below as a required
measurement, was not recorded; the plan was archived without it. Later
findings about the preset are tracked as GitHub issues rather than in this
plan.

## Contract

Ship an embedded `keys.preset: vim`, described as Vim-style, never
Vim-compatible. Preserve the Runyte preset and the 0.5 acceptance fixtures.
Engine capabilities are opt-in where semantics differ. Bindings, help and
hints continue to use one registry. The Helix register remains Runyte-only.

Visual-block uses multiple selections and includes corner switching, ragged
line ends, block edits and repeated insert. Normal and Visual retain the
Space and Ctrl-w menus; Insert Ctrl-w deletes a word. Y yanks a whole line.

## Implementation sequence

1. Add opt-in failed-input submode cancellation (gap 13).
2. Add mode-scoped prefixes, reusable binding tables, exclusive motions,
   per-buffer admission and bounded deterministic flow analysis (2, 5, 6).
3. Add cursor search, counted edits and Insert commands (1, 3, 7).
4. Add motion boundaries and missing actions (4, 8, 9, 10).
5. Add Visual-block and assess marks, number edits, gv and gi (11).
6. Ship the preset across every buffer type and teaching surface (12).
7. Convert and extend the prototype acceptance suite; document differences.
8. Measure compilation, startup and reload on Linux x86-64 and ARM64, with
   cold and warm verified-keymap storage; retain raw benchmark JSON.

## Verification and delivery

Astra High reviews significant changes and the final diff. Run all AGENTS.md
terminal and desktop gates before every push, preserve the coverage floor,
and watch PR CI. Keep this plan active until implementation, documentation,
measurements and review are complete. Do not merge the PR.

## Implemented increments

- Gap 13: inherited `leave-on-failure` cancels failed, unavailable, no-op and
  unbound submode input while preserving Runyte's default behavior. Exact
  return-mode ownership and pending operands are covered by regression tests.
- `Y` uses the atomic whole-line yank and preserves the cursor column.
  Counted `Y` remains part of the counted-edit work.
- Gap 10: opt-in `match-pair` uses the bounded text-object scan without a
  syntax tree. The prototype explicitly records quoted and escaped delimiter
  differences; these remain visible in its acceptance table and action docs.
  Grapheme endpoints use the shared helper, including corrected Unicode
  Prepend handling around ASCII punctuation.

- Gap 2: a named-mode leaf can replace an inherited window prefix. Insert
  `Ctrl-w` deletes a word; Normal, Select and terminal input retain their
  menus. Remapping moves menu prefixes without moving a bare command.
  Export/reload, custom Insert roles, aliases and per-buffer menu labels
  are covered by compiler and prototype tests.
- Gap 5 engine: `use-bindings` imports bounded direct tables independently of
  parents and mode properties. Lookup, discovery and export share the same
  deterministic precedence; imported tables do not leak retained specialized
  defaults. The prototype shares motion/object tables without YAML anchors.
  Final preset composition still needs to remove its modal-keys inheritance.
- Gaps 4 and 9: opt-in `move-last-line` excludes the final newline sentinel,
  interprets line counts and visits the first nonblank character (last
  whitespace on a whitespace-only row). New paragraph-boundary actions stop
  on empty separators. Existing motions are unchanged. Prototype coverage
  includes trailing empty lines, counts, whitespace, paragraph runs and dG;
  command tests cover temporary selection and terminal admission. Astra
  review caught and verified fixes for command-lifecycle bypass and the
  whitespace-only destination. The table now has 119 cases: 115 Vim matches,
  two documented delimiter differences and two remaining gap-3 cases.
- Gap 6: per-motion `exclusive` selects a half-open range after the complete
  count; the prototype no longer flips and backtracks for backward operators.
  Distinct motion provenance survives history and restores inclusive semantics
  on the next ordinary motion without changing pointer/syntax ranges. Coverage
  includes partial/no-op motions, words, graphemes, mixed selections, Visual,
  macros, dot repeat, serialization and step lifetime. Astra review found and
  verified fixes for retained exclusivity on ordinary and implicit caret moves.
- Per-buffer admission finding: unavailable inherited motion options stop only
  that buffer's execution path; explicit invalid scoped bindings still fail.
  First-step admission feeds help/hints, and runtime refusal cannot run a tail
  or hook. Mode constraints remain errors. No new flow states are introduced.
  The prototype table now has 129 cases: 125 Vim matches, two delimiter
  differences and two remaining gap-3 cases; other requested areas still need
  acceptance coverage and implementation.
- Gap 3, character-edit portion: new opt-in counted cut/change, replacement,
  case conversion and line-yank actions build one extent and transaction.
  They count whole graphemes, stop at logical line ends, preserve complete
  register content and do not alter existing selection-action count policies.
  Replacement refuses a short line before any mutation; line yanks preserve
  matching directory transfer metadata. Operand dispatch now honors actions
  that interpret counts. The table has 144 cases: 141 Vim matches, two
  delimiter differences and one pinned counted-insertion gap. Counted
  insertion and open-line repetition remain unfinished. Astra review found
  hidden-buffer admission and stale half-open caret provenance; both received
  explicit guards/restoration and regression coverage.
- Gap 8, case and backward word-end actions: `lowercase`/`uppercase` share
  the existing transactional case conversion without changing toggle behavior.
  The prototype supplies Normal operators and Visual actions. Opt-in backward
  word-end motions count graphemes and recognize empty logical lines, including
  CRLF. Astra review and direct checks with installed Vim identified the blank
  line boundary; coverage also includes counts, punctuation, Unicode expansion,
  beginning-of-file operator cancellation and dot repeat. The table now has
  168 cases: 165 Vim matches, two delimiter differences and one pinned
  counted-insertion gap. Other gap-8 actions remain unfinished.

### Gap 8: last-replayed macro (increment)

Added `macro-replay-or-last` and `macro-replay-last`. The prototype uses the
former for `@`: its `@` operand resolves the last accepted recorded replay,
including nested calls. Recording, configured macros, dot replay, missing
registers, recursive calls and rejected work do not overwrite that state.
Runyte's default-register actions retain their behavior. Tests cover counts,
supplied operands, recording a different register, missing and oversized
macros, nested replay, recursion and the default register. The prototype table
now contains 173 cases: 170 Vim, two documented delimiter differences, and one
remaining counted-insertion gap. Astra High reviewed this increment without
findings; the suggested successful nested-replay case was added.

### Gap 8: tag text objects (increment)

Added counted `select-inside-tag`/`select-around-tag` actions and prototype
`it`/`at` bindings. The bounded text scanner handles nested case-insensitive
ASCII tag names, quoted attributes, comments, CDATA, declarations, self-closing
and unmatched tags. It has a shared per-action scan budget, preserves failed
ranges and primary/direction, expands whole graphemes at markup boundaries,
and changes Visual-line to the buffer's characterwise Select role. Counts
choose nesting depth; repeated inside selections first include their tags.
Tests cover empty interiors, nesting, growth, excessive counts, read-only and
specialized-buffer admission, total budget refusal, Unicode, undo and dot.
The prototype table now has 194 cases: 191 Vim, two documented delimiter
differences and one counted-insertion gap, plus separate grapheme regressions.
Astra review found grapheme boundaries, ordinary unquoted bracket attributes,
and mixed failed empty-line carets; each received a fix and regression test.
The scanner's bounds and lexical limitations are in the action reference;
the final Vim guide still needs to include them.

### Compiler flow caching (increment)

Flow analysis now caches fixed mode-entry programs and independent operator
hooks across history-expansion passes. Dynamic pane, background, prompt and
selection-history transitions remain uncached. Combined body/hook count
metadata is cached separately without weakening the combined program length
or depth checks. Tests compare failures and complete reachable states against
the uncached interpreter, including invalid combined programs, dynamic
selection-history tails, both fast-pane variants and deterministic low-limit
rejection. Astra High reviewed the increment without findings.

The current prototype uses 964,647 work units (normal pane keys) or 966,007
(fast pane keys), compared with 1,082,007 / 1,083,271 with memoization disabled.
These are deterministic interpreter-work counts, not timing measurements.
Both must stay below half the unchanged 2,000,000-unit limit. The final shipped
preset must replace this prototype fixture in the headroom test. Required
cold/warm compile, startup and reload timings on x86-64 and ARM64 remain open.

### Gap 8: counted character finds and repeats (increment)

Added line-local counted `find-*-char-on-line` actions and `repeat-find` /
`repeat-find-reverse`. Existing cross-line find actions retain their behavior
and also establish repeat state. Failed line-local finds leave all carets
unchanged. The prototype now binds these actions to `f`/`t`/`F`/`T` and `;`/`,`,
with `exclusive: backward` on operator repeats so direction is resolved from
the remembered find rather than selection orientation. Visual remains
inclusive. Explicit counts select the Nth delimiter before till adjustment;
a count-one till repeat skips an adjacent delimiter. Reverse repeat leaves
the remembered direction unchanged.

Astra High found legacy cross-line till endpoints landing on LF, incorrect
adjacent-delimiter skipping for counted till repeats, and empty backward-till
cuts overwriting the register. Each has a regression and fix. Empty yanks
still clear the register, while empty changes can enter Insert. The closure
review found no remaining correctness issues. Tests cover supplied operands,
counts, operators, Visual direction, dot, CRLF, graphemes, failed multi-caret
finds and register preservation. The table now has 233 cases: 230 Vim, two
known delimiter differences and one counted-insertion gap. The next Insert
increment must also cover Vim's cursor placement on leaving Insert; the
current prototype keeps Runyte's insertion-seam position in some cases.

Flow work remains below half the unchanged limit: 966,254 / 967,614 for normal
and fast pane keys (uncached: 1,085,221 / 1,086,485).

### Gap 8: reindent operator and further flow headroom (increment)

Added `reindent`, prototype `=` / `==`, and Visual `=`. The new absolute
indentation query contract is separate from newline hints: explicit container,
body, literal-preservation and continuation captures support Rust, JSON and
Python. Answers belong to one syntax document/revision. Selected rows are
sorted and deduplicated and their leading whitespace changes form one
transaction with effective indentation settings. Unsupported syntax, injected
regions, parser-error layers, blank rows, literal contents and captured
continuations preserve their whitespace. This is intentionally different from
Vim's language scripts and `indentexpr`; the no-syntax difference is pinned in
the acceptance table and described in the action reference. The final preset
guide must include it.

The source, row, scan-work, structural-depth and output bounds reject before
editing. Tests cover closing rows, final body statements, generic closers,
Python sibling clauses and suites, macros, detached initializers, injected
Markdown code, tabs, CRLF, duplicate rows, read-only
admission, ownership/revision rejection, limits, operator counts, Visual,
one-step undo and dot replay. Astra found incomplete container captures,
injected host indentation and continuation preservation; each was corrected
with a regression. The closure review is clean.

Adding another operator raised flow work above the stricter half-limit target.
Independent `after-each` executions now have their own memo keyed by mode,
admission ownership, configuration status and complete input/count state.
Body execution, combined validation and dynamic hooks remain unchanged. Exact
cached/uncached failures and reachability agree, including explicit versus
inherited Media admission, count state, temporary origins and dynamic hooks.
Astra and the architecture reviewer found no production issue; the latter's
ownership-test suggestion was added. Current work is 933,673 / 935,033 for
normal / fast pane keys (uncached: 1,182,178 / 1,183,442), below half the
unchanged two-million limit.

The prototype table now has 234 cases: 230 Vim, three documented differences
and one counted-insertion gap; two additional file-based reindent tests cover
operators and dot/undo. Compile/startup/reload timing remains unmeasured.
- Gap 7, register and indentation portion: `insert-register` inserts a named
  register literally at every input caret, preserving register contents and
  the current undo group. Insert admits `indent` / `unindent`; these round to
  indentation-width boundaries while Normal and Select retain their unit
  shifts. Empty rows, inside-indent carets and tab seams are supported, with
  endpoints indexed by row for multi-selection edits. The prototype binds
  Insert Ctrl-r, Ctrl-t and Ctrl-d. Ctrl-o remains unfinished.
  Astra review found a pre-existing literal-insertion grapheme-boundary bug,
  then inside-indentation caret movement and tab seam loss. All three have
  fixes and regression coverage; closure review found no further issues.
  The table now has 250 cases: 246 Vim matches, three documented differences
  and one pinned counted-insertion gap. Other unfinished areas still require
  their own acceptance cases. Flow remains equivalent with and without
  memoization: 933,742 / 935,102 work units (normal / fast-pane), below half
  the 2,000,000-unit limit.

- Gap 7, one-command Insert excursion: `mode-enter` accepts
  `temporary: command`, and the prototype binds Insert Ctrl-o to Normal with
  that lifetime. Counts, register prefixes, character operands, operators,
  prompts, captures and nested/deferred macros complete before the origin is
  restored. Explicit Insert/Replace entry consumes the return; Visual continues
  through its edit. Named submodes complete at the resolved entry or an editing
  role root. Pane/buffer changes and reload discard ownership. Entry clamps an
  Insert end-of-line caret to a Normal character position.
  Review rounds found Visual/Replace and capture lifetimes, macro frame depth,
  and a runtime/flow mismatch for named modes. These have fixes and regression
  coverage; Astra High closure review found no remaining issue. The table now
  has 267 cases: 263 Vim matches, three documented differences and one pinned
  counted-insertion gap. Other unfinished areas still need their own cases.
  Runtime tests also cover cancellation, macro failure, nested calls, deferred
  counts, prompts, describe-key, jump labels, pane changes and reload.
- Flow analysis now memoizes raw static outputs independently of command-return
  frames, then settles each actual frame. Terminal dynamic pane actions omit
  already-seeded destinations that carry no lifetime state; tails retain the
  complete expansion. The prototype uses 727,554 / 730,894 work units
  (normal / fast-pane), below half the unchanged 2,000,000-unit bound. Cached
  and uncached reachability agree, and a separate comparison against the
  unnormalized interpreter covers static, history, pane and hook paths.
  These are deterministic analysis-work counts, not startup measurements.

- Insert exit now supports the opt-in inherited `insert-exit-previous` mode
  property. The prototype enables it; Runyte keeps its existing behavior.
  Escape retreats one whole grapheme on the same row, including empty Insert
  sessions, while Replace and Ctrl-o retain their own caret rules. Source
  resolution, discovery, export and cache identity include the property.
  Vim confirmed the corrected empty `cTx` followed by `P` expectation.
  Inheritance, explicit false, multiple carets, Unicode, row boundaries and
  Replace have regression coverage. Astra High review and closure were clean
  after moving the documentation into its relevant section. Focused tests,
  acceptance/parity, formatting and all-target clippy pass. Table counts remain
  267: 263 Vim matches, three differences and one counted-insertion gap.

- Gap 3, counted Insert and open-line entry: `insert-counted` accepts six
  insertion positions and owns bounded repetitions of the following Insert
  edits. The prototype uses it for i/a/I/A/o/O. Plain text expands in one
  transaction; complex edits replay accepted semantic operations with work,
  scan and output limits. Register payloads are frozen. Motions, edits outside
  the inserted span, Ctrl-o, surface changes and reload cancel ownership.
  Generated copies stay outside macro/dot input capture and share the original
  undo group. Open-line copies follow the previous copy, including initial O.
  Limits and partial-stop behavior are documented in the action reference.
  Astra review found quadratic recording paths, a Prepend literal lost by
  caret-based payload extraction, insufficient surface ownership and stale
  temporary Select state. Linear validation, in-place ASCII accumulation,
  semantic fallback, explicit ownership and gesture cleanup fix those issues;
  the closure review found no further concrete findings. A cumulative scan
  budget additionally bounds complex helpers before their context scans.
  Ten focused tests cover positions, CRLF, multiple carets, Unicode, registers,
  motions, ownership, limits, one undo, dot, macros and temporary modes.
  The acceptance table now has 279 cases: 276 Vim matches and three documented
  differences, with no remaining pinned gap cases. This does not cover the
  unfinished search, Visual-block and specialized-buffer areas yet.
  Acceptance fixtures, Runyte parity, all 14 flow tests, 277 editing regression
  tests, registry/reference/hint checks, formatting and all-target clippy pass.

- Gap 1, directional cursor search: six new actions cover forward/backward
  regex prompts, direction-preserving repeats and word searches. Each caret
  moves to a normalized match start; Select retains anchors. Prompt operands
  suspend the existing grammar program and resume through shared dispatch,
  retaining counts, step options, undo and operator hooks. Revision, selection,
  pane, destination and registry ownership prevent stale continuations.
  Cancellation and reload unwind the prompt; ordinary prompts remain terminal
  actions. Word searches handle whitespace, punctuation and combining marks.
  Valid unmatched queries are remembered; invalid regexes retain the prior
  query. Cursor prompts apply on acceptance without incremental preview, and
  use Runyte's regex syntax rather than Vim's pattern language.
  Astra review found Visual endpoint exclusivity, grapheme candidate ordering,
  word-search fallback/boundaries, stationary-selection provenance and a
  multiline column-zero operator boundary. Shared motions remain inclusive;
  only operator bindings opt into exclusivity. Candidate normalization precedes
  direction/count selection. Forward exclusive column-zero motions now preserve
  the preceding separator or promote whole lines according to the origin;
  linewise changes preserve the separator and begin insertion on the edited row.
  Mixed multi-selections keep characterwise registers. Pointer/syntax half-open
  behavior is unchanged. The closure review found no further concrete issues.
  Sixteen focused tests cover directions, counts, ordinary tails and hooks,
  dot/macros/Ctrl-o, Unicode, multi-selection, cancellation, ownership, CRLF and
  linewise register semantics. The acceptance table has 304 cases: 301 Vim
  matches and three documented differences. Both older acceptance fixtures,
  Runyte parity, all 14 flow tests (including less-than-half-budget headroom),
  277 editing regressions, registry/reference/hint checks, formatting and
  all-target clippy pass. The bundled protocol version is 102 for the new prompt
  identity; desktop and complete coverage gates remain part of the final handoff.

- Gap 11, Visual-block: `selection-extent: block` is honored for Select-role
  modes over text. The editor owns the rectangle (corners, display columns,
  desired column, ragged `$` edge) and projects it as one half-open range per
  row; a foreign selection, edit, pane or buffer change restarts or discards
  it instead of using stale offsets. Motions move the active corner as a
  caret. Thirteen block actions cover corner switching, cut, change, yank,
  put, replace, insert, append, case and shifts. Yanks are remembered as
  blockwise registers and pasted as rectangles; appending to a named register
  makes it characterwise. Block insert copies the top row's growth when Insert
  ends, as Vim's op_insert does, and undoes as one step. Geometry is bounded
  by rows, columns, scanned characters, selected cells and tab width; edits
  bound replicated bytes including padding before allocating.
  Straddled tabs split into spaces; other wide glyphs become spaces when cut
  and move right of text inserted or put at an edge, as Vim does. Astra High
  found destructive wide-glyph insertion, `/` and `?` losing the block,
  stale block-insert sessions, padding outside the replication bound, an
  unbounded shift allocation and LF-only appended rows; each received a fix and
  a regression. `.` replays the keys that formed a block (recorded difference).
- Gap 11, optional pieces: `Ctrl-a`/`Ctrl-x` (and Visual `g Ctrl-a`) edit
  decimal, `0x` and `0b` numbers as `nrformats=bin,hex`. Visual reads only the
  selected characters (whole rows for `V`); hexadecimal and binary keep their
  digit count and decimal its leading zeros, as Vim's `do_addsub` does; decimal
  values beyond 38 digits are refused. `gv` and `gi` read positions each
  buffer keeps and maps through every applied transaction, including undo and
  redo, and forgets on a whole-text replacement. They follow edits on their own
  line where Vim keeps old columns (recorded difference). Named marks and
  `:normal`/ex ranges remain accepted differences from #182.
- Shipping: `keys.preset: vim` embeds `src/keymap/presets/vim.yaml` and layers
  its `buffer-types`, `modes` and `keys.bind` under the person's own sections
  (modes merge by property, bindings by parsed key sequence; a person's key
  also drops preset keys it prefixes or extends) without changing their
  configuration value. Only the person's own `modes` count as configured
  properties for diagnostics and provenance, a bare `preset: vim` records the
  verified flow marker, and `:write-config` validates bindings against the
  preset's modes. The prototype fixture is removed; the acceptance
  suite, unit tests and the flow headroom test load the shipped preset. The
  user guide has a Vim-style preset page listing the accepted differences.
  Decoding now rejects unknown `temporary` durations, so the direct and value
  step decoders agree again.
- Startup cost (`context/reference/startup-performance.md`, 2026-12-05): a
  bare `keys.preset: vim` verifies its flow on the first start after a
  configuration or build change (about 627 ms to readiness in release against
  28 ms with the default keys), then trusts the verified-keymap marker (about
  111 ms). Trusting the embedded preset without verification was declined so
  every keymap is verified on the machine that runs it.
