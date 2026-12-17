<!-- SPDX-License-Identifier: MPL-2.0 -->
<!-- SPDX-License-Identifier: MPL-2.0 -->
# Design: `Leader` and `Window` as ordinary variables (D14)

Design input for stages 4 and 5 of `context/plans/completed/PLAN_KEY_TABLES.md`.
Read at `dev` af830817.

Marks: **[code]** read in the source; **[test]** asserted by the named test;
**[assumed]** inferred and to be confirmed by the implementing stage.

Direction from the maintainer folded in: `Window` gets no special treatment,
the same as `Leader`; whatever the window key does today must be available to
any key through something a person writes in the configuration; a coherent
design is preferred to reproducing today's behaviour exactly, with every
behaviour change listed for the guide.

## 0. Summary of the recommendation

1. **Bound means taken.** In a typing mode of a terminal, a key that the
   current mode's effective table binds, exactly or as the first key of a
   sequence, runs in the editor; every other key goes to the program. There is
   no claim index and no named key.
2. **The presets say which keys those are.** The shared table every typing
   mode inherits, `typing`, holds only keys that should work wherever text is
   typed, terminals included (the `Window` menu, the way to Normal, copy,
   session navigation). Text-editing keys move to a new shared table,
   `text-typing`, which text Insert and Replace inherit and terminals do not.
   This is the mechanism the maintainer asked for: a person gives any key or
   prefix every power the window key has by binding it in `typing`.
3. **Key hints open for any prefix in a typing mode**, by the same lookup that
   decides what a terminal takes. A key that opens hints is exactly a key
   taken from the program.
4. **A text key cannot start a binding in a typing mode** (typed text stays
   text).
5. **Conditions** on entries, from a fixed set of two: `input-empty` (lists,
   pickers, text-taking controls) and `persistent-session` (editing tables).
   Every leader role becomes an entry spelled `Leader`, with `input-empty`
   where today's role has a condition.
6. **Way-out checks** gain the terminal buffer type: the palette from its
   Normal-role mode and a way to Normal from its typing modes.
7. Optional, recommended: an action `terminal-send-key`, so that a prefix the
   editor takes can still be typed into the program (`Window Window`), and so
   that one entry gives a whole prefix back in terminals.

## 1. The window key in terminals

### 1.1 What the window key does today, in full

| # | Effect | Code |
| --- | --- | --- |
| W1 | Taken from the program in Terminal Insert as a first key | `src/keymap/terminal_input.rs` `Index::build` (`first == map.window_prefix()`), fallback in `Keymap::terminal_input_route` **[code]** |
| W2 | Works while typing in text and in terminals: its menu is bound in `insert-keys`, which `insert`, `replace`, `terminal-insert` and `terminal-replace` inherit, and in `modal-keys` | `resources/key-tables/presets/runyte.yaml` **[code]** |
| W3 | Opens a titled menu ("Window") | `namespaces:` in the preset **[code]** |
| W4 | The only key that opens key hints in a typing mode | `App::key_hint_mode_for_key` (`src/app/input.rs`), `KeyHintState::observe_at_named` (`src/key_hints.rs`) **[code]**; `configured_window_prefix_opens_insert_hints_from_canonical_input`, `frontend_observes_the_configured_window_prefix_in_insert_mode` (`src/cli.rs`), `the_special_prefixes_have_the_limits_the_text_names` **[test]** |
| W5 | Hint-scroll keys are reserved after its first key in Insert and Replace (any declared one-key namespace) | `src/keymap/validate.rs` (`observes_hints`) **[code]** |
| W6 | Must be one key, not an unmodified character | `parse_named_prefix` (`src/keymap/configured.rs`) **[code]** |
| W7 | Rejected if executable in Normal, Select, Insert or Replace, unless it is the base's own key and binding | `compile_checked` **[code]**; `invalid_window_and_conflicting_rules_are_rolled_back` **[test]** |
| W8 | Under `keys.preset: null`: its namespace kept whole; terminal copies of every removed binding headed by literal `Ctrl-w` (and of copy and session navigation) put into Terminal Insert | `actions::without_defaults`, `reaches_terminal_input`, `terminal_copies`, `terminal_keys` **[code]**; `without_defaults_terminals_keep_their_insert_keys` **[test]** |
| W9 | `Window` token in `bind` | `actions::parse_rule_in`, `actions::sequence_for` **[code]** |
| W10 | Alias spelling of the fast pane keys (`Ctrl-w h`) | `fast-pane:` section **[code]** |
| W11 | `:describe-key` in a terminal says whether a key reaches the program | `src/app/action_discovery.rs` (`terminal_input_route_named`) **[code]** |
| W12 | Help lists in Terminal Insert only the rows the route admits | `terminal_insert_admits` (`src/help.rs`) **[code]** |
| W13 | Action admission in `terminal-insert` is the set of actions on routed default keys | `scopes::admit` (`src/keymap/scopes.rs`) **[code]**; `terminal_insert_rejects_text_editing_actions` **[test]** |

### 1.2 The current rule, with every special case

The gate is in `App::handle_key_stroke` (`src/app/input.rs`). It is reached
only after every overlay and control handler, jump labels, hover and a pending
character operand have declined the key. It requires: the current binding
mode's `unbound-keys` is `pass-to-buffer`, the active pane is a terminal, and
the grammar has no pending sequence. Then
`Keymap::terminal_input_route_named(current_binding_mode, key, persistent_session, editor.fast_pane_keys)`
decides, and `Route::Child` sends the key to the PTY **[code]**.

