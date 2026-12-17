<!-- SPDX-License-Identifier: MPL-2.0 -->
# Stage 0a, part 2: control executors, approval gates and the cost of sequences

Read at `dev` 03464cc3. Every statement is marked **(read)** when it was
verified in the source named, or **(assumed)** when it is inferred from a
pattern seen elsewhere and not read for that owner.

## Summary

- Every `keys.ui` owner resolves exactly one `KeyStroke` to at most one
  `ui::Action` through `ui::Bindings::lookup` or `lookup_with_leader`
  (`src/keymap/ui.rs`) and matches the result in a hand-written executor. No
  executor has a step loop. **(read)**
- Two surfaces already run key sequences and multi-step programs, and they are
  the precedent for this stage: the **list layer** and the **merge review**,
  both through `src/app/owner_program.rs` (`run_owner_program`). The merge
  review also keeps prefix state (`merge_ui.keys`) next to typed text. Context
  review keeps a narrow prefix state (`surface.pending_keys`) for borrowed
  motions. Native preview has a sequence table in the frontend. **(read)**
- `owner_program.rs` already enforces the rule this plan needs:
  *only a binding's first step may approve*, a following approving step is
  refused with "… approves this choice and must be the binding's first step",
  an approving step ends the binding, and the physical-input flag is cleared
  after the first step. Tests: `src/app/tests/owner_program.rs`
  (`only_a_first_step_gives_a_language_server_permission`,
  `only_a_first_step_carries_the_authority_of_its_key`,
  `only_a_first_step_approves_a_merge_review`). **(read)**
- 34 of the 45 owners are modal controls for which sequences and several
  actions are coherent. 11 are not controls in that sense (grammar adjuncts,
  transparent layers, frontend-local tables) and should stay single-key,
  single-action entries. **(read, classification proposed)**
- The order in which surfaces take input is written out separately in about
  thirteen functions. A shared sequence mechanism needs one input-owner router
  first; this is the largest hidden cost of stage 5. **(read)**

## 1. Owner executors

Legend: *Lookup* is how the action reaches the executor. *Prefix* is existing
pending-sequence state. *Close/stack* is what happens to state on dismissal or
when another surface covers it. Unless stated, dispatch is
`handle_key_stroke` in `src/app/input.rs`, which tests surfaces in a fixed
order and returns at the first open one, so a covered surface keeps its state
and receives nothing until it is uncovered. **(read)**

