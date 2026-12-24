<!-- SPDX-License-Identifier: MPL-2.0 -->
<!-- Stage 0d inventory for PLAN_KEY_TABLES.md, read at dev 03464cc3. -->
## Stage 0d: fixtures, converter and stage 2

Read at `dev` 03464cc3. Every statement is marked **(read)** when it was
checked in the source or by a read-only scan of tracked files, and
**(assumed)** when it is an inference or a proposal.

Method **(read)**: tracked files outside `vendor/` and `licenses/` were
scanned with a throwaway lexer that extracts every Rust string literal (normal
and raw), records its line, whether it lies in a test file or an inline
`#[cfg(test)]` module, and the macro or call it is an argument of. A literal
counts as *key configuration YAML* when it contains a YAML mapping key named
`keys`, `bind`, `modes`, `leader`, `window`, `rebind`, `ui`, `pointer`,
`buffer-types`, `preset` or `macros`, and is not prose. Markdown files were
scanned for fenced `yaml` blocks and for inline mentions. Counts of YAML keys
are occurrences inside literals, not lines. The `ui:`, `window:` and
`pointer:` counts include a few occurrences outside `keys` (for example
`ui:` inside `key_spelling.rs` placeholders); they are upper bounds.

### 1. Census of 0.5-format configuration in the repository

#### 1.1 Rust string literals by location (read)

| Location | Key-configuration literals | Of which change in stage 2 |
| --- | ---: | ---: |
| `src/**/tests/*.rs` (test files) | 654 | 430 |
| Inline `#[cfg(test)]` modules in `src/` | 220 | 123 |
| `tests/` (integration tests) | 124 | 119 |
| `src/` outside tests | 8 | 3 |
| `benchmarks/config_reload.rs`, `benches/config_export.rs` | 6 | 5 |
| `crates/`, `examples/` | 0 | 0 |
| **Total** | **1012** in 114 files | **680** in 83 files |

"Change in stage 2" means the literal contains `bind:`, `modes:` or one of the
three shared-table names.

#### 1.2 Rust literals by shape (read)

| Shape | All key-configuration literals | Stage 2 literals |
| --- | ---: | ---: |
| Normal string passed to a call or bound to a variable | 773 | 530 |
| `format!` template | 194 | 147 |
| Raw string `r#"…"#` | 33 | 33 (3 of them `format!`) |
| Argument of `assert_eq!`/`assert!` | 15 | (included above) |
| `concat!` | 0 | 0 |
| `serde_json::json!` | 0 | 0 |
| Built from `serde_yaml::Value` by indexing (`value["bind"]["normal"]["h"] = …`, `source["keys"]["bind"][…]`) | 57 lines, 55 of them in tests | 55 |
| Separate fixture files (see 1.6) | 4 files | 4 files |

By document form, stage 2 literals are 396 whole configurations (top level
`keys`, `modes`, `buffer-types`, `editor`), 277 bare `keys` sections (top level
`bind`, `preset`, `leader`, `ui` …, handed to a helper that stores them in
`Config.keys`), and 7 fragments that are only valid once concatenated
(`src/app/tests/prompt_continuation.rs`, the commented template in
`src/config/fragments.rs`). Of all 1012 literals, 459 are bare `keys`
sections. 295 stage 2 literals are single-line flow YAML; 12 contain a `#`
comment. 104 contain both `modes:` and `bind:` and so need a merge per table
name, 79 only `modes:`, 497 only `bind:` **(read)**.

#### 1.3 Token counts (read)

Inside Rust key-configuration literals:

| YAML key | Occurrences |
| --- | ---: |
| `bind:` | 601 |
| `modes:` | 183 |
| `keys:` | 473 |
| `preset:` | 176 |
| `ui:` (keys.ui) | 128 |
| `leader:` | 80 |
| `buffer-types:` | 52 |
| `rebind:` | 50 |
| `pointer:` (keys.pointer) | 32 |
| `macros:` | 17 |
| `window:` | 12 |
| `modal-keys` | 17 (14 as a table key) |
| `git-browser-keys` | 15 |
| `insert-keys` | 4 |

Across the 1012 literals, the shared-table names occur 33 times as table keys
and 3 times as references (`inherits`, `use-bindings`, `arg`).

Outside YAML, as exact Rust string literals **(read)**: `"bind"` 83 (28 in
production code), `"modes"` 23 (14 production), `"leader"` 16, `"window"` 13,
`"rebind"` 10, `"ui"` 11, `"pointer"` 13, `"keybinds.d"` 12 (11 test paths, 1
constant), `"modal-keys"` 4, `"git-browser-keys"` 3, `"insert-keys"` 1 (all
eight in tests).

Raw line counts with `git grep`, for comparison with the plan: `\bbind:` is on
563 lines in 76 Rust files; across all tracked files `bind:` is on 748 lines in
110 files, `keybinds.d` on 108 lines in 19 files, `modal-keys` on 117 lines in
25 files, `insert-keys` on 35 lines in 10 files, `git-browser-keys` on 78 lines
in 11 files **(read)**.

#### 1.4 Rust literals by the stage that changes them (read)

| Stage | Literals that name its members |
| --- | ---: |
| 2 (`bind`, `modes`, shared names) | 680 (627 name nothing else) |
| 4 (`leader`, `window`, `rebind`) | 118 |
| 5 (`ui`) | 128 |
| 6 (`pointer`) | 32 |
| None (only `preset`, `macros`, `buffer-types`, settings) | 123 |

If test helpers change from "a `keys` section" to "a whole configuration"
(section 2), 182 bare `keys` sections that stage 2 does not otherwise touch
also need wrapping in `keys:` **(read count; proposal assumed)**.

#### 1.5 Files with the most stage 2 literals (read)

