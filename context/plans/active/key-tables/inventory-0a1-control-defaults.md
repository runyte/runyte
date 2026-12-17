<!-- SPDX-License-Identifier: MPL-2.0 -->
## Stage 0a, part 1: control defaults inventory

Read at `dev` 03464cc3. Every statement below was verified by reading the
code named beside it unless it is marked *(assumed)*. No build or test was run.

### How defaults are computed today

- `Bindings::legacy()` (`src/keymap/ui.rs`) evaluates `legacy_action(owner, key)`
  for each of the 45 owners over 64 modifier sets (Shift, Ctrl, Alt, Super,
  Hyper, Meta; `src/input.rs`, `Modifiers`) and 42 key codes, and stores each
  hit under `key.canonical_for_binding()`. Every key used by any
  `legacy_action` arm is in the 42-code grid, so no arm is dead (verified by
  comparing each arm in `src/keymap/ui.rs`, `src/keymap/ui/*.rs`,
  `native_window::lookup`, `native_preview::legacy_ui` with the grid).
- `canonical_for_binding` drops Shift from character keys only. A character
  default therefore always ignores Shift; "EXACT" for a character key below
  means "exactly these modifiers apart from Shift". Configured keys
  (`compile`) are canonicalised the same way.
- Advertised spellings come from `legacy_labels`, a separate table.
- `Bindings::with_leader` adds the leader as `cancel` to every owner for which
  `Owner::inherits_leader()` is true (`OwnerBindings::add_owner_leader`,
  `add_leader`). The overlay overwrites whatever default the leader key had,
  except in `provider-overwrite` when the leader is already an `accept` key.
  `without_leader` keeps the map without the overlay for
  `lookup_with_leader(.., false)`.
- `compile` (keys.ui): per owner, a listed action replaces all its default
  keys; `[]` removes them; structural keys are rejected; an overlap rolls the
  owner back to defaults; configuring `cancel` drops the leader overlay;
  limits are 64 owners, the owner's action count, 32 keys per action and 64
  bytes per spelling. `grammar-prefix` and `key-hints` are compiled once
  before the editing tables and re-checked against them after
  (`src/keymap/configured.rs`, `input_policy_configured`,
  `input_policy_conflict`, one retry under factory policy).

### Matching policy notation

- **EXACT**: only the written modifiers (Shift ignored on characters).
- **ANY**: the written modifiers plus any others; spelled `Any-KEY`.
- **IRREGULAR**: neither. Four distinct rules occur:
  - **R1** any modifiers except Ctrl;
  - **R2** any modifiers except Ctrl and Alt;
  - **R3** Alt plus any others except Ctrl;
  - **R4** any modifiers except Ctrl, Alt and Super (Shift, Hyper and Meta
    allowed).

### Frontend note: `BackTab`

Shift-Tab reaches the editor as `BackTab` *with* Shift: verified for the
desktop (`crates/runyte-native/src/lib.rs`, `translate_key`, then
`modifiers(key.modifiers)`) and the Windows console parser
(`src/tui/windows_input.rs`, `'Z' => modifiers |= SHIFT; BackTab`). For
crossterm on Unix this is *(assumed)* to be the same. Every `BackTab` default
today is either ANY or accepts Shift, which is why they work; an EXACT
`BackTab` entry, as the labels spell it, would never match a real Shift-Tab.
Exported spellings must be `Any-BackTab` or `Shift-BackTab`.

### Owner inventory

Counts: 45 owners, 455 default rows (one of them macOS only), 63 IRREGULAR
rows in 7 owners, 19 owners with a leader overlay.

Columns: *Text* says whether the control takes typed text. *Leader* gives the
exact condition under which the leader cancels. "Leader: none" means
`inherits_leader()` is false.

#### Pane previews (`src/keymap/ui/resize.rs`)

**1. `pane-resize`.** Keyboard resize preview (`:resize`). Text: no.
Defaults (`resize::action`, canonical first, then modifiers must be none or
Shift), all EXACT, 23 rows:

| Spelling | Action |
| --- | --- |
| `Tab` | next |
| `Shift-Tab`, `BackTab`, `Shift-BackTab` | previous |
| `Enter` | accept |
| `Esc` | cancel |
| `u` | back |
| `h`, `Left` / `l`, `Right` / `k`, `Up` / `j`, `Down` | move-left / -right / -up / -down |
| `H`, `Shift-Left` / `L`, `Shift-Right` / `K`, `Shift-Up` / `J`, `Shift-Down` | extend-left / -right / -up / -down |

Labels: previous is advertised as `Shift-Tab` only, which parses to Tab+Shift;
the real keypress is `Shift-BackTab`. `Shift-Esc` and `Shift-Enter` do
nothing. Structural: none. Leader: none. Special case: the legend shows a
fixed text "hjkl/Arrows resize · Shift+direction extend" while no motion
action is configured (`src/app/pane_resize.rs`).

**2. `pane-move`.** `:move` preview. Same function and the same 23 EXACT rows
as `pane-resize`. Leader: none.

**3. `pane-merge`.** `:merge` preview. Text: no. `resize::merge_action`, all
EXACT, 20 rows: `Enter` accept; `Esc` cancel; `u`, `Backspace` back;
`h`, `H`, `Left`, `Shift-Left` extend-left, and the same four forms for right
(`l L Right`), up (`k K Up`), down (`j J Down`). `Shift-Backspace` and
`Shift-u` (canonical `u`) differ: `Shift-u` is `u`; `Shift-Backspace` does
nothing. Leader: none.

#### Completion

**4. `completion`.** Insert-mode completion popup; an interceptor over
Insert. Text: typing continues in the buffer (unbound keys return `false` from
`handle_completion_key` and go to Insert). All ANY, 8 rows
(`legacy_action`, `owner == Completion` arm):

| Spelling | Action |
| --- | --- |
| `Any-Esc` | cancel-or-continue |
| `Any-Down`, `Any-Ctrl-n` | next |
| `Any-Up`, `Any-Ctrl-p` | previous |
| `Any-Tab` | accept |
| `Any-Enter` | dismiss-and-continue |
| `Any-Ctrl-c` | cancel |