| Owners | Executor (file, function) | Lookup | Prefix | Close / stack |
| --- | --- | --- | --- | --- |
| `pane-resize`, `pane-merge` | `src/app/pane_resize.rs`, `handle_resize_input` | `lookup(owner, key)`, enum match | none | Preview taken out and dropped on `cancel`/`accept`; reached from `handle_frontend_input_owned` before every other owner, so nothing stacks over it (read) |
| `pane-move` (and `pane-resize` for floating placement) | `src/app/pane_move.rs`, `handle_placement_input` | `lookup`, enum match | none | Same as above (read) |
| `completion` | `src/app/language_workflows.rs`, `handle_completion_key`, called from the Insert path | `lookup`, enum match; returns `false` to let the key fall through to Insert | none | `self.completion = None`; `cancel-or-continue`, `dismiss-and-continue` and every unbound key continue into the editor by design (read) |
| `context-actions` | `language_workflows.rs`, `handle_context_action_key` | `lookup`, enum match; fallback matches the preset mnemonic `action.mnemonic == key.canonical_for_binding()` | none | `context_action_menu = None` (read) |
| `path` | `language_workflows.rs`, `handle_path_popup_key` | `lookup`, enum match | none | `path_popup = None`; `open-actions` stacks `path_action_menu` over it (read) |
| `path-actions` | `language_workflows.rs`, `handle_path_action_key` | `lookup`, enum match; fallback matches fixed letters `r`/`s` from `PathClipboardTarget::mnemonic`, any modifiers | none | `path_action_menu = None` (read) |
| `program-actions` | `src/app/input.rs`, `handle_program_action_key` | `lookup`, enum match | none | `program_action_menu = None`; it sits over the program prompt (read) |
| `buffer-actions`, `terminal-actions`, `session-actions` | `language_workflows.rs`, `handle_buffer_action_key`, `handle_terminal_action_key`, `handle_session_action_key`, reached through `handle_list_key` | `lookup`, enum match | none; but `close_armed` / `force_armed` is a two-press confirmation state | Menu set to `None`; the list below survives (read) |
| `plugin-manager-actions` | `language_workflows.rs`, `list_input_action` (returns `ReturnToManager`) | `lookup_with_leader`, compared to `cancel` | none | Adjunct of the list layer, which is single-key (`validate_keys`: "list bindings require one key") (read) |
| `command-prompt` | `input.rs`, `handle_command` and `handle_prompt_action` | `lookup(prompt_ui_owner(), key)`, enum match; unbound `Char` without Ctrl/Alt is typed | none | `close_prompt`; a prompt opened by an editor program resumes or cancels that program (`prompt_continuation`) (read) |
| `text-prompt`, `path-prompt`, `program-prompt` | `input.rs`, `handle_search_prompt` and `handle_prompt_action` | as above | none | as above (read for the head of the function; the remainder assumed to follow the same shape) |
| `file-picker`, `finder` | `input.rs`, `handle_picker`, `handle_resource_picker` | `lookup_with_leader(owner, key, query.is_empty())`, enum match; unbound `Char` without Ctrl/Alt/Super is typed | none | `close_file_picker` (read) |
| `session-directory`, `session-inventory` | `src/app/workspace_workflows.rs`, `handle_session_directory_key`, `handle_session_inventory_key` | `lookup`, match on `(action, key.code)`; typed characters in the fallback | none | Chooser taken; inventory restores the saved session list (read) |
| `confirmation`, `stash-confirmation`, `text-confirmation`, `filesystem-confirmation` | `input.rs`, `handle_fs_confirmation`, `handle_directory_reload_confirmation`, `handle_file_reload_confirmation`, `handle_git_discard_confirmation`, `handle_branch_deletion_confirmation`, `handle_branch_switch_confirmation`, `handle_pull_rebase_confirmation`, `handle_worktree_removal_confirmation`, `handle_buffer_discard_confirmation`; `src/app/git_workflows.rs`, `handle_git_stash_confirmation` | `confirmation_action` = `lookup_with_leader(confirmation_ui_owner(), key, space_dismisses_input_overlay())`; `P` matched literally in `filesystem_permanent_choice`; typed confirmations edit text through `edit_confirmation_text` | none | Each confirmation is its own `Option` field set to `None`; `confirmation_ui_owner` picks the topmost by a fixed order (read) |
| `tree-destination`, `tree-delete` | `src/app/directory_tree.rs`, `handle_tree_destination_key`, `handle_tree_delete_key`, `tree_delete_choice` | `confirmation_action`; digits are an operand (`destination.digits`); `y Y n N` matched literally when no Ctrl/Alt/Super | digits accumulate as an operand, not a key sequence | Field set to `None` (read) |
| `list-close` | `src/app/list_close.rs`, `handle_list_close_key` | `lookup`, enum match; refuses the key that opened it (`opened_by == Some(key)`) and any key that runs `list-close-target` | none | `list_close = None` (read) |
| `context-review` | `src/app/context_access.rs`, `handle_context_input` | `context_review_route` → `Owned` or `ReviewThenFallback`; the latter consults the **Normal editing table** for six scroll motions (`review_motion`); `x r n 1 2` matched literally | `surface.pending_keys` for borrowed motion prefixes such as `g g` | Surface taken; a decision field records grant or revoke; refuses all input while recording or replaying a macro (read) |
| `provider-reload` | `src/app/plugin_recovery.rs`, `handle_provider_reload_input` | `lookup`, enum match | none | Decision recorded; reached from `handle_frontend_input_owned` before the key path, only when `approval` is true (read) |
| `provider-overwrite` | `src/app/plugin_provider_overwrite.rs`, `handle_provider_overwrite_input` | `lookup`, enum match | none | Decision recorded; same entry conditions (read) |
| `plugin-confirmation`, `plugin-picker`, `plugin-form`, `plugin-choice`, `plugin-path-completion` | `src/app/plugin_interaction.rs`, `handle_plugin_input` with `plugin_input_route` | `lookup`, enum match; `plugin-path-completion` is layered over `plugin-form` when hints exist; typed text for plain or Shift characters | none | `finish_plugin_input`; host can replace the surface between keys (read) |
| `merge-acknowledgment`, `merge-prefix` | `src/keymap/ui/merge.rs`, `Bindings::merge_input`; `src/app/git_merge_review.rs`, `handle_merge_review_key` | Adjuncts of the `git-merge-review` / `git-merge-input` editing-scope tables: literal characters first, then acknowledgment editing, then the scoped table with sequences | `merge_ui.keys` (cleared on match, on mismatch, and by `merge-prefix` reset) | Review cleared in `src/app/git_merges.rs` (read) |
| `macro-replay` | `input.rs`, `handle_frontend_input_owned` | `lookup`, compared to `cancel` | none | Replay cancelled; every other key only reports progress (read) |
| `hover` | `input.rs`, `hover_accepts_key` | `lookup`, compared to `accept` | none | One-shot: any other key clears the popup and is processed normally (read) |
| `character-input` | `src/input_grammar.rs`, `translate_modal` | `lookup`, compared to `cancel` | the editor grammar's own operand state | Grammar adjunct (read) |
| `grammar-prefix` | `src/input_grammar.rs`, `translate_modal`; `src/key_hints.rs` | `lookup`, compared to `cancel`/`back` | cancels the editor's pending sequence | Grammar adjunct (read) |
| `key-hints` | `src/key_hints.rs`, `scroll_action`, `unconditional_hint_action` | `lookup`, client-side hint state | client-side `KeyHintState` | Grammar adjunct; runs in the client loop (`src/cli.rs`, `observe_editor_key_hint`) (read) |
| `context-launcher` | `input.rs`, `handle_key_stroke` | `lookup`, compared to `open-actions` | — | An editor key (Tab in modal editing), not a surface (read) |
| `native-window` | `crates/runyte-native/src/input_routing.rs`, `window_shortcut`; projection `ui::Bindings::native_window`, guard `src/app/native_input.rs`, `native_window_bindings` | Single-stroke `native_window::Bindings`, carried in the frame protocol as `WindowBinding` (`src/protocol/frame.rs`) | none | Frontend-local (read) |
| `native-preview` | `crates/runyte-native/src/preview.rs`, `preview_key`; projection `src/keymap/native_preview.rs` | Sequence table derived from the Media and PDF-pages tables, with this owner as a raw fallback layer; carried as `PreviewBinding` | frontend-local pending chord | Frontend-local (read) |