| File | Stage 2 literals | Not mechanically rewritable |
| --- | ---: | ---: |
| `src/app/tests/key_actions.rs` | 81 | 0 |
| `tests/mode_flow.rs` | 47 | 1 |
| `src/app/tests/own_presets.rs` | 44 | 2 |
| `src/app/tests/vim_preset_mistakes.rs` | 35 | 6 |
| `src/app/tests/guide_examples.rs` | 30 | 2 (plus ~20 tests that index or edit guide text) |
| `src/app/tests/submodes.rs` | 27 | 1 |
| `tests/key_actions.rs` | 26 | 1 |
| `src/config/tests/fragments.rs` | 22 | 0 (most tests are about `keybinds.d`) |
| `src/keymap/named.rs` (tests) | 18 | 0 |
| `src/tests/scoped_bindings.rs` | 18 | 2 |
| `src/app/tests/editing.rs` | 17 | 0 |
| `src/app/tests/owner_program.rs` | 16 | 3 |
| `src/keymap/configured.rs` (tests) | 16 | 0 (plus 35 `Value` index lines) |
| `src/app/tests/git_browser_keys.rs` | 14 | 1 (plus 18 shared-name uses) |
| `src/app/tests/terminal_input.rs` | 14 | 0 |

#### 1.6 Helpers that build configurations (read)

Helpers that take a bare `keys` section and store it in `Config.keys`, with the
number of stage 2 literals passed to them where the scan could attribute it:

| Helper | Literals | Notes |
| --- | ---: | --- |
| `src/app/tests/key_actions.rs` `configured` | 79 (98 key-configuration literals in all) | `Config { keys: Some(from_str(source)) }` |
| `src/app/tests/terminal_input.rs` `terminal_app` | 7 | through `merge_keys_source` |
| `src/app/tests/editing_and_buffers.rs` `launcher_map`, `configurable_path_menu`, `configured_hover` | 4 + 3 + 5 | |
| `src/app/tests/language.rs` `configurable_completion` | 4 (8 in all) | |
| `src/app/tests/search_and_pickers.rs` `configure_picker_actions` | 4 (6 in all) | |
| `src/app/tests/git_merges.rs` `configure_merge_actions` | 3 | |
| `src/app/tests/prompt_input.rs` `configured_prompt` | 5 in all | through `merge_keys_source` |
| `src/app/tests/vim_preset_mistakes.rs` `config(modes, keys)` | 7 | two strings, one per section |
| `src/app/tests/owner_program.rs` `list`, `editor`, `configured` | 3 | build YAML by concatenation |
| `src/app/tests/prompt_continuation.rs` `with`, `editor` | 4 | structural `format!` |
| `src/app/tests/register_prefix.rs` `editor` | 1 | structural `format!` |
| `src/app/tests/surround.rs` `atomic_surround_app` | 1 | |
| `src/app/tests/media_programs.rs` `media_app` | 2 | |
| `Config::merge_keys_source` (`#[cfg(test)]`, `src/config/fragments.rs`) | 13 call sites | merges like a `keybinds.d` file |
| `configured` in `src/settings.rs`, `src/keymap/configured.rs`, `src/keymap/native_preview.rs`, `src/tests/scoped_bindings.rs`, `src/tests/ui_bindings.rs`, `src/tests/pointer_actions.rs` | – | keys sections, mostly `ui`/`pointer` |
| `crate::keymap::configured::compile(&Value, &Keymap)` | about 100 call sites pass a section with `bind:` (estimate; about 230 lines call some `compile(&…)`, many of them local helpers) | public API taking a bare `keys` section |

Helpers that take a whole configuration: `src/app/tests/guide_examples.rs`
`compile`, `app_with`; `tests/mode_flow.rs` `compile`, `accepts`, `rejects`;
`src/keymap/export.rs` `round_trip`; `serde_yaml::from_str::<Config>` at 102
call sites **(read)**.

Separate fixture files **(read)**:

| File | Content | Used by |
| --- | --- | --- |
| `tests/fixtures/keymap/vim-acceptance.yaml` | `modes`, `buffer-types`, `keys.bind`, comments | `tests/acceptance_presets.rs`, `src/app/tests/keymap_compilation.rs`, `src/keymap/flow.rs`, `benchmarks/config_reload.rs` |
| `tests/fixtures/keymap/no-select-acceptance.yaml` | same shape | `tests/acceptance_presets.rs`, `tests/mode_flow.rs`, `src/app/tests/keymap_compilation.rs` |
| `tests/fixtures/keymap/export-implicit.txt` | three rows naming `modal-keys` and `git-merge-input` | `src/keymap/export.rs` tests |
| `config.example.yaml` | commented 0.5 `keys` block (`leader`, `window`, `rebind`, `bind`) and a `keybinds.d` mention | documentation only |

`tests/fixtures/keymap/runyte.txt`, `runyte-fast.txt`, `preferred.txt` and
`platforms/*.txt` hold `BindingScope` debug output and name no table, so they
do not change **(read)**.

#### 1.7 Presets and the documented keymap (read)

| File | Lines | Comment lines | Sections | Shared names |
| --- | ---: | ---: | --- | --- |
| `resources/key-tables/presets/runyte.yaml` | 2843 | 4 | `buffer-types`, `modes`, `keys.bind`, `namespaces`, `context-actions`, `fast-pane.bind` | 17 / 7 / 10 |
| `resources/key-tables/presets/vim.yaml` | 531 | 101 | `buffer-types`, `modes`, `keys.bind` | 2 / 0 / 13, plus `git-browser-visual` 11 |
| `docs/keymaps/runyte.yaml` | 736 | 29 | `buffer-types`, `modes` (one flow line per mode), `keys.bind` | 16 / 6 / 10 |

The Runyte preset is machine-formatted (it carries a PyYAML anchor, `&id001`,
on `terminal-insert`) and has almost no comments, so a converter can rewrite it.
The Vim preset and `docs/keymaps/runyte.yaml` are shown verbatim on the website
(`<!-- file: … -->` markers in `docs/user-guide/key-binding-reference.md`), so
their comments are documentation and must survive by hand conversion.

#### 1.8 Markdown (read)

Fenced YAML blocks that hold key configuration:

| File | Blocks | Change in stage 2 | Stage 4 | Stage 5 | Stage 6 | Blocks with comments |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `docs/user-guide/key-binding-advanced.md` | 25 | 23 | 1 | 0 | 0 | 11 |
| `docs/user-guide/key-binding-basics.md` | 20 | 15 | 3 | 0 | 0 | 4 |
| `docs/user-guide/key-binding-reference.md` | 11 | 3 | 0 | 5 | 3 | 1 |
| `docs/user-guide/key-binding-syntax.md` | 7 | 6 | 2 | 1 | 1 | 3 |
| `docs/user-guide/configuration.md` | 2 | 2 | 0 | 0 | 0 | – |
| `docs/user-guide/custom-key-bindings.md` | 1 | 1 | 1 | 0 | 0 | 1 |
| `docs/user-guide/terminals.md` | 1 | 1 | 0 | 0 | 0 | 0 |
| `docs/user-guide/vim-preset.md` | 1 | 0 | 0 | 0 | 0 | 0 |
| `docs/user-guide/migrating-to-0.5.md` | 5 | 4 (historical; keep) | 0 | 0 | 0 | 2 |