No `BackTab`. Structural: none. Leader: none. Special case:
`cancel-or-continue` and `dismiss-and-continue` pass the pressed key on to
Insert (`src/app/language_workflows.rs`, `handle_completion_key`).

#### Menus

**5. `context-actions`.** The `Tab` action menu for the current buffer type.
Text: no. 9 rows (generic arm at the end of `legacy_action`):

| Spelling | Action | Policy |
| --- | --- | --- |
| `Esc`, `Tab` | cancel | ANY |
| `Ctrl-c` | cancel | ANY (Ctrl required) |
| `Down`, `j` | next | IRREGULAR R1 |
| `Up`, `k` | previous | IRREGULAR R1 |
| `BackTab` | previous | ANY |
| `Enter` | accept | IRREGULAR R1 |

So `Ctrl-Down`, `Ctrl-Up`, `Ctrl-Enter`, `Ctrl-j`, `Ctrl-k` do nothing, while
`Alt-j`, `Super-Enter`, `Meta-Up` act. `Ctrl-n`/`Ctrl-p` are unbound. Labels
(`Down j` / `Up k BackTab` / `Enter` / `Tab Esc Ctrl-c`) do not show the R1
exclusions. Option keys: the letters of the preset's `context-actions` section
(`resources/key-tables/presets/runyte.yaml`, `context-actions:`; loaded by
`src/keymap/presets.rs` into `ContextAction.mnemonic`; filtered by buffer type
in `open_context_actions`), matched exactly against the canonical key
(`handle_context_action_key`). `Owner::structural` reserves every plain ASCII
letter except `j` and `k`. Only the embedded presets can declare
`context-actions`; `presets.d` admits only `keys`, `modes`, `buffer-types`
(`src/keymap/presets.rs`, line 144). In a plugin buffer type, `Tab` opens the
plugin's "Application actions" list instead (`open_plugin_actions`), which is
a list, not this owner. Leader: always (plain `lookup`).

**6. `path`.** The `:path` popup. Text: no. 3 rows: `Any-Tab` open-actions;
`Any-Esc`, `Any-Ctrl-c` cancel. Structural: none. Leader: always.