Observations:

- All executors share one shape: `let action = lookup(owner, key); match
  action { Some(A) => …, _ => raw fallback }`. Splitting each into
  `run_action(owner, action) -> StepOutcome` plus a raw-key fallback is
  mechanical, about 30 functions. **(read)**
- The surface order is restated in `handle_frontend_input_owned`,
  `handle_key_stroke`, `list_layer_reads_keys`, `has_single_line_text_input`,
  `handle_text`, `confirmation_ui_owner`, `input_requires_presented_approval`,
  `space_dismisses_input_overlay`, `fresh_physical_approval_key`,
  `handle_replayed_input`, `provider_ui_owner`, `editor_reads_keys` and
  `native_window_structural_key`. **(read)**

## 2. Approval gates

| Gate | File, function | What it checks | Tests |
| --- | --- | --- | --- |
| G1 Repeated events | `src/app/input.rs`, `handle_repeated_input`; `handle_frontend_input_owned` (drops a repeat for which `key_accepts_decision` holds, and every repeat while `list_close` is open); `src/app/presentation.rs`, `key_accepts_decision`, `confirmation_accepts`, `armed_menu_accepts` | A key the system repeats commits nothing: context `accept`, provider `accept`, plain Enter elsewhere, confirmation `accept`, `P`, `y`, armed menus, merge approval, list decisions | `src/app/tests/confirmation_repeat.rs` (all `a_held_key_*`, `the_held_key_that_opens_a_confirmation_does_not_accept_it`), `context_access.rs` (`repeated_enter_cannot_approve_but_repeat_navigation_remains_live`), `plugin_recovery.rs` (`provider_reload_enter_leader_keeps_inherited_repeat_guard_and_explicit_cancel_can_repeat`), `owner_program.rs` (`a_repeated_key_never_gives_a_language_server_permission`) |
| G2 Presented frame | `src/workspace/host.rs`, `accepts_frontend_input`; `presentation.rs`, `input_requires_presented_approval`; `context_access.rs`, `context_input_requires_presented_approval`, `note_context_presented`; `plugin_interaction.rs`, `plugin_input_requires_presented_approval` | While a decision is pending, a key that would commit it is admitted only if the client painted the current frame; context review also requires the whole grant to have been shown at the current top and room ≥ 80×22 | `src/app/tests/context_access.rs` (`small_or_stale_frontend_cannot_approve_and_literal_spelling_is_unambiguous`, `configured_context_review_acceptance_requires_fresh_presented_physical_input`), `src/app/tests/merge_review_keys.rs` (`an_approval_under_a_list_question_waits_to_be_drawn`), `src/workspace/host/tests/plugin_frontend_presentation.rs` |
| G3 Physical input | `input.rs`, `handle_input` → `fresh_physical_approval_key` sets `plugin_physical_input`; `plugin_interaction.rs`, `handle_plugin_input` (`fresh && submission`); consumed in `plugin_workflows.rs`, `submit_plugin` and plugin validation (`native_handoff_allowed`, Windows) | Plain Enter, or an explicitly configured `accept` (prompt) or list accept, counts as physical approval for a native handoff | `src/workspace/host/tests/plugin_handoffs_windows.rs`, `src/app/tests/plugin_validation.rs`, `owner_program.rs` (`only_a_first_step_carries_the_authority_of_its_key`) |
| G4 Macro origin | `context_access.rs`, `request_context_access`, `handle_context_input`; `plugin_provider_overwrite.rs`, `show_provider_overwrite`, `sync_provider_overwrite`; `input.rs`, `handle_replayed_input` | Context, provider and plugin decisions refuse recording and replay; ordinary confirmations may be accepted by a macro | `context_access.rs` (`macro_replay_paste_and_modified_keys_cannot_approve`), `plugin_provider_overwrite.rs` (`provider_overwrite_macro_origin_remains_ineligible_after_recording_or_replay_ends`), `plugin_recovery.rs` (`provider_reload_macro_and_stale_queued_binding_are_refused_before_choice`), `confirmation_repeat.rs` (the macro half of `the_held_key_that_opens…`) |
| G5 Captured owner | `handle_frontend_input_owned` (`reload_owned_input`, `overwrite_owned_input` latch); `plugin_provider_overwrite.rs`, `sync_provider_overwrite`; `plugin_recovery.rs` | A stale surface's acceptance cannot approve a surface that replaced it | `plugin_provider_overwrite.rs` (`provider_overwrite_stale_surface_cancels_without_redirecting_approval`, `stale_provider_remapped_acceptance_cannot_authorize_an_unrelated_plugin_command`), `plugin_recovery.rs` (`stale_provider_reload_remapped_acceptance_does_not_approve_a_covering_confirmation`) |
| G6 Opening key | `list_close.rs`, `handle_list_close_key` (`opened_by`); G1 for confirmations | The key that opened a question does not answer it | `src/app/tests/list_close.rs` (`list_close_confirmation_requires_fresh_input_and_teaches_remapping`), `confirmation_repeat.rs` |
| G7 Two-press arming | `language_workflows.rs`, terminal `ForceKill`, session `ForceClose` | A destructive menu item needs `accept` twice | `src/app/tests/ui_list_menus.rs` (`configured_hidden_terminal_menu_close_arms_and_accepts_only_effective_key`), `confirmation_repeat.rs` (`a_held_key_kills_no_terminal`) |
| G8 First step only | `owner_program.rs`, `refuse_following_step`, `owner_step_goes_on`, `merge_review_key_approves`, `list_key_decides` | Lists (LSP permission) and merge review | `owner_program.rs` (see Summary) |
| G9 Captured targets | Each confirmation revalidates its captured revision, path, repository or plan on `accept` (e.g. `handle_file_reload_confirmation`, `handle_git_stash_confirmation`, `list_close` buffer revision) | Acceptance applies to what was shown | `src/app/tests/ui_confirmations.rs` |
| G10 Filesystem | `input.rs`, `apply_fs_confirmation`, `filesystem_permanent_choice`; `directory_tree.rs`, `tree_delete_choice`; `src/workspace/host/plugin_filesystem.rs` (`filesystem_accepted`) | Trash on `accept`/`y`, permanent on plain `P`; plugin plans reuse the native confirmation | `ui_confirmations.rs` (`filesystem_permanent_choice_preserves_raw_modifiers_and_leader_precedence`, `configured_plugin_filesystem_confirmation_retains_owner_and_acceptance_mode`), `confirmation_repeat.rs`, `src/app/tests/directory_tree.rs` |
| G11 LSP permission | A list (`ListAction::LspTrust`), already a table; G1, G2, G8 | — | `owner_program.rs`, `src/app/tests/language.rs`, `tests/security_storage.rs` |
| G12 Provenance | `explicitly_configured` at 15 call sites outside `ui.rs` (`input.rs`, `plugin_provider_overwrite.rs`, `context_access.rs`, `pane_resize.rs`, `key_hints.rs`, `keymap/ui/context_review.rs`, `keymap/ui/grammar.rs`, `keymap/native_preview.rs`); `lookup_with_leader` matches unconfigured defaults of provider, plugin, macro-replay and key-hints owners against the raw key | Whether a key is a default or the person's changes routing and physical status | `src/tests/ui_bindings.rs`, `plugin_provider_overwrite.rs` (`provider_overwrite_enter_precedes_leader_and_raw_control_shift_c_stays_inert`) |