So 52 blocks change in stage 2, 48 outside the historical 0.5 migration page,
about 460 lines of YAML **(read)**.

Inline mentions, whole files, excluding `context/plans/` and
`context/issues/` **(read)**:

| Area | `keys.bind` | `keys.ui` | `keys.pointer` | `keys.rebind`/`leader`/`window` | `keybinds.d` | `modal-keys` | `insert-keys` | `git-browser-keys` |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `docs/user-guide/` | 25 | 11 | 6 | 9 | 13 | 33 | 13 | 21 |
| `context/reference/` | 6 | 4 | 3 | 4 | 5 | 2 | 0 | 1 |
| `README.md`, `skills/` | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |

`context/reference/startup-performance.md` mentions `keybinds.d` and
`keys.bind` in historical measurements; they stay. `context/reference/helix-keymap-v1.md`
needs the new names in stage 7. Historical plans and issues hold 73 such lines in
11 files and are not changed **(read)**.

#### 1.9 Embedded text and messages in `src/` (read)

Production strings that name 0.5 members:

| File | What |
| --- | --- |
| `src/keymap/configured.rs` | `bind.{name}: …`, `bind rejected: …`, `keys.bind rejected; … preset restored`, `modes.{name}.motions`, `keys.defaults was removed …`, `keys.scopes was removed in 0.5; use keys.bind.<mode> …`, `rebind …`, `leader prefix rejected …`, `window prefix rejected …`, `ui.grammar-prefix/ui.key-hints rejected` (36 strings) |
| `src/keymap/actions.rs` | `bind rejected: …`, `bind.{} {key:?} rejected: …` (9), and the reference text "Use these names in `keys.bind`" (line 1495) |
| `src/keymap/named.rs` | `bind.{mode} …` (8), `bind rejected` (3), `modes.{name}: …` (2) |
| `src/keymap/mode_graph.rs` | `modes.{name}.display-name …`, `.after-each`, `.inherits`, `.use-bindings` (5) |
| `src/app/action_discovery.rs` | `:describe-mode` sources `configuration modes.{mode}.{property}`, `preset modes.…` (18), and `:describe-key` sources `Source: FILE:LINE (keys.{path})` |
| `src/command/discovery.rs` | the "copy this binding" snippet is built as `bind: {MODE: {KEY: VALUE}}` and resolved through `source_paths` starting with `bind` |
| `src/keymap/scopes.rs` | reference text "Use an action name or null in `keys.bind.<mode>` … `keys.ui`" (line 126) |
| `src/manual.rs` | `:help` configuration paragraph: "keys.rebind moves default bindings and prefixes; keys.bind assigns actions …" (line 174) |
| `src/config/fragments.rs` | `keybinds.d` constant, the commented-default template text |
| `src/app/config_write.rs` | status "… beside it in themes.d and keybinds.d" |
| `src/config/key_sources.rs`, `src/config/fragments.rs` | merge depth table naming `bind`, `ui`, `rebind`, `pointer`, `macros`, `scopes` |

`src/help.rs`, `src/tutorial.rs`, `src/about.rs` and `skills/` hold no 0.5
format outside tests **(read)**.

#### 1.10 Everything that reads or writes `keybinds.d` (read)

- `src/config/fragments.rs`: `KEYBINDS_DIRECTORY`, `PREFIXES_FILE`,
  `merge_prospective_fragments` (reads every file in name order, merges with
  `merge_keys`, records `KeySources` with `main = false`), `merge_keys_source`
  (test helper), `to_files` and `split_keys` (write one file per role plus
  `00-prefixes.yaml`, with commented built-in defaults), `key_files`.
- `src/config.rs`: re-exports, doc comments of `reload`, `read`.
- `src/settings.rs`: `persist_key_preset` patches `keys.preset` in every
  `keybinds.d` file that sets it; `write_config` writes `to_files`;
  `parse_config_at` merges fragments for validation.
- `src/keymap/actions.rs`: `default_bindings` (only caller: `to_files`).
- `src/app/config_write.rs`: status text.
- Tests touching `keybinds.d` or `to_files`: 28, in
  `src/config/tests/fragments.rs` (15), `src/settings.rs` (7),
  `src/app/tests/config_reload.rs` (2), `src/app/tests/config_write.rs` (1),
  `src/app/tests/vim_preset_mistakes.rs` (1), `tests/action_discovery.rs` (1),
  `src/keymap/actions.rs` (1), `src/tests/scoped_bindings.rs` (1).
- Docs: `docs/user-guide/configuration.md` (6), `key-binding-advanced.md` (4),
  `key-binding-syntax.md`, `key-binding-reference.md`, `vim-preset.md` (1 each),
  `config.example.yaml` (1).

The `:settings` page itself does not list `keybinds.d` **(read)**.

### 2. What a tool can rewrite, and how to convert the fixtures

#### 2.1 Mechanical and hand shapes

Measured by parsing each stage 2 literal as a standalone YAML mapping, with
`format!` holes replaced by sentinel scalars **(read; the parse used a YAML 1.1
library, so the split is an estimate)**:

| Shape | Count | Rewritable by a tool |
| --- | ---: | --- |
| Normal string, parses alone | 494 | yes |
| Raw string, parses alone | 30 | yes |
| `format!`, holes in value position | 85 | yes, with sentinel substitution |
| `format!`, a hole is a table name (`bind: {{{mode}: …}}`) | 32 | yes, with sentinel substitution |
| `format!` whose holes are YAML structure (`bind:\n{bindings}`) | ~30 | no |
| Fragments assembled by concatenation or `.replace()` | ~9 | no |
| `serde_yaml::Value` indexing in tests | 55 lines | no |
| Text edits of YAML in tests (`.replace("modes:\n", …)`, `.replacen("keys:\n", …)`, `.split("buffer-types:")`) | ~6 | no |
| Calls of `configured::compile(&keys_section, …)` whose section gains `tables` | ~100 | no (call changes to `compile_configuration`) |
| Assertions on message prefixes `bind.X`, `modes.X`, `keys.bind rejected` | ~80 lines | sed-able, reviewed by hand |

