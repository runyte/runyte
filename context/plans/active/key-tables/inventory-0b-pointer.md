<!-- SPDX-License-Identifier: MPL-2.0 -->
## Stage 0b inventory: pointer

Read at `dev` 03464cc3. Every statement below was checked by reading the
named code unless it is marked *(assumed)*. The default reproductions in
section 2 were also checked by an exhaustive simulation of the precedence rule
over all 64 modifier sets, written outside the repository; no build was run.

Sources: `src/keymap/pointer_actions.rs` (actions, triggers, masks, defaults,
`compile`, `from_masks`, `export`, `label`, `help`), `src/keymap/pointer.rs`
(`PaneGestures`), `src/app/input.rs` (`handle_pointer_repeated`,
`open_pointer_link`, `forward_terminal_pointer`), `src/app/pane_drag.rs`
(`handle_pane_drag`), `src/app/floating.rs` (`handle_floating_pointer`),
`crates/runyte-native/src/{input_routing.rs, pointer.rs, interactions.rs,
viewport.rs, preview.rs, lib.rs}`, `src/protocol/frame.rs`, `src/help.rs`,
`src/keymap/native_preview.rs`, `src/keymap/export.rs`,
`docs/user-guide/key-binding-reference.md` ("Mouse gestures", "Gesture
groups", "Which gesture wins").

Modifier bits (`src/input.rs`): Shift 1, Ctrl 2, Alt 4, Super 8, Hyper 16,
Meta 32. A mask has one bit per exact modifier set, so 64 bits.

### 1. The 27 actions

Triggers: *Click* = `LeftClick`, `MiddleClick`, `RightClick`; *Drag* =
`LeftDrag`, `MiddleDrag`, `RightDrag`; *Double* = `LeftDoubleClick`,
`MiddleDoubleClick`, `RightDoubleClick`; *DirWheel* = `WheelUp`, `WheelDown`,
`WheelLeft`, `WheelRight`; *Wheel* = the native window's smooth wheel.

A Click and a Drag of one button are the same physical event: `Bindings::press`
evaluates a button-down as a Click for actions that accept clicks and as a
Drag for actions that accept drags. Double is a second press, timed by the
host for the tree (`TREE_DOUBLE_CLICK_INTERVAL`) and by GPUI `click_count == 2`
for media.

| Action | Description | Group | Triggers | Where it applies (consumer) | Frontend |
| --- | --- | --- | --- | --- | --- |
| `pane-move` | Move the pane | 0 | Drag | A tiled pane, anywhere in its area, except on a split border where `pane-resize` also matches (`pane_drag.rs`, `handle_pane_drag`, via `PaneGestures::action`). A floating pane, anywhere (`floating.rs`, `handle_floating_pointer`). The native client claims the press before media or preview handling (`input_routing.rs`, `Queue::editor_pane_gesture`). | both |
| `pane-extend` | Extend the pane into its neighbours | 0 | Drag | Tiled panes as above. On a floating pane the press is consumed with no effect (`handle_pane_drag` returns early for floating panes). | both |
| `pane-resize` | Resize the split at a shared pane border | 1 | Drag | Split borders (`input.rs`, `handle_pointer_repeated`, `pointer_resize_pair`); floating pane borders (`floating.rs`). Also used as an exclusion: pane gestures and `preview-select` yield to it on a border. | both |
| `tree-resize` | Resize the directory tree | 2 | Drag | The right-most column of the directory tree (`input.rs`, tree branch). | both |
| `select` | Select text | 3 | Drag | Pane content: documents and other text buffers, terminal review cells inside the body. On a native preview pane it only focuses the pane (`input.rs`). | both |
| `extend` | Extend the selection | 3 | Drag | As `select`. | both |
| `open-link` | Follow the link under the pointer | 4 | Click | Any press not taken earlier (see section 5); the link is looked up in the pane body (`input.rs`, `open_pointer_link`). Gated on `native_media`. | native only |
| `copy` | Copy the current selections | 5 | Click | A press on the active selection of the active pane (`input.rs`, copy branch, `pointer_over_active_selection`). Also reached from a native preview: a right press there is forwarded to the host while `preview-select` is at its default (`native/pointer.rs`, `factory_preview_fallback`). | both |
| `scroll-up`, `scroll-down` | Scroll up / down | 6 | DirWheel | Panes: document scroll, terminal scrollback (`input.rs`). The directory tree: moves the tree selection three rows (`input.rs`, tree branch). Native: smooth wheel outside media and preview surfaces, or over an overlay, is converted to these (`input_routing.rs`, `scroll_policy`; `lib.rs`, `ScrollAccumulator`). | both |
| `scroll-left`, `scroll-right` | Scroll left / right | 6 | DirWheel | Panes with horizontal overflow or a row prefix (`input.rs`). Ignored in the tree. | both |
| `tree-select` | Select a tree row | 7 | Click | Tree rows below the header row (`input.rs`). | both |
| `tree-open` | Open a file or toggle a directory | 8 | Double | Tree rows, second press on the same row and button within the interval (`input.rs`). | both |
| `session-activate` | Switch to the session | 9 | Click | The session strip row directly above the editor area (`input.rs`). | both *(native drawing of the strip assumed from the shared host cells)* |
| `media-pan` | Pan | 10 | Drag | Native media surface (`native/interactions.rs`, `media_mouse_down`; `viewport.rs`, `Viewport::begin_pointer`). | native only |
| `media-region` | Select a rectangular region | 10 | Drag | As `media-pan`. | native only |
| `media-auto-select` | PDF text in reading order; region on a scanned page; pan on an image | 10 | Drag | As `media-pan`. | native only |
| `media-toggle-zoom` | Toggle fit and twice fit on an image | 11 | Double | Media surface, `click_count == 2` (`interactions.rs`; `viewport.rs`). | native only |
| `media-zoom` | Zoom at the pointer | 12 | Wheel | Media surface (`interactions.rs`, `media_scroll`; `viewport.rs`, `pointer_scroll`). | native only |
| `media-horizontal` | Pan horizontally | 12 | Wheel | As `media-zoom`. | native only |
| `media-scroll` | Pan; at fit size a PDF changes pages | 12 | Wheel | As `media-zoom`. | native only |
| `preview-select` | Select document text | 13 | Drag | Native document preview surface (`native/pointer.rs`, `begin_local_pointer`; `preview.rs`, `preview_pointer`). The host only focuses the pane (`input.rs`). | native only |
| `preview-horizontal` | Scroll horizontally | 14 | Wheel | Preview surface (`preview.rs`, `preview_scroll`). | native only |
| `preview-scroll` | Scroll | 14 | Wheel | As above. | native only |
| `preview-zoom` | Zoom | 14 | Wheel | As above. | native only |
| `input-overflow-dismiss` | Dismiss the overflowing input notice | 15 | Click | The input-loss banner at the top right of the native window (`native/lib.rs`, banner `on_mouse_down`; `pointer.rs`, `dismiss_overflow`). | native only |

### 2. Defaults as spellings

Notation: `Any-M-T` matches every modifier set that contains `M`; `M-T` matches
exactly `M`. "Rule" is the plan's precedence: exact, then more required
modifiers, then table order. "Rule without order" replaces the last step by an
error for a tie between different actions.

#### Exact or `Any-`

| Region | Entry | Policy |
| --- | --- | --- |
| pane | `Alt-LeftDrag: pane-move` | EXACT |
| pane | `Alt-Shift-LeftDrag: pane-extend` | EXACT |
| border | `Any-LeftDrag: pane-resize` | ANY |
| tree | `Any-LeftDrag: tree-resize` | ANY |
| tree | `Any-LeftClick: tree-select` | ANY |
| tree | `Any-LeftDoubleClick: tree-open` | ANY |
| text | `Any-RightClick: copy` | ANY |
| text | `Any-WheelUp: scroll-up` | ANY |
| text | `Any-WheelDown: scroll-down` | ANY |
| text | `Any-WheelLeft: scroll-left` | ANY |
| text | `Any-WheelRight: scroll-right` | ANY |
| sessions | `Any-LeftClick: session-activate` | ANY |
| media | `Any-MiddleDrag: media-pan` | ANY |
| media | `Any-RightDrag: media-pan` | ANY |
| preview | `Any-LeftDrag: preview-select` | ANY |
| window | `Any-LeftClick: input-overflow-dismiss` | ANY |

The hand-written label for `pane-extend` is `Shift-Alt-LeftDrag`; the
generated spelling order is `Alt-Shift-` (`Modifiers::label`). Both parse.

#### Conditional

**Select and extend (text, `LeftDrag`).** Default: Shift → `extend`, else
`select`.

```yaml
text:
  Any-LeftDrag: select
  Any-Shift-LeftDrag: extend
```

64/64 sets reproduce under the rule, without the order step.

**Open-link (text, `LeftClick`).** Default: exactly `Super` on macOS, exactly
`Ctrl` on every other target (`cfg!(target_os = "macos")`, so FreeBSD and
other targets get `Ctrl`).

```yaml
text:
  Ctrl-LeftClick: { action: open-link, platforms: [linux, windows] }
  Super-LeftClick: { action: open-link, platforms: [macos] }
```

64/64 per platform. The preset already has an embedded-only `platforms` field
for key bindings (`src/keymap/presets.rs`, `Detail`), but `Platform::Other` is
`#[serde(skip)]`, so the non-macOS default cannot be stated for other targets.
A `not-platforms` form, a nameable `other`, or a built-in pointer default is
needed for bit-exactness on those targets.

**Media left drag (media, `LeftDrag`).** Default: Alt → `media-pan`, else
Shift → `media-region`, else `media-auto-select`.

```yaml
media:
  Any-LeftDrag: media-auto-select
  Any-Shift-LeftDrag: media-region
  Any-Alt-LeftDrag: media-pan
  Any-Alt-Shift-LeftDrag: media-pan    # resolves the Alt+Shift tie
```

With the fourth entry: 64/64 under the rule without the order step. Without it,
the 16 sets containing Alt and Shift tie between two one-modifier entries;
the order step reproduces the default only if `media-pan` is listed before
`media-region` (verified; the opposite order fails all 16).

**Media and preview wheel (`Wheel`).** Default: Ctrl or Super → zoom, else
Shift → horizontal, else scroll.

```yaml
media:
  Any-Wheel: media-scroll
  Any-Shift-Wheel: media-horizontal
  Any-Ctrl-Wheel: media-zoom
  Any-Super-Wheel: media-zoom
  Any-Ctrl-Shift-Wheel: media-zoom     # resolves the Ctrl+Shift tie
  Any-Super-Shift-Wheel: media-zoom    # resolves the Super+Shift tie
preview:                               # the same six with preview- actions
  Any-Wheel: preview-scroll
  Any-Shift-Wheel: preview-horizontal
  Any-Ctrl-Wheel: preview-zoom
  Any-Super-Wheel: preview-zoom
  Any-Ctrl-Shift-Wheel: preview-zoom
  Any-Super-Shift-Wheel: preview-zoom
```

With six entries: 64/64 under the rule without the order step. With the first
four only, 24 sets (Shift with Ctrl or Super) tie between one-modifier
entries of different actions; the order step reproduces the default only if
both zoom entries precede the horizontal entry. A tie between two entries of
the same action (Ctrl+Super) is harmless.

**Media toggle zoom (media, `LeftDoubleClick`).** Default: any set without Alt
and without Shift (16 sets). Neither `Any-` nor exact expresses "without".
The plan's rule cannot reproduce it compactly. Options:

1. Sixteen exact entries, one per subset of {Ctrl, Super, Hyper, Meta}.
   64/64; verbose in the preset and in export.
2. A blocker value that binds a gesture to nothing and takes part in
   precedence: `Any-LeftDoubleClick: media-toggle-zoom`,
   `Any-Alt-LeftDoubleClick: ignore`, `Any-Shift-LeftDoubleClick: ignore`.
   64/64 (an Alt+Shift tie between two blockers has one outcome).
3. Change the default to `Any-LeftDoubleClick` (a D5-style decision). An
   Alt- or Shift-double-click on an image would then also toggle zoom while
   starting a pan or region (`Viewport::begin_pointer`).

#### Summary of the rule

The rule as written (exact, more modifiers, table order) reproduces every
default except `media-toggle-zoom`, and only through table order for the media
drag and both wheels. Proposed smallest rule: exact, then more required
modifiers; a tie between different actions is an error, and the preset writes
the intersection entry (five extra entries: one for the media drag and two
for each wheel region). Reasons: YAML mapping order carries no
meaning in the YAML data model, a person's additions have no defined position
in "the preset's order", and an error is order-independent as the rest of the
keys section already is ("conflicting rules are rejected whatever their
order"). `media-toggle-zoom` still needs option 1, 2 or 3.

Precedence is resolved per (region, trigger) at compile time: the compiled
mask of an action is the set of modifier sets for which it wins. Entries with
different triggers never compete in compilation, even when they are the same
press (section 5).

### 3. Regions

| Region | Hit area | Actions | Groups |
| --- | --- | --- | --- |
| `pane` | Any pane, over its text, terminal, media or preview content; not over the tree | `pane-move`, `pane-extend` | 0 |
| `border` | Split borders and floating pane borders | `pane-resize` | 1 |
| `text` | Pane content that is not a native media or preview surface: documents, lists, terminal review, the active selection | `select`, `extend`, `open-link`, `copy`, `scroll-up`, `scroll-down`, `scroll-left`, `scroll-right` | 3, 4, 5, 6 |
| `tree` | The directory tree, its rows and its right border column | `tree-select`, `tree-open`, `tree-resize` | 7, 8, 2 |
| `sessions` | The session strip | `session-activate` | 9 |
| `media` | A native image or PDF surface | `media-pan`, `media-region`, `media-auto-select`, `media-toggle-zoom`, `media-zoom`, `media-horizontal`, `media-scroll` | 10, 11, 12 |
| `preview` | A native document preview surface | `preview-select`, `preview-zoom`, `preview-horizontal`, `preview-scroll` | 13, 14 |
| `window` | The native window's input-loss notice | `input-overflow-dismiss` | 15 |

Mappings considered and rejected, each because it breaks a default or
misdescribes the hit area:

- `pane` and `border` merged: `Alt-LeftDrag: pane-move` (exact) would beat
  `Any-LeftDrag: pane-resize` on a border; today the border resizes.
- `tree-resize` in `border`: its default equals `pane-resize`'s
  (`Any-LeftDrag`), so the table could not hold both defaults.
- `pane` merged into `text`: the defaults would reproduce (exact over `Any-`),
  but pane gestures also win over media, preview and mouse-reporting
  terminals, which `text` does not cover.
- `sessions` with `window`: both defaults are `Any-LeftClick`.
- `media` with `preview`: both zoom defaults are `Any-Ctrl-Wheel`.

Group 6 crosses regions: `scroll-up` and `scroll-down` also act in the tree.
Masks are per action, so a `tree` table cannot have wheel entries of its own
without new actions, which would change the `[[u64; 14]; 27]` wire shape. The
proposal keeps the wheel out of the `tree` table and documents that the tree
follows `text`'s `scroll-up` and `scroll-down`.

### 4. D8: pairs affected

Under the mapping in section 3, two actions can collide in a table only when
their accepted triggers overlap. Pairs in one region from different groups:

| Region | Pair | Triggers overlap | Effect of D8 |
| --- | --- | --- | --- |
| text | `open-link` / `copy` | yes (Click) | The only affected pair. |
| text | `select`, `extend` / `open-link`, `copy` | no (Drag / Click) | None; they cannot share a key now or after. They still share a press (section 5). |
| text | `scroll-*` / any other `text` action | no | None. |
| tree | `tree-resize` / `tree-select` / `tree-open` | no (Drag / Click / Double) | None. |
| media | groups 10 / 11 / 12 | no (Drag / Double / Wheel) | None. |
| preview | groups 13 / 14 | no (Drag / Wheel) | None. |

**`open-link` / `copy`.** Today both may list the same exact gesture. In the
native window `open-link` is tested first and consumes the press even where no
link is found (`input.rs` returns `Changed` after `open_pointer_link`), so
`copy` never runs there for that gesture; in the terminal edition `open-link`
does not exist and `copy` runs. No default relies on it (`Ctrl-LeftClick` and
`Any-RightClick` use different buttons). After the change a shared exact
gesture is impossible, and an exact `open-link` entry also takes that set from
an `Any-` `copy` entry at compile time. What is lost: one exact gesture that
opens links in the native window and copies in a terminal. Nothing else.

**Reverse (one group, several regions).** Group 6 (`scroll-up`,
`scroll-down`) acts in `text` and in the tree; see section 3. Groups 0 and 1
act on tiled and floating panes, which stay in one region each. Group 5
(`copy`) is also reached from a preview by the right-click fallback.

### 5. Hit precedence not expressible in tables

Host order, `src/app/input.rs`, `handle_pointer_repeated`:

1. In the command line or with an input overlay open, all pointer input is
   consumed.
2. A floating pane: `pane-move` anywhere in it; `pane-resize` on its border; a
   left press on its title row moves it whatever the bindings (hard-coded); any
   other border press only activates it. `pane-extend` is consumed with no
   effect.
3. A drag in progress keeps its action until release (tree resize, pane move,
   selection, resize).
4. The tree, unless a floating pane covers it: `tree-resize` on the right-most
   column; otherwise `tree-select` and `tree-open` on rows below the header
   row; the header row is inert; `scroll-up` and `scroll-down` move the tree
   selection; nothing else applies there, including pane gestures.
5. Pane gestures anywhere in a tiled pane, except on a split border where
   `pane-resize` also matches.
6. Native: a press that matches `preview-select` in a preview body (not on a
   resize border) focuses the pane.
7. Native: a press that matches `open-link`, with no border or session-strip
   check. A Ctrl-press (Super on macOS) on a split border or on the session
   strip is consumed and does nothing. This contradicts the guide's "Border
   resizing comes first"; either the code adds the border check that step 6
   has, or the guide states it.
8. A terminal whose program reads the mouse, outside review, receives every
   event in its body.
9. The session strip: `session-activate`.
10. A split border: `pane-resize`.
11. Text: `select` or `extend`, unless `copy` matches and the press is on the
    active selection. Inside a native preview pane, focus only.
12. The wheel over a pane: `scroll-*`.
13. `copy` on the active selection; elsewhere the press is consumed.

Native client order, `crates/runyte-native/src/input_routing.rs`,
`route_pending`:

- Pane gestures are claimed first, over media and preview surfaces, and own
  the release even if the modifier is let go first.
- A press on a media surface goes to the media actions; an unmatched press is
  swallowed. On a preview surface, a right press goes to the host while
  `preview-select` is at its default (host `copy`); `preview-select` starts a
  selection; anything else is swallowed.
- A middle press elsewhere reaches the host only if a host action
  (`Action` index below `media-pan`) or `preview-select` matches.
- The wheel over an overlay goes to the host; over a media or preview surface
  to that surface's wheel actions, unmatched swallowed; elsewhere it becomes
  `scroll-*` steps.
- The input-loss banner takes `input-overflow-dismiss` before the window.

Behaviour tied to an action being at its default (`Bindings::is_default`):
the preview right-click fallback; `copy` claiming its button when changed;
media "strict" capture (`begin_local_pointer`); the wording of link, copy,
region and overflow messages. With additive entries, any added entry makes the
action non-default, so adding a second `preview-select` gesture turns off the
right-click copy fallback. Stage 6 should decide whether these key on "the
default entries are present" instead of whole-mask equality.

### 6. Rollback and errors

Today (`compile`): a `pointer` value that is not a mapping, has more than 27
keys, or names an unknown action rejects the section (all defaults). Within
each of the 16 groups, any error rolls the whole group back to its defaults
and keeps other groups' changes: value not a list, more than 192 gestures,
non-string gesture, spelling over 64 bytes, trigger not accepted by the action,
unparseable modifiers, duplicate gesture within an action, or an overlap
between two actions of the group ("explicitly replace both lists"). The
receiving side re-checks owner disjointness and accepted triggers in
`Bindings::from_masks` (`src/protocol/frame.rs`).

Proposed for region tables:

| Error | Unit dropped | Report |
| --- | --- | --- |
| `pointer` not a mapping | all personal pointer entries | expected region tables |
| Unknown region | that region's entries | list of regions |
| Region value not a mapping | that region's entries | |
| Gesture key not a string, over the byte limit, unknown trigger, bad or repeated modifier, `Any-` not first or repeated | the entry | |
| Two keys that normalise to one gesture (modifier order, `Cmd-` and `Super-`) | both entries, whatever their order | both spellings |
| Value not an action name, `null` or the blocker value | the entry | |
| Action not in this region | the entry | the action's region |
| Trigger not accepted by the action | the entry | accepted triggers |
| `KEY: null` where only `Any-KEY` exists | the entry | the spelling to use |
| `KEY: null` that removes nothing | the entry | warning; silent for an entry filtered out by `platforms` |
| Tie between `Any-` entries of different actions (if order is dropped) | the person's entries for that (region, trigger) | the intersection entry to add |
| Entry count over the region limit | the region's entries | |

`Any-LeftDrag` and `LeftDrag` are not duplicates: they are two entries, and
`LeftDrag` wins for the empty set. A gesture whose winning action does not
exist on the running frontend (`open-link` in a terminal) is not an error.
Compiled masks stay disjoint within each group because every group lies in one
region and each (region, trigger, modifier set) has one winner, so
`from_masks` validation needs no change.

### 7. Export, label and help

- `Bindings::export` writes only changed actions in the 0.5 shape. Masks do not
  determine entries uniquely, so the keymap must keep the resolved entry list
  per region beside the masks, and export and `:write-config` print entries
  (`null` for removed built-in entries). The round-trip test in
  `src/keymap/export.rs` already compares masks and can stay.
- `label(action)` serves actionable messages (`input.rs` link and copy
  feedback; native overflow hint and media copy message) and help. The native
  client receives masks only, so `label` must stay mask-based. It can render
  an up-set mask as `Any-M-T`; the hand-written default labels become
  unnecessary once help prints tables.
- `help(title, actions)` becomes help per region. Callers: `src/help.rs`
  (`HelpTopic::pointer_actions` for media, and the general Mouse section,
  which prints `name: label` for all 27), `src/keymap/native_preview.rs`
  (preview gestures).
- Wire and native crate: the protocol carries `[[u64; 14]; 27]` and nothing
  else (`src/protocol/frame.rs`, `pointer_bindings`, `from_masks`). The native
  crate uses `Action` variants, `press`, `matches`, `wheel`, `is_default`,
  `same_action`, `pane_gestures` and `label`; it reads no action names.
  `input_routing.rs`, `host_pointer_press`, relies on the enum order (index
  below `MediaPan`), so the enum order must not change.

### 8. Converter from 0.5

0.5 form: `keys.pointer.ACTION: [GESTURE, ...]`; a list replaces the action's
defaults, `[]` removes them; omitted actions keep their defaults, also with
`keys.preset: null`.

1. Apply 0.5 validation first. A section 0.5 rejected, or a group it rolled
   back, converts to nothing, with a note: 0.5 kept the defaults there.
2. For each remaining action A with list L, in A's region: emit `KEY: null` for
   each built-in entry of A (for `open-link`, both platform entries), then
   `SPELLING: A` for each spelling in L, normalised, exact.
3. Compile the result and compare each (region, trigger) with the 0.5 masks.
   Removing A's `Any-` entry can hand sets to another action's less specific
   `Any-` entry. Example: 0.5 `extend: [Ctrl-Shift-LeftDrag]` leaves
   `Shift-LeftDrag` unbound; the naive conversion makes it `select` (31 sets
   differ, verified). Repair per differing set with a blocker entry, or, without
   a blocker value, by replacing the other action's `Any-` entry with exact
   entries for its 0.5 mask (at most 64 per trigger).
4. A gesture both `open-link` and `copy` listed: keep `open-link` (the native
   result) and report that the terminal edition no longer copies on it.

Examples:

| 0.5 | New |
| --- | --- |
| `pane-extend: [Ctrl-Alt-LeftDrag]` | `pane: {Alt-Shift-LeftDrag: null, Ctrl-Alt-LeftDrag: pane-extend}` |
| `select: [LeftDrag]`, `extend: [Ctrl-LeftDrag]` | `text: {Any-LeftDrag: null, Any-Shift-LeftDrag: null, LeftDrag: select, Ctrl-LeftDrag: extend}` |
| `open-link: [Alt-MiddleClick]` | `text: {Ctrl-LeftClick: null, Super-LeftClick: null, Alt-MiddleClick: open-link}` |
| `tree-open: [MiddleDoubleClick]` | `tree: {Any-LeftDoubleClick: null, MiddleDoubleClick: tree-open}` |
| `copy: []` | `text: {Any-RightClick: null}` |
| `media-zoom: [Alt-Wheel]` + `media-horizontal: [Shift-Wheel]` + `media-scroll: [Wheel]` | `media:` the six built-in wheel entries as `null`, then `Alt-Wheel: media-zoom`, `Shift-Wheel: media-horizontal`, `Wheel: media-scroll` |

There is no single "replace this action's defaults" form; it is the `null`
entries of step 2.

### 9. Corrections to the plan

- The tie-break "the table's order in the preset" is needed for three defaults
  and avoidable with five intersection entries; it depends on YAML mapping
  order and gives a person's entries no defined place. Proposed: a tie between
  different actions is an error.
- `media-toggle-zoom`'s default ("without Alt or Shift") is neither exact nor
  `Any-`: it needs sixteen exact entries, a blocker value, or a changed default.
- "The mapping cannot hold one gesture twice" does not make one action per
  press: a Click entry and a Drag entry of one button are the same press, and
  their order is fixed in code (section 5).
- `scroll-up` and `scroll-down` act in the tree as well as in text; a separate
  tree wheel would need new actions and a wire change.
- `null` alone cannot reproduce every valid 0.5 configuration; the converter
  needs a blocker value or exact enumeration.
- `open-link`'s non-macOS default covers targets that `platforms` cannot name.
- `keys.preset: null` keeps pointer defaults today. If pointer defaults move
  into the preset file, as "a preset file has the same sections" implies, the
  mouse loses selection, scrolling and the rest under `keys.preset: null`.
  Either the pointer tables stay built in, or `keys.preset: null` is
  documented to clear them.
- The native window lets `open-link` pre-empt border resizing and the session
  strip; the guide says border resizing comes first.
- Additive entries interact with `is_default`-keyed behaviour (section 5).