### Gates that assume one key is one action

Every gate classifies one `InputEvent` by `lookup(owner, key)`. None knows a
pending prefix or a second step. Specifically **(read)**:

- `key_accepts_decision`, `confirmation_accepts`, `armed_menu_accepts`,
  `provider_accept_key`, `provider_repeat_suppressed`, `context_accept_key`,
  `plugin_input_requires_presented_approval`, `fresh_physical_approval_key`
  (prompt branch) and `refuse_lost_destination`'s `activating` for list menus.
- `list_close.opened_by` stores a `KeyStroke`.
- Literal option keys carry authority: `y`/`Y` (`tree_delete_choice`), `P`
  (`filesystem_permanent_choice`), `x` revoke
  (`context_input_requires_presented_approval`).
- Hard-coded fallbacks keep authority on a spelling rather than an action:
  `input_requires_presented_approval` ends with `Enter || (context && 'x')`
  (conservative: it gates more, grants nothing); `fresh_physical_approval_key`
  gives plain Enter physical status for every owner other than prompts and
  lists; `provider_repeat_suppressed` special-cases Enter as leader.
- Armed menus would be defeated by a binding `[accept, accept]`.

### What must hold

For **`accept` reached through a key sequence**:

1. Each classifier resolves *pending prefix + key* against the control table,
   not the key alone. Prefix keys commit nothing and need no presented frame;
   the completing key is classified exactly as a single key is today.
