<!-- SPDX-License-Identifier: MPL-2.0 -->
# Key tables: one input-to-action format for keys, controls and the pointer

Source: user guide feedback in
[#304](https://github.com/runyte/runyte/issues/304), second round
(comments of 2026-12-15).
Tracking issue: [#329](https://github.com/runyte/runyte/issues/329).
Co-author of the design: Andrew Browne (@DerSaidin), whose feedback proposed
key variables, `bind` under each mode, menu titles, input-to-action control
bindings and a separate word for binding tables.
Status: approved 2026-12-15. Three approvals remain, each after a stage 0
inventory: D5, D8 and D12.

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
  removed in their favour.
- A prefix can carry a **menu title**.
- `keybinds.d/` is removed.

It also fixes the guide text the feedback names, first on the current format
and then as a rewrite for the new one.

The change breaks the 0.5 configuration format once. It targets 0.6.

## What was verified in the source

These facts shape the design. They were read at `dev` 15307db1.

- `keys` accepts `preset`, `leader`, `window`, `rebind`, `bind`, `macros`,
  `pointer`, `ui`; `defaults` and `scopes` are already removed and reported
  (`src/keymap/configured.rs`, `parse_section`).
- `rebind` admits only left sides headed by `Space` or `Ctrl-w`, plus the
  advertised aliases (`admit_rebinds`). Each preset key is rewritten once by
  its longest matching rule, so a permutation such as
  `Space g → Space L → Space P → Space g` is simultaneous. This was read, not
  run.
- The embedded presets already hold menu titles in a `namespaces:` section
  (`key`, `description`, `scope`, `modes`). A configuration or a preset in
  `presets.d` may contain only `keys`, `modes` and `buffer-types`
  (`src/keymap/presets.rs`), which is why a person's prefix has no title.
- The Runyte preset writes its keys literally (`Space s u`). `Leader` and
  `Window` are tokens only in a person's `bind` and on the right of `rebind`.
- Mode properties are already described as acting on a *binding table*
  (`src/keymap/mode_schema.rs`), and the guide calls `common`, `modal-keys`,
  `insert-keys` and `list` *tables*.
- `terminal-insert` differs from `insert` by `unbound-keys: pass-to-buffer`.
  `insert-keys` is the parent both inherit.
- `keys.ui` has 45 owners (`src/keymap/ui.rs`, `Owner`). Their defaults are not
  a table: `legacy_action(owner, key)` is evaluated over 64 modifier sets and
  42 key codes, and most defaults ignore extra modifiers (`Enter` with any
  modifier accepts a confirmation). Some are irregular, such as "no `Ctrl`,
  `Alt` or `Super`". Configured strokes match exactly. Advertised spellings
  come from a separate `legacy_labels`.
- Seventeen owners take the leader as an extra cancel key
  (`inherits_leader`, `add_owner_leader`).
- `keys.pointer` stores a 64-bit modifier mask per action and trigger
  (`src/keymap/pointer_actions.rs`). Sixteen internal groups decide which
  actions compete. Defaults are again loose: any-modifier left drag selects,
  with `Shift` it extends; the media and preview wheels choose by `Ctrl` or
  `Super`, then `Shift`.
- `keybinds.d/` holds fragments of `keys`, all read in file-name order.
  `:write-config` writes `keybinds.d/00-prefixes.yaml` and one file per role
  (`src/config/fragments.rs`, `src/app/config_write.rs`).
- About 90 Rust files hold some 660 `bind:` lines, most of them YAML fixtures
  in tests. The guide's examples are executed by
  `src/app/tests/guide_examples.rs`, and a test keeps
  `docs/keymaps/runyte.yaml` equal to the embedded preset.
- 0.5.0 is the released version. `presets.d` and `keys.preset: null` are newer.
- The guide's diagrams are SVG files in the website repository,
  `runyte.github.io`, under `static/images/guide/`, and the guide links to
  them by URL.

## Goals

1. One direction everywhere: input, then action.
2. One word for the thing keys are bound in, with *mode* kept for editor
   state.
3. Moving a menu works for every prefix a preset names, not for two.
4. A person's prefix can have a title.
5. One place for a person's keys beside presets.
6. A guide whose basics need no shared-table vocabulary.

## Non-goals

- No change to dispatch, the mode graph, flow verification, programs,
  conditions or macros beyond what the new syntax needs.
- No change to the plugin wire contract, `themes.d/`, `macros.d/` or the
  private protocol. Internal names such as `BindingScope` stay.
- No release. Version and publication follow
  `context/reference/releasing.md` when asked for.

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

tables:
  normal:                   # a table that is a mode
    bind:
      Ctrl-p: open-file-picker
      J: null
      Tools: { menu: "My tools" }
      Tools a: select-all
  scrolling:                # a mode of your own
    display-name: SCROLL
    inherits: common
    bind:
      j: view-scroll-down
  completion:               # the table of a control
    bind:
      Ctrl-y: accept
      Tab: null

pointer:
  media:
    MiddleDrag: media-pan
    Shift-LeftDrag: media-region

buffer-types:
  directory:
    normal: directory
```

A preset file has the same sections. `keys.preset` inside it still says what it
builds on.

### Tables

- `tables.NAME` replaces both `modes.NAME` and `keys.bind.NAME`. Its members
  are today's mode properties plus `bind`.
- A table is a **mode** when a buffer type names it for a role or a binding
  enters it with `mode-enter`. Nothing is declared for this; it follows from
  use, as it does today.
- Tables have a kind, fixed by the preset for built-in names:
  - *editing*: everything a mode can be today;
  - *list*: `list`, `session-manager`, with today's limits;
  - *control*: the tables of prompts, menus, confirmations and the other
    `keys.ui` owners, under the invariants below.
- A table of a person's own is an editing table. It may not take the name of a
  built-in list or control table.
- `buffer-types` and the `mode-enter` action keep their names and meaning.

Shared tables lose the `-keys` suffix if D3 is accepted, since the section
name now says what they are.

### Key variables

- `keys.variables` maps a name to a key sequence of one or more keys. A value
  may start with another variable; cycles are an error.
- A name starts with an upper-case letter, has letters and digits only, and may
  not equal a key name (`Space`, `Esc`, `F5` and so on).
- A variable may appear at any position in a bound sequence. Today `Leader`
  and `Window` are accepted only as the first token; nothing requires that.
- A preset declares its variables with defaults. A configuration, or a preset
  built on it, overrides a variable by naming it again. A name the preset does
  not declare defines a new variable.
- The Runyte preset declares `Leader`, `Window`, and one variable per menu
  (scope in D4), and writes its own bindings with them: `Git g`, not
  `Space g g`. The Vim preset inherits them.
- `Leader` and `Window` keep their built-in roles: the leader's cancel role in
  lists and menus, and the window key's reach while typing and in terminals.
  They are the only variables with a role. The leader's role becomes an
  ordinary entry (see Control tables). Turning the window key's role into a
  table property would change behaviour and is left as a follow-up.
- Validation keeps the current model: an override that makes a binding
  unreachable or creates a conflict is reported and that one override is
  dropped, as a bad `leader` is today.
- `keys.leader`, `keys.window` and `keys.rebind` are removed. The provenance
  and rollback code that exists for `rebind` goes with it.

What `rebind` did, and how it is written afterwards:

| Before | After |
| --- | --- |
| `leader: Ctrl-x` | `variables: {Leader: Ctrl-x}` |
| `rebind: {Space g: Leader G}` | `variables: {Git: Leader G}` |
| `rebind: {Space g l: Leader L}` | `Git l: null` and `Leader L: <action>` in the table |
| `rebind: {',': ...}` (an alias key) | An ordinary key: `null` and a new binding |

Moving one key out of a menu now needs the name of its action. That is the one
thing `rebind` did that variables do not.

### Menu titles

- A binding value `{ menu: "Title" }` declares its key as a prefix with that
  title, shown where built-in menu titles are shown.
- It is optional. A prefix without it works as today.
- A `menu` entry on a key that also runs an action is an error, as binding an
  action to a prefix is today.
- The presets' `namespaces:` section is rewritten as `menu` entries in the
  tables, so built-in and personal menus use one mechanism.

### Control tables

- The `keys.ui` owners become control tables:
  `keys.ui.completion.accept: [Ctrl-y]` becomes
  `tables.completion.bind.Ctrl-y: accept`.
- A control table may inherit another control table, and never an editing
  table. The preset declares shared control tables, such as one each for
  menus, prompts and confirmations, so that a key for `next` is written once
  and not in every menu. An inherited entry whose action a control does not
  have is skipped there.
- The 45 owners are an implementation detail. The set of control tables a
  person sees is designed in stage 0a and may be smaller: owners that behave
  alike share a table or a parent.
- A control binding is a binding like any other: it may be a sequence of keys
  and may run more than one action. What each control's executor must learn
  for this is sized in stage 0a.
- Option keys, such as the `y` and `n` of a confirmation or the letters of an
  action menu, are entries of the table and can be rebound. Text typed into a
  prompt, counts, operands and jump labels are not options and stay input.
- Entries are additive and removed with `null`, as in every other table.
  Today a list replaces all of an action's keys (D11).
- Built-in entries are written out and exported, so every default has a
  spelling. A default that ignores extra modifiers is spelled `Any-KEY`. An
  exact entry wins over an `Any-` entry for the same key.
- `KEY: null` where only `Any-KEY` exists is reported with the spelling to use.
- The leader's cancel role appears as a built-in `Leader: cancel` entry in the
  tables that have it, subject to the research in stage 0: the role is
  conditional today (a list with an empty filter), and the entry must not
  promise more than it does.

### Pointer tables

- `pointer.REGION.GESTURE: ACTION` replaces `keys.pointer.ACTION: [GESTURE]`.
- A region is where the pointer is: text, panes and their borders, the tree,
  the session strip, media, a document preview, the window. The sixteen
  internal groups are mapped onto regions in stage 0.
- The mapping cannot hold one gesture twice, so the gesture-group conflict rule
  and its group-wide fallback disappear from the format.
- `Any-` works as in control tables. Where two loose defaults overlap, as with
  the media wheel, the documented order is: exact, then the entry with more
  required modifiers, then the table's order in the preset.
- The internal masks and the private protocol that carries them do not change.
  The new syntax compiles to them.

### Plugin commands

`plugins[].bindings` is written command first, key second
(`uppercase: F12`), the one binding left in that direction. A plugin command
becomes bindable in a table like any other command. The existing form is still
read. Stage 0e records how plugin bindings are validated and scoped today, and
the design follows from it; the plugin wire contract does not change.

### What is removed

| Removed | Replacement |
| --- | --- |
| `keys.bind` | `tables.NAME.bind` |
| `modes` | `tables` |
| `keys.leader`, `keys.window`, `keys.rebind` | `keys.variables` |
| `keys.ui` | control tables |
| `keys.pointer` | `pointer` |
| `keybinds.d/` | `config.yaml`, or a preset in `presets.d/` |

`:write-config` writes keys into the configuration file. `themes.d/` and
`macros.d/` are unchanged.

## Invariants

These hold on their own merits and are kept whatever the syntax.

- **No fall-through into editing.** A control resolves keys against its own
  table and the control tables it inherits. A key it does not bind never
  reaches an editing table, so an open menu cannot edit the buffer under it.
- **Typed text stays text.** Where a control takes text, a key that types a
  character types it. A binding or a prefix that would make a character
  untypable there is rejected.
- **Approval follows the resolved action and the owner.** Acceptance authority
  is evaluated from the resolved action and the captured owner at every gate.
  Moving `accept`, or running it as one step of several, gives a key no more
  authority, and the old key keeps none.
- **A drag keeps what it started with:** the action and owner captured at
  button-down.
- **One effective keymap.** Dispatch, help, hints, the manual and every
  actionable message read it.
- **A mistake never stops startup.** It is reported, and the affected part
  keeps what it had.
- **No lock-out.** The way-out checks for `keys.preset: null` stay.
- **Bounded input.** Every part of the format has a limit. The limits are
  chosen for the new format in the stage that parses it; the 0.5 numbers are
  not carried over as requirements.

Earlier plans also record limits that are properties of the 0.5 code and not
of the design: one action per key in a control, fixed option keys, no
inheritance for controls, a variable only as the first key. This plan does not
keep them.

## Migration

Proposed policy (D2): 0.6 does not read the 0.5 format.

- Each removed member is reported once with its replacement, in the
  `Key bindings` notification, and the rest of the configuration loads.
- A converter turns a 0.5 `keys`, `modes` and `keybinds.d/` into the new
  format. `:config-migrate` writes the result beside the original and replaces
  nothing. Comments are not carried over; the dependency list does not include
  a comment-preserving YAML writer and this plan adds none.
- `rebind` rules are converted by lookup in the new preset: a rule whose left
  side is a variable's default becomes a variable override; any other rule
  becomes `null` and a new binding per affected key.
- `docs/user-guide/migrating-to-0.6.md` lists every change with before and
  after.

The converter is built first and used on the repository itself: the test
fixtures, the guide's examples and `docs/keymaps/runyte.yaml`. That is its
acceptance test.

## Stages

Every commit of stages 2 to 8 carries the trailer
`Co-authored-by: Andrew Browne <dersaidin@dersaidin.net>`, the identity of his
existing commits in this repository.

Each stage is one branch in a worktree slot and ends with targeted tests, its
own reference documentation and an independent review. Stages that share files
run in sequence; the note under each says what it owns. Full checks run once
per branch, desktop checks once on the integrated `dev`.

### Stage 0: inventories (no build; parallel)

Results are appended to this plan before stage 2 begins.

- **0a. Controls.** For each of the 45 owners: every default as a spelling,
  marked exact, `Any-`, or irregular; its option keys; the leader role and its
  condition; name collisions with existing tables. From that, a proposal for
  the control tables a person sees and the shared tables they inherit, and,
  per executor, what running sequences and several actions requires.
- **0b. Pointer.** The sixteen groups mapped to regions; each default as a
  spelling; every overlap the precedence rule must resolve.
- **0c. Variables and menus.** Every prefix in both presets with its title;
  the proposed variable names; every `alias` and how hints use it; everything
  that depends on `rebind` outside `configured.rs` (help, manual, key
  spelling, export, plugins).
- **0d. Fixtures.** A census of YAML fixtures by shape, and which of them a
  converter can rewrite mechanically.

- **0e. Plugin bindings.** How `plugins[].bindings` and negotiated view
  defaults are parsed, scoped and checked for collisions, and what binding a
  plugin command from a table requires.

### Stage 1: guide fixes on the current format (docs only; parallel with 0)

This stage is delivered to `main` ahead of the rest, so the published guide
improves while the redesign stays on `dev`.

- Introduce mode, key and action in that order, as the feedback proposes.
- Reduce "Where a key works" in the basics to the rows a beginner needs and
  move the rest to the reference.
- Move "Remove or move one key" from Rebind to Bind.
- State what `rebind` does with a cycle and that it covers the `Space` and
  `Ctrl-w` menus only, in one sentence each.
- Say why `terminal-insert` is separate from `insert`.
- Stop calling the Git buffers and the overlay lists by the same word.
- Use "keywords" in the specification.

### Stage 2: `tables`, the converter, and `keybinds.d/`

Owns `src/keymap/configured.rs`, `src/keymap/presets.rs`, both preset files,
`src/keymap/export.rs`, `src/config/fragments.rs`, `src/app/config_write.rs`.

- Parse `tables`; remove `modes` and `keys.bind`; report the old members.
- Rewrite both presets and `docs/keymaps/runyte.yaml`.
- Converter and `:config-migrate`; convert the fixtures with it.
- Remove `keybinds.d/`; `:write-config` and `:keymap-export` write the new
  format.
- Shared-table renames, if D3 is accepted.

### Stage 3: menu titles

Same files as stage 2; follows it.

- `{ menu: ... }` entries; presets' `namespaces:` rewritten as entries.
- Titles in hints, help and export.

### Stage 4: key variables

Same files, plus `src/keymap/actions.rs`, `src/key_spelling.rs`, `src/help.rs`,
`src/manual.rs`; follows stage 3.

- `keys.variables`; presets written with variables.
- Remove `leader`, `window`, `rebind` and the `rebind` rollback machinery.
- Converter rules for the three.

### Stage 5: control tables

Owns `src/keymap/ui.rs`, `src/keymap/ui/` and the control executors under
`src/app/`. May be developed beside stages 3 and 4 after stage 2 is merged; it
meets them in the export, the documented preset and the section parser, so it
rebases and merges after stage 4. It is the largest stage after stage 2 and is
split by control family if 0a shows the executors differ enough.

- Defaults as declared tables with `Any-`, option keys included; shared
  control tables and inheritance between them.
- Sequences and several actions per key in controls.
- Parser and exporter; converter rules for `keys.ui`.

### Stage 6: pointer tables

Owns `src/keymap/pointer_actions.rs` and `src/keymap/pointer.rs`. Parallel with
stage 5 under the same merge rule.

- Region tables; parser and exporter over the existing masks.
- Converter rules for `keys.pointer`.

### Stage 6b: plugin commands in tables

Follows stage 2 and the 0e inventory. Owns the plugin binding code under
`src/app/` and `src/workspace/host/`.

- A plugin command bound from a table; the existing form still read.
- `docs/plugins.md` and the plugin chapter of the guide.

### Stage 7: the guide

- Rewrite the key binding chapters for the new model, with SVG diagrams of
  how tables overlap and of how a key is resolved (D9), and the two existing
  figures redrawn for the new names.
- `migrating-to-0.6.md`; `configuration.md`; the Vim preset chapter.
- `context/reference/helix-keymap-v1.md` and `ui-vocabulary.md`; `AGENTS.md`
  terminology.
- Embedded help and tutorial text.

### Stage 8: integration

- Full checks and desktop checks on `dev`.
- Coverage at or above the floor in `context/reference/test-coverage.md` on
  each first-class target.
- Startup measured with `benchmarks/` and recorded in
  `context/reference/startup-performance.md`; the presets are parsed at
  startup and gain a variable pass.
- A final review of the whole change against this plan.

## Stage 0 results

The inventories were made at `dev` 03464cc3 and are kept beside this plan:

- [Control defaults](key-tables/inventory-0a1-control-defaults.md)
- [Control executors and approval gates](key-tables/inventory-0a2-control-executors.md)
- [Pointer](key-tables/inventory-0b-pointer.md)
- [Variables, menus and aliases](key-tables/inventory-0c-variables-menus.md)
- [Fixtures and the converter](key-tables/inventory-0d-fixtures-converter.md)
- [Plugin bindings](key-tables/inventory-0e-plugin-bindings.md)

They correct this plan in the following places. The sections above are
revised once the decisions they raise are made.

- **Fall-through.** "No fall-through into editing" holds for overlays only.
  Completion, hover, the context review, the native preview, the merge prefix,
  the context launcher and the plugin manager menu pass keys on or read
  editing tables by design, and six owners intercept editing dispatch.
- **Controls are far larger than a parser.** Sequences and several actions
  need one input router in place of surface order written out in 13 functions,
  about 30 executors split in two, and every approval gate taught about
  prefixes and first steps. Eleven owners cannot take them without a change to
  the private protocol. The inventory splits stage 5 into eight parts.
- **Provenance.** Nine places behave differently when an action was
  explicitly configured. Additive entries and exported defaults need
  provenance per entry, and an exported default read back must count as
  built in.
- **The leader.** Nineteen owners take it, not seventeen, under three
  different conditions, and lists and merge reviews read it as `Esc`.
- **Control defaults.** 455 default rows in 45 owners; 63 are irregular, under
  four rules. A set of 38 tables with shared parents is proposed.
- **Pointer.** Eight regions reproduce the defaults. Table order cannot be a
  tie-break; a tie between two actions should be an error. One default,
  `media-toggle-zoom` without `Alt` or `Shift`, needs a value that blocks a
  gesture. Pointer defaults survive `keys.preset: null` today and must not
  move into a preset. Only `open-link` and `copy` lose the ability to share a
  gesture.
- **Variables.** Twenty-five are proposed. `Leader` and `Window` are already
  accepted at any position. `Z` is tied to its literal key and should get no
  variable. Specialised tables must be written with variables too, since
  `rebind` moved keys by prefix in every table. A menu title needs owned text
  and a place for `capability`.
- **Stage 2 is the largest stage:** about 1000 fixture literals in 114 files,
  1500 to 2500 lines of production code, and the guide's YAML, which tests
  run and which therefore converts in stage 2, not stage 7. Nine sub-steps are
  proposed.
- **Plugin commands** can be bound from tables without touching the wire
  contract. Stage 6b follows stage 4, not stage 2.
- **`rebind` admits a sixth short key,** `Shift-Backspace`, which the guide
  does not list.

## Tests

- Converter: every 0.5 construct, including `rebind` rules of each kind, with
  the converted configuration producing the same effective keymap as 0.5 did.
  The 0.5 resolver is kept in the test tree for this comparison only, or its
  results are recorded as fixtures before removal.
- Variables: override, chain, cycle, bad name, conflict rollback, a preset's
  defaults under a configuration's override, and `keys.preset: null`.
- Menu titles: built-in and personal, in hints and export, and the error cases.
- Control tables: for each owner, the default table equals today's
  `legacy_action` over the full modifier and key-code grid; additive entries;
  `null`; exact over `Any-`; inheritance between control tables and its
  refusal of an editing parent; rebound option keys; sequences and several
  actions; no fall-through and untypable-character rejection; and the existing
  authorization tests unchanged in what they assert, with new ones for
  `accept` as one step of several.
- Pointer tables: the default tables equal today's masks bit for bit;
  precedence in each overlap from 0b.
- Export and reload round trips; `:write-config` output loads.
- No test writes outside temporary directories, per `AGENTS.md`.

## Risks

- **Fixture volume.** Hundreds of fixtures change shape. The converter carries
  this; if 0d finds shapes it cannot handle, stage 2 grows.
- **Irregular control defaults.** Some defaults fit neither exact nor `Any-`.
  Each needs a decision (D5) or a second spelling.
- **Authorization.** Stage 5 touches the registry that approval gates read
  and lets `accept` be one step of several. The approval invariant is tested
  at each gate for both.
- **Control executors.** Sequences, several actions and rebindable option
  keys reach into each control's input handling. The size is unknown until 0a.
- **Verified keymap markers.** Every stored marker is invalidated by the new
  presets. This is expected and costs one verification per build and
  configuration.
- **Readability of the preset.** `Git g` is less literal than `Space g g`.
  Help and hints show effective keys; only the preset file changes.

## Decisions

Made on 2026-12-15 unless marked open.

- **D1. The word and the section.** *Table*; the section is `tables`.
- **D2. Migration.** Hard break in 0.6: each removed member is reported,
  `:config-migrate` writes a converted copy, and a migration page lists every
  change. The 0.5 format is not read.
- **D3. Shared-table names.** `modal-keys`, `insert-keys` and
  `git-browser-keys` become `modal`, `typing` and `git-lists`; `common` stays.
  Done in stage 2.
- **D4. Which prefixes get a variable.** `Leader`, `Window` and every titled
  prefix, including `g`, `m` and `z`.
- **D5. Irregular control defaults (open).** A default that is neither exact
  nor `Any-` may be made one of them, case by case. Stage 0a lists the cases
  for approval before stage 5.
- **D6. `keybinds.d/`.** Removed in 0.6 without a deprecation period.
- **D7. Menu title syntax.** One field: `{ menu: "Title" }`.
- **D8. Pointer regions (open).** Two actions in one region can no longer
  share a gesture. Accepted in principle; stage 0b lists the affected pairs
  for approval before stage 6.
- **D9. Diagrams.** SVG, as the existing figures are. Stage 7 adds and
  updates them in the website repository under `static/images/guide/`, each
  with alternative text in the guide. That repository is changed and published
  separately from this one.
- **D10. Tracking.** [#329](https://github.com/runyte/runyte/issues/329).
- **D11. Additive control entries.** A new key for `accept` does not remove
  the old ones; removal is explicit.
- **D12. Control tables and executors (open).** The set of control tables,
  their shared parents and the extent of executor work come from stage 0a and
  are approved before stage 5. Sequences, several actions per key and
  rebindable option keys are built in this plan, not deferred.
- **D13. Plugin commands.** Bindable from tables; the existing
  `plugins[].bindings` form is still read.
- **D14. The window key's role.** Unchanged in this plan; a table property is
  a possible follow-up.
- **D15. Guide fixes.** Stage 1 is delivered to `main` ahead of the redesign.
