<!-- SPDX-License-Identifier: MPL-2.0 -->
# Key tables: one input-to-action format for keys, controls and the pointer

**Completed.** Merged into `main` in
[PR #335](https://github.com/runyte/runyte/pull/335) on 2026-12-17. The stage
0 inventories and the leader and window design moved with this plan to
`completed/key-tables/`. The user guide's key binding chapters and the source
describe current behavior; where they differ from this record, they hold.

Delivered on `dev` after the merge, 2026-12-17:

- The bundled plugins, the MCP adapter, `RECOMMENDED_RANGE`, the documented
  configuration and the context fixtures declare `>=0.3.0, <0.7.0`, so they
  start on 0.6. Releasing 0.6 still needs an authorized ru-time revision that
  admits 0.6, with its own inventory row; see
  [the 0.6 range](../../reference/plugin-compatibility.md#the-06-range).
- `benchmarks/config_reload.rs` measures `stock-without-defaults` with the
  smallest keymap `keys.preset: null` accepts, and completes.
- `control_decisions` compiles on every platform. Only CI runs it on macOS
  and Windows.
- Every mode graph mistake is reported, at most 32 spelled out, in an order
  that does not depend on the lines of the file. A cycle is found however
  long it is.

Still open:

- A duplicate YAML key stops the configuration from loading:
  [#337](https://github.com/runyte/runyte/issues/337).
- Key sequences in the `native-window` and `native-preview` control tables:
  [#338](https://github.com/runyte/runyte/issues/338).

Source: user guide feedback in
[#304](https://github.com/runyte/runyte/issues/304), second round
(comments of 2026-12-15).
Tracking issue: [#329](https://github.com/runyte/runyte/issues/329).
Co-author of the design: Andrew Browne (@DerSaidin), whose feedback proposed
key variables, `bind` under each mode, menu titles, input-to-action control
bindings and a separate word for binding tables.
Status: completed 2026-12-17. Approved 2026-12-15 and revised the same day
after the stage 0 inventories.

## Summary

The key binding configuration has grown in three steps: key remapping
(`leader`, `window`, `rebind`), configurable UI actions (`keys.ui`,
`keys.pointer`), and composable bindings (`keys.bind`, `modes`, presets). Each
step kept the earlier syntax. The result has three directions of mapping, two
meanings of the word *mode*, and one feature, `rebind`, whose limits come from
a design that predates `bind`.

This plan replaces them with one model:

- A **table** maps an input to what it does. Every binding in the
  configuration is written input first, action second.
- A **mode** is a table the editor can be in. Shared tables, list tables and
  the tables of prompts and menus are tables that are not modes.
- A **key variable** names a key sequence. A preset declares variables with
  defaults; a configuration overrides them. `leader`, `window` and `rebind` are
  removed in their favour, and no variable has a built-in role.
- A prefix can carry a **menu title**.
- Prompts, menus and confirmations are tables too, with sequences, several
  actions per key and rebindable option keys.
- `keybinds.d/` is removed.

The change breaks the 0.5 configuration format once. It targets 0.6.

## What was verified in the source

Read at `dev` 15307db1 and, for the inventories, 03464cc3. The six stage 0
inventories are kept beside this plan and hold the detail:

- [Control defaults](key-tables/inventory-0a1-control-defaults.md)
- [Control executors and approval gates](key-tables/inventory-0a2-control-executors.md)
- [Pointer](key-tables/inventory-0b-pointer.md)
- [Variables, menus and aliases](key-tables/inventory-0c-variables-menus.md)
- [Fixtures and stage 2](key-tables/inventory-0d-fixtures-converter.md)
- [Plugin bindings](key-tables/inventory-0e-plugin-bindings.md)

Where an inventory proposes a converter, `:config-migrate` or a limit that the
decisions below removed, the decisions take precedence.

- `keys` accepts `preset`, `leader`, `window`, `rebind`, `bind`, `macros`,
  `pointer`, `ui`; `defaults` and `scopes` are already removed and reported.
- `rebind` admits left sides headed by `Space` or `Ctrl-w`, plus any built-in
  alias. Each preset key is rewritten once by its longest matching rule.
- The embedded presets hold menu titles in a `namespaces:` section. A
  configuration or a preset in `presets.d` may contain only `keys`, `modes`
  and `buffer-types`, which is why a person's prefix has no title.
- The presets write their keys literally (`Space s u`). `Leader` and `Window`
  are tokens in a person's `bind`, at any position.
- The leader has built-in roles: an extra cancel key in 19 UI owners under
  three conditions, `Esc` in lists and merge reviews, and it cannot be bound
  alone in Normal or Select. The window key is withheld from the program in a
  terminal and is the only prefix with key hints while typing. Both must be
  one key.
- `Z` stays open after a key; that is tied to the literal key in
  `src/input_grammar.rs`.
- `keys.ui` has 45 owners and 455 default rows, computed by functions over
  every modifier combination. 63 rows are irregular, under four rules.
- Controls are executed in about 30 functions, with their order restated in
  13. Every approval gate classifies one key as one action. Fifteen call sites
  behave differently when an action was explicitly configured.
- Completion, hover, the context review, the native preview, the merge
  prefix, the context launcher and the plugin manager menu pass keys on or
  read editing tables by design.
- `keys.pointer` stores a modifier mask per action and trigger; sixteen
  internal groups decide which actions compete. Its defaults survive
  `keys.preset: null`.
- `plugins[].bindings` maps a command to one key. Plugin keys are parsed when
  the plugin registers.
- About 1000 Rust string literals in 114 files hold key configuration. The
  guide's YAML is executed by tests, and a test keeps
  `docs/keymaps/runyte.yaml` equal to the embedded preset.
- The guide's diagrams are SVG files in the website repository,
  `runyte.github.io`, under `static/images/guide/`.

## Goals

1. One direction everywhere: input, then action.
2. One word for the thing keys are bound in, with *mode* kept for editor
   state.
3. Moving a menu works for every prefix a preset names.
4. No key has a role the configuration cannot see or change.
5. A person's prefix can have a title.
6. One place for a person's keys beside presets.
7. A guide whose basics need no shared-table vocabulary.

## Non-goals

- No change to the mode graph, flow verification, programs or macros beyond
  what the new syntax needs.
- No change to the plugin wire contract, `themes.d/` or `macros.d/`. Internal
  names such as `BindingScope` stay.
- No converter and no compatibility reading of the 0.5 format. Migration is
  documented in the guide.
- No release. Version and publication follow
  `context/reference/releasing.md` when asked for.

The private protocol between the host and the bundled clients may change
where this plan needs it. It is private and versioned.

## Target format

```yaml
keys:
  preset: runyte
  variables:
    Leader: Ctrl-x          # override a variable of the preset
    Git: Leader G           # move the Git menu
    Tools: F5               # a variable of your own
  macros:
    MACRO: "the keys to press"

key-tables:
  normal:                   # a table that is a mode
    bind:
      Ctrl-p: open-file-picker
      J: null
      Tools: { menu: "My tools" }
      Tools a: select-all
      F12: plugin.case.uppercase
  scrolling:                # a mode of your own
    display-name: SCROLL
    inherits: common
    bind:
      j: view-scroll-down
  menu:                     # a shared table of controls
    bind:
      Ctrl-j: next
      Ctrl-k: previous
  completion:               # the table of one control
    bind:
      Ctrl-y: accept
      Tab: null

pointer:
  media:
    MiddleDrag: media-pan
    Shift-LeftDrag: media-region

buffer-types:
  directory:
    normal: directory-normal
```

A preset file has the same sections. `keys.preset` inside it still says what it
builds on.

### Tables

- `key-tables.NAME` replaces both `modes.NAME` and `keys.bind.NAME`. Its members
  are today's mode properties plus `bind`.
- A table is a **mode** when a buffer type names it for a role or a binding
  enters it with `mode-enter`. Nothing is declared for this.
- Tables have a kind, fixed for built-in names: *editing*, *list* (`list`,
  `session-manager`) and *control*.
- A table of a person's own is an editing table. It may not take the name of a
  built-in list or control table.
- `buffer-types` and the `mode-enter` action keep their names and meaning.
- The shared tables are renamed: `modal-keys` to `modal`, `insert-keys` to
  `typing`, `git-browser-keys` to `git-lists`, and the Vim preset's
  `git-browser-visual` to `git-lists-visual`. `common` stays.
- Table names put the specific part first, with a hyphen, and never encode
  the inheritance chain: the same table has different parents in different
  presets. Every mode is named buffer type plus role. The text modes lose
  their bare names (`normal`, `select`, `insert`, `replace` become
  `text-normal`, `text-select`, `text-insert`, `text-replace`), and the 26
  Normal modes named after their buffer type gain `-normal` (`directory`
  becomes `directory-normal`, `git-log` becomes `git-log-normal`). A buffer
  type and a table no longer share a name. Under `buffer-types`, `normal`,
  `select`, `insert` and `replace` remain the keywords for the four roles.
- The approved tree of the Runyte preset. `X-normal ── X-select` is two
  tables; the Select table inherits the Normal one.

  ```text
  common
  ├── modal                                     when you are not typing
  │   ├── text-normal ── text-select
  │   │   └── markdown-normal ── markdown-select
  │   │       └── git-conflict-markdown-normal ── git-conflict-markdown-select
  │   ├── commit-message-normal ── commit-message-select
  │   ├── diff-normal ── diff-select
  │   ├── directory-normal ── directory-select
  │   ├── directory-tree-normal ── directory-tree-select
  │   ├── media-normal ── media-select
  │   ├── pdf-pages-normal ── pdf-pages-select
  │   ├── settings-normal ── settings-select
  │   ├── help-normal ── help-select
  │   ├── workspace-search-normal ── workspace-search-select
  │   ├── terminal-normal ── terminal-select
  │   ├── git-conflict-file-normal ── git-conflict-file-select
  │   ├── git-revision-diff-normal ── git-revision-diff-select
  │   └── git-lists                             shared by the nine Git lists
  │       ├── git-status-normal ── git-status-select
  │       ├── git-branches-normal ── git-branches-select
  │       ├── git-worktrees-normal ── git-worktrees-select
  │       ├── git-log-normal ── git-log-select
  │       ├── git-network-normal ── git-network-select
  │       ├── git-blame-normal ── git-blame-select
  │       ├── git-stash-normal ── git-stash-select
  │       ├── git-comparison-normal ── git-comparison-select
  │       └── git-conflicts-normal ── git-conflicts-select
  ├── typing                                    everywhere you type
  │   ├── text-typing                           typing text into a buffer
  │   │   ├── text-insert
  │   │   └── text-replace
  │   └── terminal-typing                       typing into a program
  │       ├── terminal-insert
  │       └── terminal-replace
  ├── git-merge-review-normal ── git-merge-review-select
  ├── git-merge-detail-normal ── git-merge-detail-select
  └── git-merge-input-normal ── git-merge-input-select

  list                                          the overlay lists
  └── session-manager
  ```

- The Vim preset keeps its own names (`vim-nav`, `vim-normal`, `visual`,
  `visual-line`, `visual-block`, the `-pending` tables) between `modal` and
  the leaves, and gains `text-normal` and `text-select` as tables that inherit
  `vim-normal` and `visual`, so a key bound in `key-tables.text-normal` works for
  text in either preset.
- A key that types a character cannot start a binding in a typing table.
  Today such a binding loads and loses the typed text. Support with a timeout
  and replay is a possible follow-up, and the limit is documented.

### Key variables

- `keys.variables` maps a name to a key sequence of one or more keys. A value
  may use another variable; cycles are an error.
- A name starts with an upper-case letter, has letters and digits only, and may
  not equal a key name.
- A variable may appear at any position in a bound sequence.
- A preset declares its variables with defaults. A configuration, or a preset
  built on it, overrides a variable by naming it again. A name the preset does
  not declare defines a new variable; one that nothing uses is reported, so a
  misspelled override does not pass silently.
- The Runyte preset declares 25 variables, one per titled prefix, listed in the
  variables inventory: `Leader`, `Window`, one for each menu under the leader,
  nested ones such as `LspGoto`, and `Goto`, `Match`, `MatchInside`,
  `MatchAround` and `View`. Every table that uses a prefix writes it with the
  variable, because variables move only what is spelled with them. The Vim
  preset keeps its own `g`, `z`, `i` and `a` literal.
- `Z` has no variable. Its stay-open behaviour is tied to the literal key; a
  menu property for it is a possible follow-up.
- An override that makes a binding unreachable or creates a conflict is
  reported and that one override is dropped.
- `keys.leader`, `keys.window` and `keys.rebind` are removed, with the
  provenance and rollback code that exists for `rebind`.

#### Leader and Window are ordinary variables

After this plan nothing in the editor asks which key is the leader or the
window key. Each built-in role becomes a binding that the preset writes and a
configuration can change or remove:

| Role today | After |
| --- | --- |
| The leader cancels 19 controls | A `Leader: cancel` entry in those control tables, with a condition where the role has one |
| The leader is read as `Esc` in lists and merge reviews | Entries in `list` and the merge tables |
| The leader cannot be bound alone in Normal or Select | An ordinary conflict between a key and a prefix |
| The window key is withheld from the program in a terminal | One rule for every key: in a terminal's typing mode, a key the current table binds goes to the editor, and every other key goes to the program |
| Only the window key has key hints while typing | Hints for any prefix in a typing table |
| Both must be one key | A sequence, like any variable |
| Both exist under `keys.preset: null` | The variables stay declared, and nothing depends on them. The way-out checks decide what a preset-less keymap needs, and gain the terminal's typing and Normal modes |

What the window key does today is available to any key by binding it: in
`typing` for text and terminals, in `text-typing` for text only, in
`terminal-typing` for terminals only. The presets keep in `typing` only the
keys meant everywhere (the `Window` menu, the way to Normal, copy) and move
the text-editing keys to `text-typing`, which terminals do not inherit; that
reproduces today's defaults without naming a key in the code. The action
`terminal-send-key` sends a key the editor has taken on to the program, as in
`Window Window`. The full design, with every behaviour change, is in
[the leader and window design](key-tables/design-leader-window.md); the
changes are listed in the migration chapter. Per that design, a preset's
variables stay declared under `keys.preset: null`, the leader's entries in
control tables belong to the preset, and editing tables accept the same small
set of conditions as control tables.

### Menu titles

- A binding value `{ menu: "Title" }` declares its key as a prefix with that
  title, shown where built-in menu titles are shown.
- It is optional. A prefix without it works as today.
- A `menu` entry on a key that also runs an action is an error.
- The presets' `namespaces:` section is rewritten as `menu` entries in the
  tables. Titles become owned text. `capability`, which six built-in menus
  carry, is derived from the menu's keys or kept as a preset-only member;
  stage 3 chooses.

### Control tables

- The `keys.ui` owners become control tables:
  `keys.ui.completion.accept: [Ctrl-y]` becomes
  `key-tables.completion.bind.Ctrl-y: accept`.
- The 45 owners become 38 tables with shared parents, as proposed in the
  control-defaults inventory: a `navigation` mixin, and `menu`, `prompt`,
  `picker`, `confirmation` and `pane-preview` parents. A control table may
  inherit another control table, and never an editing table. A table's own
  entries come before inherited ones. An inherited entry whose action a
  control does not have is skipped there, and the search continues; `null`
  stops it.
- Built-in control entries belong to the editor, not to a preset, so they
  survive `keys.preset: null` as they do today.
- Entries are additive and removed with `null`. Every entry keeps its origin:
  built in, or a person's (the configuration and presets in `presets.d`). An
  exported built-in entry read back still counts as built in.
- Every default has a spelling. A default that ignores extra modifiers is
  spelled `Any-KEY`. An exact entry wins over an `Any-` entry for the same
  key. `KEY: null` where only `Any-KEY` exists is reported with the spelling
  to use. The 63 irregular defaults are normalised as the inventory
  recommends: most become `Any-`; `j`/`k`, `Alt-b`/`Alt-f` and the tree-delete
  option keys become exact. `Shift-Tab` and `BackTab` are one spelling.
- A control binding may be a sequence of keys and may run several actions.
  Steps are actions of that control and run while the same control still reads
  keys; the rest are dropped once it closes or is covered. An unmatched key or
  `Esc` drops a pending prefix only. Pending prefixes are shown in the key
  hints. The merge review's own prefix handling changes to match.
- A control binding may carry a condition from a small fixed set, such as
  `input-empty`. That is how the leader's cancel role is written in a picker.
- Option keys are entries and can be rebound: `y Y n N` in the tree delete,
  `P` in the filesystem confirmation, `x r n 1 2` in the context review, and
  `r s` in the path actions. Those that approve get approving actions of their
  own. The letters of the context-action menus stay data of the preset's
  `context-actions:` section, and plugin choices stay the plugin's.
- The context review declares its scrolling motions as entries and stops
  reading the Normal table.
- Lists gain sequences too, so that lists and the controls inside them agree.
- Nine controls are single-key by nature and stay so: the grammar prefix,
  character input and key hints (they act on the editor's own pending
  sequence), the context launcher, macro replay, completion and hover (they
  pass unbound keys on), and the two merge adjuncts. They get the table
  syntax, `Any-` and export.
- The native window and native preview resolve keys in the frontend. They get
  sequences and several actions through a change to the private protocol.
- `text-confirmation` is two controls today, one where a name is typed and one
  that is a yes or no; it becomes two tables.

### Pointer tables

- `pointer.REGION.GESTURE: ACTION` replaces `keys.pointer.ACTION: [GESTURE]`.
- There are eight regions: `pane`, `border`, `text`, `tree`, `sessions`,
  `media`, `preview` and `window`.
- Built-in pointer entries belong to the editor, not to a preset.
- `Any-` works as in control tables. Precedence is: exact, then the entry with
  more required modifiers. Two entries for different actions that still tie
  are an error; table order decides nothing. The defaults are written with the
  extra entries that make them unambiguous.
- The value `ignore` matches a gesture and does nothing. The default
  double-click zoom needs it for `Alt` and `Shift`.
- `open-link` and `copy` can no longer share a gesture. No default did.
- A click entry and a drag entry for one button describe the same press, and
  the code still chooses between them; the guide says so. The same holds for
  hit-region precedence that tables do not express.
- The internal masks stay. The new syntax compiles to them.

### Plugin commands

- A plugin command is bound from a table by its full name without the colon,
  as in `F12: plugin.case.uppercase`, with an optional `arg`. Aliases are
  refused with a hint.
- The entry is looked up when the key is pressed. While the plugin is not
  running, the key says so, does nothing else, never falls through, and is
  marked in the hints.
- A table entry turns off the command's negotiated default key and its
  primary `Enter`.
- `plugins[].bindings` is still read. Stable per-plugin view tables are a
  follow-up; view commands keep using `plugins[].bindings`.
- The wire contract and the process boundaries do not change.

### What is removed

| Removed | Replacement |
| --- | --- |
| `keys.bind` | `key-tables.NAME.bind` |
| `modes` | `key-tables` |
| `keys.leader`, `keys.window`, `keys.rebind` | `keys.variables` |
| `keys.ui` | control tables |
| `keys.pointer` | `pointer` |
| `keybinds.d/` | `config.yaml`, or a preset in `presets.d/` |

Each removed member is reported once, naming its replacement and the migration
page, and the rest of the configuration loads. `:write-config` writes keys
into the configuration file and no longer writes built-in keys as comments.

## Invariants

These hold on their own merits and are kept whatever the syntax.

- **A control that blocks keys keeps blocking them.** A modal control resolves
  keys against its own table and the control tables it inherits; a key it does
  not bind never reaches an editing table. Completion and hover pass unbound
  keys on by design, and say so in their tables.
- **Typed text stays text.** Where a control takes text, a key that types a
  character types it. No key at any position of a sequence may be a text key
  there, except under a condition that holds only while nothing can be typed
  into, such as `input-empty`.
- **Approval.** Only the first step of a binding may approve, an approving
  step ends the binding, every gate classifies a key by its first step, and
  the physical-input flag is cleared after that step. A key reached through a
  sequence approves only if the whole sequence was typed at the surface that
  is presented. A rebound approving key leaves the old key with no authority.
- **A drag keeps what it started with:** the action and owner captured at
  button-down.
- **One effective keymap.** Dispatch, help, hints, the manual and every
  actionable message read it.
- **A mistake never stops startup.** It is reported, and the affected part
  keeps what it had.
- **No lock-out.** The way-out checks for `keys.preset: null` stay, and cover
  what the leader and window key guaranteed implicitly.
- **Bounded input.** Every part of the format has a limit, chosen for the new
  format in the stage that parses it.

Earlier plans record limits that are properties of the 0.5 code and not of the
design: one action per key in a control, fixed option keys, no inheritance for
controls, a variable only as the first key, built-in roles for two keys. This
plan does not keep them.

## Migration

0.6 does not read the 0.5 format, and there is no converter. Few
configurations exist, and the change is mechanical enough to do by hand or
with an assistant.

- The guide gets one migration chapter with two parts: from versions before
  0.5, and from 0.5 to 0.6. The second lists every removed member with a
  before and an after, including each kind of `rebind` rule.
- The removed members are reported at load with a pointer to that chapter.

## Stages

Every commit of stages 2 to 8 carries the trailer
`Co-authored-by: Andrew Browne <dersaidin@dersaidin.net>`, the identity of his
existing commits in this repository.

Each stage is one or more branches in a worktree slot and ends with targeted
tests, its own reference documentation and an independent review. Stages that
share files run in sequence. Full checks run once per branch, desktop checks
once on the integrated `dev`.

### Stage 0: inventories — done

### Stage 1: guide fixes on the 0.5 format — done

Delivered in pull request
[#330](https://github.com/runyte/runyte/pull/330).

### Stage 2: `tables`

The largest stage: about 1000 fixture literals, 1500 to 2500 lines of
production code, both presets, the documented keymap and the guide's YAML,
which tests execute. Sub-steps, each leaving the tree green:

- **2a. Reference dumps.** Record the effective keymap of both presets, for
  both `editor.fast_pane_keys` settings, as test fixtures. Later stages prove
  against them that rewriting the presets changed no key.
- **2b. `keybinds.d/` removed;** `:write-config` writes keys inline.
- **2c. The renames,** still in the old format.
- **2d. `tables` parsed** beside the old format, with source locations,
  messages, export and `:describe-key`. Reading both is temporary and never
  leaves `dev`.
- **2e. Fixtures converted,** in parallel across files, with throwaway scripts
  that are not committed. A YAML 1.1 tool must not be used: it reads `y` and
  `n` as booleans.
- **2f. Presets, `docs/keymaps/runyte.yaml` and the guide's YAML** converted.
- **2g. The old format dropped;** removed members reported. The mode schema
  gains a `bind` row.

### Stage 3: menu titles

- `{ menu: ... }` entries; presets' `namespaces:` rewritten as entries.
- Titles in hints, help and export.

### Stage 4: key variables

- **4a.** `keys.variables`; expansion while keys are parsed, with the authored
  tokens kept for `:describe-key`, hints and export; both presets written
  with variables in every table; the reference dumps unchanged.
- **4b.** `leader`, `window`, `rebind` and the `rebind` machinery removed.
- **4c.** The leader's roles in lists and merge reviews, and the restriction
  on binding it alone, replaced by ordinary bindings and conflicts.
- **4d.** The window key: the general rule for keys a terminal's typing table
  takes from the program, and key hints for any prefix while typing.
- The tutorial and help stop naming literal keys that can now move.

The leader's cancel role in controls moves in stage 5, where control tables
exist.

### Stage 5: control tables

- **5a. Foundation,** first and alone: the control table with sequences,
  steps, conditions, origin, `Any-`, inheritance and validation; one input
  router in place of the order restated in 13 functions; pending state; the
  classifiers and approval gates taught about prefixes and first steps;
  `Shift-Tab`; and a pure-move commit that splits the control handlers out of
  `input.rs` and `language_workflows.rs` so the families can proceed in
  parallel.
- **5b. Pane geometry,** the pilot.
- **5c. Action menus.**
- **5d. Confirmations,** with the option keys `y Y n N P` and their approving
  actions.
- **5e. Prompts, pickers and session navigation,** with the text rule and the
  conditional leader entry.
- **5f. Provider, plugin and context-review surfaces.** The riskiest part;
  reviewed last and separately.
- **5g. The nine single-key controls,** and the native window and preview
  with their protocol change.
- **5h. Lists gain sequences.**
- **5i. Parser and exporter** for control tables in the configuration; the
  leader's cancel entries; `keys.ui` removed.

### Stage 6: pointer tables

- Region tables, `Any-`, `ignore`, the tie error; parser and exporter over the
  existing masks; `keys.pointer` removed.

### Stage 6b: plugin commands in tables

Follows stage 4.

- The table entry, its lookup at key press, the not-running state and hints.
- Editor programs drop the physical-input approval after their first step, as
  list programs already do.
- `docs/plugins.md`, a note in `context/reference/plugin-compatibility.md`.

### Stage 7: the guide

- The key binding chapters rewritten for the new model, with SVG diagrams of
  how tables overlap and of how a key is resolved, and the two existing
  figures redrawn for the new names. The diagrams go to the website repository
  under `static/images/guide/`, each with alternative text in the guide. That
  repository is changed and published separately.
- The migration chapter.
- A section that states the limits of control tables and why each exists:
  the nine controls that take one key and one action per entry, with the
  reason for each; that the steps of a control binding are that control's own
  actions; which keys stay input (typed text, counts, operands, jump labels);
  and which option letters belong to a preset's `context-actions` or to a
  plugin. The same limits are reported at load with a message that names the
  control and the reason.
- `configuration.md`; the Vim preset chapter.
- `context/reference/helix-keymap-v1.md` and `ui-vocabulary.md`; `AGENTS.md`
  terminology.
- Embedded help and tutorial text.

### Stage 8: integration

- Full checks and desktop checks on `dev`.
- Coverage at or above the floor in `context/reference/test-coverage.md` on
  each first-class target.
- Startup measured with `benchmarks/` and recorded in
  `context/reference/startup-performance.md`.
- A final review of the whole change against this plan.

## Tests

- Presets: after every stage that rewrites them, the effective keymap equals
  the stage 2a reference dumps, for what each key does.
- Variables: override, chain, cycle, bad name, unused name, conflict rollback,
  a preset's defaults under a configuration's override, `keys.preset: null`,
  and a variable moved in every table that spells it.
- Leader and window: each former role exercised as an ordinary binding, then
  removed or moved by configuration.
- Menu titles: built-in and personal, in hints and export, and the error cases.
- Control tables: for each owner, the default table equals today's
  `legacy_action` over the full modifier and key-code grid, apart from the
  approved normalisations; additive entries; `null`; exact over `Any-`;
  inheritance and its refusal of an editing parent; skipped entries; origin
  after an export round trip.
- Approval, per approving control: `accept` at the end of a sequence (fresh,
  repeated, unpainted frame); `accept` as a later step refused at load and at
  run time; a prefix typed before the surface was replaced; an option key
  moved with the old key inert. The existing authorization tests stay
  unchanged in what they assert.
- Text: untypable-character rejection for each text-taking control, and the
  conditional exception.
- Pointer tables: the default tables equal today's masks bit for bit; the tie
  error; `ignore`.
- Plugin commands: bound from a table while the plugin runs, stops, restarts
  and is refused.
- Removed members: each reported once, with the rest of the file loading.
- Export and reload round trips; `:write-config` output loads.
- No test writes outside temporary directories, per `AGENTS.md`.

## Risks

- **Size.** Stage 2 and stage 5 are each larger than most earlier plans.
- **Authorization.** Stage 5 changes how every approval gate classifies a
  key. 5f combines presented-frame checks, host-replaced surfaces, physical
  handoff, macro refusal and option keys that approve.
- **The window key.** Today's rule for what a terminal takes from the program
  is specific to one key. A general rule can change which of a person's keys
  reach their shell.
- **Lock-out.** With no built-in leader or window key, the way-out checks
  carry more.
- **Fixture volume.** About 1000 literals change shape without a converter;
  the reference dumps and the existing tests are the safety net.
- **Verified keymap markers.** Every stored marker is invalidated by the new
  presets. This is expected.
- **Readability of the preset.** `Git g` is less literal than `Space g g`.
  Help and hints show effective keys.

## Decisions

Made on 2026-12-15.

- **D1.** The word is *table*; the section is `tables`.
- **D2.** Hard break in 0.6. No converter, no `:config-migrate`; a migration
  chapter covers versions before 0.5 and 0.5 to 0.6.
- **D3.** `modal-keys`, `insert-keys`, `git-browser-keys` and
  `git-browser-visual` become `modal`, `typing`, `git-lists` and
  `git-lists-visual`.
- **D4.** Every titled prefix gets a variable: the 25 in the inventory. `Z`
  gets none.
- **D5.** The irregular control defaults are normalised as the inventory
  recommends.
- **D6.** `keybinds.d/` is removed without a deprecation period.
- **D7.** A menu title is one field: `{ menu: "Title" }`.
- **D8.** Pointer regions; `open-link` and `copy` can no longer share a
  gesture.
- **D9.** Diagrams are SVG, in the website repository.
- **D10.** Tracking issue [#329](https://github.com/runyte/runyte/issues/329).
- **D11.** Control entries are additive; removal is explicit.
- **D12.** Controls are built in full in this plan: the 38 tables with shared
  parents, sequences, several actions, conditions and rebindable option keys.
- **D13.** Plugin commands are bound from tables by full name; a table entry
  turns off the default key; a stopped plugin's key says so. Per-plugin view
  tables are deferred.
- **D14.** `Leader` and `Window` are ordinary variables with no built-in
  role. This supersedes the earlier decision to leave the window key as it
  was.
- **D15.** Stage 1 was delivered to `main` ahead of the redesign.
- **D16.** Pointer ties are an error; `ignore` is added; built-in control and
  pointer entries belong to the editor and survive `keys.preset: null`.
- **D17.** A variable that a person defines and nothing uses is reported.
- **D18.** `:write-config` no longer writes built-in keys as comments.
- **D19.** Both formats are read on `dev` only while stage 2 converts
  fixtures.

- **D20.** Nine controls keep one key and one action per entry, and the
  steps of a control binding are that control's own actions. Both limits are
  documented in the guide with their reasons. Editor actions after a control
  closes are a possible follow-up.
- **D21.** What the window key does is offered to any key through an explicit
  mechanism. A solid design takes precedence over compatibility with 0.5.

- **D22.** The window key's reach is a rule, not an action: bound in the
  current typing table means the editor takes the key. `terminal-send-key` is
  added.
- **D23.** Names: `text-typing` and `terminal-typing` under `typing`; every
  mode is buffer type plus role, so the four text modes gain `text-` and 26
  Normal modes gain `-normal`. The tree in "Tables" is approved. The Vim
  preset gets `text-normal` and `text-select` too. The mode renames happen
  while stage 2 converts the fixtures, so each literal is rewritten once.
- **D24.** A character key cannot start a binding in a typing table.

- **D25.** The policy unifications that follow from shared parent tables
  (the second table in section A of the control defaults inventory) are
  approved, approving keys included: a control that inherits a parent takes
  the parent's keys and matching policy. One exception: the leader does not
  start cancelling the session pickers, the plugin picker or the plugin
  confirmation; that waits for the stage that makes the leader a variable.
  The built-in control tables are the 38 of the inventory, without leaf
  overrides that only preserve 0.5 behaviour. D5 row 6 (the tree's delete
  question, `y Y n N` exact) is implemented in the tree's own key matching.
- **D26.** In control tables `Shift-Tab` and `BackTab` are one key. A key a
  person binds wins over a built-in `Any-` entry that matches it only with
  extra modifiers.
- **D27.** The leader cancels an ordinary confirmation unconditionally,
  including over a picker with a query or a list with a filter, where 0.5
  let the key through. Typed confirmations keep reading the leader as text.

Chosen by the orchestrator from the inventories' recommendations, open to
correction:

- The context review declares its scrolling keys and stops borrowing the
  Normal table, which changes behaviour for anyone who rebound those motions.
- Lists gain sequences.
- The private protocol changes for the native window, the native preview and
  the display of a pending prefix.
- An inherited entry that is a text key in a child control is skipped and
  reported.

From 2026-12-15 the maintainer delegates the remaining implementation
decisions to the orchestrator: each is taken from the recommendation of the
implementing or reviewing work and recorded here when taken. Recorded so far:

- Control tables have no special rule for Shift on letters; `y` and `Y` are
  the keys as written.
- At provider-overwrite the leader's plain `Enter` accepts and `Shift-Enter`
  cancels, through a tier that yields to the control's own entries.
- A sequence in a control is tied to one control instance: the surface, its
  owner, an epoch bumped by the one setter that opens or retargets it, and
  the target it acts on. A control that changes under a pending prefix drops
  the prefix and the rest of the binding.
- An approving action runs only as the first step of a binding and ends it. A
  held or replayed key completes no approving sequence, and a held key starts
  no prefix.
- The terminal and session action menus approve only while armed, so
  navigation followed by accept is one binding in a list menu, and an accept
  on an armed menu is refused as a later step.
- Accepting a pane merge, move or resize approves nothing: it closes pane
  areas, never a buffer or a terminal session.
- The path menu's `r` and `s` and the context actions' letters stay choice
  keys read raw until the action vocabulary gains actions for them. A choice
  key never starts or continues a sequence.
- While a pane preview is open the approval gates do not classify a key by
  the control beneath it.
- An owner whose approval must come from physical input keeps refusing
  compound entries unless every key of a sequence can be shown physical,
  presented and not repeated.
- Stage 2 keeps the compiler's internal split of a table into properties and
  keys; `tables` is the only format a file can write. A removed `modes` or
  `keys.bind` is reported once, is never read, is written back as found by
  `:write-config`, does not count as a rejected entry, and leaves a keymap
  unverifiable.
- The shared tables `text-typing` and `terminal-typing` arrive with the
  terminal key rule in stage 4, not with the renames.
- In `mode-enter` and in a `mode` condition, `normal`, `select`, `insert` and
  `replace` always name the role, as in 0.5; every other name is a table.
- An old mode name is reported and left out, never read as an alias. As a
  `buffer-types` value it leaves out that buffer type's entry, which falls
  back to the preset's, and the rest of the file applies.
- In the Vim preset `visual-line` and `visual-block` inherit `text-select`,
  which keeps their Select role in text, and the Markdown modes inherit
  `text-normal` and `text-select` as in the Runyte preset. A key bound in
  `text-normal` or `text-select` then reaches text and Markdown under either
  preset.
- The scalar `buffer-types` form takes `text-select`, `text-insert` and
  `text-replace` for the other roles, so under the Vim preset it gives Visual.
- The provider overwrite and provider reload decisions take sequences: every
  key of one is fresh, physical and on a presented frame, and a repeat that
  arrives while a prefix is pending is read by nobody. The plugin controls
  and the context review took single keys only until the entries below.
- The stack signature holds each routed control's own identity; the shared
  confirmation revision is not part of it. A control that joins the
  compound-capable owners hashes what it acts on.
- The native window takes the path menu's option keys from the host in the
  editor snapshot (private protocol 107). Sequences in the native window's
  and the native preview's own controls are deferred until asked for.
- The Runyte preset's `markdown-select` keeps inheriting `markdown-normal`,
  as in the approved tree.
- Menu titles (stage 3): a person writes `{ menu: TITLE }` and nothing else;
  `capability` belongs to the built-in presets, and a person's title on the
  same prefix keeps it. A title is 1 through 64 bytes with at least one
  character that shows, no control, format or separator characters, and the
  same rule holds for a mode's `display-name`; hints shorten a title to the
  row width. A title on a key that runs an action, or that no key begins, is
  a per-entry error. Titles follow the named mode the editor is in; the help
  window stays on the buffer type's starting tables. `:keymap-export` writes
  every effective title. The `list` and `session-manager` tables take no
  titles while lists read one key at a time (revisit in 5h). `namespaces` is
  a removed member.
- A `null` removes only the exact key it names, under every preset. With the
  Vim preset 0.5 removed every preset key the null began. A `null` that
  removes nothing stays silent, because an export writes nulls for keys that
  exist only on some platforms.
- Text a person writes is never read for key-spelling markers, and a marker
  that does not resolve is shown as written outside debug builds.
- An exported row unchanged from the preset's loads as the preset's row in
  every table, so an export reloads to the same keymap on top of its preset.
  Loading an export with `preset: null` is not supported.
- Option keys of confirmations are table entries with their own actions
  (`yes`, `no`, `accept-permanent`), exact as written, and never part of a
  sequence. The plugin confirmation has its own table and does not inherit
  `confirmation`.
- A replayed key still answers a confirmation, as in 0.5: a macro is the
  person's own keys.
- A `keys` section with a YAML tag is to be rejected whole, including its
  `preset` member (stage 4).
- Stage 8 records a release startup measurement for the preset layout of
  stage 2 (about 0.6 ms of debug parse time), and raises the timeout of the
  development test job if the suite's growth requires it.
- Prompts, pickers, session pickers and typed confirmations (5d, 5e): the
  rule that the key which opened a control does not answer it applies to
  sequences too. A pending prefix is shown appended to the tree's question.
  A prompt's answer key is shown by its letter when it has one, otherwise by
  its shortest spelling. An option key is a key that resolves alone to an
  option action. Hints read the leader where entries written with it apply.
  Prompts get no leader entries. `session-directory` with a filter is left
  out of the characterisation record.
- One text rule for the controls that take text: a character key without
  Ctrl, Alt, Super, Meta or Hyper types. With Super, Meta or Hyper it types
  nothing and can be bound, where 0.5's prompts and pickers typed it. The
  plugin manager's return key follows the same rule; the list filter beneath
  it keeps typing those characters until lists join the router (5h).
- Text, a paste or a control character read under a pending prefix drops the
  prefix and is typed or handled as if no prefix were pending, without a
  "not bound" report.
- Accepting a prompt or a typed confirmation approves. A held key completes
  no approving sequence at any routed control, and a held choice key or
  plugin-manager return key after a prefix is read by nobody. A held single
  `Enter` at a prompt still runs, and replayed keys are not refused at
  prompts, because macros replay prompts.
- The picker guard compares the rows themselves, not a revision counter: a
  file row is its scan and entry, a finder file row the scan its rows were
  ranked against and the entry, a resource row its target and kind. Query,
  selection and scores are left out. In a binding of several keys or steps,
  a step that opens a row first publishes an answer pacing held back and is
  refused when the rows differ from those at the binding's first key. A
  single key computes nothing and behaves as in 0.5.
- The session-manager state of the characterisation record types a filter no
  temporary path matches, so its rows are the same on every run. Every
  recorded state asserts that its opening step opened something.
- Lists gain sequences (5h) through the editing keymap's list tables, after
  key variables land: sequences up to the control limit, no key of one may
  type, the leader drops only a pending prefix, the rows' identity joins the
  control signature, and steps that act on the selection are refused when the
  rows changed. No overlay-list action approves by itself.
- Key variables (stage 4a). A variable stands for 1 through 8 keys once
  expanded. A name starts with an upper-case letter, holds ASCII letters and
  digits, is at most 32 bytes and is not a key name; there are at most 256.
  A capitalised word that is not a key reads as a variable. A variable may
  use other variables; a cycle is reported. A variable may stand at any key
  position, and takes no modifier. Variables work in the keys of `tables`,
  in `alias`, menu prefixes, fast-pane keys and `presets.d` files; not yet
  in `keys.ui`, a macro's keys or pointer gestures. Layers apply in the
  order preset, `presets.d`, the person's file. An unknown variable is a
  per-entry error. A variable nothing uses, directly or through another
  used variable, is reported and kept, without counting as rejected. A
  number or boolean as a value is rejected with advice to quote it.
- The Runyte preset declares 24 variables under `keys.variables`: `Leader`,
  `Window` and the 22 titled prefixes of D4's inventory, nested as the
  inventory gives them; `Z` gets none. All of D4 landed with stage 4a so
  that the migration from `keys.rebind` has a variable to name. The Vim
  preset declares none; the 24 apply under it and move Runyte's keys, while
  Vim's own `g`, `z`, `m`, `i` and `a` stay where they are. `Space Space`
  is written `Leader Space`.
- `keys.leader`, `keys.window` and `keys.rebind` are removed members,
  handled as the other removed members are. The rebind machinery is gone.
- An override of a preset variable that causes a conflict, makes the
  preset's own keys longer than 8, or lets a preset key in an inheriting
  table hide the moved menu is dropped and reported, and the preset's keys
  come back. A key that already hides the menu under the preset's own value
  is exempt. When several overrides are involved the order of dropping is
  other names, then `Window`, then `Leader`; for a nested preset variable
  the nearest override it comes through is dropped. When a `presets.d` file
  and the person both override a variable, a dropped override restores the
  embedded preset's value.
- A person's own table key that hides a menu written with one of the 22
  variables is kept, as a more specific table's entry ordinarily wins, and
  is reported once without counting as rejected, whether or not a variable
  moved. 0.5 was silent there. `Leader` and `Window` keep 0.5's checks
  until stage 4c.
- `:keymap-export` writes every variable and every key as written.
  `:describe-key` adds a "Written as" line and names `keys.variables.NAME`
  as a source; `:copy-key-binding` copies the written keys. Hints and help
  show the keys pressed.
- The context review (stage 5) declares its scrolling keys in its own table:
  the Runyte preset's page, half-page and file start and end keys, the page
  keys of the `z` and `Z` menus, `Home` and `End`. It keeps its own executor
  and resolves through the control table. At the review an approving action
  takes exactly one key and every entry runs one action, so no sequence
  approves; a key after a prefix that does not continue it only spends the
  prefix, the approving and choice keys included.
- For stage 7, the guide must say: characters with Super, Meta or Hyper no
  longer type in prompts, pickers, session pickers and typed confirmations
  and can be bound there; the review's keys are rebound in its own table,
  and a `keys.ui.context-review` entry that gives one of its scrolling keys
  to another action is refused for that control; after a prefix at the
  review `Esc`, `Up`, `Down` and `Tab` only cancel the prefix.
- The plugin confirmation, picker, form and choice controls take sequences
  and steps through the router. Every key of a sequence is physical, fresh
  and on a presented frame; a held key starts no prefix, and a held key
  after a prefix is read by nobody. Replays never reach these controls, and
  text, a paste or a pointer press drops a prefix. A surface the host opens
  is a new control instance. Only the first step of a binding carries the
  physical flag, and it is taken from the key with the prefix it completes.
  A single key of one step keeps the earlier executor, so the plugin
  receives what it received before. The plugin picker has no rows guard:
  its rows are the plugin's fixed choices. Path completion in a plugin form
  stays single-key, is asked first for every key, and a key it claims drops
  the form's prefix. A compound entry of `prompt` or `picker` reaches the
  plugin form, choice and picker. `input-empty` at a plugin control reads
  the picker's filter or the selected text field.
- The context review shows its pending prefix on the message line while it
  is the control reading keys, its choice labels follow the table, and focus
  loss drops its prefix as it drops the router's.
- Stage 4c. The leader is an ordinary variable in the editing keymap: it can
  be bound alone, which in a child table hides its menus and is reported as
  advice, and in the menu's own table is the ordinary conflict of a key and
  a prefix. A moved `Leader` follows the hidden-menu rules of the other
  variables, against the layered Vim preset's and `presets.d` keys too.
  The preset writes the leader's former roles as entries: `Leader:
  { steps: [list-close], when: input-empty }` in `list`, and `Leader` for
  cancel and back in the merge review tables, with the compatibility role
  so legends keep naming `Esc`. In a list the leader no longer follows a
  rebound `Esc`. `Leader: Enter` is refused because it meets the list's
  `Enter`.
- `when:` beside `steps` takes one condition, `input-empty`. While it is
  false the table has no entry for the key and no inherited entry stands
  in. Until later stages give it meaning elsewhere it is accepted only in
  tables read in List mode and is a per-entry error in the others.
  `persistent-session` arrives with stage 4d.
- Until lists take sequences (5h), a variable that would make a list entry
  longer than one key is dropped and reported, so `Leader` is one key in
  practice; an unconditional text key in a list is refused only for
  `Space`, and 5h extends that to every text key.
- Advice (an unused variable, a person's key that hides a menu) is carried
  apart from errors by the code that produces it, shown at Info in its own
  notification, never counted as rejected, and does not stop
  `:write-config`. An identical notification counts as another occurrence
  of the earlier one.
- A `keys` section with a YAML tag is read nowhere and reported once; the
  settings page refuses to change it and says why; `:write-config` keeps
  its text.
- Under `preset: null` only a moved `Leader` or `Window` makes kept keys
  give way, as in 0.5; any other moved variable that meets a kept key is
  dropped and reported.
- Stage 6 keeps `is_default` as equality of the whole mask, so changing an
  action's gestures turns off what depends on its default.
- Pointer tables (stage 6). `pointer` is compiled apart from `keys`, so a
  mistake in either leaves the other standing. Errors leave out one entry or
  one region table. A tie between entries for different actions leaves out
  the person's entries for that region and trigger, removals included. An
  `ignore` or an entry whose trigger no action of its region takes is
  reported. A `null` that removes nothing is silent; a `null` written in the
  other spelling of a built-in entry is advised of the spelling to use. A
  YAML tag anywhere under `pointer` leaves out what it is on. Limits: 8
  region tables, 256 entries a region, 64 bytes a gesture, and every echoed
  name cut and escaped. A preset file cannot hold `pointer`. The export
  writes the effective tables, leaves out an unchanged built-in entry whose
  spelling depends on the platform, and writes both spellings as `null` for
  a removed one. Labels come from the table entries on the host and are
  capped where only masks are known. The tree's wheel follows `scroll-up`
  and `scroll-down` of `text`. `keys.pointer` is a removed member.
- For stage 8: in the desktop window `open-link` is checked before the pane
  border and the session strip, so its gesture does nothing there; the guide
  states it, and whether border and pane gestures should win is undecided.

Decided by the maintainer on 2026-12-16, after review feedback on #329:

- The top-level `tables` member is renamed `key-tables`.
- `buffer-types` gains a `default` entry that supplies the roles a buffer
  type does not name.
- `pointer` stays a section of its own: a key table is chosen by the mode
  the editor is in, and a pointer table by what is under the pointer, where
  a gesture does the same thing in every mode. Pointer entries inside key
  tables would need a redesign of how the pointer works and are left as a
  possible later change.

Taken by the orchestrator while implementing those two decisions:

- A top-level `tables` is not read and gets one advice line naming
  `key-tables`; `:write-config` writes it back as found. It is not a removed
  member, because no release read it, and it does not stop a keymap from
  being verified.
- A buffer type that names no such role at any layer takes it from
  `default`. A person's `default` merges role by role over the preset's.
  With the Runyte preset a buffer type the person writes replaces the
  preset's entry whole and then takes missing roles from `default`; with the
  Vim preset or a preset of one's own it first merges role by role with what
  that preset writes for the type.
- A `null` role in a buffer type means the type has no such role, under
  every preset. A `null` inside `default` keeps the layer below. The
  merge-review buffer types are written with `insert: null, replace: null`.
- Under `keys.preset: null` the embedded preset's `default` fills only the
  embedded preset's own buffer types; a buffer type the person or a preset
  file writes takes roles only from a `default` written there, so an omitted
  role is unavailable as in 0.5.
- The short form of a buffer type ignores `default`, and `default` has no
  short form. `default` is a reserved name. A mistake in `default` is blamed
  on `buffer-types.default` and drops only it.
- The effective role of every buffer type is recorded in
  `tests/fixtures/keymap/reference/buffer-type-roles.txt`.

Stage 4d (typing tables, the window key, `terminal-send-key`), 2026-12-16:

- The terminal-only window keys and `Window Window` are entries of
  `terminal-typing`, not of `typing`. `when: persistent-session` is accepted
  only on one-key entries of the typing tables.
- `terminal-send-key` sends one key through the path a typed key takes. It
  has no command name, so the command line, the palette, attached clients,
  plugins and the context protocol cannot run it. A count is refused. A
  replayed macro may run it.
- Written without `arg`, `terminal-send-key` sends every key of the variable
  its binding ends with, or the binding's last key. The keys are filled in
  when the binding runs, so the binding stores no argument and an export
  writes none. An authored `arg` is one key.
- A `Ctrl-4` that has no binding of its own is looked up as `Ctrl-\`, under
  every keymap. Terminals without the kitty keyboard protocol report
  `Ctrl-\` as `Ctrl-4`. No alias exists for the other legacy pairs.
- Under `keys.preset: null` no preset entry stays in a typing table, so every
  key typed into a terminal reaches the program unless the configuration
  binds it. No key stays for being a way out; the way-out checks gain the
  terminal's typing modes (`mode-enter normal`) and its Normal mode
  (`open-command-palette`). A keymap that fails them keeps the built-in
  bindings, and the report names the entries to add.
- Key hints show while a prefix is pending in a typing mode.
- A key of the configuration that a preset entry hides in an inheriting or
  imported table is reported as advice, one line per entry.
- A text key that starts a binding in a typing table is a violation kind of
  its own and leads the rollback report.
- Left for stage 5i: `without_defaults` still keeps the leader and window
  menus under `keys.preset: null`, and `Keymap::leader()` remains.
- Known and left: the way-out report writes dotted paths, not YAML that can
  be pasted as it stands; a prefix written as `Ctrl-\ x` and received as
  `Ctrl-4` shows a hint title with no rows.

Stage 5h (overlay lists take sequences and menu titles), 2026-12-17:

- A list entry has at most 4 keys. No key of it may be a character the
  filter would type, except an entry of one key with `when: input-empty`.
  The rule holds in every list table. Characters with Meta or Hyper do not
  type into a filter and can be bound, digits included.
- A preset list entry that the variables in effect break is left out alone
  and the variable stays. It is reported as advice, which an entry for the
  same keys in the same table of the configuration silences.
- Under a pending prefix a key that alone closes the list drops only the
  prefix, the plugin manager's return key included; a key that types drops
  the prefix and does what it does alone; another key is reported as not
  bound. A held key starts no prefix and completes no sequence that
  approves or decides.
- A pending prefix belongs to the list instance and its rows. The session
  manager and the plugin manager keep their identity when rebuilt with rows
  that stand for the same things; session rows are compared by the session
  they name, other rows by their action, or by label and detail.
- A step that acts on the selected row is refused when the rows changed
  after the keys were typed. Once the list closes, the remaining steps run
  in the editor, as for one key. When the list changes partway through a
  binding the rest is dropped without a message, as in other controls.
- A list accept that allows a language server ends the binding, whether or
  not the step counts as failed. Declining goes on.
- The approval gates look a key up with the pending prefix; the legend and
  the other display code look up single keys. The prefix hints leave out
  continuations whose `when:` does not hold.
- Known and left: advice computed for a `presets.d` file alone is silenced
  only in that file. The list's prefix hints are built apart from the
  editor's key hint state.

Stage 6b (plugin commands in key tables), 2026-12-17:

- A plugin command is admitted where colon commands are: tables read in
  Normal and Select. One rule, `PluginCommandName::refused_in`, refuses it
  elsewhere and gives the advice for alias and colon spellings. The control
  table parser of stage 5i is to call it.
- The name is checked for shape and interned at load, at most 4096 names per
  process, and resolved when the key is pressed. No load-time check requires
  the plugin id in `plugins[]`; an id without an entry is reported as advice.
- While the plugin is away the binding is refused whole before its first
  step, also when only one branch of a condition reaches the plugin step. A
  binding that waited for a prompt or a character is not checked again; the
  plugin step fails with the same message when it is reached.
- The default key and the primary `Enter` are turned off only by an entry in
  a table some mode reads. A key registered through `plugins[].bindings`
  yields in a table only where the table entry gives the same keys to the
  same command alone; any other collision refuses the registration as
  before.
- In an editor binding only the first action carries the authority of the
  physical key press, and only a fresh plain `Enter` has any. The editor
  program engine did not clear it between steps before this stage.
- Hints, help and exports show the entry as written.
- For the release: the example in `docs/plugins.md` declares
  `runyte: ">=0.3.0, <0.6.0"` and uses `key-tables`; the range changes with
  the 0.6 release.

Stage 5i (control tables in the configuration, `keys.ui` removed),
2026-12-17. Earlier entries of this list that name `keys.ui` describe the
state before this stage.

- A control table is written under `key-tables.NAME` and has only `bind`.
  `keys.ui` is a removed member. Entries add to the built-in ones and `null`
  removes a key; a mistake drops only its own entry. Controls that share a
  table share the configuration's entries, so they cannot give one key two
  meanings.
- Precedence: a table's own entries before its parents', then the
  configuration's entry before a built-in one of the same table, then an
  exact entry before an `Any-` entry. An entry in a parent table that a
  child's built-in entry hides is reported as advice.
- The leader's cancel entries are built-in `Leader` entries. A variable that
  lands on keys written for another action in its own table or a nearer one
  is a conflict when the variable entry's action decides something: the
  override is dropped, reported, and the preset value restored. When the
  action only passes the key on (`keep-open-and-continue` in the document
  preview) the table's variable entry is left out with advice and the
  variable stays. The rule is `Action::decides`.
- The document preview keeps open on the `Leader` and `Window` variables,
  matched exactly; `:` stays literal.
- Choice and input keys of a control cannot be bound, also not through a
  variable of the configuration; only the built-in variable entries are
  exempt. In a control that takes text a typing key is allowed only as one
  key with `when: input-empty`.
- The single-key controls of D20 report the control and its reason.
- Limits: 256 entries per control table, 128 bytes per key spelling, and 8
  settling passes, after which the configuration's control entries are left
  out and reported. Reports follow source order.
- Under `keys.preset: null` the controls keep their built-in tables, and the
  leader and window menus are no longer kept whole by fixed keys.
  `Keymap::leader()`, `lookup_with_leader` and the 0.5 reading paths are
  removed.
- A plugin command in a control table is refused through
  `PluginCommandName::refused_in`, is not interned, and turns off no default
  key.
- A preset file's control entries reach the final compile as authored; which
  entries a variable leaves out is decided there.
- The list instance keeps no owner; the plugin manager's return key is read
  from the `plugin-manager-actions` table.
- Known and left: startup in a debug build is about 1.3 ms slower than
  before this stage; a release measurement belongs to stage 8.

Stage 7 (the guide), 2026-12-17:

- The limits of control tables are one section of the key binding
  reference, "Limits of control tables": the single-key controls with the
  reason the code reports for each (`Owner::single_key_reason`), steps that
  are the control's own actions, approving as the first step, the keys that
  stay input, and option keys. `plugin-path-completion` is listed there too,
  though its reason is not one of D20's.
- "Migrating to 0.6" follows what a 0.5 file has, member by member, with the
  report of each removed member, then the renamed tables and the keys that
  behave differently. A test loads every 0.6 example on the page, mouse
  gestures included, and requires a report for every 0.5 configuration.
- The guide's diagrams in the website repository: `roles-and-modes`,
  `key-lookup` and `keymap-steps` redrawn for the new names and variables,
  and `key-tables` and `key-resolution` added.
- "View" for a buffer type is gone from the welcome page, contextual help,
  describe-key, the action picker's filter and a few refusals.

Stage 8 (integration), 2026-12-17. The final review compared the whole
change with this plan. Where an entry below differs from the design text or
from an earlier entry of this list, this entry holds.

- The option keys of the permission review are built-in entries of
  `context-review`: `x` runs `revoke`, `r` `toggle-remember`, `n`
  `next-identity`, `1` `toggle-read` and `2` `toggle-write`. `revoke`
  approves: it is a first step, alone, and ends the binding. No sequence in
  the review runs any of the five. A held key revokes and toggles as in 0.5;
  only `accept` refuses a held key. `context-review` has no parent and no
  `Leader` entry.
- The path menu's `r` and `s` are the entries `Any-r: copy-to-register` and
  `Any-s: copy-to-clipboard`. This replaces the earlier entry that left them
  choice keys. The letters of the context-action menus and plugin choices
  stay as they were.
- D25's exception is closed: the session pickers and the plugin picker take
  the picker's leader entry, and the plugin confirmation has
  `Leader: cancel`.
- `text-confirmation` is one table with an `input-empty` entry, as in the 38
  tables of the inventory, not the two tables of the design text.
- In a control table `when:` takes `input-empty` only.
- There are 24 preset variables; the design text and D4 say 25.
- The leader's entries in control tables are built in and do not belong to a
  preset.
- A row of the configuration identical to the preset's own row for the same
  table and keys counts as the preset's, so an export reloads without
  advice.
- A key that enters a role a buffer type writes as `null` is reported
  against that buffer type only.
- The hint-scroll keys are not reserved in list sequences. A list prefix
  shows its title.
- `:write-config` writes a renamed table name back as found.
- The terminal's Replace role cannot be entered. The preset keeps
  `terminal-replace` so that the approved tree stands, and the way-out
  checks ask for no exit from it.
- The native window and the native preview take one key and one action per
  entry; sequences there are not built.
- Coverage was not measured locally, since the coverage tool is not
  installed on the development machine; the pull request's coverage job
  reads it. Startup was measured with the `preset_startup` probe only.
- Known and left: only the first mode-graph error of a configuration is
  reported; a duplicate YAML key stops startup. Both predate this plan.

After the pull request was opened, 2026-12-17:

- The presets are data files under `resources/key-tables/presets/`, embedded
  from there and included in the published crate. In a preset each menu
  title sits above its first entry. The logo is under `resources/logo/`.
- A report that names one menu or conflict out of several picks it by a
  stable rule, not by the order of lines in a preset: fewest keys first,
  then the keys as spelled, then the table name (`stable_order`).
- The control router record is compared on macOS with `Cmd-` read as
  `Super-`. `control_decisions` is still compiled on Linux only.
- The enforced line coverage floor is 90% (maintainer, 2026-12-17). The
  pull request measured 93.69% on Linux and 93.62% on macOS.
- The `runyte` package's tests compile at `opt-level = 1` (maintainer,
  2026-12-17). With it the Linux gates job takes 30 minutes; without it the
  unit tests alone took 37.
- Configured keymaps compile with less repeated work: each mode's effective
  table is computed once per binding list, the lookup index is built once,
  and flow analysis decides command-return ownership once per program. Help
  reads a buffer type's bindings once per page. Results are identical; the
  reference dumps did not change. In unit tests each test thread keeps its
  own compiled keymaps. The memo's key leaves out the verified-keymap store,
  as the process-wide memo's always did.
- Tests that read guide pages accept CRLF line endings, for Windows
  checkouts.
- `benchmarks/config_reload.rs` fails in its `stock-without-defaults` case:
  its configuration predates `preset: null` needing a way into Normal. Not
  fixed here.