2. A completing key that is a repeat is refused (G1) and the prefix is reset.
3. The prefix is captured with the owner **and the instance** of the surface
   it was typed in. If the instance changes between keys (closed, replaced by
   the host, covered), the prefix is discarded before the next key is looked
   up, so a prefix typed for one question cannot complete over another (G5).
4. Non-key input (pointer, paste, text) discards the prefix, as context review
   does today.
5. `opened_by` records the binding's sequence (or binding identity), not a key.

For **`accept` as one step of several** (generalising `owner_program.rs`):

1. In a control whose `accept` approves (table below), an approving action is
   valid only as the first step. Loading reports any other position, and the
   driver refuses it at run time as `refuse_following_step` does.
2. An approving step ends the binding.
3. `plugin_physical_input` is cleared after the first step.
4. Every classifier uses the binding's **first** action as resolved now
   (`list_binding_first_action` precedent), so `[next, accept]` is classified
   as `next` and cannot approve.
5. Steps run only while the same control instance reads keys (rule R2 below).

Controls whose `accept` (or option) approves: `provider-reload`,
`provider-overwrite`, the five `plugin-*` owners, `context-review` (`accept`,
revoke), `confirmation`, `stash-confirmation`, `text-confirmation`,
`filesystem-confirmation` (`accept`, permanent delete), `tree-delete`
(`y`/`Y`), `list-close`, `terminal-actions` and `session-actions` when armed,
and `command-prompt` `accept` for the physical-handoff flag. `tree-destination`
digits are not an approval (`confirmation_accepts` returns `false`). **(read)**

## 3. Sequences in controls: design assessment

### Where prefix state lives

One field on `App`, shared by every control:

```rust
struct PendingControl {
    owner: ui::Owner,
    instance: u64,        // identity of the open surface
    keys: KeySequence,    // bounded, e.g. at most 4 keys
}
pending_control: Option<PendingControl>
```

The instance identity is computed per owner from state that already exists:
`confirmation_revision` (confirmations, list close, provider surfaces),
`prompt_revision` (prompts), `ListPicker::id` (list menus), the plugin
surface handle, the context surface attachment and identity, the pane
preview's existence. Where no identity exists, the opening code bumps a shared
`control_epoch`. **(proposed)**

### Router

`fn input_owner(&self) -> InputOwner` returns the surface that reads the next
key, in the order of `handle_frontend_input_owned` and `handle_key_stroke`.
The thirteen functions listed in section 1 are rewritten to call it. This is a
prerequisite: without it the pending prefix, the gates and dispatch can
disagree about who owns a key, which is exactly the class of fault the gates
exist to prevent. **(proposed; the duplication is read)**

### Resolution

`Keymap::control_lookup(owner, &KeySequence) -> Exact(&ControlBinding) |
Prefix | None`, where `ControlBinding { sequence, steps: bounded Vec<ui::Action>,
provenance }`. A shared `resolve_control_key(owner, key)` returns:

- `Pending`: prefix extended, nothing runs;
- `Run(binding)`: prefix cleared, the driver runs the steps;
- `Unbound(key)` with no prefix pending: the executor's raw fallback runs
  (typed text, operands, preset mnemonics);
- `Dropped`: a prefix was pending and the key does not continue it. The prefix
  and the key are dropped and the message line says so. Escape while a prefix
  is pending clears the prefix only. This matches the editor grammar; the
  merge review differs (its `reset-and-continue` re-dispatches Escape), and
  one rule should be chosen for both. **(proposed)**

### Typed text

Text-taking controls and their rules, from `Owner::structural` **(read)**:

