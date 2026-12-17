<!-- SPDX-License-Identifier: MPL-2.0 -->
# Stage 0c inventory: key variables, menu titles, aliases, and what depends on `leader`, `window` and `rebind`

Read at `dev` 03464cc3. Each claim is marked **[code]** when it was verified by
reading the source, **[test]** when a test in the tree asserts it, and
**[assumed]** when it was inferred without confirmation. Nothing was built or
run.

## 1. Prefixes in the presets

### 1.1 How titles are stored and looked up today

- The Runyte preset's `namespaces:` section has 28 entries, each with `scope`,
  `modes`, `key`, `description` and an optional `capability`
  (`resources/key-tables/presets/runyte.yaml`, parsed by `presets::compile_for_platform`
  in `src/keymap/presets.rs` into `BindingNamespace`, `src/keymap.rs`). **[code]**
- Every entry has `scope: global`. Modes are `[normal, select]` for 27 entries
  and `[insert, replace]` for the second `Ctrl-w`. **[code]**
- The Vim preset has no `namespaces:` section. It is configuration-shaped
  (`Overlay`, applied through `named::apply`) and may contain only `keys`,
  `modes` and `buffer-types`; its prefixes take the Runyte titles whose mode
  and scope match. **[code]**
- `BindingNamespace.description` is `&'static str`; `modes` is
  `&'static [Mode]`. **[code]**