About 640 of the 680 stage 2 literals (94%) can be rewritten by a tool.

#### 2.2 Recommended approach (assumed)

Convert with **the converter itself, driven by a temporary source rewriter
written in Rust**, and make test helpers **accept the new format only**.

- **Not Python.** Python with PyYAML is on the machine, but PyYAML implements
  YAML 1.1: `y`, `n`, `on`, `off`, `yes`, `no` become booleans. Keys such as
  `y: yank` and `n: search-next` are common in these fixtures and would be
  corrupted. A second YAML implementation also disagrees with `serde_yaml` on
  quoting. It would also make the result depend on a tool the repository does
  not require.
- **Not a test-helper shim.** A helper that converts 0.5 text on the fly would
  keep the 0.5 format in the repository, test the converter instead of the
  parser, and leave every new test free to copy the old format.
- **The rewriter.** A temporary `examples/migrate_fixtures.rs` run with
  `contrib/agent cargo run --example migrate_fixtures -- FILES…`. It lexes Rust
  sources for string literals (the census lexer is about 150 lines), substitutes
  `format!` holes with sentinel scalars, parses with `serde_yaml`, calls the
  converter, re-emits in the literal's own style (one-line flow when the
  original was one line, block otherwise; a flow emitter is about 60 lines),
  re-parses the emitted text and asserts it equals the converted value, restores
  holes and `{{`/`}}`, and writes the file. Bare `keys` sections become whole
  documents (`keys: {…}` plus `tables: {…}`). Literals it cannot parse are
  listed, not touched. The example is deleted in the last stage 2 commit, as
  no test may write into the repository.
- **Helpers.** Every helper in 1.6 that stores a string in `Config.keys`
  changes to `serde_yaml::from_str::<Config>(document)`. `configured::compile`
  keeps taking a `keys` section, which after stage 2 has no `bind`; tests that
  need tables call `compile_configuration`. `merge_keys_source` goes with
  `keybinds.d`; its 13 callers use whole documents.

**Residue of hand edits (assumed from the counts above):** about 40 literals,
about 55 `Value`-indexing lines, about 6 text manipulations, about 20 helper
signatures, about 100 call sites of `configured::compile`, about 80 message
assertions, the guide YAML blocks (48, 28 of them with comments), the Vim preset
(101 comment lines), `docs/keymaps/runyte.yaml` (29 comment lines), the two
acceptance fixtures (comments), and `config.example.yaml`. The Runyte preset goes
through the converter, and its four comments are restored by hand.

### 3. How the guide is tested, and what fails when the format changes

Tests that read documentation **(read)**:

| Test | Reads | Fails in stage 2 because | Regenerated by |
| --- | --- | --- | --- |
| `src/app/tests/guide_examples.rs` (31 tests) | `custom-key-bindings.md`, `key-binding-basics.md`, `-syntax.md`, `-advanced.md`, `-reference.md`, `docs/keymaps/runyte.yaml` | see below | hand |
| `src/keymap/mode_schema.rs` `guide_contains_the_generated_mode_schema` | table between `<!-- mode-schema:start -->` and `end` in `key-binding-reference.md` | only if `PROPERTIES` changes (a `bind` row, or "declared mode name" becoming "table") | copy `reference()` output by hand |
| `tests/action_discovery.rs` `generated_guide_contracts_match_the_shared_renderer` | block between `<!-- action-reference:start -->` and `end` in `actions-reference.md` | the text "Use these names in `keys.bind`" (`src/keymap/actions.rs`) and "`keys.bind.<mode>`" (`src/keymap/scopes.rs`) change; a new colon command `config-migrate` adds a row if colon commands are listed | copy `discovery::guide_reference()` output by hand |
| `tests/action_family_names.rs` | `migrating-to-0.5.md`, a completed plan | not by format; two bare `keys` literals need conversion | – |
| `src/keymap.rs` tests on the Editing and Insert tables | guide tables | no | – |
| `src/keymap/export.rs` test using `tests/fixtures/keymap/export-implicit.txt` | the fixture | D3 renames `modal-keys` | hand |
| `build.rs` | embeds the whole guide as `:help` manual | no test; the manual shows whatever the guide says | – |

There is no bless or regenerate switch anywhere in the repository; generated
blocks are kept equal by copying test output **(read)**.

`src/app/tests/guide_examples.rs` in detail **(read)**:

- `chapter_configurations_load_and_the_error_examples_fail` compiles every block
  whose first line starts with `keys:`, `modes:` or `buffer-types:` and expects
  no errors. Once old members are reported every unconverted block fails; a
  converted block starting with `tables:` would be silently skipped unless
  `is_configuration` learns `tables:` (and later `pointer:`).
- Inline 0.5 strings: `the_three_visual_modes_share_the_keys_of_visual`,
  `the_syntax_page_names_what_a_binding_can_be` (including the list of wrong
  configurations with `modes: {normal: {inherit: common}}`),
  `the_configured_macros_press_their_keys`,
  `the_special_prefixes_have_the_limits_the_text_names` (also names
  `insert-keys`), `a_mistake_in_after_each_turns_off_the_keys_the_text_names`
  (text edits on `"modes:\n"` and assertions on `modes.normal rejected: `,
  `modes.pending rejected: `), `the_complete_examples_do_what_their_comments_say`,
  `a_binding_and_null_hide_what_the_table_says`.
- Index the 0.5 structure: `the_readable_runyte_keymap_matches_the_preset_and_loads`
  (compares `buffer-types` and `modes` sections and `keys.bind` per mode, with a
  `fixed` list naming `modal-keys`), `the_vim_excerpts_match_the_preset`
  (`excerpt["keys"]["bind"]`, `preset["modes"]`).
- Edit block text: `the_git_list_example_does_what_the_text_says`
  (`replacen("keys:\n", …)` would silently do nothing on a block without
  `keys:`), `ctrl_w_replaces_the_window_menu_in_insert_only`,
  `the_short_form_of_a_buffer_type_sets_all_four_roles`,
  `the_syntax_outline_loads_with_its_capitals_replaced` (rebuilds the outline of
  "The whole structure", with `rebind` and `use-bindings → insert-keys` special
  cases).