| Owners | Text keys |
| --- | --- |
| Prompts (4), `session-directory`, `session-inventory`, typed `text-confirmation` | `Char` without Ctrl or Alt (Super types) |
| `file-picker`, `finder`, `plugin-manager-actions` (list filter) | `Char` without Ctrl, Alt or Super |
| `plugin-picker`, `plugin-form`, `plugin-path-completion` | plain or Shift `Char` |
| `merge-acknowledgment` | plain or Shift `Char` |

Rule: in a text-taking control, no key of a sequence, at any position, may be
a text key there. This is the rule `validate_keys` already applies to
`git-merge-input` (`src/keymap/scopes.rs`), and it keeps "typed text stays
text" absolute: a pending prefix can never swallow a character. A text key
typed while a prefix is pending is typed and clears the prefix. An inherited
entry that is a text key in a child control is skipped there and reported
once. **(proposed)**

### Key hints

The hint popup is client-side state (`KeyHintState` in `src/cli.rs` and
`src/ui.rs`), keyed by editing mode and scope, and it is cleared whenever an
overlay owns input. It cannot show a control prefix without knowing the
control's table. Two options: (a) the message line shows the pending keys and
the control's legend shows bindings by their full sequence, with no protocol
change; (b) a snapshot field carries the pending control keys and
continuations, which changes `src/snapshot.rs` and `src/protocol/`, against
the plan's non-goal. Recommend (a) for stage 5. Labels (`label`,
`compact_label`, `reachable_label`, `dismissal_label`) must spell sequences and
prefer a binding whose only step is the action, as
`git_merge_review.rs::review_key_hint` already does. **(proposed)**

### Macros and replay

Keys are recorded per `InputEvent` (`handle_input_action`), so a control
sequence records and replays key by key without special handling. The
deferral while `grammar.pending_sequence()` is non-empty exists for the
recording-stop key, which is an editor binding, and is not needed for control
prefixes. Owners that refuse replay (context, provider, plugin, list close)
continue to refuse it. Controls do not participate in `.`. **(read for
recording; consequences proposed)**

### The leader

In a table with `Leader: cancel`, the leader cannot start a sequence; this is
an ordinary exact-versus-prefix conflict once the leader's role is an entry.
Its conditions (picker or list with an empty query,
`space_dismisses_input_overlay`, typed confirmations) stay evaluated at lookup,
as `lookup_with_leader` does. In text-taking controls the leader (Space) is a
text key and is excluded from sequences by the text rule. **(read for current
behaviour)**

### Owners that should not take sequences

| Owner | Reason |
| --- | --- |
| `grammar-prefix`, `character-input`, `key-hints` | Adjuncts of the editor grammar: they cancel or scroll *its* pending state. A sequence that cancels a sequence is circular. |
| `context-launcher` | An editor key in modal editing, not a surface. |
| `macro-replay` | One cancel key while a replay runs. |
| `completion`, `hover` | Transparent: unbound keys continue into Insert or the editor by design. A prefix would need the swallowed keys replayed into the editor on mismatch. |
| `merge-acknowledgment`, `merge-prefix` | Adjuncts of the merge review, whose sequences live in its editing-scope table. |
| `native-window` | Frontend-local; single-stroke `WindowBinding` in the frame protocol. |
| `native-preview` | Frontend-local sequence table derived from editing tables; several actions would need host round trips ("action chains remain host-owned", completed plan). |

These keep a table syntax, `Any-`, export and rebinding, but one key and one
action per entry.

## 4. Several actions per key: design assessment

### Meaningful chains

Repeated motion (`[next, next, next]`, `[page-down, first]`), text editing in
prompts (`[move-end, delete-to-start]`, `[delete-to-start, complete]`), choose
then open in non-approving controls (`[first, accept]` in `file-picker`,
`finder`, `context-actions`, `path-actions`), pane geometry (`[extend-left,
accept]`), and toggles with navigation in context review or plugin choices
(`[toggle-selection, next]`). In approving controls a chain may follow an
approving first step only to do nothing useful, because the step ends the
binding.

### Rule

- **R1.** Steps are actions of that control (`Owner::actions`). An inherited
  entry with an action the control lacks is skipped there.
- **R2.** A step runs only while the control instance that resolved the binding
  still reads keys. When a step closes it, or another surface covers it, the
  remaining steps are dropped without error. This follows `owner_reads_keys`
  in `owner_program.rs`.
- **R3.** Approving actions follow section 2 (first step only, end the binding).
- **R4.** The first step carries the key's physical status; later steps carry
  none.
- **R5.** No conditions in control programs in this stage. `owner_condition`
  answers only three conditions today, and none is useful in a control.