**7. `path-actions`.** The menu opened from the `:path` popup. Text: no. The
same 9 rows and the same R1 exclusions as `context-actions`. Option keys: `s`
copies to the system clipboard, `r` to the selected register
(`PathClipboardTarget::mnemonic`, `src/app.rs`); matched by key code with any
modifiers (`handle_path_action_key`; `structural` reserves `r`/`s` with any
modifiers; the desktop window's `GUARD_PATH_CHOICE` protects them). Leader:
always.

**8. `program-actions`.** The "open with" menu opened from the program
prompt. Text: no. All ANY, 9 rows: `Any-Esc`, `Any-Tab`, `Any-Ctrl-c` cancel;
`Any-Down`, `Any-Ctrl-n` next; `Any-Up`, `Any-BackTab`, `Any-Ctrl-p` previous;
`Any-Enter` accept. Structural: none. Leader: always.

**9. `plugin-manager-actions`.** The plugin's action list inside the plugin
manager. Text: yes (the list filter). 2 rows: `Any-Esc`, `Any-Ctrl-c` cancel.
Structural: every character without Ctrl, Alt or Super, and control
characters. Leader: when `space_dismisses_input_overlay()` is true, which for
a list is "the list takes no filter, or the filter is empty"
(`src/app/input.rs`). Special case: only `cancel` is read
(`list_input_action`); every other key goes to the `list` table. Without
`cancel`, `Esc` reaches `list-close` in the `list` table.

**10–12. `buffer-actions`, `terminal-actions`, `session-actions`.** The row
menus inside the buffer, terminal and session lists. Text: no. All ANY, 9 rows
each: `Any-Tab` back; `Any-Esc`, `Any-Ctrl-c` cancel; `Any-Down`,
`Any-Ctrl-n` next; `Any-Up`, `Any-BackTab`, `Any-Ctrl-p` previous;
`Any-Enter` accept. Structural: control characters only for
`session-actions`; none for the other two. Leader: always. Special case: in
the terminal and session menus `accept` both arms and confirms a forced
action.

#### Prompts (`src/keymap/ui/prompt.rs`)

The prompt rule has precedence: if Ctrl is held, only the Ctrl-letter rows
apply and every other Ctrl key does nothing; else if Alt is held, only
`Alt-b`/`Alt-f` apply; else the named-key rows apply with any other
modifiers. Text: yes in all four. Structural: every character without Ctrl
or Alt (Super-characters are text), and control characters. Leader: none.

Common rows (all four prompts), 13:

| Spelling | Action | Policy |
| --- | --- | --- |
| `Ctrl-c` | cancel | ANY |
| `Ctrl-s` | save | ANY |
| `Ctrl-b`, `Ctrl-f` | move-left, move-right | ANY |
| `Ctrl-a`, `Ctrl-e` | move-start, move-end | ANY |
| `Ctrl-w` | delete-word-backward | ANY |
| `Ctrl-u`, `Ctrl-k` | delete-to-start, delete-to-end | ANY |
| `Ctrl-h`, `Ctrl-d` | delete-backward, delete-forward | ANY |
| `Alt-b`, `Alt-f` | word-left, word-right | IRREGULAR R3 |

Named-key rows, all IRREGULAR R2:

| Spelling | command-prompt | text-prompt | path-prompt | program-prompt |
| --- | --- | --- | --- | --- |
| `Esc` | cancel | cancel | cancel | cancel |
| `Enter` | accept | accept | accept | accept |
| `Backspace` | backspace | backspace | backspace | backspace |
| `Delete` | — | delete | delete | delete |
| `Left`, `Right` | move-left/right | move-left/right | move-left/right | move-left/right |
| `Home`, `End` | first, last | move-start, move-end | move-start, move-end | move-start, move-end |
| `Up`, `BackTab` | previous | — | previous | previous |
| `Down` | next | — | next | next |
| `Tab` | complete | — | complete | open-actions |

**13. `command-prompt`** (the `:` palette): 24 rows, 13 IRREGULAR.
**14. `text-prompt`** (search, rename, settings and other text entry): 21
rows, 10 IRREGULAR. **15. `path-prompt`** (Finder path, tree Move): 25 rows, 14
IRREGULAR. **16. `program-prompt`** ("open with"): 25 rows, 14 IRREGULAR.
Owner selection: `prompt_ui_owner` (`src/app/input.rs`).

Consequences of the precedence: `Ctrl-Esc`, `Ctrl-Enter`, `Ctrl-Backspace`,
`Ctrl-Left`, `Alt-Enter`, `Alt-Backspace` do nothing; `Shift-Enter`,
`Super-Enter`, `Meta-Esc` act; `Ctrl-Alt-b` is move-left, not word-left.
Labels do not show any of this. Special case: in Command mode a non-plain-Enter
`accept` counts as a fresh physical approval only if `accept` is explicitly
configured (`fresh_physical_approval_key`).

#### Pickers (`src/keymap/ui/picker.rs`)

**17. `file-picker`.** **18. `finder`.** Text: yes (the query). 29 rows each:
`Any-Esc`, `Any-Ctrl-c` cancel; `Any-Ctrl-p` previous; `Any-Ctrl-n` next;
`Any-Ctrl-u` page-up; `Any-Ctrl-d` page-down; `Any-Ctrl-s` split-horizontal;
`Any-Ctrl-v` split-vertical; `Any-Ctrl-t` toggle-preview; `Any-Ctrl-b`
move-left; `Any-Ctrl-f` move-right; `Any-Ctrl-h` delete-backward; `Any-Ctrl-w`
delete-word-backward; `Any-Ctrl-k` delete-to-end; `Any-Ctrl-a` move-start;
`Any-Ctrl-e` move-end; `Any-Down` next; `Any-Up`, `Any-BackTab` previous;
`Any-PageUp`, `Any-PageDown`; `Any-Home` first; `Any-End` last; `Any-Left`,
`Any-Right`; `Any-Backspace` backspace; `Any-Delete` delete; `Any-Enter`
accept. The one difference: `file-picker` has `Any-Tab` next; `finder` has
EXACT `Tab` toggle-mode and every modified `Tab` does nothing. Structural:
characters without Ctrl, Alt or Super, and control characters. Leader: while
the query is empty (`handle_picker`; labels use
`label_with_leader(.., picker.query.is_empty())`).

#### Session navigation (`src/keymap/ui/session_navigation.rs`)

**19. `session-directory`.** **20. `session-inventory`.** The directory chooser
and the session inventory. Text: yes (filter). All ANY: `Any-Esc`,
`Any-Ctrl-c` cancel; `Any-Up`, `Any-BackTab`, `Any-Ctrl-p` previous;
`Any-Down`, `Any-Ctrl-n` next; `Any-PageUp`, `Any-Ctrl-u` page-up;
`Any-PageDown`, `Any-Ctrl-d` page-down; `Any-Home` first; `Any-End` last;
`Any-Enter` accept; `Any-Backspace` backspace (15 rows); `session-directory`
adds `Any-Tab` enter-directory (16 rows). Structural: characters without Ctrl
or Alt, and control characters. Leader: none.

#### Confirmations (`src/keymap/ui/confirmation.rs`)

Owner selection is `confirmation_ui_owner` (`src/app/input.rs`). Lookup goes
through `confirmation_action`, i.e. `lookup_with_leader(owner, key,
space_dismisses_input_overlay())`. For an open confirmation that function is
true unless a typed Git confirmation is open
(`exact_confirmation_accepts_space`), or an open picker with a query, or a
filterable list with a filter, is checked first in its chain.

**21. `confirmation`.** Reload (directory and file), Git discard and
pull/rebase. Text: no. 3 ANY rows: `Any-Enter` accept; `Any-Esc`,
`Any-Ctrl-c` cancel. Structural: control characters. Leader: as above.

**22. `stash-confirmation`.** Text: no. 2 ANY rows: `Any-Enter` accept;
`Any-Esc` cancel. No `Ctrl-c`. Leader: as above.

**23. `text-confirmation`.** Branch switch, branch deletion, worktree removal.
One owner, two shapes: when an exact name must be typed
(`git_branch_switch` always; deletion and removal when `typed()`), characters
without Ctrl or Alt are text and the leader is off; otherwise it is a plain
yes/no, characters are not structural (`src/app/native_input.rs`) and the
leader is on. 9 ANY rows: `Any-Enter` accept; `Any-Esc`, `Any-Ctrl-c`
cancel; `Any-Backspace`, `Any-Delete`, `Any-Left`, `Any-Right`; `Any-Home`
move-start; `Any-End` move-end.

**24. `filesystem-confirmation`.** Review of a directory edit. Text: no. 13
ANY rows: `Any-Down`, `Any-Ctrl-n` next; `Any-Up`, `Any-Ctrl-p` previous;
`Any-PageDown`, `Any-Ctrl-d`; `Any-PageUp`, `Any-Ctrl-u`; `Any-Home` first;
`Any-End` last; `Any-Enter` accept (trash); `Any-Esc`, `Any-Ctrl-c` cancel. No
`BackTab`. Option key: plain `P` chooses permanent deletion
(`filesystem_permanent_choice`, EXACT, approval-bearing). Leader: as above.

**25. `tree-destination`.** Pane number question in the directory tree. Text:
digits only. 3 ANY rows: `Any-Enter` accept (only with digits typed);
`Any-Esc` cancel; `Any-Backspace` backspace. No `Ctrl-c`. Structural: plain
digits are pane-number operands (stay input). Leader: as above.

**26. `tree-delete`.** Directory-tree delete question. Text: no. 2 rows, both
IRREGULAR R4: `Enter`, `Esc` cancel. Option keys (`tree_delete_choice`,
`src/app/directory_tree.rs`): `y`, `Y` yes (delete to trash; approval-bearing),
`n`, `N` no, all R4. Leader: as above.

#### Permission review (`src/keymap/ui/context_review.rs`)

**27. `context-review`.** The grant dialog for external context access. Text:
no. 9 rows: `Any-BackTab` toggle-selection (ANY); EXACT `Shift-Tab`, `Tab`
toggle-selection; `Up` previous; `Down` next; `Enter` accept; `Esc` cancel;
`Home` first; `End` last. `page-up`, `page-down`, `half-page-up`,
`half-page-down` have no default key. Option keys (EXACT, plain;
`src/app/context_access.rs`): `x` revoke (approval-bearing,
`context_input_requires_presented_approval`), `r` toggle remember, `n` next
identity, `1`/`2` toggle the two permissions. Leader: none. Special case
(`context_review_route`): an explicitly configured action, or one of `Up`,
`Down`, `Tab`, `BackTab`, `Enter`, `Esc`, is owned; every other key is first
tried as a Normal-mode motion from the editing keymap, including multi-key
prefixes, and only then as a review key. Scrolling therefore follows the
person's Normal-mode motions, and `Home`/`End` apply only when Normal does not
claim them.

#### Choice dialogs (`src/keymap/ui/provider.rs`)

Rule: `plain` = no modifiers, `control` = exactly Ctrl (raw).

**28. `list-close`.** The close question in lists (several answers cycled).
**29. `provider-reload`.** Reloading a plugin's remote document. Text: no.
Identical defaults, 9 rows: `Any-Esc` cancel; EXACT `Ctrl-c` cancel; EXACT
`Enter` accept; EXACT `Down`, `Tab`, `Ctrl-n` next; `Any-BackTab` previous;
EXACT `Up`, `Ctrl-p` previous. Leader: always (plain `lookup`). Special cases:
`list-close` ignores the key that opened it (`handle_list_close_key`);
`provider-reload` suppresses a held key when the leader is plain `Enter` and
neither `cancel` nor `accept` is configured (`provider_repeat_suppressed`).

**30. `provider-overwrite`.** Overwriting a plugin's remote document. Text:
no. 3 rows: `Any-Esc` cancel; EXACT `Ctrl-c` cancel; EXACT `Enter` accept.
Leader: always, except that a leader equal to an `accept` key stays `accept`
(`add_owner_leader`, and the matching exception in `compile`).

#### Plugin input (`src/keymap/ui/plugin_input.rs`)

Text and leader: picker filter and form text are literal; no plugin owner
takes the leader. Structural: plain characters for `plugin-picker`,
`plugin-form`, `plugin-path-completion`; none for the other two.

**31. `plugin-confirmation`.** 3 rows: `Any-Esc` cancel; EXACT `Ctrl-c`
cancel; EXACT `Enter` accept.

**32. `plugin-picker`.** 9 rows: `Any-Esc`; EXACT `Ctrl-c`; EXACT `Enter`;
`Any-Up`, `Any-BackTab` previous; `Any-Down` next; EXACT `Ctrl-n` next;
EXACT `Ctrl-p` previous; `Any-Backspace` backspace.

**33. `plugin-form`.** 13 rows: `Any-Esc`; EXACT `Ctrl-c`; EXACT `Enter`;
`Any-Up`, `Any-BackTab` previous; `Any-Down`, `Any-Tab` next;
`Any-Backspace`; `Any-Left`, `Any-Right`; `Any-Delete`; `Any-Home`
move-start; `Any-End` move-end.

**34. `plugin-choice`.** Boolean and choice fields. 10 rows: `Any-Esc`; EXACT
`Ctrl-c`; EXACT `Enter`; `Any-Up`, `Any-BackTab` previous; `Any-Down`,
`Any-Tab` next; EXACT `Left`, `Right`; EXACT `Space` toggle-selection.

**35. `plugin-path-completion`.** 4 EXACT rows: `Tab` accept; `Enter`
accept-or-continue; `Up` previous; `Down` next. Special case: layered *above*
`plugin-form` while path hints exist; `accept-or-continue` applies only when
the typed path is partial (`plugin_input_route`).

#### Merge review (`src/keymap/ui/merge.rs`)

**36. `merge-acknowledgment`.** The acknowledgment field. Text: yes (plain
and Shift characters, routed as `Input::Literal` before lookup). 4 ANY rows:
`Any-Backspace`, `Any-Delete`, `Any-Left`, `Any-Right`.

**37. `merge-prefix`.** An unfinished review key sequence. 1 row: `Any-Esc`
reset-and-continue (the key then runs as usual in the `git-merge-*` table).

Leader for both: not via `inherits_leader`. `merge_input` substitutes `Esc`
for the leader when `space_dismisses_input_overlay()` is true, i.e. in a
review whose input field is not focused (`merge_input_route`,
`src/app/git_merge_review.rs`).

#### Small interceptors

**38. `macro-replay`.** A running macro. 2 rows: `Any-Esc` cancel; EXACT
`Ctrl-c` cancel. Every other key is ignored. Leader: none.

**39. `hover`.** A long hover popup. 1 EXACT row: `Enter` accept (open in a
buffer). Applies only with no overlay, outside Command mode, without
completion or a pending sequence, and when the popup is taller than its rows
(`hover_accepts_key`); otherwise `Enter` reaches the editing table. Structural:
plain digits, control characters. Leader: none.

**40. `character-input`.** Waiting for a character operand. 1 row: `Any-Esc`
cancel. Structural: every character. Leader: none.

**41. `context-launcher`.** `Tab` in Normal and Select. 1 EXACT row: `Tab`
open-actions. With no actions and a language server, the key continues to the
keymap. Reserves `Tab` at position 0 of modal sequences (`scopes.rs`,
`actions.rs`). Leader: none.

**42. `native-window`.** Desktop window. EXACT: `Ctrl-+`, `Ctrl-=`
font-increase; `Ctrl--` font-decrease; `Ctrl-V` paste-text; on macOS also
`Super-v` paste-text (`#[cfg(target_os = "macos")]` in
`native_window::BINDINGS` and in `legacy_labels`). 5 rows. Structural:
characters without Ctrl, Alt or Super. Special case: *authored* character keys
yield to text under the frame's guard (`eligible`, `GUARD_*`); factory keys do
not. Leader: none.

**43. `native-preview`.** Document previews in the desktop window. 16 rows:
EXACT `Ctrl-Left`, `Ctrl-Right`, `Ctrl-Up`, `Ctrl-Down`, `Ctrl-h`, `Ctrl-j`,
`Ctrl-k`, `Ctrl-l` forward-pane; `Any-Esc` back; `Any-Ctrl-c`,
`Any-Super-c`, `Any-Ctrl-C`, `Any-Super-C` copy; `Any-Space`, `Any-:`,
`Any-Ctrl-w` keep-open-and-continue. Labels omit the `C` forms and the extra
modifiers. Structural: plain digits, control characters. Special case: the
preview's own navigation comes from the `media` editing table and forwarding
from the source mode (`native_preview::project`); configured `back`/`copy`
drop the factory media keys; configured `keep-open-and-continue` projects to
`ForwardInput` instead of `Forward`. Leader: none.

**44. `grammar-prefix`.** A pending sequence in Normal or Select. 2 ANY rows:
`Any-Esc` cancel; `Any-Backspace` back. Its keys are reserved at positions
after the first in modal sequences and plugin bindings (`validate.rs`,
`scopes.rs`, `keymap.rs`). Leader: none.

**45. `key-hints`.** Scrolling key hints. 4 EXACT rows: `Ctrl-n`, `Down`
next; `Ctrl-p`, `Up` previous. Special case: factory arrows act only when no
binding continues the pending sequence; authored keys always act
(`unconditional_hint_action`, `scroll_action`). Must not share a key with
`grammar-prefix`. Leader: none.

#### Lookup special cases (`lookup_with_leader`)

For `provider-reload`, `provider-overwrite`, the five plugin owners,
`macro-replay` and `key-hints`, a default action that is not explicitly
configured is looked up with the *raw* key, not the canonical one. Only
character keys differ: a default `Ctrl-c`, `Ctrl-n`, `Ctrl-p` or `Space` there
rejects Shift (`Shift-Ctrl-c`), while a configured key and the leader accept
it. No other owner does this; `list-close` shares `provider::legacy_action`
but not this branch.

### Leader summary

19 owners take the leader (`inherits_leader`), with three conditions:

| Condition | Owners |
| --- | --- |
| Always (plain `lookup`) | `context-actions`, `path`, `path-actions`, `program-actions`, `buffer-actions`, `terminal-actions`, `session-actions`, `list-close`, `provider-reload`, `provider-overwrite` (not when the leader is an `accept` key) |
| `space_dismisses_input_overlay()` | `confirmation`, `stash-confirmation`, `text-confirmation` (off while a name must be typed), `filesystem-confirmation`, `tree-destination`, `tree-delete`, `plugin-manager-actions` (filter empty or no filter) |
| Query empty | `file-picker`, `finder` |

In every case the leader runs `cancel` and overrides the default at that key
(`add_leader` inserts over it), so a leader equal to `j` cancels in
`context-actions`. Two more leader roles exist outside `keys.ui`: in lists the
leader is read as `Esc` while the filter is empty or the list has none
(`list_leader_active`), and in merge reviews as `Esc` unless the input field
is focused (`merge_input`).

### A. IRREGULAR defaults for D5

| # | Owners and keys | Rule today | Recommendation | Behaviour change | Confidence |
| --- | --- | --- | --- | --- | --- |
| 1 | `context-actions`, `path-actions`: `Down`, `Up`, `Enter` | R1 | ANY | `Ctrl-Down`/`Ctrl-Up` move and `Ctrl-Enter` runs the selected action, with any other modifiers | High |
| 2 | `context-actions`, `path-actions`: `j`, `k` | R1 | EXACT | `Alt-j`, `Super-k`, `Meta-j` and so on stop moving | High |
| 3 | All four prompts: `Esc`, `Enter`, `Backspace`, `Delete`, `Left`, `Right`, `Home`, `End`, `Up`, `Down`, `BackTab`, `Tab` | R2 | ANY | Ctrl- and Alt- forms start acting: `Ctrl-Enter` accepts, `Alt-Esc` cancels, `Ctrl-Backspace` deletes one character, `Ctrl-Left` moves one character. If word behaviour is wanted there, exact built-ins such as `Ctrl-Left: word-left` would win over `Any-Left` (separate decision) | Medium |
| 4 | All four prompts: `Alt-b`, `Alt-f` | R3 | EXACT | `Super-Alt-b`, `Meta-Alt-b`, `Hyper-Alt-b` stop moving by word; `Ctrl-Alt-b` stays move-left via `Any-Ctrl-b` | High |
| 5 | `tree-delete`: `Enter`, `Esc` (cancel) | R4 | ANY | Ctrl-, Alt- and Super- forms also cancel (safe direction) | High |
| 6 | `tree-delete` options `y`, `Y` (yes), `n`, `N` (no) | R4 | EXACT | `Hyper-y`, `Meta-y` no longer approve a deletion; `Hyper-n`, `Meta-n` no longer refuse | High |

Policy unifications that are not IRREGULAR but follow from sharing a parent
(section B), each a behaviour change to approve with D5:

| Owners | Today | Under a shared parent |
| --- | --- | --- |
| `list-close`, `provider-reload` | EXACT `Enter`, `Ctrl-c`, `Down`, `Tab`, `Up`, `Ctrl-n`, `Ctrl-p` | ANY; `Shift-Enter`, `Ctrl-Down` and so on start acting |
| `provider-overwrite`, `plugin-confirmation` | EXACT `Enter`, `Ctrl-c` | ANY; `Shift-Enter` overwrites or confirms (approval gates unchanged) |
| `plugin-picker`, `plugin-form`, `plugin-choice` | EXACT `Enter`, `Ctrl-c`, `Ctrl-n`, `Ctrl-p`; EXACT `Left`/`Right` in choice | ANY |
| `stash-confirmation`, `tree-destination` | no `Ctrl-c` | `Any-Ctrl-c` cancels |
| `context-actions`, `path-actions` | no `Ctrl-n`/`Ctrl-p` | `Any-Ctrl-n`/`Any-Ctrl-p` move |
| `program-actions`, `list-actions`, `question` | no `j`/`k` | `j`/`k` move (from `menu`) |
| `filesystem-confirmation` | no `BackTab` | `Any-BackTab` previous (from `navigation`) |
| `session-inventory`, `plugin-picker` | `Tab` does nothing | `Any-Tab` next (from `picker`; the skipped `enter-directory` lets the search continue to the parent) |
| `text-confirmation`, `plugin-form` | no `Ctrl-b`/`Ctrl-f`/`Ctrl-a`/`Ctrl-e` | they move the cursor (from `prompt`) |
| `finder` | EXACT `Tab` toggle-mode, modified `Tab` nothing | only if `file-picker` and `finder` share one table: `Ctrl-Tab` becomes next |
| raw-key owners (lookup special case) | default character keys reject Shift | Shift ignored, as for every other key; practically unreachable because frontends deliver the upper-case character *(assumed for crossterm)* |

### B. Proposed control tables

Mechanism: reuse the editing tables' `inherits` (one parent) and
`use-bindings` (direct tables, searched after the table's own entries and
before its parent; `src/keymap/mode_schema.rs`). Abstract tables hold entries
but are no control's table. All spellings below assume section A is approved.

Shared tables (6):

- **`navigation`** (abstract, used through `use-bindings`): `Any-Down` next,
  `Any-Ctrl-n` next, `Any-Up` previous, `Any-Ctrl-p` previous, `Any-BackTab`
  previous, `Any-PageDown`/`Any-Ctrl-d` page-down, `Any-PageUp`/`Any-Ctrl-u`
  page-up, `Any-Home` first, `Any-End` last.
- **`menu`** (abstract): uses `navigation`; `Any-Enter` accept, `Any-Esc`
  cancel, `Any-Ctrl-c` cancel, `Any-Tab` cancel, `j` next, `k` previous,
  `Leader` cancel.
- **`prompt`** (concrete for `text-prompt` and `path-prompt`, and parent):
  `Any-Esc`, `Any-Ctrl-c` cancel; `Any-Enter` accept; `Any-Ctrl-s` save;
  `Any-Left`, `Any-Ctrl-b` move-left; `Any-Right`, `Any-Ctrl-f` move-right;
  `Any-Home`, `Any-Ctrl-a` move-start; `Any-End`, `Any-Ctrl-e` move-end;
  `Alt-b` word-left; `Alt-f` word-right; `Any-Backspace` backspace;
  `Any-Delete` delete; `Any-Ctrl-h` delete-backward; `Any-Ctrl-d`
  delete-forward; `Any-Ctrl-w` delete-word-backward; `Any-Ctrl-u`
  delete-to-start; `Any-Ctrl-k` delete-to-end; `Any-Up`, `Any-BackTab`
  previous; `Any-Down` next; `Any-Tab` complete.
- **`picker`** (concrete for `file-picker` and `finder`, and parent): inherits
  `prompt`, uses `navigation`; `Any-Ctrl-s` split-horizontal, `Any-Ctrl-v`
  split-vertical, `Any-Ctrl-t` toggle-preview, `Tab` toggle-mode, `Any-Tab`
  next, `Leader` cancel (query empty).
- **`confirmation`** (concrete for `confirmation` and `stash-confirmation`,
  and parent): `Any-Enter` accept, `Any-Esc` cancel, `Any-Ctrl-c` cancel,
  `Leader` cancel.
- **`pane-preview`** (concrete for `pane-resize` and `pane-move`, and parent):
  the 23 resize rows.

Control tables: 36 concrete tables for 45 owners, plus the abstract
`navigation` and `menu`, 38 names in all:

| Table | Owners | Parent / uses | Own entries | Inherited entries skipped (action missing) |
| --- | --- | --- | --- | --- |
| `context-actions` | context-actions | `menu` | option letters (see below) | page-up/down, first, last |
| `path-actions` | path-actions | `menu` | `s`, `r` options | page-up/down, first, last |
| `program-actions` | program-actions | `menu` | — | page-up/down, first, last |
| `list-actions` | buffer-, terminal-, session-actions | `menu` | `Any-Tab` back | page-up/down, first, last |
| `question` | list-close, provider-reload | `menu` | `Any-Tab` next | page-up/down, first, last |
| `path` | path | `menu` | `Any-Tab` open-actions | next, previous, accept, all navigation, `j`, `k` |
| `plugin-manager-actions` | plugin-manager-actions | none (see below) | `Any-Esc`, `Any-Ctrl-c` cancel; `Leader` cancel (filter empty) | — |
| `prompt` | text-prompt, path-prompt | — | (above) | text-prompt: previous, next, complete |
| `command-prompt` | command-prompt | `prompt` | `Any-Home` first, `Any-End` last | delete |
| `program-prompt` | program-prompt | `prompt` | `Any-Tab` open-actions | complete |
| `text-confirmation` | text-confirmation | `prompt` | `Leader` cancel (no name to type) | save, word-*, delete-backward/forward, delete-word-backward, delete-to-*, previous, next, complete |
| `plugin-form` | plugin-form | `prompt` | `Any-Tab` next | save, word-*, delete-backward/forward, delete-word-backward, delete-to-*, complete |
| `plugin-choice` | plugin-choice | `plugin-form` | `Space` toggle-selection | backspace, delete, move-start, move-end, line editing |
| `picker` | file-picker, finder | `prompt` + `navigation` | (above) | file-picker: toggle-mode; prompt's save, word-*, delete-forward, delete-to-start, complete |
| `session-picker` | session-directory, session-inventory | `picker` | `Any-Tab` enter-directory, `Leader: null` | split-*, toggle-preview, toggle-mode, line editing; inventory: enter-directory |
| `plugin-picker` | plugin-picker | `picker` | `Leader: null` | all but accept, cancel, next, previous, backspace |
| `confirmation` | confirmation, stash-confirmation | — | (above) | — |
| `filesystem-confirmation` | filesystem-confirmation | `confirmation` + `navigation` | `P` permanent (option) | — |
| `tree-destination` | tree-destination | `confirmation` | `Any-Backspace` backspace | — |
| `provider-overwrite` | provider-overwrite | `confirmation` | leader exception (see D) | — |
| `plugin-confirmation` | plugin-confirmation | `confirmation` | `Leader: null` | — |
| `tree-delete` | tree-delete | none (on purpose) | `Any-Enter`, `Any-Esc` cancel; `y`, `Y` accept; `n`, `N` cancel; `Leader` cancel | — |
| `pane-preview` | pane-resize, pane-move | — | (above) | — |
| `pane-merge` | pane-merge | `pane-preview` | plain directions extend; `Backspace` back | next, previous, move-* |
| `completion` | completion | none | 8 rows | — |
| `plugin-path-completion` | plugin-path-completion | none | 4 rows | — |
| `context-review` | context-review | none | 9 rows + options | — |
| `prefix` | grammar-prefix, key-hints | none | `Any-Esc` cancel, `Any-Backspace` back, `Ctrl-n`/`Down` next, `Ctrl-p`/`Up` previous | — |
| `character-input`, `macro-running`, `hover`, `context-launcher`, `merge-acknowledgment`, `merge-prefix`, `native-window`, `native-preview` | one owner each | none | as today | — |

Justification of the merges:

- `buffer-`, `terminal-`, `session-actions` → `list-actions`: identical
  defaults and actions (`legacy_action` list-menu arm, `Owner::actions`).
- `list-close`, `provider-reload` → `question`: one function
  (`provider::legacy_action`) and the same four actions.
- `text-prompt`, `path-prompt` → `prompt`: same rows; text-prompt lacks
  next/previous/complete, which are skipped.
- `file-picker`, `finder` → `picker`: same 28 rows; `Tab` resolves by the
  exact-over-`Any-` rule and by skipping `toggle-mode` in the file picker.
- `session-directory`, `session-inventory` → `session-picker`: same rows;
  only `enter-directory` differs and is skipped in the inventory.
- `confirmation`, `stash-confirmation`: same rows once stash gains `Ctrl-c`.
- `pane-resize`, `pane-move`: one function (`resize::action`).
- `grammar-prefix`, `key-hints` → `prefix`: both act on a pending sequence and
  today must not share a key (`input_policy_conflict`); one table makes that
  structural. Optional; `character-input` is kept apart because every
  character is its operand.
- `text-confirmation` and `plugin-form` under `prompt`: their rows are a
  subset of the prompt's with the same actions; inheriting adds `Ctrl-b`,
  `Ctrl-f`, `Ctrl-a`, `Ctrl-e` to both (behaviour change, listed in A by
  implication) and `Ctrl-h`/`Ctrl-w`/`Ctrl-k` are skipped for lack of action.

Why `tree-delete` has no parent: it binds `Enter` to `cancel`, the opposite of
`confirmation`, so every inherited entry it would use is overridden; and if a
skipped or removed own entry ever let the search reach the parent, `Enter`
would delete. A destructive control whose safe default contradicts its family
should not inherit that family.

Why `plugin-manager-actions` has no parent: only `cancel` is read and every
other key belongs to the `list` table. Under `menu`, the inherited
`Any-Tab: cancel` would take `Tab` from the list, and `j`/`k` sit on filter
text.

The skip rule must be specified: a skipped entry lets the search continue (as
in the `session-inventory` and `plugin-picker` rows above), unlike `null`,
which stops it (`docs/user-guide/key-binding-syntax.md`, "`null` stops the
search too"). Where it hides an entry: `path` (most of `menu`),
`session-picker` and `plugin-picker` (most of `picker`), `text-confirmation`
and `plugin-form` (most line editing), `pane-merge`. The typed-text check must
consider only entries that resolve to an action the control has.

Option keys proposed as entries (new actions in parentheses):
`path-actions` `s`/`r` (copy-to-clipboard, copy-to-register);
`filesystem-confirmation` `P` (accept-permanent, approval-bearing);
`tree-delete` `y`/`Y` (accept, approval-bearing), `n`/`N` (cancel);
`context-review` `x` (revoke, approval-bearing), `r` (toggle-remember),
`n` (next-identity), `1`/`2` (toggle-permission-1/2). `context-actions`
letters come from the embedded preset's `context-actions` section and are
per buffer type; turning them into entries means either a `context-actions`
table per buffer type or keeping that section as their source (decision).
Inputs that stay input: prompt, picker, filter and form text; typed
confirmation names; `tree-destination` digits; counts in `hover`,
`context-launcher`, `native-preview`; operands in `character-input`; literal
text in `merge-acknowledgment` and `native-window`.

Two owners are candidates to become editing-table bindings instead of
controls, each needing a new condition: `context-launcher` (`Tab` with an
"actions available" condition and fall-through) and `hover` (`Enter` with a
"long hover open" condition). Not proposed for this plan.

### C. Name collisions

- Owner names against table names in `resources/key-tables/presets/runyte.yaml` and
  `resources/key-tables/presets/vim.yaml` (including the D3 names `modal`, `typing`,
  `git-lists`): none.
- Proposed names against those tables: none. `list-actions` and `list`,
  `prefix` and the Vim `*-pending` submodes are distinct but close; `question`
  avoids a clash with the existing word *choice* in `plugin-choice`.
- Against editor action names (`src/command.rs`): `pane-move`, `pane-merge`,
  `macro-replay` are both owners and actions; `macro-replay` the action
  *starts* a replay while the owner controls a running one. Proposed
  `pane-preview` removes the first; `macro-running` the third; `pane-merge`
  remains. Palette commands `path` and `file-picker` share owner names; they
  open those controls, which reads naturally.
- Against pointer action names (`src/keymap/pointer_actions.rs`): `pane-move`
  and `pane-resize` are also pointer actions (drag a pane, drag a border).
  Different sections, but the same word means a keyboard preview table and a
  drag action.

### D. Is `Any-` with exact-over-`Any-` enough?

Enough for every default once section A is applied, given two further rules
that the plan does not yet state:

1. **Own before inherited.** A table's own entries (exact, then `Any-`)
   before `use-bindings`, before the parent. Required by `command-prompt`
   (`Any-Home: first` over the parent's `Any-Home: move-start`), `picker`
   (`Any-Ctrl-u: page-up` over `delete-to-start`) and `tree-delete`. The
   order between "own `Any-`" and "inherited exact" must be fixed; own first is
   what editing-table inheritance does.
2. **The leader entry against an exact built-in.** Today the leader overrides
   any default at its key (`add_leader`), except `provider-overwrite`, where an
   `accept` key keeps precedence; `provider-reload` resolves the same collision
   the other way. With `j` EXACT in `context-actions`, `Leader = j` gives two
   exact entries for one key. Either the leader entry wins (today's
   behaviour, plus a stated exception), or the plan's "report and drop the
   override" applies, which would drop a leader that works today.

Without section A a second matching rule is needed:

- R1, R2, R4 are exclusions. In editing tables `null` already stops the
  search, so `Any-Down: next` with `Any-Ctrl-Down: null` would express R1, but
  only with a rule that among `Any-` entries the one with more required
  modifiers wins. R2 needs two such blockers per key (`Any-Ctrl-`,
  `Any-Alt-`), 24 in each prompt; R4 needs three per key.
- R3 needs a tie-break between `Any-Ctrl-b` and `Any-Alt-b` on `Ctrl-Alt-b`;
  "more required modifiers" does not break it (one each), so table order would
  decide.
- The raw-key lookup (Shift rejected on default characters for nine owners)
  is not representable; immaterial in practice.

Behaviour that depends on whether an action was configured, not on matching,
cannot be expressed by any spelling rule and needs per-entry provenance (see
E3).

### E. Plan corrections and underestimates

1. "Seventeen owners take the leader" is 19 (`inherits_leader`; the guide's
   list agrees with 19).
2. The leader's role has three conditions (table above), not one, and two
   more roles outside `keys.ui` (lists and merge reviews read it as `Esc`).
   A `Leader: cancel` entry needs a condition; the list conditions
   (`list-filter-empty`) suggest a conditional entry such as
   `Leader: {if: input-empty, then: [cancel]}`. A multi-key `Leader`
   variable would also need sequence matching in every control that takes
   it, and in pickers its first key is typed text.
3. **Provenance.** Nine places change behaviour on
   `explicitly_configured` or on factory-vs-authored keys: `key-hints` arrows,
   `context-review` routing, `native-preview` projection (two rules),
   `native-window` character guard, `provider-reload` repeat suppression,
   Command-mode approval (`fresh_physical_approval_key`), the `pane-resize`
   legend, the `grammar-prefix`/`key-hints` deferred validation, and the
   raw-key lookup. With additive entries and exported built-ins, "configured
   action" stops being meaningful. Stage 5 needs per-entry provenance, and
   an exported built-in entry read back from a configuration must stay
   built-in (for example by comparing against the built-in table), or export
   and reload change behaviour.
4. **No fall-through into editing** holds for overlays only. Several owners
   read or pass to non-control tables by design: `context-review` reads
   Normal-mode motions (with prefixes); `plugin-manager-actions` falls through
   to the `list` table; `native-preview` takes its navigation from `media` and
   forwards to the source mode; `completion`, `merge-prefix`,
   `context-launcher`, `hover` pass their key on. `grammar-prefix`,
   `key-hints`, `character-input`, `macro-replay`, `native-window`,
   `merge-acknowledgment` are interceptors on editing dispatch, not overlays.
   The invariant should be restated per kind: overlays are closed;
   interceptors pass on what they do not bind, and pass-on is explicit where
   an action does it.
5. **Cross-table reservations.** `grammar-prefix`, `context-launcher`,
   `merge-prefix`, `merge-acknowledgment` and the leader reserve keys in
   editing, list and plugin bindings (`validate.rs`, `scopes.rs`,
   `actions.rs`, `keymap.rs`), with a retry under factory policy on conflict.
   Stage 5 changes those tables while stage 2 owns the validator; the coupling
   is not in the stage plan.
6. **Approval-bearing option keys.** `P` (permanent deletion), `x` (revoke)
   and tree-delete `y` become actions; the approval gates
   (`context_input_requires_presented_approval`, held-key suppression,
   `fresh_physical_approval_key`) must learn them. The invariant should list
   these actions, not only `accept`.
7. **`context-actions` section.** The context-menu letters live in the
   embedded presets' `context-actions:` section, per buffer type, which the
   plan does not mention beside `namespaces:`.
8. **`context-review` defaults.** Its scrolling actions have no default key;
   the default is "your Normal motions". "Every default has a spelling"
   requires either copying those keys into the table (and losing the link to
   Normal) or keeping the fallback as a documented exception.
9. **`text-confirmation`** is two controls in one (typed and untyped), with
   different typed-text and leader rules.
10. **`BackTab` spelling.** See the frontend note: a `BackTab` entry without
    `Any-` or `Shift-` never matches. The guide's "Shift-Tab does nothing" in
    `provider-reload` is probably wrong, since Shift-Tab arrives as
    `Shift-BackTab`, which is previous there *(verify on crossterm)*.
11. **Existing sequence support.** `context-review` (Normal prefixes),
    `native-preview` (projected sequences up to 8 keys) and merge reviews
    already handle multi-key input; the other executors are single-key.