- Name shared tables: `the_vim_modes_have_the_roles_and_parents_the_diagram_shows`
  (`vim-nav modal-keys common`, `insert-keys common`),
  `the_inheritance_table_matches_both_presets` and
  `the_vim_lookup_table_matches_the_preset` (names come from guide tables and
  the presets, so both change together).
- Stage 4 only: `rebind_moves_the_short_keys_the_table_lists_and_no_others`, the
  `leader`/`window`/`rebind` lines of `the_special_prefixes_…`.

About 20 of the 31 tests need source edits in stage 2, and every block they
read must be converted in the same commit **(read)**.

### 4. Parsing entry points and the smallest change to `tables`

#### 4.1 Where the sections are read today (read)

- `src/config.rs`: `Config.keys`, `Config.modes`, `Config.buffer_types` are raw
  `Option<serde_yaml::Value>`; no `Config` struct denies unknown fields, so an
  unknown top-level member such as `tables` is silently ignored today.
  `Config::read` parses the file, `key_sources.merge(source, path, main=true)`,
  then `merge_fragments`, then built-in defaults.
- `src/config/fragments.rs`: `merge_prospective_fragments` reads `themes.d`,
  `keybinds.d` (merged into `keys` by `merge_keys`: `bind`/`ui` two levels,
  `rebind`/`pointer`/`macros` one level, `scopes` three, anything else
  replaced), `macros.d`, then `load_preset` reads only the `presets.d` file
  `keys.preset` names into `PresetFile { name, file, source, document,
  key_sources }`.
- `src/config/key_sources.rs`: `KeySources` maps a path to `{file, line}`.
  For the main file it records `keys.*` paths without the `keys` prefix (depth
  by member as above) and `["modes", MODE, PROPERTY]`; line numbers come from
  `crate::syntax::yaml_mapping_locations`. Consumers: `:describe-key`
  (`src/app/action_discovery.rs`, printed as `keys.{path}`), mode property
  provenance (`src/keymap/named.rs`), the keymap cache key `KeymapConfiguration`
  (`src/app.rs`, paths starting with `modes`), macro authoring.
- `src/keymap/configured.rs`: `compile_configuration*` → `compile_selected`.
  `selection_errors` checks the preset; with a preset file, `compile_preset`
  compiles `presets::alone` (the file's `keys`, `modes`, `buffer-types` plus the
  person's macros) over its base, `presets::combined` turns what was kept into an
  `Overlay` document `{modes, buffer-types, keys: {preset, bind}}`, and the
  person's configuration compiles over it. `compile_layers` → `settle` →
  `Candidate::compile` → `presets::layer` (modes and buffer types merged two
  levels deep, `bind` tables replaced per mode and re-layered by
  `named::apply`) → `named::configure_graph(modes, bind, sources)` →
  `compile_checked(keys section)` → `parse_section`. Fallbacks blame
  `Modes` (drops `modes` and `buffer-types`), `Bind` (drops `keys.bind`) or
  `Keys` (drops `keys`). `may_run_flow` and `src/app.rs` decide whether to
  compile from `keys.get("bind")`, `modes.is_some()`, `buffer_types.is_some()`.
- `src/keymap/presets.rs`: the embedded Runyte preset is a serde struct
  `Preset { keys: Tables { bind }, modes, buffer_types, namespaces,
  context_actions, fast_pane: Tables }` with `deny_unknown_fields`; the table
  name becomes `Binding::binding_mode`. The Vim preset is a `Value` document
  (`VIM_OVERLAY`) layered like a preset file.
- `src/keymap/mode_graph.rs`: `Properties` has `deny_unknown_fields`, so a
  `bind` member must be removed before mode properties are parsed.
- Removed members today: `keys.defaults` is accepted by `parse_section`,
  reported as "keys.defaults was removed and is ignored; use keys.preset: null
  to start without a preset" and otherwise ignored (test
  `the_removed_defaults_switch_is_reported_and_changes_nothing_else` in
  `src/keymap/configured.rs`); `keys.scopes` is reported after compilation as
  "keys.scopes was removed in 0.5; use keys.bind.<mode> and buffer-types role
  maps" (test in `src/tests/scoped_bindings.rs`, line 103). Any other unknown
  `keys` member rejects the whole section.

#### 4.2 Smallest change (assumed)

Keep the compiler's internal shape (`modes` plus `keys.bind`) and convert at the
boundary:

1. `Config` gains `tables: Option<Value>` (serialized) and keeps the raw 0.5
   `modes` only for reporting (`#[serde(rename = "modes",
   skip_serializing)]`). `Config.keys` holds only what the person wrote.
2. One function, for example `keymap::tables::split(&Value) -> (modes, bind,
   errors)`, splits each `tables.NAME` into its properties and its `bind`. It
   emits a `modes` entry when the table has a member other than `bind` or has
   no `bind` at all (so `tables: {foo: {}}` still declares `foo`), a `bind`
   entry when it has `bind`, and returns `None` for either side when empty, so
   `has_modes`, `may_run_flow` and the fallback order keep their meaning.
3. It is called at three places: `compile_selected` on a clone of the person's
   configuration (after the removed members are reported, so the person's own
   `keys.bind` is dropped, not merged), `PresetFile::read` and
   `VIM_OVERLAY` (both documents become internal shape once; `PresetFile.source`
   stays the file text for `:write-config`). `presets::combined`,
   `presets::layer` and everything below stay as they are.
4. The embedded preset struct reads `tables: Ordered<TableDef>`, where a small
   visitor sends `bind` to `Ordered<BindingDef>` and the other members to
   `mode_graph::Properties`. `serde(flatten)` cannot be used with
   `deny_unknown_fields`. Going through `Value` would add a pass over about 2000
   bindings at startup.
5. `KeySources::merge` records `tables.NAME.bind.KEY` under the internal path
   `["bind", NAME, KEY]` and `tables.NAME.PROPERTY` under `["modes", NAME,
   PROPERTY]`, with the line of the new path. One function renders an internal
   path for people: `["bind", t, k]` → `tables.t.bind.k`, `["modes", t, p]` →
   `tables.t.p`, other → `keys.…`. It is used by `:describe-key`, the 18
   `:describe-mode` strings and the copy snippet in `src/command/discovery.rs`,
   which must emit `tables: {MODE: {bind: {KEY: VALUE}}}`.