A load-time check that rejects an always-closing action (`cancel`) followed by
more steps would catch dead steps, but whether `accept` closes is dynamic (a
typed confirmation with wrong text, a command needing an argument, a plugin
form failing validation, an armed menu), so R2 is the run-time rule in every
case.

### Editor actions as steps

Allowing an editor action while the control is open breaks "no fall-through
into editing" and is not recommended in any form.

Allowing editor actions **after** the control has closed and the editor reads
keys is possible: lists do it (`continue_in_editor`, `refused_continued_step`,
`editor_reads_keys`). For controls it adds interaction with prompt
continuations (a prompt opened by an editor program resumes that program on
`accept`), with Insert-mode completion, and with controls opened from inside
other controls. It is a medium extension per family and needs its own tests
for each.

Recommendation: stage 5 admits control actions only. A trailing editor tail
is a separate follow-up, built on `continue_in_editor`, if wanted.

## 5. Rebindable option keys

| Owner | Matched today | Proposed entries | Notes |
| --- | --- | --- | --- |
| `tree-delete` | `tree_delete_choice`: `y Y` → delete, `n N` → keep, no Ctrl/Alt/Super; `tree_interaction` probes the four letters to draw `[y/n]` | `y`, `Y`: `accept`; `n`, `N`: `cancel`; spelled with the irregular modifier rule from part 1 | `accept` added to the owner's actions; G1, G2 and `tree_interaction` read the table |
| `filesystem-confirmation` | `filesystem_permanent_choice`: plain `P`, raw modifiers | `P: delete-permanently` (new action) | Approving; first-step rule applies |
| `context-review` | `handle_context_input`: `x` revoke, `r` remember, `n` next identity, `1`/`2` permissions, plain only; `context_structural_key` | `x: revoke`, `r: toggle-remember`, `n: next-identity`, `1: toggle-read`, `2: toggle-write` (names to be chosen) | `revoke` needs a presented frame; `ContextReviewRoute` simplifies |
| `path-actions` | `PathClipboardTarget::mnemonic` `r`/`s`, any modifiers | `r: copy-to-register`, `s: copy-to-clipboard` (names to be chosen) | `native_input.rs` guard `GUARD_PATH_CHOICE` hard-codes `r`/`s` and travels in the frame protocol; replace the guard by a load-time conflict check between native-window and control entries |

Stay as they are:

- `context-actions` mnemonics: already preset data (`context-actions:` with
  `key:` and `target:` per scope, `src/keymap/presets.rs`), so already
  rebindable in a preset; plugin actions opened by `open_plugin_actions` are
  dynamic. The plan should say whether that section moves into tables; it
  need not for this stage.
- Operands: `tree-destination` digits, session numbers `1`–`9` in the session
  list, jump labels, counts, character operands, typed text.

## 6. Stage 5 work breakdown

| Sub-stage | Owners | Main files | Size | Order |
| --- | --- | --- | --- | --- |
| 5a Foundation | all | `src/keymap/ui.rs` (table with sequences, steps, provenance, `Any-`, inheritance, validation), new `src/app/control_input.rs` (router, pending state, driver), classifiers in `src/app/presentation.rs` and `src/app/input.rs`; a pure-move commit splitting control handlers out of `input.rs` and `language_workflows.rs` into per-family modules | Large: about 10 files, the router touches 13 functions | First, alone |
| 5b Pane geometry (pilot) | `pane-resize`, `pane-move`, `pane-merge` | `pane_resize.rs`, `pane_move.rs` | Small | After 5a |
| 5c Action menus | `context-actions`, `path`, `path-actions`, `program-actions`, `buffer-actions`, `terminal-actions`, `session-actions`, `plugin-manager-actions` (single key) | `language_workflows.rs`, program menu module, `native_input.rs` guard | Medium; armed menus and `r`/`s` | Parallel after 5a |
| 5d Confirmations | `confirmation`, `stash-confirmation`, `text-confirmation`, `filesystem-confirmation`, `tree-destination`, `tree-delete`, `list-close` | confirmation module (moved from `input.rs`), `git_workflows.rs`, `directory_tree.rs`, `list_close.rs`, `presentation.rs` | Medium-large; approving; option keys `y Y n N P`; `opened_by` | Parallel after 5a, if handlers were moved |
| 5e Prompts, pickers, session navigation | 4 prompts, `file-picker`, `finder`, `session-directory`, `session-inventory` | prompt and picker module (moved from `input.rs`), `workspace_workflows.rs` | Medium-large; text rule, prompt continuations, physical flag | Parallel after 5a, if handlers were moved |
| 5f Native approval surfaces | `provider-reload`, `provider-overwrite`, five `plugin-*`, `context-review` | `plugin_recovery.rs`, `plugin_provider_overwrite.rs`, `plugin_interaction.rs`, `context_access.rs`, `input.rs` (`handle_repeated_input`), `presentation.rs`, host tests | Large; riskiest | Parallel after 5a; reviewed last |
| 5g Single-key owners | the 11 in section 3 | `keymap/ui/grammar.rs`, `keymap/ui/merge.rs`, `keymap/native_window.rs`, `keymap/native_preview.rs`, `key_hints.rs` | Small-medium: syntax, `Any-`, export; no executor change | Any time after 5a |
| 5h Parser, exporter, converter rules for `keys.ui` | — | stage-2 files | Medium | After stage 4 |