`terminal_input_route_named` **[code]**:

1. No named mode: fall through to `terminal_input_route`.
2. Look the canonical key up in the current named mode.
3. If any matching binding, exact or continuation, has `configured_actions`
   (assigned by `bind`, including a preset layered as configuration: the Vim
   preset and files in `presets.d`; `src/keymap/named.rs` sets it for both),
   the editor takes the key.
4. If the mode is not `pass-to-buffer`, the editor takes it (unreachable from
   this gate).
5. `NoMatch`: the program gets it.
6. Otherwise `terminal_input_route`:
   - Claims are built once per keymap from the effective bindings of
     (Insert, Terminal), the terminal's Insert-role mode, keyed by first key.
     A first key is claimed unconditionally when the binding is an explicit
     assignment in a table governing that mode; when it equals
     `window_prefix()`; when `is_terminal_normal_key` holds (Control plus `\`
     or `4`, with any other modifiers); or when the binding is a built-in,
     unconfigured `clipboard-yank`. It is claimed only in a persistent session
     when the target is `session-next-running`, `session-previous-running` or
     `session-previous`, and only with `editor.fast_pane_keys` when the key is
     `Ctrl-h/j/k/l`.
   - A legacy fallback captures the terminal-normal key, the window prefix and
     (when on) the fast pane keys even without a binding, unless a one-key
     `null` in a governing table suppresses it.
   - Anything else goes to the program.

Consequences read from the code:

- In dispatch, step 5 runs before the fallback, so the fallback matters only
  for bound keys, which the claims already cover. It is effective only for the
  direct callers of `terminal_input_route`: help (`terminal_insert_admits`),
  admission (`scopes::admit`) and tests **[code]**. So
  `terminal_window_tombstone_suppresses_capture_only_after_last_descendant_removed`
  asserts a capture of `Ctrl-w` that dispatch no longer performs once every
  descendant is removed **[code, test]**.
- Claims come from the Insert-role mode; the lookup uses the current mode. A
  person's own `pass-to-buffer` mode entered in a terminal is routed by the
  Insert-role mode's claims **[code]**.

Default outcome, Runyte preset (`terminal-insert` inherits `insert-keys` and
`common`; the Vim preset binds no table in that chain, so it is identical)
**[code]**; pinned by
`terminal_first_key_routing_preserves_all_default_modifier_policies` **[test]**:

| Taken by the editor | Bound but given to the program |
| --- | --- |
| `Ctrl-w` and its menu; `Ctrl-\`, `Ctrl-4`; `Ctrl-C` (`Ctrl-Shift-c`), `Super-c` on macOS; `Shift-Left`, `Shift-Right` in a persistent session only; `Ctrl-h/j/k/l` with `editor.fast_pane_keys` only | `Esc`, `Enter`, `Tab`, `Shift-BackTab`, `Backspace`, `Shift-Backspace`, `Delete`, `Alt-Backspace`, `Alt-Delete`, `Ctrl-u`, `Ctrl-k`, `Ctrl-c`, `Ctrl-j`, `Ctrl-x`, `Ctrl-v`, `Alt-v`, `Ctrl-s`, arrows, `Home`, `End`, `PageUp`, `PageDown` |

### 1.3 Mechanisms evaluated

| Mechanism | Reproduces defaults | What a person writes | Verdict |
| --- | --- | --- | --- |
| (a) Taken iff bound in the terminal typing table itself, not inherited | Only after restating `Ctrl-\`, `Ctrl-4`, copy, session keys and fast keys in `terminal-insert` | Take: an entry in `terminal-insert`. Give back: `null` there. A person's `typing` entry is not taken in terminals | Rejected: own-versus-inherited is invisible in hints and help, and a key shared by every typing mode cannot be shared |
| (b) Per-entry member, e.g. `take-from-program: true` | Yes, if every preset entry is marked | Take: the member. Give back: remove it | Rejected: ownership is per first key, so every entry under a prefix must agree; a new conflict class; redundant once tables say it |
| (b') Table property, e.g. `terminal-insert: {pass: inherited}` or a list of claimed keys | Yes | Edit the property | Rejected: a second list of keys beside the table, or an implicit rule |
| (c) Origin: a person's keys taken, built-in ones only if marked | Yes | Take: any entry of their own | Rejected per direction: invisible, and a preset in `presets.d` behaves differently from the embedded one |
| Action, e.g. `take` or `open-menu: Window` | — | — | Rejected: a prefix is not an action (a key with continuations cannot also run one, `ExactAndPrefix`), and "open menu X" as an action would be a submode duplicating prefixes and `{ menu: }` |
| **R. Bound means taken, with `typing` as the shared table** | **Yes, with one condition** (1.4) | Take: bind in `typing` (text and terminals) or `terminal-insert` (terminals only). Give back: `null` in `terminal-insert`, or a leaf there | **Recommended** |

R is (a) without the own/inherited distinction: the rule is uniform, and the
preset arranges inheritance so that only intended keys are visible in
terminals. It is the rule the guide already teaches ("Most keys go to the
program in the terminal. The ones you bind in `terminal-insert` or
`insert-keys` don't", `docs/user-guide/key-binding-advanced.md`), with the
preset's exceptions removed.

### 1.4 Rule R precisely

> In a typing mode (`unbound-keys: pass-to-buffer`) of a terminal pane, with no
> pending sequence, a key that the current mode's effective table binds,
> exactly or as the first key of a sequence, and whose entry's condition holds,
> runs in the editor. Every other key goes to the program.

Implementation: `terminal_input_route_named` becomes one lookup in the current
named mode (`NoMatch` or a false condition → `Child`, otherwise
`EditorGrammar`). Deleted: `terminal_input::Index`, `Claim`, the `suppressed`
set, the fallback, `Keymap::terminal_input_route`, `terminal_clipboard_key`,
the routing uses of `is_terminal_normal_key` and `is_fast_pane_key`, and the
`configured_actions` test in step 3. `terminal-replace` (`overwrite`) keeps
its current handling; the gate never applied to it **[code]**.

### 1.5 The presets under R

| Table | Inherits | Entries |
| --- | --- | --- |
| `typing` (D3's name, now shared by every typing mode) | `common` | `Window: { menu: Window }` and the menu: `Window n p P a x H J K L h j k l Ctrl-h Ctrl-j Ctrl-k Ctrl-l`; `Ctrl-\` and `Ctrl-4` to Normal; `Ctrl-C`, `Super-c` (macOS) `clipboard-yank`; `Shift-Left`, `Shift-Right` with `when: persistent-session` |
| `text-typing` (new; name open) | `typing` | `Esc`, `Ctrl-v`, `Alt-v`, `Alt-Backspace`, `Alt-Delete`, `Ctrl-u`, `Ctrl-k`, `Ctrl-c`, `Backspace`, `Shift-Backspace`, `Delete`, `Ctrl-j`, `Enter`, `Tab`, `Ctrl-x`, `Shift-BackTab`, arrows, `Home`, `End`, `PageUp`, `PageDown`, `Ctrl-s` |
| `insert`, `replace` | `text-typing` | unchanged |
| `terminal-insert`, `terminal-replace` | `typing` | unchanged: `Window t v Ctrl-v s Ctrl-s f z` |

- `fast-pane:` writes `Ctrl-h/j/k/l` into `typing`, and also into
  `text-typing` over `Ctrl-j` and `Ctrl-k` (a table's own entries come before
  inherited ones). With the option off, `Ctrl-j`/`Ctrl-k` exist only in
  `text-typing`, so terminals give them to the program, as today.
- The Vim preset needs no change: its `insert` leaf `Ctrl-w` still shadows the
  inherited window menu in text Insert only **[code]**.
- `scopes::admit` for (Terminal, Insert) becomes "the actions of the
  terminal's effective table, filtered by `admission::admits`", which is the
  same set as today's routed defaults **[assumed; prove by comparing the
  inventories in a test]**. `terminal_insert_admits` in help is deleted: every
  row of the terminal table is now reachable.

Equivalence proof for 4d: for every first key over the modifier grid of
`terminal_first_key_routing_preserves_all_default_modifier_policies`, both
`fast` values and both `persistent` values, "bound in the new terminal table
with a true condition" equals today's route. With the restructure alone (old
routing still in place) routing is already unchanged, because the removed
inherited keys were all `Child`; this lets the restructure land first.

### 1.6 What a person writes

```yaml
tables:
  typing:                 # every typing mode, terminals included
    bind:
      F5: { menu: Tools }  # taken from the program; hints while typing
      F5 a: pane-floating-toggle-all
  terminal-insert:        # terminals only
    bind:
      Ctrl-\: null        # give Ctrl-\ back to the program
      Window: terminal-send-key   # optional action: Ctrl-w goes to the program,
                                  # the leaf hides the inherited menu here
  text-typing:            # text buffers only; terminals never see these
    bind:
      Ctrl-y: clipboard-paste
```

- `null` removes the exact entry; the key is then unbound in that mode and goes
  to the program. A `null` on a one-key prefix removes nothing else, as today.
- To give a whole prefix back in terminals: `null` each entry under it in
  `terminal-insert`, or bind the prefix key itself to a leaf there. A child
  table's leaf hides the inherited entries it begins (`named::Tables::indices`,
  the `leaves` set) **[code]**.
- `keys.preset: null`: `typing` and `text-typing` are shared tables and lose
  the preset's keys; `terminal-insert`'s own entries survive. Nothing is taken
  but those and the person's keys. The way-out checks (section 6) require an
  exit.
- `editor.fast_pane_keys`: only selects the preset overlay; no routing code
  reads it.

### 1.7 Optional action: `terminal-send-key`

Sends a key to the active terminal's program as if typed: with no argument the
key that completed the binding, or `arg:` one key spelled as in a binding.
Uses: `Window Window: terminal-send-key` types `Ctrl-w` into the shell (as
tmux's send-prefix), and one leaf gives a prefix back (1.6). It writes through
the existing native terminal key path (`handle_terminal_key`), not the context
protocol, so the guarded-Enter rule of the context profile is untouched.
Admitted in terminal tables only. The design is complete without it; without
it, a prefix taken from the program can never be typed into it, as today.

### 1.8 Behaviour changes (section 1)

| # | Change |
| --- | --- |
| T1 | A person's entries in `text-typing` (the old `insert-keys`) no longer apply in terminals, so those keys reach the program there. Entries meant for both go in `typing` |
| T2 | A person's `null` in `text-typing` no longer affects terminals; a `null` in `typing` affects both |
| T3 | Outside a persistent session, `Shift-Left`/`Shift-Right` in text Insert do nothing instead of reporting that no persistent session is available (the entry's condition is false). Terminals unchanged |
| T4 | A person's own `pass-to-buffer` mode used in a terminal is routed by its own table, not by the Insert-role mode's claims |
| T5 | `terminal-insert`'s effective table no longer lists text-editing keys that never ran there: help, hints, `:describe-key` and export show the shorter table |
| T6 | With every `Window …` entry removed in `terminal-insert`, `Ctrl-w` reaches the program in every reader; today help and admission still counted it as taken |
| T7 | `Window` set to a printable key: refused through the typing text rule (each typing entry it spells is refused, so the override is dropped) rather than by a one-key prefix rule |
| T8 | A binding whose first key is a text key in a typing table (`j k` in `insert`) is refused; today it loads and loses the typed characters (section 2) |
| T9 | Direct-route-only captures disappear (`Alt-Ctrl-4` and the like were never captured in dispatch) |
| T10 | Under `keys.preset: null`: `Ctrl-\`, `Ctrl-4` and the fast pane keys are no longer kept, and the terminal copies of window, copy and session keys are gone (section 6) |

### 1.9 Tests that pin today's behaviour

- `src/tests/scoped_bindings.rs`:
  `terminal_insert_actions_claim_only_effective_scoped_keys_and_prefixes`,
  `terminal_first_key_routing_preserves_all_default_modifier_policies`,
  `terminal_window_tombstone_suppresses_capture_only_after_last_descendant_removed`,
  `terminal_help_and_routing_follow_scoped_remaps_and_removals`,
  `terminal_insert_rejects_text_editing_actions`.
- `src/app/tests/guide_examples.rs`:
  `the_special_prefixes_have_the_limits_the_text_names`,
  `the_terminal_example_keeps_and_gives_back_the_keys_it_names`,
  `without_a_preset_the_keys_the_table_names_stay`.
- `src/keymap/configured.rs`: `without_defaults_terminals_keep_their_insert_keys`,
  `terminal_copy_admission_follows_the_effective_registry`,
  `invalid_window_and_conflicting_rules_are_rolled_back`,
  `without_defaults_prefix_conflicts_are_reported_as_they_are`.
- `src/keymap.rs`: `terminal_insert_ctrl_w_registers_terminal_window_actions`.
- `src/key_hints.rs`: `configured_window_prefix_opens_insert_hints_from_canonical_input`.
- `src/cli.rs`: `live_jump_labels_own_the_window_prefix_in_insert_mode`,
  `frontend_observes_the_configured_window_prefix_in_insert_mode`.

The modifier-grid test is kept and rewritten as the equivalence proof of
1.5; the others are rewritten to the table form.

## 2. Key hints while typing

**Rule.** In a typing mode (`unbound-keys` is `pass-to-buffer` or
`overwrite`), with nothing pending, a key opens hints when the current mode's
effective table binds it as a prefix (lookup `Prefix`; `ExactAndPrefix` is a
validation error in one table). Once a sequence is pending, every key is
observed, as today.

Code:

- `App::key_hint_mode_for_key`: replace `key == window_prefix()` with
  "`lookup_named(current_binding_mode(), key)` is a prefix with a true
  condition".
- `KeyHintState::observe_at_named`: replace the `window_prefix()` comparison
  with the same lookup through `self.lookup`.
- `validate.rs`: `observes_hints` becomes true for every sequence in a typing
  mode, so hint-scroll keys are reserved after the first key of any typing
  sequence, as in Normal and Select. No default sequence is affected (the
  `KeyHints` defaults are not second keys of any `Window` entry) **[assumed;
  the 2a dumps confirm]**.

**Printable prefixes.** Today nothing refuses a text key as the first key of a
typing binding **[code: no check in `actions::parse_rule_in`,
`scopes::validate_keys`, `validate.rs`]**, and the grammar loses text with one:
a pending `j` followed by an unbound key reports "No binding" and drops both,
and a composed `Text` event drops the prefix (`src/input_grammar.rs`)
**[code]**. Rule: in a typing mode, a key that would type a character (the
grammar's own test: `Char` without Control, Alt or Super, Space included) may
not be the first key of a binding; the entry is refused and reported. Later
keys of a sequence may be anything except the reserved `Esc`/`Backspace` and
hint-scroll keys, because the first key already left text input. A
`jk`-style escape with replay of the held text is a possible follow-up, not
part of this plan.

**Typed text and a pending prefix.** Unchanged: while a prefix is pending, keys
belong to the grammar; an unbound continuation reports "No binding" and types
nothing. This is today's behaviour of the window key.

**PTY.** Under R the key that opens hints is exactly a key taken from the
program, so hints and routing cannot disagree. While a prefix is pending
nothing reaches the PTY (the gate requires an empty pending sequence).

**Completion.** Completion passes unbound keys on; a prefix pressed with the
completion menu open becomes pending and opens hints, as `Ctrl-w` does today
(`observe_key_or_text_hint` in `src/cli.rs` skips only input overlays, and
completion is not one) **[code]**. No change.

**Macros.** While a macro replays, hints are cleared and keys forwarded
(`macro_replay_pending`) **[code]**. Recording stores keys, so a prefix is
recorded as its keys. No change.

**Behaviour change.** H1: a person's prefix in a typing table opens hints;
today only the window key does (`the_special_prefixes_have_the_limits_the_text_names`
asserts `F5` gets none **[test]**). By default nothing differs: no other
prefix exists in either preset's typing tables **[code]**.

## 3. The leader in lists and merge reviews; the condition set

### 3.1 Entries

All are preset entries (the Runyte preset writes them; the Vim preset
inherits them).

| Table | Entry | Replaces |
| --- | --- | --- |
| `list` (and `session-manager`, which inherits it) | `Leader: { steps: [list-close], when: input-empty }` | `App::list_leader_active`, the `registry_key` rewrite to `Esc` and `ListInputAction::ConsumedLeader` in `list_input_action` (`src/app/language_workflows.rs`); the legend's leader in `src/app/presentation.rs` |
| `git-merge-review` | `Leader: git-review-cancel` | `Bindings::merge_input`'s rewrite to `Esc` (`src/keymap/ui/merge.rs`), whose `Esc` entry is `git-review-cancel` |
| `git-merge-detail` | `Leader: git-review-back` | the same rewrite; `Esc` is `git-review-back` there |
| `git-merge-input` | none | used only while the input is focused (`App::merge_scope`, `MergeReview::input_focused`), when the leader is `None` today **[code]** |
| control `plugin-manager-actions` (stage 5) | `Leader: { steps: [cancel], when: input-empty }` | `lookup_with_leader(PluginManagerActions, key, space_dismisses_input_overlay())` |
| none | — | the overlay rewrite `legacy_key` in `App::handle_key_stroke`: every owner for which `space_dismisses_input_overlay` can hold is dispatched before that line or before `handle_key_stroke` **[code; assumed dead, confirm by deleting it with the suite green]** |

Removed with them: the `leader` parameter of `merge_input`,
`merge_reset_label` and `Keymap::merge_binding_reachable`; the leader
arguments at `src/help.rs` (merge rows), `src/app/git_merge_review.rs`
(`review_key_hint`, `merge_input_route`); both leader checks in
`scopes::validate_keys`; the hover label exclusion in `hover_accept_label`
(dead: `hover_accepts_key` requires no input overlay, and every branch of
`space_dismisses_input_overlay` that returns true implies one **[code]**).

`scopes::validate_keys` refuses an unmodified Space or digit as a list's first
key **[code]**. The new rule: a text key as the first key of an entry in a
list that takes filter text is refused unless the entry has
`when: input-empty`; digits stay refused (structural session numbers).

Interim: lists are single-key until 5h, so until then an override that makes
`Leader` several keys breaks the `list` entry and is dropped by the ordinary
override rule.

### 3.2 Conditions

Syntax: a member `when:` on the mapping form of a binding value, beside
`steps`; one condition per entry, no expressions. Semantics, uniform across
editing, list and control tables:

- Evaluated when the entry's first key is pressed.
- When false, the table has no entry for that key: the key is unbound there,
  typed if it is a text key, and the search does not fall back to an inherited
  entry for the same key.
- Hints show the entry only while it holds; help lists it with its condition.
- Way-out checks ignore conditional entries (as `enters_normal` already
  ignores conditional programs).
- Flow verification treats a conditional entry as possibly absent
  **[assumed; confirm in `src/keymap/flow.rs`]**.

The complete set the roles need:

| Condition | True when | Used by |
| --- | --- | --- |
| `input-empty` | The surface reading the key has no text field, or its text field is empty. Picker and finder: `picker.query.is_empty()`. List (and a control over a list): `!list.accepts_filter_input() \|\| list.filter.is_empty()`. Prompts and other text-taking controls: their line is empty | `list`, `file-picker`, `finder`, `plugin-manager-actions`; available to a person in prompts |
| `persistent-session` | `App::persistent_session` | `typing` entries `Shift-Left`, `Shift-Right` |

Not needed, because a table already expresses them:

- *Merge input focused*: the focused state reads `git-merge-input`, which has
  no `Leader` entry.
- *Exact-text confirmations* (`exact_confirmation_accepts_space`: branch
  switch, typed branch deletion, typed worktree removal, merge input): the plan
  splits `text-confirmation` into a typed-name table, where Space is text and
  no `Leader` entry may exist, and a yes/no table with an unconditional one.
- *`space_dismisses_input_overlay` in confirmations*: unconditional entries.

`space_dismisses_input_overlay` and `exact_confirmation_accepts_space`
disappear once stage 5 is complete.

### 3.3 The 19 controls (stage 5)

| Entry | Tables |
| --- | --- |
| `Leader: cancel` | `context-actions`, `path`, `path-actions`, `program-actions`, `buffer-actions`, `terminal-actions`, `session-actions`, `list-close`, `provider-reload`, `provider-overwrite`, `confirmation`, `stash-confirmation`, `filesystem-confirmation`, `tree-destination` (digits only, so Space is not text) **[code]**, `tree-delete`, the yes/no table of `text-confirmation` |
| `Leader: { steps: [cancel], when: input-empty }` | `file-picker`, `finder`, `plugin-manager-actions` |

Precedence: today the leader overrides any default at its key (`add_leader`),
except that provider overwrite keeps `Enter` as accept. Under tables, a
`Leader` expansion that lands on a key an editor entry binds to a different
action in the same table is a conflict: the override is reported and dropped.
That reproduces the provider rule and replaces
`provider_repeat_suppressed`'s `Enter`-as-leader branch
(`src/app/plugin_provider_overwrite.rs`), which becomes "suppress the repeat of
a key whose entry is a decision", decided in 5f.

### 3.4 Behaviour changes (section 3)

| # | Change |
| --- | --- |
| L1 | In a list, Space no longer follows `Esc`: rebinding `Esc` does not change it, and nulling `Esc` no longer turns Space into a swallowed key. `Leader: null` in `list` removes it; Space is then filter text (or unbound in a report) |
| L2 | In a merge review, the leader pressed while a person's sequence is pending drops the pending keys instead of cancelling the review (it no longer resets and continues as `Esc`). No default sequence exists there |
| L3 | Merge-review and list entries may contain the leader key at later positions; today refused or unreachable |
| L4 | A confirmation opened over a picker with a query, or over a filtered list, is cancelled by the leader; today `space_dismisses_input_overlay` returned false there |
| L5 | `Leader` set to a key that a control binds to another action (`Enter`, a navigation letter such as `j`) is refused as a conflict; today the leader took precedence there |

Tests that pin today's behaviour: `configured_list_leader_follows_escape_and_consumes_tombstones`,
`list_hints_resolve_named_leader_before_advertising_acceptance`,
`configured_leader_dismisses_an_empty_picker_and_space_becomes_query_text`,
`shifted_character_leader_uses_canonical_input_for_overlay_ownership`
(`src/app/tests/search_and_pickers.rs`); `configured_leader_is_owned_by_the_app_and_space_becomes_insertable`
(`src/app/tests/mod.rs`); `configured_plugin_manager_return_removal_restores_literal_leader_without_escape_alias`;
`configured_confirmation_leader_and_covering_owner_agree_with_approval_and_hints`,
`filesystem_permanent_choice_preserves_raw_modifiers_and_leader_precedence`;
`tree_delete_structural_masks_and_inherited_leader_match_the_presented_hint`;
`provider_overwrite_enter_precedes_leader_and_raw_control_shift_c_stays_inert`;
`provider_reload_enter_leader_keeps_inherited_repeat_guard_and_explicit_cancel_can_repeat`;
`configured_leader_is_an_inherited_menu_cancel_without_rewriting_other_owners`,
`hover_acceptance_respects_pending_sequences_operands_and_leader`;
`src/tests/ui_bindings.rs` (`replacing_cancel_restores_keys_covered_by_the_inherited_leader`,
`leader_masking_a_default_spelling_still_teaches_a_surviving_modifier_alias`,
`conditional_picker_leader_restores_the_configured_map_and_its_hints`,
`session_navigation_defaults_preserve_modifiers_and_do_not_inherit_leader`,
`provider_explicit_aliases_use_normal_canonical_matching_but_default_leader_stays_canonical`,
`provider_overwrite_authored_acceptance_can_keep_its_leader_precedence`);
the merge tests in `src/keymap/ui/merge.rs`.

## 4. "Cannot be bound alone" and "rejected if executable"

Today **[code]**:

- `scopes::validate_keys`: a non-null one-key entry equal to the leader in a
  global table (`normal`, `select`, `modal-keys`, …) in Normal or Select is
  refused ("reserved for the leader prefix"); a list or merge-review entry
  containing the leader is refused.
- `compile_checked`: once no other violation is left, a window key executable
  in any of the four modes, or a leader executable in Normal or Select, is
  rejected and restored, unless it is the base's own key and binding.

After D14, two ordinary rules cover them:

1. **Same table**: `Leader` (or `Window`) as an exact entry where the table
   also has `Leader …` is `ViolationKind::ExactAndPrefix` (`validate.rs`, per
   named mode) **[code]**.
2. **Child table**: a leaf in a child table hides the inherited entries it
   begins (`named::Tables::indices`) **[code]**. For a person's entry this is
   the designed meaning, as for `normal: {g: x}` hiding the Goto menu. For a
   variable override, the plan's rule applies: an override that makes a
   binding unreachable is reported and dropped. "Unreachable" must be defined
   to include this shadowing: a binding in the effective table of some mode
   under the defaults that is absent under the override.

Coverage:

| Today | After |
| --- | --- |
| `Leader: q` while `help` binds `q: close` → rejected (executable in Normal) | `help`'s leaf `q` hides `q …` there → unreachable → override dropped |
| `Window: Ctrl-n` with the Vim preset's `insert` leaf `Ctrl-n` → rejected (executable in Insert) | the leaf hides `Window …` from `typing` in Vim's Insert → dropped |
| `Window` executable in a mode that inherits no `Window` entry → rejected | accepted: nothing is shadowed, and no role acts there any more |
| `normal: {Space: x}` → refused | accepted; hides every `Leader` entry in Normal and Select, like any key. No lock-out: `:` opens the palette in both presets (`modal-keys`) **[code]**; under `preset: null` the way-out checks apply |
| `modal: {Space: x}` → refused | `ExactAndPrefix` with the preset's `Leader …` in the same table → that entry reported |
| `Window` an unmodified character → refused | each `typing` entry it spells is a text-key violation → dropped (T7) |

What is lost: the refusal of a person's lone leader entry in a child table
(it now hides the menu silently, as any key does) and the rejection of a key
executable where no entry of the variable is visible. Neither guarded
anything once no role acts before a key is bound under the prefix
(the comment in `compile_checked` gives exactly that role as the reason)
**[code]**. Tests: `invalid_window_and_conflicting_rules_are_rolled_back`
and the `leader prefix rejected` / `window prefix rejected` cases in
`src/keymap/configured.rs`, `the_special_prefixes_have_the_limits_the_text_names`.

## 5. One key only: every reader

`Keymap::leader()` and `Keymap::window_prefix()` (`src/keymap.rs`) and the
`leader`/`window` fields set by `with_spelling_metadata`:

| Reader | Today | After | Stage |
| --- | --- | --- | --- |
| `src/keymap/terminal_input.rs` (claims, fallback) | window routing | deleted (rule R) | 4d |
| `src/app/input.rs` `key_hint_mode_for_key`; `src/key_hints.rs` `observe_at_named` | window opens typing hints | prefix lookup (section 2) | 4d |
| `src/app/input.rs` `legacy_key` | leader → `Esc` | deleted | 4c |
| `src/app/input.rs` `hover_accept_label` | leader excluded | deleted (dead) | 4c |
| `src/app/language_workflows.rs` `list_leader_active`, `list_input_action` | leader as `Esc` | `list` entry | 4c |
| `src/app/presentation.rs` list legend | leader advertised as close | ordinary label of the conditional entry | 4c |
| `src/app/git_merge_review.rs`, `src/help.rs` merge rows, `src/keymap/ui/merge.rs` | leader parameter | parameter removed; entries | 4c |
| `src/keymap/scopes.rs` `validate_keys` | two leader refusals | removed (section 4) | 4c |
| `src/keymap/configured.rs` `compile_checked` executable checks; `Parsed`/`Resolution` `leader`, `window`; `export_base` | roles, rollback order | override rollback by unreachable/conflict; effective variable table | 4b |
| `src/keymap/actions.rs` `parse_rule_in`, `sequence_for` | `Leader`/`Window` tokens | variable table lookup | 4a |
| `src/keymap/export.rs` | writes `leader`, `window` | writes `keys.variables` that differ or are new | 4a/4b |
| `src/config/key_sources.rs` | `leader`, `window` paths | `variables.NAME` | 4a |
| `src/app/action_discovery.rs` | `:describe-key` sources; terminal "reaches the program" | `keys.variables.NAME` and its chain; "unbound in this mode, so it reaches the program" | 4a, 4d |
| `src/keymap/configured.rs` `ui::compile(section, leader)` and `Bindings::with_leader`, `add_leader`, `inherits_leader`, `inherited_leader`, `lookup_with_leader`'s flag, `label_with_leader`, `compact_label_with_leader` (`src/keymap/ui.rs`; callers in `src/ui.rs`, `src/app/presentation.rs`, `src/app/directory_tree.rs`, `src/app/language_workflows.rs`, `src/app/input.rs`) | leader cancel in 19 controls; labels | entries with conditions; one label function that evaluates conditions against the current state. Until then, interim: the one-key expansion of `Leader`, or none | 5 (interim from 4b) |
| `src/app/plugin_provider_overwrite.rs` `provider_repeat_suppressed` | `Enter` as leader | decision-key repeat rule | 5f |
| `src/key_spelling.rs` markers | default → effective map | unchanged mechanism; the map comes from expansion | 4a |
| `src/key_spelling.rs` stale-literal test (literal `Space`, `Ctrl-w`) | headed by the two keys | headed by any multi-key variable default | 4a |
| `src/help.rs` | `{prefix:Ctrl-w}` markers; a comment that the leader closes the session manager | markers unchanged; comment and prose rewritten | 4, 7 |
| `src/manual.rs` | "shortcuts follow the configured leader"; "another bare {prefix:Space} closes it" | prose naming the entries | 7 |
| `src/tutorial.rs` `MotionHints` | literal `gh`, `ge` | markers | 4 |
| `src/about.rs` | markers | none | — |
| `src/command/discovery.rs` `copy-key-binding` | effective sequence | authored spelling preferred | 4a |
| `src/protocol/`, `src/snapshot.rs`, `crates/` | no reader **[code: no match]** | none | — |

Summary: the routing, hint, list, merge, validation and rollback readers
disappear; export, discovery and key sources read the variable table ("the
spelling of this binding"); labels read entries. Once stage 5 removes the
interim, `leader()` and `window_prefix()` and both fields are deleted
(`window_prefix()` already at 4d). Variables of several keys need nothing more
from any reader.

## 6. `keys.preset: null` and the way-out checks

### 6.1 What survives today

`actions::without_defaults` removes global-scope bindings in Normal, Select,
Insert and Replace (`BIND_MODES`) that `bind` could recreate. It keeps
specialized buffer-type tables, list tables, `Ctrl-\`/`Ctrl-4` and the fast
pane keys (`is_default` exceptions), the leader and window namespaces, and
terminal copies of removed bindings headed by `Ctrl-w`, of copy and of session
navigation **[code]**. The leader and window key keep their values.

`missing_way_out` checks, only under `preset: null`: the palette from the text
buffer type's Normal-role mode, and a way to Normal from its Select, Insert
and Replace modes; a failure recompiles the section with the preset and
reports it (`src/keymap/configured.rs`) **[code]**.

### 6.2 What rests on the leader or window key

| Guarantee | Provided today by |
| --- | --- |
| Palette from text Normal | checked |
| Normal from text Select, Insert, Replace | checked |
| Normal from typing in a terminal | `is_default` keeps `Ctrl-\`/`Ctrl-4` (a named key, not the leader or window) |
| Another pane from a terminal | **only the window key**: the terminal copies of `Ctrl-w …` |
| Closing a list | the list's `Esc` entry (lists survive). The leader is an alias of `Esc`, so it never adds a way out |
| Closing a menu or confirmation | built-in `cancel` keys. The leader is an extra key, skipped when `cancel` is reassigned (`ui::compile`) **[code, inventory 0c 5.1]** |

### 6.3 After D14

Rule for the preset's variables: **`keys.preset: null` removes keys, not
variables.** The preset's variables stay declared at their defaults, overridden
by the person's values, because entries spelled with them survive
(`terminal-insert`'s `Window t`, the `terminal` table's `Leader c p`, the list
and control `Leader` entries) and because a preset-less configuration may
still write `Leader x`. No guarantee rests on them.

Removed: the `is_default` exceptions for the terminal escape and the fast pane
keys, `reaches_terminal_input`, `terminal_copies`, `terminal_keys`, and the
special keeping of two namespaces (menus follow their keys; a menu whose keys
survive in a specialized table keeps its title, as `name_scoped_prefixes`
does today).

Minimal additional checks:

| Check | Definition |
| --- | --- |
| C3 | From each typing mode of the terminal buffer type (its Insert and Replace roles), an unconditional binding whose program ends by entering the terminal's Normal-role mode (`enters_normal`, with the terminal's role in place of text's) |
| C4 | From the terminal's Normal-role mode, an unconditional binding that opens the palette; pane commands are reachable from the palette **[assumed; confirm `pane-focus-*` are palette commands]** |

C3 and C4 replace the terminal copies as the way from a terminal to another
pane, and the `Ctrl-\` exception as the way out of terminal typing. They run
on expanded keys and ignore conditional entries.

Overlays need no new check for D14: built-in control entries (D16) and list
entries survive, and the leader never provided a way out the `Esc`/`cancel`
entries did not. Recommended separately, because stage 5 makes every control
fully editable: a person's change that leaves a modal control or a list with
no entry that closes it is reported and that change is dropped. This is not
required by D14.

A stronger variant, not minimal: C1 to C4 for every buffer type in
`buffer-types`. It would refuse configurations that bind the palette only in
`normal`; worth deciding in stage 7 with the guide.

## 7. Stages, commit order and sizes

Every commit leaves the tree green.

| Order | Commit | Stage | Size |
| --- | --- | --- | --- |
| 1 | `keys.variables`, expansion, presets written with variables; variables survive `preset: null`; `leader()`/`window_prefix()` return the one-key expansions | 4a | plan's |
| 2 | `leader`, `window`, `rebind` removed; executable checks replaced by "unreachable or conflict" override rollback (section 4); export writes variables | 4b | plan's; the rollback definition is medium |
| 3 | Conditions in editing and list tables (`when:`, `input-empty`); `list` and merge entries; removal of the list, merge, overlay and validation leader code | 4c | medium |
| 4 | Preset restructure: `typing`/`text-typing`, `persistent-session` on `Shift-Left`/`Right`, fast-pane overlay into both; old routing untouched, so routing is unchanged (proved on the modifier grid) | 4d-1 | medium |
| 5 | Text-key-first refusal in typing tables | 4d-1 | small |
| 6 | `preset: null` exceptions and terminal copies removed, with C3 and C4 | 4e | small–medium |
| 7 | Rule R: routing becomes one lookup; claim index, fallback, `terminal_clipboard_key` deleted; admission and help follow; tests rewritten | 4d-2 | small–medium (mostly deletion and tests) |
| 8 | Hints for any typing prefix; hint-scroll reservation generalised | 4d-3 | small |
| 9 | Optional `terminal-send-key` | 4d | small |
| 10 | Per control family (5c menus, 5d confirmations, 5e pickers, 5f provider and plugin manager): that family's `Leader` entries with conditions, replacing `inherits_leader` for its owners; 5f also the repeat rule | 5 | small each |
| 11 | Interim leader in `ui::compile` removed; `with_leader`, `add_leader`, `lookup_with_leader`'s flag, `label_with_leader`, `space_dismisses_input_overlay`, `exact_confirmation_accepts_space`, `leader()` deleted; control-closing check | 5i | small–medium |

Order 6 must not follow 7 alone: removing the terminal copies without C3 and C4
would let a preset-less keymap trap a person in a terminal. Writing each
family's `Leader` entries with the family, rather than all in 5i, keeps every
family commit's behaviour equal to today's.

**Riskiest piece:** commits 4 and 7, the terminal routing. They change which of
a person's keys reach their shell (T1, T2, T4), and an error there is a
lock-in inside a terminal or a lost shell key. Second: the "unreachable"
definition in commit 2, which carries the no-lock-out duty of the executable
checks.

## 8. Obstacles and deviations

No hard obstacle: every role becomes an entry or a general rule, and nothing
needs to know which key is the leader or the window key. Three statements in
the plan must change:

1. **"Both exist under `keys.preset: null`: No."** Entries spelled with
   `Leader` and `Window` survive `preset: null` (specialized tables, list and
   control entries), so the variables must stay declared. Smallest deviation:
   "the preset's variables stay declared under `preset: null`; no guarantee
   rests on them". The alternative, dropping every surviving entry spelled
   with an undeclared variable, also drops `terminal-insert`'s window keys and
   Space closing a picker.
2. **D16 covers editor entries only.** The `Leader` entries in control tables
   are preset entries (the leader is a preset name), layered between the
   editor's entries and the person's; they survive `preset: null` with the
   variables (point 1).
3. **Conditions are needed in editing tables**, not only in control and list
   tables, for `persistent-session`. The alternative is to drop the condition
   and take `Shift-Left`/`Shift-Right` from the program in terminals always,
   which changes standalone terminals.

Interim limits on `dev` only: until 5i the `keys.ui` leader cancel uses the
one-key expansion of `Leader`; until 5h (lists) and 5a (controls) an override
that makes `Leader` several keys is dropped by the ordinary rule, because a
single-key table spells it.