6. Messages: the about 45 production format strings that start `bind.`,
   `bind rejected`, `modes.` or say `keys.bind` change to `tables.NAME.bind …`,
   `tables.NAME.PROPERTY …`, `tables rejected …`; the `left_out` names of the
   fallbacks become, for example, `bindings in tables` and stay `mode graph`.
   About 80 test assertions change with them.
7. Reporting: `parse_section` keeps `bind` as an accepted member and reports
   "keys.bind was removed in 0.6 and is ignored; use tables.NAME.bind
   (:config-migrate converts a 0.5 configuration)"; the captured `modes`
   reports "modes was removed in 0.6 and is ignored; use tables.NAME"; a
   `presets.d` file's `selection_errors` accepts `keys`, `tables`,
   `buffer-types` and reports `modes`; a `keybinds.d` directory with YAML files
   reports "keybinds.d is no longer read in 0.6; move its keys into config.yaml
   or a preset in presets.d (:config-migrate converts them)". A table or
   `inherits` naming `modal-keys`, `insert-keys` or `git-browser-keys` reports
   the new name. Each goes to the `Key bindings` notification through the
   existing error list. Tests follow the `keys.defaults` one.
8. `may_run_flow`, the compile condition in `src/app.rs` (`keys`, `modes`,
   `buffer_types`), `KeymapConfiguration` (cache key) and the `write_config`
   validation condition (`prospective.keys.is_some()`) also look at `tables`.

### 5. `:write-config`, `:keymap-export` and `keybinds.d`

#### 5.1 Today (read)

- `:write-config` (`src/app/config_write.rs` → `settings::write_config` →
  `Config::to_files`) writes the configuration file without `keys`, one file per
  custom theme in `themes.d`, a copy of the `presets.d` preset unless it is
  already in place, `keybinds.d/00-prefixes.yaml` with every `keys` member
  except the four role tables, and `keybinds.d/{normal,select,insert,replace}.yaml`
  with the person's table followed by the built-in defaults of that role as
  comments (from `actions::default_bindings`). It validates the generated files
  together with retained fragments, both fast-pane variants, before writing.
- `:keymap-export` (`src/keymap/export.rs::yaml`) writes a header, then
  `modes` (every graph mode, with its definitions), `buffer-types`, and `keys`
  with `preset: null` when the defaults are off, `macros`, `leader`, `window`,
  `bind` (every mode, empty ones included, tombstones for moved preset keys),
  `ui` and `pointer`. Its tests load the export back and compare dispatch.

#### 5.2 After stage 2 (assumed)

- `:keymap-export` writes `tables` (one entry per graph mode: its properties,
  then `bind` when it has entries), `buffer-types`, and `keys` with `preset`,
  `macros`, `leader`, `window`, `ui`, `pointer` until stages 4 to 6 move them.
- `:write-config` writes `keys`, `tables` and `buffer-types` inside the
  configuration file (`Config::to_yaml` with the new field), plus `themes.d`
  and `presets.d` as today, and nothing in `keybinds.d`. A `keybinds.d` left on
  disk is not touched and is reported at load. The status text drops
  "keybinds.d".
- **Commented built-in defaults: drop them** (decision below). Reasons: they
  would add several hundred comment lines to the main file; uncommenting a
  second `tables:` header next to an existing one makes the file fail to parse
  (duplicate mapping key), which stops the whole configuration, not only keys;
  the same list exists as `docs/keymaps/runyte.yaml`, `:keymap-export`,
  `Space ?` and `:describe-key`. A two-line comment pointing to those is enough.
  `actions::default_bindings`, `fragments::BIND_MODES` and `split_keys` then
  have no caller.
- `settings::persist_key_preset` patches only the main file;
  `merge_prospective_fragments` keeps `themes.d`, `macros.d` and `presets.d`;
  `KeySources::merge(main = false)` goes; `merge_keys` stays, since
  `presets::layer` uses it.
- Tests: of the 28 in 1.10, about 12 are about `keybinds.d` itself and go, about
  16 are rewritten to inline output.

### 6. The converter

#### 6.1 Design (assumed)

- **Module.** `src/keymap/migrate.rs`: pure, values in and values out, no file
  access, usable from `:config-migrate`, from tests and from the temporary
  fixture rewriter. `src/app/config_migrate.rs` reads files and writes the
  result.
- **Input.** `Legacy { config: Value, keybinds: Vec<(file_name, Value)>,
  presets: Vec<(name, Value)> }`. The whole configuration document is taken as a
  `Value`, not a `Config`, so settings the converter does not know pass through
  unchanged and in order (serializing `Config` would write every default).
- **Output.** `Converted { config: Value, presets: Vec<(name, Value)>, notes:
  Vec<Note> }`, with a `Note { path, kind: Converted | Dropped | Review, text }`.
  Unparsable YAML in the main file is an error and nothing is written.
- **Rules in stage 2.** Merge `keybinds.d` into `keys` in file-name order with
  `merge_keys`, and their `macros` with the 0.5 conflict rule (a conflicting
  name is noted and dropped, as 0.5 rejected it). Move `modes.NAME.*` and
  `keys.bind.NAME` into `tables.NAME`: names in `modes` order, then bind-only
  names, properties first and `bind` last. Rename the three shared tables as
  table keys and wherever a table is named: `inherits`, `use-bindings`,
  `buffer-types` role values, `mode-enter` `arg` (including `temporary`), `if:
  {mode: …}` conditions, `after-each` programs. Convert each `presets.d` file the
  same way. Drop `keys.defaults` and `keys.scopes` with a note. Pass `leader`,
  `window`, `rebind`, `ui` and `pointer` through until their stages add rules.
  New-format input passes through unchanged, so the converter is idempotent.
- **Cannot convert.** A table of the person's own named `modal`, `typing` or
  `git-lists` (later: a control table name) is renamed with a suffix and its
  references rewritten, with a note. A table that is not a mapping is copied
  with a note; the 0.6 parser reports it. Comments are lost, and the header of
  the written file says so.