- Lookup: `Keymap::namespaces_for_scope(mode, scope)` (`src/keymap.rs`) yields
  namespaces active in the editor `Mode`, global (except in merge-review scopes)
  or of the active scope, that are a `Lookup::Prefix` in that context
  (`has_prefix_in`, which reads the role's named mode). Readers: **[code]**
  - `KeyHintState::build_rows_in` (`src/key_hints.rs`): one namespace row per
    declared child prefix, shown only when something under it is admitted in
    the scope; `KeyHintRow::from_namespace` carries the description and the
    `capability`.
  - Untitled prefixes are folded by `fold_undeclared_prefixes` and labelled by
    `fold_label` (`src/key_hints.rs`): "`<shared command stem>` commands", or
    "`N` commands".
  - `Keymap::entry_points` (`src/keymap.rs`) gives a first key without a
    description of its own the namespace's title; `src/help.rs` lists entry
    points in each help page.
  - `src/keymap/validate.rs`: `NamespaceDuplicate`, `NamespaceUnreachable`,
    `NamespaceExecutable`; and the Insert/Replace hint-scroll reservation, which
    treats every single-key namespace declared for Insert/Replace as observed by
    hints.
  - `src/key_spelling.rs` `prefix_spelling`: a `{prefix:…}` marker must name a
    default namespace and renders its effective spelling.
  - `src/keymap/actions.rs` `name_scoped_prefixes` (only under
    `keys.preset: null`): copies a namespace into the scopes whose own keys
    still continue it.
- `capability` (GitProject, LspDocument, Syntax) is set on `Space g`, `Space l`,
  `Space l g`, `Space x`, `Space x [`, `Space x ]`. Key hints use it to mark
  the menu unavailable while keeping it navigable. **[code]**

### 1.2 How `scope`/`modes` map onto tables

`presets::bindings` derives each table's `(scope, modes)` from the mode graph:
a table owned by one buffer type's role gets that scope, a shared one gets
`Global`, and the modes are those whose role chain reaches it. **[code]** By the
same rule:

| Namespace modes | Table that holds the `menu` entry (0.5 name, D3 name) | Tables reached |
| --- | --- | --- |
| `[normal, select]`, global | `modal-keys` (`modal`) | `normal`, `select` and every modal buffer-type table; not the merge-review tables, which inherit `common` and are excluded from global namespaces anyway |
| `[insert, replace]`, global | `insert-keys` (`typing`) | `insert`, `replace`, `terminal-insert`, `terminal-replace` |

So `{ menu: … }` on a key in a table declares a namespace with that table's
derived `(scope, modes)`, and the two `Ctrl-w` titles become two entries in two
tables. `presets::modes` accepts only `[normal, select]`, `[insert, replace]`
or one mode, so a menu in `common` (four modes) would need that function
widened. **[code]**

### 1.3 Runyte preset: every prefix, per table

Counts are bindings whose sequence starts with the prefix, nested ones
included (from `keys.bind`; the `fast-pane` overlay adds no prefixes). **[code]**

| Table | Prefix | Title | Bindings |
| --- | --- | --- | ---: |
| modal-keys | `Space` | Application commands | 124 |
| modal-keys | `Space b` | Buffers | 4 |
| modal-keys | `Space c` | Clipboard | 3 |
| modal-keys | `Space d` | Directory tree | 2 |
| modal-keys | `Space g` | Git (GitProject) | 12 |
| modal-keys | `Space h` | Help | 3 |
| modal-keys | `Space l` | Language (LSP) (LspDocument) | 15 |
| modal-keys | `Space l g` | Language navigation (LspDocument) | 5 |
| modal-keys | `Space m` | Macros | 5 |
| modal-keys | `Space o` | Configuration | 3 |
| modal-keys | `Space p` | Text layout and whitespace | 6 |
| modal-keys | `Space s` | Selections | 8 |
| modal-keys | `Space t` | Terminals | 9 |
| modal-keys | `Space /` | Look past this buffer | 5 |
| modal-keys | `Space w` | Windows | 17 |
| modal-keys | `Space x` | Syntax (Tree-sitter) (Syntax) | 16 |
| modal-keys | `Space x [` | Previous syntax object (Syntax) | 3 |
| modal-keys | `Space x ]` | Next syntax object (Syntax) | 3 |
| modal-keys | `Ctrl-w` | Pane commands | 27 |
| modal-keys | `g` | Goto | 15 |
| modal-keys | `m` | Match | 40 |
| modal-keys | `m i` | Select inside | 18 |
| modal-keys | `m a` | Select around | 18 |
| modal-keys | `z` | View alignment | 15 |
| modal-keys | `Z` | View alignment, staying open | 15 |
| insert-keys | `Ctrl-w` | Move between panes | 17 |
| media | `z` | (View alignment, inherited) | 4 (`z f`, `z 1`, `z h`, `z l`) |
| directory-tree | `g` | (Goto, inherited) | 6 (`g g`, `g e`, `g w`, `g t`, `g c`, `g b`) |
| directory-tree | `Space` | (Application commands, inherited) | 1 (`Space r`) |
| terminal | `Space`, `Space c` | (inherited) | 2 (`Space c p`, `Space c P`) |
| terminal-insert | `Ctrl-w` | (Move between panes, inherited) | 7 |
| terminal-replace | `Ctrl-w` | (same YAML anchor as terminal-insert) | 7 |

Notes. **[code]**

- No Git buffer table has a multi-key binding: `git-status` binds only
  `Enter`. The single letters of the Git buffers (`d`, `s`, `u`, …) are
  `context-actions` mnemonics, local to the open action menu, never dispatched
  and never rewritten by `rebind`. There is no scoped Git prefix to name.
- `directory-tree` binds `m` (`directory-tree-move`) as a single key, which
  shadows the `m` menu there.
- `Space Space` (`session-list`) is the only preset sequence with `Space` in a
  non-first position.

### 1.4 Vim preset: every prefix, per table

None has a title of its own. **[code]** Titles come from the Runyte namespaces
by mode and scope: `g` shows "Goto", `z` "View alignment", `Z` "View alignment,
staying open" in Normal and Select; `i`/`a` in `op-objects` are untitled and
fold as "select commands" **[assumed from `fold_label`]**. For prefixes typed
in operator-pending submodes the title lookup goes through the role's mode
(`has_prefix_in`), so what is shown there is **[assumed]**.

| Table | Prefix | Bindings |
| --- | --- | ---: |
| op-motions | `g` | 3 (`g e`, `g E`, `g g`) |
| op-objects | `i` | 17 |
| op-objects | `a` | 17 |
| vim-nav | `z` | 3 (`z z`, `z t`, `z b`), on top of Runyte's `z` |
| vim-normal | `Z` | 2 (`Z Z`, `Z Q`), on top of Runyte's sticky `Z` |
| vim-normal | `g` | 7 (`g ~`, `g u`, `g U`, `g v`, `g i`, `g d`, `g r`) |
| visual | `g` | 2 (`g Ctrl-a`, `g Ctrl-x`) |
| operator-pending | `g` | 1 (`g g`) |
| lowercase-pending, uppercase-pending, case-pending | `g` | 1 each |
| directory-tree | `g` | 1 (`g ~: null`) |

`vim.yaml` `insert` binds `Ctrl-w: delete-word-backward`, a leaf that replaces
the inherited window menu in text Insert mode. **[code]**

## 2. Proposed variables

### 2.1 Naming rule and the key names it must avoid

A name starts with an upper-case letter and has letters and digits only. It may
not equal anything `KeyStroke::parse` accepts (`src/input.rs`,
`KeyCode::parse`) **[code]**:

- `Backspace`, `Enter`, `Left`, `Right`, `Up`, `Down`, `Home`, `End`, `PageUp`,
  `PageDown`, `Tab`, `BackTab`, `Delete`, `Insert`, `Space`, `Null`, `Esc`,
  `CapsLock`, `ScrollLock`, `NumLock`, `PrintScreen`, `Pause`, `Menu`,
  `KeypadBegin`;
- `F` followed by a number that fits a `u8` (`F0` … `F255`);
- any single character, so every one-letter name (`G`, `Z`) is a key;
- `Media(…)` and `Modifier(…)` contain parentheses and cannot collide.

`Menu`, `Insert`, `Delete`, `Home`, `End` and `Pause` are the plausible menu
names this excludes. Modifier prefixes (`Ctrl-`, `Cmd-`, …) cannot appear in a
letters-and-digits name.

### 2.2 The list

Defaults are written as they would be in the preset. `Leader` and `Window` are
built in (see 5.4). The other names follow D4.

| Variable | Default | Replaces prefix | Title |
| --- | --- | --- | --- |
| `Leader` | `Space` | `Space` | Application commands |
| `Window` | `Ctrl-w` | `Ctrl-w` | Pane commands (modal), Move between panes (typing) |
| `Buffers` | `Leader b` | `Space b` | Buffers |
| `Clipboard` | `Leader c` | `Space c` | Clipboard |
| `Tree` | `Leader d` | `Space d` | Directory tree |
| `Git` | `Leader g` | `Space g` | Git |
| `Help` | `Leader h` | `Space h` | Help |
| `Lsp` | `Leader l` | `Space l` | Language (LSP) |
| `Macros` | `Leader m` | `Space m` | Macros |
| `Config` | `Leader o` | `Space o` | Configuration |
| `Layout` | `Leader p` | `Space p` | Text layout and whitespace |
| `Selections` | `Leader s` | `Space s` | Selections |
| `Terminals` | `Leader t` | `Space t` | Terminals |
| `Search` | `Leader /` | `Space /` | Look past this buffer |
| `Panes` | `Leader w` | `Space w` | Windows |
| `Syntax` | `Leader x` | `Space x` | Syntax (Tree-sitter) |
| `LspGoto` | `Lsp g` | `Space l g` | Language navigation |
| `SyntaxPrevious` | `Syntax [` | `Space x [` | Previous syntax object |
| `SyntaxNext` | `Syntax ]` | `Space x ]` | Next syntax object |
| `Goto` | `g` | `g` | Goto |
| `Match` | `m` | `m` | Match |
| `MatchInside` | `Match i` | `m i` | Select inside |
| `MatchAround` | `Match a` | `m a` | Select around |
| `View` | `z` | `z` | View alignment |
| (`StickyView`) | `Z` | `Z` | View alignment, staying open; see 2.3 |

That is 25 names for the 25 distinct titled sequences (28 entries; `Ctrl-w`
twice).

Rewritten preset examples: `Git g: git-status`, `Search f` with `alias:
Leader f`, `Leader Space: session-list` (see 2.3), `Goto g` in `modal` and in
`directory-tree`, `View f` in `media`, `Clipboard p` in `terminal`, `Leader r`
in `directory-tree`, `Window v` in `terminal-insert`.

### 2.3 Awkward cases and recommendations

- **`Z`, the sticky prefix.** Stickiness is tied to the literal key: in
  `src/input_grammar.rs` (`RunyteGrammar`, `Lookup::Exact` branch) a binding
  that is not `configured_actions` and whose typed sequence starts with
  `Key::char('Z')` returns `GrammarPostAction::RetainPrefixIfModal(Key::char('Z'))`.
  **[code]** A `Z` variable moved elsewhere would leave stickiness on a key
  with no menu. Options: (a) no variable for `Z`, an exception to D4; (b) a
  third variable with a role, one key only, whose effective value the grammar
  compares and retains; (c) a general "stays open" property on a menu entry,
  replacing the hard-coded check (new feature). The plan says `Leader` and
  `Window` are the only variables with a role, so (b) contradicts it.
  Recommendation: (a) in this plan, (c) as a follow-up. Maintainer decision.
- **Nested prefixes** (`Space l g`, `Space x [`, `Space x ]`, `m i`, `m a`).
  A nested variable defined from its parent (`LspGoto: Lsp g`) follows the
  parent automatically, and it makes every 0.5 sub-prefix `rebind` convertible
  to one override instead of per-key `null` plus binding. Without one, the
  preset writes `Lsp g d` and the title is `Lsp g: { menu: … }`. Recommendation:
  keep D4 (give them variables); the runtime cost is nil. If the maintainer
  prefers fewer names, drop `SyntaxPrevious`/`SyntaxNext` and `MatchInside`/
  `MatchAround` first: nobody is likely to move `[` without `Syntax`, and the
  Vim preset already has its own `i`/`a` objects.
- **`Space w` "Windows" next to `Window`.** `Windows` beside `Window` invites
  mistakes; `Panes` is proposed. The title "Windows" itself may want renaming
  to match the pane vocabulary (`AGENTS.md`).
- **Scoped single-letter prefixes in Git buffers.** None exist (1.3). Nothing
  to name.
- **Prefixes in several tables with different titles.** Only `Ctrl-w`: one
  variable, two `menu` entries (`modal`, `typing`).
- **Specialized tables that continue a menu** (`media` `z`, `directory-tree`
  `g` and `Space r`, `terminal` `Space c`, `terminal-insert` `Ctrl-w`). `rebind`
  moved them because it matched every binding by prefix, whatever its table
  (`configured.rs` `resolve`). **[code]** Variables move only what the preset
  spells with them, so the preset must write these with the variable too.
  A preset test should check that no multi-key preset sequence starts with a
  variable's literal default where the variable is not used. Single-key leaves
  equal to a default (`directory-tree` `m`) are exempt; they are not menu uses.
- **`Space Space`.** 0.5 rewrites only the first key (`resolve`, `keys.first_mut()`),
  so with `leader: Ctrl-x` it is `Ctrl-x Space`. Writing `Leader Space` keeps
  that; `Leader Leader` changes it to `Ctrl-x Ctrl-x`. Recommendation:
  `Leader Space` (no behaviour change). Maintainer decision.
- **The Vim preset's own `g`, `z`, `Z`, `i`, `a`.** These are Vim spellings,
  not Runyte menus. Recommendation: keep them literal, add no variables. With
  `Goto` moved, Runyte's goto keys move and Vim's `g g`, `g d`, … stay; `g`
  then loses its title in the Vim preset and folds. Acceptable; the Vim preset
  could add its own `g: { menu: "Goto" }` if wanted.
- **Where a variable is not worth having.** `Z` (above). Possibly the four
  nested ones listed above. Every other titled prefix: keep.

## 3. Aliases

### 3.1 Every `alias:` (Runyte preset only; the Vim preset has none) **[code]**

| Table | Binding (0.5) | Binding (variables) | Alias | Alias written | `alias-modes` | Command |
| --- | --- | --- | --- | --- | --- | --- |
| modal-keys | `Space s u` | `Selections u` | `Alt-u` | `Alt-u` | | selection-undo |
| modal-keys | `Space s U` | `Selections U` | `Alt-U` | `Alt-U` | | selection-redo |
| modal-keys | `Space / f` | `Search f` | `Space f` | `Leader f` | | open-file-picker |
| modal-keys | `Space s c` | `Selections c` | `,` | `,` | | selection-keep-primary |
| modal-keys | `Space s a` | `Selections a` | `&` | `&` | | selections-align |
| modal-keys | `Space l c` | `Lsp c` | `Ctrl-x` | `Ctrl-x` | insert, replace | trigger-completion |
| insert-keys | `Backspace` | `Backspace` | `Shift-Backspace` | `Shift-Backspace` | | delete-char-backward |
| fast-pane modal-keys | `Ctrl-h/j/k/l` | same | `Ctrl-w h/j/k/l` | `Window h/j/k/l` | | pane-focus-left/down/up/right |
| fast-pane insert-keys | `Ctrl-h/j/k/l` | same | `Ctrl-w h/j/k/l` | `Window h/j/k/l` | | pane-focus-left/down/up/right |

Fifteen `alias:` lines. Every alias is also an ordinary binding of its own in
the same table, except `Ctrl-x`, which is bound in `insert-keys` and advertised
from `modal-keys` through `alias-modes`. **[code]**

### 3.2 What `alias` does

An alias is teaching metadata on a `Binding` (`alias: Option<KeySequence>`,
`alias_modes`), naming another key that reaches the same command. **[code]**

- **Hints.** `KeyHintRow` carries it; `key_hint_keys` renders
  `Space s c, ,` or `Space l c, INS/REP Ctrl-x` (`src/key_hints.rs`,
  drawn by `src/ui.rs`). `build_rows_in` re-checks each alias against the
  effective lookup and drops it if it no longer reaches the same plain action.
- **Validation.** `validate.rs` `alias_violations` (`AliasBroken`); in the
  `rebind` loop such a violation rolls a rule back. In the mode-graph path
  `named::drop_unreachable_aliases` and `actions::drop_stale_aliases` remove
  the advertisement instead of rejecting anything.
- **Help.** `src/help.rs` does not read `alias`; the alias keys appear as their
  own rows because they are real bindings.
- **`:describe-key`.** `src/app/action_discovery.rs` does not read `alias`.
- **Key spelling.** `key_spelling::binding_spelling` accepts an alias's default
  spelling as a `{binding:…}` identity and uses `alias_modes`;
  `Keymap::record_identity_spellings` records alias spellings in
  `default_spellings`.
- **`rebind`.** `admit_rebinds` admits any alias as a left side even outside
  `Space`/`Ctrl-w`; `resolve` rewrites `Binding::alias` with the same function
  as `Binding::sequence`, so a rule on `,` moves both the real `,` binding and
  the advertisement on `Space s c`. The alias sequence counts toward the 8-key
  limit.
- **Export.** Omitted, with `role`, `target`, `availability`; the export header
  says preset teaching metadata is left out (`src/keymap/export.rs`).

### 3.3 Aliases with variables

- The alias value is a key sequence and is expanded with the same variable
  table as the binding key: `alias: Leader f`, `alias: Window h`. The authored
  tokens are kept so that an override re-expands the alias as it re-expands the
  key, which is what `resolve` does today.
- `alias`, `alias-modes`, `role`, `target`, `availability` and `platforms` are
  accepted only in embedded presets. A configuration's `bind` value that has
  any member other than `steps` and `description` is refused with "binding
  metadata is reserved for embedded presets" (`actions::parse_rule_in`). The
  Vim preset and files in `presets.d` are configuration-shaped and cannot use
  them either. **[code]**
- With variables an alias key is an ordinary key. Moving one means `null` and a
  new binding; the advertisement on the menu binding then no longer reaches its
  command and is dropped by `drop_unreachable_aliases`, where 0.5 moved it.
- The guide says `rebind` moves "five short keys" (`,`, `&`, `Alt-u`, `Alt-U`,
  `Ctrl-x`). The code admits every alias, so `Shift-Backspace` is accepted too
  and, because `resolve` matches every binding by prefix, it also moves the
  `list` table's `Shift-Backspace` (list-backspace). **[code]**

## 4. Semantics of `configured.rs` and their equivalents

### 4.1 Parsing and admission **[code]**

| 0.5 behaviour (function) | Variables |
| --- | --- |
| `parse_section`: `keys` members limited to `preset`, `leader`, `window`, `rebind`, `bind`, `macros`, `defaults`, `pointer`, `ui`, `scopes`; others reject the whole section | `variables` replaces `leader`, `window`, `rebind`; removed members reported once (D2) |
| `leader`/`window` must be strings; `rebind` a string-to-string mapping of at most `MAX_REBINDS` (256), sequences at most `MAX_SEQUENCE_KEYS` (8) | A mapping of name to string; limits chosen in stage 4; 8 keys still bounds every expanded sequence |
| `parse_named_prefix`: exactly one key; `window` not an unmodified character | Same two rules for `Leader` and `Window` only; other variables may be several keys |
| `parse_rebind`: `Leader`/`Window` refused on the left; right side tokens anywhere; empty right side refused | Value tokens may be variables at any position; empty value refused; cycles refused |
| Duplicate canonical left sides: later one rejected | Not applicable (names are mapping keys) |
| `admit_rebinds`: bare `Space`/`Ctrl-w` refused (use `leader`/`window`); left side must be a default binding, alias or proper prefix; must start with `Space`/`Ctrl-w` or be an alias | Replaced by declaration: a name is a preset variable or a new one. A person's variable that no binding, menu or other variable uses should be reported; otherwise a typo (`Gti`) silently does nothing, which `PLAN_KEY_REMAPPING.md` ruled out for unmatched left sides |

### 4.2 Resolution **[code]**

`resolve(parsed, active, leader_active, window_active, built_in)` rewrites
every preset binding, every alias and every namespace:

- the longest active rule whose left side the default sequence starts with
  wins: its right side is emitted (`Leader`/`Window` tokens become the current
  effective keys, literal `Space`/`Ctrl-w` stay literal) followed by the rest of
  the default sequence;
- with no rule, a leading `Space` becomes the leader, and a leading `Ctrl-w`
  becomes the window key if the sequence is longer than one key or is a
  namespace (a bare one-key `Ctrl-w` binding is not moved; the Runyte preset has
  none);
- only the first key is rewritten, so `Space Space` becomes `<leader> Space`;
- it records `spelling` (default → effective), `provenance` by effective and by
  default sequence, and `source_paths` (`["rebind", rule]`, `["leader"]`,
  `["window"]`) on each binding.

Equivalent: each binding, alias and menu entry keeps its authored tokens;
resolution expands them under the effective variable table. Spelling is the
pair (expansion under preset defaults, expansion under effective values).
Provenance is the set of variables an expansion used, through chains
(`Git` → `Leader`). `source_paths` become `["variables", NAME]`.

### 4.3 Validation and rollback loop **[code]**

`compile_checked` loops, at most `rebinds + 2` passes:

1. Any resolved binding, alias or namespace longer than 8 keys rejects the
   whole section; the built-in keymap is kept.
2. `validate::with_input_policy` over bindings, namespaces and context actions,
   with the UI input policy unless `ui.grammar-prefix`/`ui.key-hints` are
   configured (then deferred to a single retry at the end).
3. `NamespaceUnreachable` is ignored under `preset: null`, and otherwise kept
   only if the namespace was reachable before remapping and a rule or moved
   prefix emptied it.
4. With no violation left: a window key that is itself executable in any of the
   four modes is rejected ("window prefix rejected; the default Ctrl-w prefix
   was restored: … is executable in …"), unless it is the base's own window key
   and binding; a leader executable in Normal or Select is rejected likewise.
5. Otherwise provenance of every violating sequence is merged (plus, for an
   unreachable namespace, the provenance of the default bindings under it), and
   one source is rolled back per pass: the lexicographically smallest `rebind`
   rule; else `window`; else `leader`; else the built-in keymap is kept with
   "configured keymap could not be validated". Messages:
   `rebind "X" -> "Y" rejected: …` (at most three violations, then a count),
   `window prefix rejected; …`, `leader prefix rejected; …`.

Equivalent rule: an override of a variable is a rule. Each pass drops one
override, in increasing blast radius: the override whose expansion reaches the
fewest bindings first, then ties by name, with `Window` before `Leader` and
`Leader` last, as today. Dependants follow automatically: dropping `Leader`
restores `Leader` and therefore every default written `Leader …`. Messages name
the variable and the restored default. The executable-key check of step 4 stays
for `Leader` and `Window` only, because only their roles act before any key is
bound under them. The pass bound becomes overrides + 2.

Does not carry over: the lexicographic order of rule names; the special handling
of rule left sides; the "ignored under `preset: null`" message for `rebind`.

### 4.4 Reserved keys **[code]**

| Check | Where | Applies to |
| --- | --- | --- |
| Digits `1`–`9` unmodified as the first key in Normal/Select (not the directory tree) | `validate.rs` (remapped preset), `actions::parse_rule_in` and `scopes::validate_keys` (`bind`) | both |
| A key the `grammar-prefix` owner binds (`Esc`, `Backspace` by default) after the first key in Normal/Select | `validate.rs`, `parse_rule_in`, `scopes::validate_keys` | both |
| `Esc`/`Backspace` after the first key in Insert/Replace | `parse_rule_in`, `scopes::validate_keys`, `actions::is_reserved` | `bind` only |
| Hint-scroll keys after the first key where hints observe (Normal/Select, and Insert/Replace under a declared one-key namespace) | `validate.rs` | remapped preset |
| `Tab` as the first key in Normal/Select when the context launcher owns it | `parse_rule_in`, `scopes::validate_keys` | `bind` only; `validate.rs` has no `Tab` check |
| The leader alone in Normal/Select, global scope: "key is reserved for the leader prefix" | `scopes::validate_keys` | `bind` |
| A list or merge-review binding containing the leader | `scopes::validate_keys` | `bind` |

Equivalent: run the stricter `bind` set on every expanded sequence, so a
variable cannot reach a key that `bind` would refuse (today a remap is not
checked for `Tab`). A violation is attributed to the override that produced it.

### 4.5 `keys.preset: null` **[code]**

- `rebind` rules are ignored, each reported as "rebind … ignored: keys.preset is
  null, so there is no built-in binding to move" if the defaults stay out.
- `leader` and `window` still apply. `actions::without_defaults` keeps the
  leader and window namespaces whole so `bind` can continue them, and lets a
  moved prefix take a key only a dropped default used (`Prefixes::respell`,
  `specialized_defaults`).
- Help and tutorial spellings come from a second `resolve` over the whole
  built-in keymap (`complete`), so markers resolve.
- If `bind` leaves no way out (`missing_way_out`), the section is recompiled
  without `preset` and reported.
- `name_scoped_prefixes` re-declares a namespace for scopes whose own keys still
  continue it (for example the terminal's `Ctrl-w v`).

Equivalent: `Leader` and `Window` exist without a preset (their roles do), so
they are declared by the editor, not by the Runyte preset. The preset's other
variables are absent under `preset: null`; a name the person gives defines a
variable. The `complete` spelling expands the preset under the preset defaults
overridden by the person's values of the same names. The menu entries of
`Leader` and `Window` need the treatment `name_scoped_prefixes` gives their
namespaces today.

## 5. Built-in roles of the leader and the window key

### 5.1 Leader **[code]**

| Role | Code |
| --- | --- |
| Extra cancel key in 17 UI owners | `src/keymap/ui.rs` `Owner::inherits_leader` (false for pane resize/move/merge, completion, context review, merge acknowledgment/prefix, macro replay, hover, character input, context launcher, native window/preview, grammar prefix, key hints, plugin inputs, prompts, session navigation); `Bindings::with_leader`, `OwnerBindings::add_owner_leader`/`add_leader`; `ui::compile(section, leader, …)` re-adds it after a person's `keys.ui`, refuses an assignment of the leader key while the owner inherits it, and skips it when `cancel` is reassigned; provider overwrite keeps `Enter` as accept first |
| When it is active | `App::space_dismisses_input_overlay` (`src/app/input.rs`): never for exact-text confirmations (merge input focused, branch switch, typed branch deletion, typed worktree removal); always in merge review and action menus; picker: empty query; list: no filter or empty filter; otherwise any input overlay. `App::list_leader_active` (`src/app/language_workflows.rs`); picker `handle_picker` (`leader_active = query.is_empty()`); `confirmation_action` |
| Rewritten to `Esc` for a modal overlay | `src/app/input.rs` (`legacy_key` in the overlay key handler) |
| Resets a pending merge-review sequence; bindings containing it are unreachable there | `src/keymap/ui/merge.rs` `Bindings::merge_input`, `merge_reset_label`; `Keymap::merge_binding_reachable`; `src/app/git_merge_review.rs`; `src/help.rs` |
| Advertised as a close key | `label_with_leader`/`compact_label_with_leader` (`ui.rs`), `src/ui.rs`, `src/app/presentation.rs`, `src/app/directory_tree.rs`; excluded from the hover accept label (`input.rs`) |
| Cannot be bound alone in Normal/Select; lists and merge reviews cannot use it | `scopes::validate_keys` |
| Rejected if executable in Normal/Select | `configured.rs` `compile_checked` |
| `Enter` as leader in the provider reload dialog | `src/app/plugin_provider_overwrite.rs` `provider_repeat_suppressed` |
| `Leader` token in `bind` | `actions::parse_rule_in`, `actions::sequence_for` (any position) |

### 5.2 Window key **[code]**

| Role | Code |
| --- | --- |
| Withheld from the PTY in Terminal Insert | `src/keymap/terminal_input.rs`: `Index::build` gives the first key an unconditional claim when it is the window key; `Keymap::terminal_input_route` falls back to capturing `window_prefix()` unless a one-key `null` in a table governing Terminal Insert suppresses it. Called from `src/app/input.rs` (`terminal_input_route_named`), `src/app/action_discovery.rs`, `src/help.rs`, `src/keymap/scopes.rs` |
| "Changing it gives `Ctrl-w` back, `null` doesn't" | The comparison is with the effective `window_prefix()`, so `window: F2` releases `Ctrl-w`; nulling `Ctrl-w` in `insert-keys` and `terminal-insert` leaves the surviving window namespace's claim and the fallback; without a preset the keymap's window key is still `Ctrl-w`. **[test]** `src/app/tests/guide_examples.rs`, `src/tests/scoped_bindings.rs` |
| Key hints while typing | `App::key_hint_mode_for_key` (`src/app/input.rs`) opens hints for the window key or a pending sequence while text is accepted; `KeyHintState::observe_at_named` (`src/key_hints.rs`) forwards other literal input. A person's prefix in `insert-keys` gets no hints **[test]** |
| One key, not an unmodified character; rejected if executable in any mode | `parse_named_prefix`, `compile_checked` |
| `Window` token in `bind` | `actions.rs` |
| Kept whole under `preset: null`; terminal copies keyed on literal `Ctrl-w` | `actions::without_defaults`, `actions::reaches_terminal_input` (default spellings) |

### 5.3 Others

- **`Z`**: see 2.3; tied to the literal key, not to a name. A configured
  `Z x` or `Z j` is not sticky. **[code, test]**
- **`editor.fast_pane_keys`**: two compiled keymaps (`keymap::keymap_for`,
  statics `DEFAULT_KEYMAP`/`FAST_PANE_KEYMAP`). `presets::compile_for_platform`
  with `fast` replaces bindings of equal sequence and table with the
  `fast-pane:` overlay (`Ctrl-h/j/k/l`, role `fast`, alias `Ctrl-w h/j/k/l`).
  Terminal routing claims them when the option is on (`is_fast_pane_key`, a
  literal check). Both variants are compiled for a configured keymap and errors
  that differ are prefixed `fast_pane_keys=false:`/`=true:` (`src/app.rs`
  `compile_configured_keymaps_uncached`, `configured::has_mistake`). Not tied to
  `Window` except through the alias spelling, which becomes `Window h`. A
  `Window` override can be valid in one variant and not the other, so both are
  still diagnosed. **[code]**

### 5.4 What stays special

Only `Leader` and `Window`. Each role compares one `KeyStroke`, so both stay
one key, and `Window` not an unmodified character. Every reader asks
`Keymap::leader()`/`Keymap::window_prefix()`, so they need no change if the
keymap stores the effective values of the two variables there. Both must exist
under `keys.preset: null`.

## 6. Code outside `configured.rs`

| File | What it does today | With variables |
| --- | --- | --- |
| `src/keymap/presets.rs` | Typed `Preset` (`keys`, `modes`, `buffer-types`, `namespaces`, `context-actions`, `fast-pane`); `binding()` parses keys and aliases with `KeySequence::parse` | `variables` section; key and alias parse through the variable table, keeping authored tokens; `namespaces` replaced by `menu` entries; `capability` derived or kept preset-only |
| `src/keymap/actions.rs` | `Leader`/`Window` tokens in `parse_rule_in` and `sequence_for`; `Prefixes` and `without_defaults` for `preset: null`; `drop_stale_aliases`; `name_scoped_prefixes` | Token lookup generalized to the variable table; `Prefixes` becomes the override set |
| `src/keymap.rs` | `leader`, `window`, `default_spellings`, `record_identity_spellings`, `BindingNamespace`, `namespaces_for_scope`, `entry_points` | Store effective `Leader`/`Window` as today; `BindingNamespace.description` must hold owned text for a person's titles |
| `src/key_spelling.rs` | `{key:}`, `{binding:}`, `{prefix:}`, `{literal-key:}`, `{ui:}` resolve default spellings through `spelling_for_default`; `stale_namespace_literals` (test) searches prose for unmarked sequences headed by `Space` or `Ctrl-w` | Markers keep default spellings; no template churn if the default → effective map is kept. `prefix_spelling` validates against menu entries. The stale test extends to multi-key sequences headed by any variable default; single-key defaults (`g`, `m`, `z`) cannot be searched in prose |
| `src/tutorial.rs` | `MotionHints` returns literal `gh` and `ge` (Helix-like); lessons use markers | These become stale once `Goto` can move; return `{binding:g h}`/`{binding:g e}` markers (the text is resolved by `render_for`) |
| `src/help.rs` | 34 markers, 8 `{prefix:Ctrl-w}`; `entry_points` titles; merge-review leader; tests that use `rebind` | Tests rewritten; behaviour follows the keymap |
| `src/manual.rs` | "keys.rebind moves default bindings and prefixes; keys.bind assigns actions…"; "shortcuts follow the configured leader" | Rewrite for variables and tables (stage 7) |
| `src/about.rs` | 8 markers | None |
| `src/keymap/export.rs` | Writes `leader`, `window`; tombstones against `configured::export_base` (preset resolved under the two prefixes only); no aliases or titles | Writes `variables` that differ from the preset's and every new one; base = preset expanded under effective variables; a person's menu titles exported; a person's keys written in their authored spelling (`source_paths`) rather than the effective literal |
| `src/keymap/terminal_input.rs` | Window routing (5.2); comment names `keys.rebind` | No logic change |
| `src/keymap/ui.rs`, `src/keymap/ui/merge.rs` | Leader roles (5.1) | No logic change; stage 0a decides the `Leader: cancel` entry |
| `src/keymap/ui/grammar.rs` | `grammar-prefix` (`Esc` cancel, `Backspace` back) and `key-hints` owners, which feed the reserved-key checks; a test uses `rebind` | Test only |
| `src/keymap/scopes.rs` | Leader reservations (5.1) | Read the effective `Leader` |
| `src/keymap/validate.rs` | Namespace checks; reserved keys | Applies to `menu` entries; a person's empty menu should be reported and dropped |
| `src/input_grammar.rs` | Sticky `Z` | Unchanged under recommendation (a) |
| `src/key_hints.rs` | Namespace rows, fold labels, aliases, window hints while typing | Reads the keymap; person titles appear automatically |
| `src/app/input.rs` | Overlay dismissal by leader, hover label, picker and confirmation leader state, window hints, terminal routing | No change |
| `src/app/action_discovery.rs` | `:describe-key` prints `Source:` for each `source_paths` entry with file and line from `key_sources` | Prints `keys.variables.Git` (and the chain) |
| `src/config/key_sources.rs` | Records `rebind`, `pointer`, `macros` one level deep | `variables` one level deep |
| `src/config/fragments.rs`, `src/app/config_write.rs` | `00-prefixes.yaml` holds `preset`, `leader`, `window`, `rebind` | Removed with `keybinds.d/` (stage 2) |
| `src/config.rs` | `keys` captured raw, outside `validate_settings`; tests use `leader`/`rebind` | Tests only |
| `src/settings.rs` | Only `keys.preset`; tests use `leader: Ctrl-x` as filler | Tests only |
| `src/app/binding_modes.rs` | `rebind_named_mode` re-resolves the current named mode after a keymap change; unrelated to `keys.rebind` | None |
| `src/app.rs` | Compiles both variants; `KeymapConfiguration` memo key; a stale comment about "the effective leader namespace" (the field it described is gone) | None for variables |
| `src/command/discovery.rs` | `copy-key-binding` writes the effective sequence | Prefer the authored spelling |
| Plugin code | `resource.rebind` (`src/plugin/application.rs`, `src/workspace/host/plugin_providers.rs`, `plugin_provider_writes.rs`) is a provider operation, unrelated. Plugin binding sequences are parsed with `KeySequence::parse` (`src/workspace/host/plugins.rs`), so `Leader` is not accepted there today | Stage 6b decides whether plugin bindings take variables |
| References | `context/reference/helix-keymap-v1.md` (keys.leader/keys.window, rebinding), `ui-vocabulary.md` (effective leader dismissal), `terminal-compatibility-v1.md` (`keys.window`) | Stage 7 |

## 7. Implementing expansion

**Where.** Not as text substitution of the YAML: the variable table is in the
same document, descriptions and comments contain words, and YAML anchors
(`terminal-replace: *id001`) are resolved by the parser. Instead:

1. `Preset` gains `variables` (ordered mapping). Before bindings are built,
   the table is resolved (chains, cycles, name rule).
2. `presets::binding` parses each key and alias with a variable-aware parser
   and keeps the authored token form on the binding (for example
   `Option<Arc<[Token]>>`, `Token = Key | Variable(id)`), and likewise for
   `menu` entries. The built-in keymaps are compiled with the defaults, so an
   unconfigured start does no other new work.
3. A configured keymap re-expands those tokens under the effective table in
   `resolve`, which already walks every binding, alias and namespace of both
   variants for every configured start. Recompiling the preset from its typed
   document instead would repeat program construction (about 3 ms per variant
   by decision 39 of `PLAN_COMPOSABLE_KEY_BINDINGS.md`) on every rollback pass.
4. The Vim preset, files in `presets.d` and a person's tables go through
   `named::apply`/`actions::apply`, whose token lookup (`parse_rule_in`,
   `sequence_for`) is generalized from `Leader`/`Window` to the table. The
   keymap carries the effective table as it carries `leader`/`window` today.
   Layering: Runyte defaults, then a `presets.d` file's overrides, then the
   person's.

**Who learns the variable.** Provenance from step 3 gives `:describe-key` its
`source_paths` (`["variables", NAME]`), resolved to file and line by
`key_sources`. Export reads the effective table. Hints need nothing: they show
effective keys.

**Cost.** Preset parse gains a token lookup per key (about a thousand keys, a
hash lookup each) and an `Arc` per binding. Configured starts pay what `resolve`
pays today. `TIMINGS` in `presets.rs` (`startup-timing` feature) and
`benchmarks/` measure it; stage 8 records it in
`context/reference/startup-performance.md`.

**Verified keymap markers.** The marker key is a SHA-256 of
`runyte-keymap-flow-v4`, the target, the build identity and the configuration's
YAML (plus a `presets.d` file's text) (`src/verified_keymaps.rs`). The embedded
presets are not hashed; a new build changes the identity. `variables` is part
of the configuration YAML and is covered. Bump the version tag only if the
check's rules change for unchanged configuration text. **[code]**

## 8. Converter rules from 0.5

The converter needs the 0.5 resolution itself: which rules survived admission
and rollback, and which rule each preset key matched. It keeps a frozen copy of
the 0.5 parse, admission, `resolve` and rollback for this purpose.

1. `leader: K` → `variables: { Leader: K }`; `window: K` → `variables: { Window: K }`.
2. For each preset binding (every table, both fast-pane variants) whose
   longest matching surviving rule has a left side equal to a variable's
   default spelling (`Space g` = `Git`), the rule becomes that variable's
   override, its right side copied with `Leader`/`Window` tokens kept:
   `Space g: Leader G` → `Git: Leader G`.
3. Every other surviving rule (one key in a menu, a sub-prefix with no variable,
   an alias key, a key outside menus) converts per affected binding, in the
   binding's own table: the vacated key as `null`, spelled with variables so
   that it finds the key under the converted overrides (`Git l`), and an
   assignment of the binding's program at the 0.5 target, written as 0.5 wrote
   it (absolute; `Leader`/`Window` tokens kept, literal `Space` literal).
4. Simultaneity: compare effective sequences per table. A vacated key that an
   assignment lands on gets no `null` (one YAML mapping cannot hold both, and
   two entries for one sequence are a duplicate).
5. Rules 0.5 rejected, and every rule under `keys.preset: null`, are dropped
   with a note.
6. Not preserved, because a converted key is a person's binding: `role`
   (`Ctrl-w x` is `compatibility`), alias advertisements (a moved alias key is
   no longer advertised), `configured_actions` effects (hint target, terminal
   explicit claim, export standing) and `source_paths`. The acceptance test
   compares dispatch (sequence → program per table and mode) and records these
   differences.

Examples, using D3 table names:

```yaml
# 0.5
keys:
  leader: Ctrl-x
  window: Ctrl-a
  rebind:
    Space g: Leader G
    Space g l: Leader L
# 0.6
keys:
  variables:
    Leader: Ctrl-x
    Window: Ctrl-a
    Git: Leader G
tables:
  modal:
    bind:
      Git l: null
      Leader L: git-log
```

```yaml
# 0.5: an alias key, and one key that two tables bind
keys:
  rebind:
    ",": F12
    Ctrl-w x: Window e
    Shift-Backspace: F11
# 0.6
tables:
  modal:
    bind:
      ",": null
      F12: selection-keep-primary
      Window x: null
      Window e: pane-swap
  typing:
    bind:
      Window x: null
      Window e: pane-swap
      Shift-Backspace: null
      F11: delete-char-backward
  list:
    bind:
      Shift-Backspace: null
      F11: list-backspace
```

```yaml
# 0.5: a swap of two menus, and a swap of two keys
keys:
  rebind:
    Space g: Leader P
    Space p: Leader G
    Space s u: Space s U
    Space s U: Space s u
# 0.6
keys:
  variables:
    Git: Leader P
    Layout: Leader G
tables:
  modal:
    bind:
      Space s U: selection-undo      # Selections u and U are vacated and
      Space s u: selection-redo      # reassigned, so no null is written
```

```yaml
# 0.5: a sub-prefix
keys:
  rebind:
    Space l g: Leader G
# 0.6 with nested variables
keys:
  variables:
    LspGoto: Leader G
# 0.6 without them: five pairs such as
#   Lsp g d: null
#   Leader G d: goto-definition
```

## 9. Corrections and underestimates in the plan

1. "Today `Leader` and `Window` are accepted only as the first token" (Key
   variables), and "a variable only as the first key" among the 0.5 limits
   (Invariants), are not what the code does. `parse_rule_in`, `sequence_for`
   and `parse_rebind` map the tokens at every position. What is first-key-only
   is how the leader and window key rewrite preset keys (`resolve`,
   `Prefixes::respell`), visible in `Space Space`. **[code]**
2. "The Runyte preset declares `Leader`, `Window`": their roles exist under
   `keys.preset: null`, so they must be declared by the editor.
3. "They are the only variables with a role" conflicts with D4 including `Z`,
   whose stickiness is hard-wired (2.3).
4. `{ menu: "Title" }` has no place for `capability`, which six namespaces carry
   and hints use. Either derive it from the menu's bindings (a preset test
   checks that the derived value equals today's for all six) or allow a
   preset-only `capability` member.
5. `BindingNamespace.description` is `&'static str`; a person's titles need
   owned text.
6. "A name the preset does not declare defines a new variable" leaves typos
   silent. Report a person's variable that nothing uses.
7. The converter cannot do without the 0.5 resolver: it has to know which rules
   survived and which rule each key matched. "The provenance and rollback code
   that exists for `rebind` goes with it" holds for the loader, not for
   `:config-migrate`.
8. "The converted configuration producing the same effective keymap as 0.5":
   true for dispatch, not for metadata (8, rule 6).
9. Preset discipline is new work: `rebind` moved every binding by prefix in
   every table; variables move only what is spelled with them. The preset must
   use variables in `directory-tree`, `media`, `terminal` and `terminal-insert`
   as well, with a test (2.3).
10. Teaching surfaces: under D4 `g`, `m` and `z` sequences become movable.
    Help already uses `{binding:g g}` markers; the tutorial's `MotionHints`
    (`gh`, `ge`) do not; the stale-literal test covers only `Space`/`Ctrl-w`
    heads.
11. Stage 4's file list omits `src/keymap/presets.rs` (variables are parsed
    there), `src/keymap/scopes.rs`, `src/keymap/validate.rs`,
    `src/config/key_sources.rs`, `src/app/action_discovery.rs`,
    `src/tutorial.rs`, `src/keymap.rs`, and `src/input_grammar.rs` if `Z` gets
    a variable.
12. Stages 3 and 4 both rewrite every titled prefix of the presets (`menu`
    entries, then variables). Writing the `menu` entries directly with
    variables, or merging the two stages, avoids editing the same lines twice.
13. "An override that makes a binding unreachable or creates a conflict is
    reported and that one override is dropped, as a bad leader is today": 0.5
    rolls back `rebind` rules in name order, then `window`, then `leader`, not
    by measured blast radius (4.3).
14. Variable values "may start with another variable"; bound sequences may use
    one at any position. Allowing any position in values too is simpler and
    costs nothing.
15. Risk "Verified keymap markers … invalidated by the new presets": markers key
    on the configuration text and the build identity, not on the embedded
    presets; any new build already invalidates them (7).
16. The leader's roles are wider than "cancel in lists and menus": the `Esc`
    rewrite for modal overlays, the merge-review reset, the exclusions for
    exact-text confirmations, the provider reload case and the binding
    reservations (5.1). Stage 0a and stage 5 should cover all of them before a
    `Leader: cancel` entry is promised.
17. Minor: the guide's "five short keys" for `rebind` omits `Shift-Backspace`,
    which the code admits (3.3). Insert/Replace hint-scroll reservation follows
    declared one-key namespaces, while hints while typing follow only the
    window key (`validate.rs` against `key_hint_mode_for_key`); a person's
    `menu` in `typing` would reserve keys without showing hints. D14 leaves
    this.

## Decisions for the maintainer

1. `Z`: no variable (recommended), a third role variable, or a "stays open"
   menu property.
2. Nested prefixes: variables for all five (recommended), or none of
   `SyntaxPrevious`, `SyntaxNext`, `MatchInside`, `MatchAround`.
3. Names, in particular `Panes` for `Space w` and `Search` for `Space /`.
4. `Leader Space` (0.5 behaviour, recommended) or `Leader Leader` for
   `session-list`.
5. Report a person's unused variable (recommended).
6. Menu `capability`: derived (recommended) or a preset-only member.
7. The Vim preset's `g`, `z`, `Z`, `i`, `a` stay literal (recommended).
8. Keep a frozen 0.5 resolver for `:config-migrate` (recommended), or convert
   rules without knowing which ones 0.5 rejected.