`presentation.rs` is shared by 5a, 5d and 5f; the classifiers should be
completed in 5a so that 5d and 5f only add owner cases. Without the move
commit in 5a, 5c, 5d and 5e all edit `input.rs` and must run in sequence.

The riskiest family is **5f**: it combines presented-frame checks,
host-replaced surfaces, physical handoff on Windows, macro refusal, the
context review's borrowed editing motions and its literal option keys. 5d is
second: every owner there approves, and two carry literal option keys.

Tests per family: the existing authorization tests unchanged in what they
assert, plus, per approving owner, `accept` at the end of a sequence (fresh,
repeated, unpainted frame), `accept` as a later step (refused at load and at
run time), a prefix typed before the surface was replaced, an option key moved
to another key with the old key inert, and untypable-character rejection for
each text-taking owner.

## 7. Findings against the plan

1. **"No fall-through into editing" is not true of every owner today.**
   `completion` and `hover` pass unbound keys to the editor by design;
   `context-review` reads six scroll motions, including sequences, from the
   Normal editing table (`review_motion`); `native-preview` derives its
   navigation from the Media and PDF-pages tables and forwards other keys. The
   invariant should name the modal controls it applies to. For context review,
   declared entries (`g g: first`, `Ctrl-d: half-page-down`, …) can replace
   the borrowing once controls take sequences; that changes behaviour for
   people who rebound those editor motions.
2. **"A control binding is a binding like any other" cannot hold for 11
   owners** without a private protocol change (`native-window`,
   `native-preview`) or without becoming circular (`grammar-prefix`,
   `character-input`, `key-hints`). The plan should list the single-key
   tables.
3. **The approval invariant should be stated as the existing rule**: only a
   binding's first step may approve, an approving step ends the binding, and
   classifiers use the first step. "Gives a key no more authority" is not
   checkable as written.
4. **Provenance is not mentioned.** Fifteen call sites change behaviour
   depending on whether a key is a default or the person's (physical approval
   in prompts, provider repeat suppression, context review routing, hint
   scrolling, native window guards, native preview), and four owners match
   unconfigured defaults against the raw key. Once built-in entries are written
   out in the preset and entries are additive, each entry must keep its
   origin, and what counts as "configured" (a person's `config.yaml`, a preset
   in `presets.d`) must be decided.
5. **The size is underestimated.** Before any family can be converted, the
   surface order restated in 13 functions has to become one router, and about
   15 classifiers must learn pending prefixes and first steps. The executor
   split itself (about 30 functions) is mechanical. Realistic total: one
   large foundation branch, two large and two medium-large family branches,
   and small branches for the rest.
6. **Pending control keys have no display path** under the "no private
   protocol change" non-goal; the message line is the only place without one.
7. **Lists keep one key per binding** (`validate_keys`) while controls gain
   sequences, and four controls live inside the list layer. Either lists gain
   sequences in the same stage or the plan states the asymmetry.
8. **"Letters of an action menu" are mostly preset data already**
   (`context-actions`). The fixed option keys are `y Y n N` (tree delete), `P`
   (filesystem), `x r n 1 2` (context review) and `r s` (path actions), and
   the last pair is also encoded in the native window guard, which crosses the
   frame protocol.

## Decisions for the maintainer

- **M1.** Accept the 11 single-key tables, or change the private protocol for
  `native-window` and `native-preview`.
- **M2.** Control actions only as steps (recommended), or an editor tail after
  the control closes.
- **M3.** The approval rule as worded in section 2.
- **M4.** Prefix behaviour: unmatched key and Escape drop the prefix only
  (recommended), and whether the merge review changes to match; display on
  the message line (recommended) or a protocol field.
- **M5.** Context review: keep borrowing editing motions, or declare them as
  entries.
- **M6.** What counts as a configured entry for provenance.
- **M7.** An inherited entry that is a text key in a child: skipped and
  reported (recommended) or an error.
- **M8.** Whether lists gain sequences too.