- **`rebind` skeleton.** The function takes a `&dyn PresetView` with
  `variable_defaults()` and `bindings_under(prefix) -> [(table, sequence,
  value)]`. Stage 2 passes an empty view; stage 4 implements it over the new
  preset, so a rule whose left side is a variable's default becomes an
  override, and any other rule becomes `null` plus one binding per affected key.
- **`:config-migrate`.** Reads the configuration the editor loaded (or a path),
  its `keybinds.d` and `presets.d`, and writes the result to a new directory
  beside it, for example `migrated-0.6/config.yaml` and
  `migrated-0.6/presets.d/NAME.yaml`, with `write_new_fragment` (never
  replaces). Writing `NAME.migrated.yaml` into `presets.d` would itself become
  a selectable preset. The notes open in a read-only buffer. It is a new colon
  command: `src/command.rs`, `src/command/descriptor.rs`,
  `src/command/descriptor/classification.rs`, `src/app/input.rs`, the command
  inventory count in `src/key_hints.rs` (563), `docs/user-guide/commands.md`.

#### 6.2 Testing, and where the 0.5 reference comes from (assumed)

Recommended: **recorded fixtures**, captured once before stage 2 changes
anything. Keeping the 0.5 resolver in the test tree is not recommended:
`rebind`, the leader and window rollback, `keys.ui`'s `legacy_action` and the
pointer masks are about 2000 lines that stages 4 to 6 delete or rework, and they
would have to keep compiling against a `Keymap` that stages 5 and 6 change.
Recording has precedent: `tests/fixtures/keymap/runyte.txt` is a frozen
baseline (read).

- A corpus under `tests/fixtures/migrate/`: one directory per case with a 0.5
  `config.yaml` and optional `keybinds.d/` and `presets.d/`, covering every
  construct (bind forms, modes, buffer types, a preset file, `keybinds.d`
  merging and macro conflicts, each kind of `rebind` rule, `leader`, `window`,
  `ui`, `pointer`, `preset: null`), plus the 0.5 guide examples and
  `docs/keymaps/runyte.yaml`.
- Beside each, `effective-0.5.txt`: a canonical dump of the **difference** the
  configuration makes to the effective keymap of its preset (per mode: the
  resolved sequences with program and description that were added, changed or
  removed; mode properties and buffer-type roles that differ; `ui` owner,
  stroke and action triples that differ over the full grid; pointer masks that
  differ), and the errors. A difference stays stable when unrelated preset keys
  change during the cycle; a full dump would not.
- The dump function lives in the test support code from the start and keeps one
  output format. The recorder is a temporary example that prints the dumps; it
  is run at the commit before stage 2, and its output is committed with that
  commit hash in each header.
- Converter tests: unit tests per rule; idempotence; for every corpus case,
  dump of the 0.6 compilation of the converted configuration equals the recorded
  dump, with the D3 names mapped. In stage 2, before anything is removed, the
  same comparison can also run live against the internal shape.

### 7. Stage 2 in sub-steps (assumed)

Each sub-step leaves the tree compiling and its tests passing. A transitional
"dual read" (both `tables` and the 0.5 members accepted) exists only on `dev`
between 2e and 2h, so fixtures can be converted in parallel batches.

| Step | Content | Depends on | Owns |
| --- | --- | --- | --- |
| 2a | Corpus, dump function and recorded `effective-0.5.txt` (test-only) | – | `tests/fixtures/migrate/`, test support |
| 2b | Remove `keybinds.d`; `:write-config` writes keys inline, without commented defaults; report a `keybinds.d` directory; simplify `persist_key_preset` | 2a recorded | `src/config/fragments.rs`, `src/config.rs`, `src/config/key_sources.rs`, `src/settings.rs`, `src/app/config_write.rs`, `src/keymap/actions.rs` (`default_bindings`), their tests, `configuration.md`, `config.example.yaml` |
| 2c | D3 renames in the 0.5 format: presets, documented keymap, guide, `helix-keymap-v1.md`, tests, `export-implicit.txt` | 2a recorded | both presets, `docs/keymaps/runyte.yaml`, guide chapters, ~15 test files |
| 2d | Converter library with unit tests | – (can run beside 2b and 2c) | `src/keymap/migrate.rs` |
| 2e | Parse `tables` beside the 0.5 members; split at the boundary; preset struct and preset files read `tables`; sources and messages; `:keymap-export` writes `tables`; copy snippet | 2b | `src/keymap/configured.rs`, `presets.rs`, `named.rs`, `actions.rs`, `mode_graph.rs`, `export.rs`, `src/config/key_sources.rs`, `src/app/action_discovery.rs`, `src/command/discovery.rs`, `src/app.rs`, about 80 test assertions |
| 2f | Convert Rust fixtures with the temporary rewriter, then the hand residue; helpers take whole documents | 2d, 2e | test files; splittable into 3 or 4 disjoint batches in parallel slots |
| 2g | Presets in `tables` (Runyte by converter, Vim by hand), `docs/keymaps/runyte.yaml` by hand, the two acceptance fixtures, the 48 guide blocks, `guide_examples.rs`, regenerated mode-schema and action-reference blocks, benchmarks and benches | 2e, stage 1 merged | presets, docs, `guide_examples.rs`, `tests/fixtures/keymap/` |
| 2h | Remove the dual read; report `keys.bind`, `modes`, old shared names; delete the temporary rewriter; equivalence test over the corpus | 2f, 2g | `configured.rs`, `src/config.rs`, `presets.rs` |
| 2i | `:config-migrate` | 2d, 2b | command registry and descriptors, `src/app/config_migrate.rs`, `src/key_hints.rs` count, `commands.md` |

Must land together: within 2e, the message-prefix change and its test
assertions; within 2g, each guide block and the `guide_examples.rs` test that
reads it, and the preset conversion and the excerpt tests; 2c as one commit
(a partial rename leaves `inherits` naming missing tables).

What can start in parallel (assumed):

- Stage 5 executor work (sequences, several actions and rebindable option keys
  inside controls, `src/keymap/ui.rs` and `src/app/` executors) does not depend
  on the format and can start once D12 is approved; its parser part needs 2e.
- Stage 6 (`pointer` top-level section over the existing masks) needs only 2b
  for the `Config` field and loader; it meets stage 2 in `configured.rs` and
  `export.rs` and merges after 2h.
- Stage 3 (menu titles) needs 2e and the presets in `tables` (2g).
- Stage 4 (variables) needs 2g and 2h, and the converter (2d) for its rules.
- Stage 6b (plugin commands in tables) needs 2e.
- Converter rules for stages 4 to 6 extend `src/keymap/migrate.rs` after 2d.

### 8. The renames (D3)

Where the three names appear outside YAML fixtures **(read)**:

| Place | `modal-keys` | `insert-keys` | `git-browser-keys` |
| --- | ---: | ---: | ---: |
| `resources/key-tables/presets/runyte.yaml` | 17 | 7 | 10 |
| `resources/key-tables/presets/vim.yaml` | 2 | 0 | 13 (and `git-browser-visual` 11) |
| `docs/keymaps/runyte.yaml` | 16 | 6 | 10 |
| `docs/user-guide/key-binding-syntax.md` | 14 | 5 | 8 |
| `docs/user-guide/key-binding-reference.md` | 10 | 3 | 4 |
| `docs/user-guide/key-binding-basics.md` | 2 | 3 | 5 |
| `docs/user-guide/key-binding-advanced.md` | 2 | 0 | 1 |
| `docs/user-guide/git.md` | 0 | 0 | 1 |
| `docs/user-guide/migrating-to-0.5.md` (historical) | 3 | 0 | 0 |
| `context/reference/helix-keymap-v1.md` | 2 | 0 | 1 |
| Rust comments, `src/keymap/actions.rs` | 3 | 0 | 0 |
| Rust tests (strings and literals) | 40 | 7 | 24 |
| `tests/fixtures/keymap/export-implicit.txt` | 1 | 0 | 0 |
| Test module name `src/app/tests/git_browser_keys.rs` | – | – | optional rename |

No production Rust code depends on the names; they exist only in preset data,
documents and tests. `modal`, `typing` and `git-lists` are valid mode names and
collide with nothing in either preset or in the code **(read)**.

On-disk state **(read)**: `src/workspace_state.rs` stores no mode or table
name; the snapshots and protocol carry the current binding mode name only at
run time, between a host and a client of the same build; verified keymap
markers store SHA-256 hashes of the build identity and `Config::to_yaml`, so a
new build invalidates them anyway; the plugin contract names no shared table.
A file written by `:keymap-export` is an ordinary 0.5 configuration and is
converted by `:config-migrate` like any other. Nothing on disk needs handling
beyond the converter.

### 9. What the plan underestimates or gets wrong

- **Stage 2 ownership.** The plan lists six files. Stage 2 also changes
  `src/config.rs`, `src/config/key_sources.rs`, `src/keymap/named.rs`,
  `actions.rs`, `mode_graph.rs`, `scopes.rs`, `src/app/action_discovery.rs`,
  `src/command/discovery.rs`, `src/app.rs`, `src/settings.rs`, `src/manual.rs`,
  the command registry for `:config-migrate` (with the inventory count in
  `src/key_hints.rs`, an `AGENTS.md` collision point), five guide chapters,
  `guide_examples.rs`, two generated documentation blocks, and tests in more
  than 100 files **(read)**.
- **The converter does not convert fixtures by itself.** It works on YAML
  values; Rust sources need a rewriter around it, and about 6% of stage 2
  literals, the `Value` indexing, the helper contracts and the message
  assertions are hand work **(read counts)**.
- **Comments.** "Comments are not carried over" is fine for people's files, but
  the Vim preset, `docs/keymaps/runyte.yaml` and 28 guide blocks carry comments
  that are documentation (the website shows the two files verbatim), so they
  are converted by hand **(read)**.
- **The guide in stage 2.** The guide's YAML is executed by tests, so stage 2
  must convert the 48 blocks and about 20 tests, leaving the prose stale until
  stage 7, on `dev` only. Stage 1 edits the same chapters and must be merged
  into `dev` before 2g **(read)**.
- **Recording must come first.** The plan builds the converter first; the 0.5
  reference results must be recorded even earlier, before `keybinds.d` is
  removed and before the D3 renames **(assumed)**.
- **Sources and copy snippets.** `:describe-key`, `:describe-mode` and the
  binding copy snippet print 0.5 paths and YAML; the plan does not mention them
  **(read)**.
- **`git-browser-visual`.** The Vim preset's companion table to
  `git-browser-keys` is not covered by D3 **(read)**.
- **Plan figures.** "About 90 Rust files hold some 660 `bind:` lines" is close:
  563 lines in 76 Rust files, 601 YAML `bind` keys in 1012 key-configuration
  literals in 114 files, and 680 literals in 83 files that stage 2 must change
  **(read)**.
- **Honest size of stage 2 (assumed).** Production code: about 1500 to 2500
  changed lines (split and preset struct about 300, sources about 100, about
  45 message sites, export about 80, `keybinds.d` and `:write-config` minus
  about 400 plus about 100, converter with tests about 1000, `:config-migrate`
  about 200). Tests and fixtures: about 860 literals (680 plus 182 wrapped),
  about 100 call sites, about 55 `Value` lines, about 80 assertions, about 20
  guide tests. Data and docs: about 4100 preset and keymap lines rewritten and
  about 460 lines of guide YAML. It is the largest stage, about nine sub-steps,
  with 2f split over three or four parallel slots.

### 10. Decisions for the maintainer

1. Commented built-in defaults from `:write-config`: drop them, and write a
   two-line pointer instead (recommended), or keep them as a comment block at
   the end of the configuration file.
2. Where `:config-migrate` writes: a new directory beside the configuration
   (recommended: `migrated-0.6/`), or `NAME.migrated.yaml` files.
3. Rename `git-browser-visual` (Vim preset) to `git-lists-visual` with D3.
4. Test helpers accept the new format only (recommended), not a converting
   shim.
5. The 0.5 reference: recorded fixtures of the difference to the preset
   (recommended), not the 0.5 resolver kept in the test tree.
6. A temporary dual read on `dev` between 2e and 2h, so fixtures convert in
   parallel batches (recommended), or one large switch commit.
7. Message wording for the fallbacks: `mode graph` and `bindings in tables` in
   place of `mode graph` and `keys.bind`.
8. Whether the mode-schema table gains a `bind` row in stage 2 or the wording
   waits for stage 7.
