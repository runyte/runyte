# Floating panes

Tracking issue: [#193](https://github.com/runyte/runyte/issues/193).
Target: `dev`. Status: implementation completed 2026-12-05; archived
2026-12-06. Delivered by [PR #194](https://github.com/runyte/runyte/pull/194),
[#196](https://github.com/runyte/runyte/pull/196),
[#197](https://github.com/runyte/runyte/pull/197) and
[#205](https://github.com/runyte/runyte/pull/205) into `dev`.

## Behavior

Panes have docked or floating placement independently of their content. All
buffer types and terminals work in floating panes in both frontends. Hidden
floats retain pane state; their terminals keep running. A PTY has at most one
visible presentation. Floats remain above the docked layout, including its
fullscreen or Zen presentation. Focus and z-order are explicit; pointer hits
never pass through a float. Native prompts and approvals remain above panes.

Defaults:

| Binding | Action |
| --- | --- |
| Ctrl-w p | Hide all visible floats; else show the set last hidden together; create scratch if none exists |
| Ctrl-w P | `pane-floating-new`: always a new scratch float. A single action: the earlier three-step program `[pane-floating-open, new-buffer, mode-enter]` made mode-flow analysis of every configured keymap measurably slower (+17% host readiness in debug with `keys.bind`) |
| Ctrl-w c | Hide the focused float |
| Ctrl-w t / Space t f | Toggle last floating terminal; create if none exists |
| Space t N | New floating terminal |
| Space t c | Next floating terminal, including hidden floats, stable creation order |
| Space w w | Next visible pane (`Ctrl-w w` removed) |
| Space t n / :terminal | Terminal in current pane, unchanged |

The `Ctrl-w p`/`P` split, the `f` destination marker and `:merge` were added
after the first implementation, to keep the `Ctrl-w` namespace small while
making all floats show and hide together.

All operations use action descriptors and configured bindings, including
terminal Insert admission. Preserve displaced previous-pane navigation as a
bindable action. Terminal toggling tracks terminal identity after replacement
by another buffer. New float, float active pane, dock active pane, hide one/all,
and list Float operations are independently available. Explicit list bring
moves content rather than duplicating a PTY. Splits from floats create offset
floats, with existing document/terminal split content semantics.

Floats start centered at approximately 80% of available editor space; saved
bounds clamp to smaller screens. At least one docked pane remains. Converting
the last docked pane creates a scratch replacement. Docking a float inserts it
beside the most recently focused docked pane, falling back to an existing one.
Hiding restores the last valid visible focus, ultimately a docked pane.

`:move` previews placement; floating movement preserves size, docked movement
selects valid Alt-drag destinations (outer edges, beside another pane, swaps).
Directional keys select/move; Enter applies and Escape cancels. `:resize`
retains Tab/Shift-Tab edge cycling, directional edge moves, undo, apply/cancel.
Geometry previews do not resize PTYs until accepted. Title drag and Alt-drag
move floats; border/corner drag resizes live. Screen/layout/attachment changes
cancel stale drafts and gestures. Terminal Escape continues to reach the child.

## Architecture

- Retain `Layout` as the docked split tree and `App::panes` as content owner.
  Add bounded floating placement/order/visibility metadata keyed by pane id.
  Centralize visibility, hit testing, focus, clamping and lifecycle helpers.
- Prepare docked panes followed by visible floats in z-order. Preserve the
  maximized docked identity independently of focused float. Snapshots carry
  floating presentation so both renderers compose frames and occlude bodies,
  cursors, media and hit regions consistently. Update the private protocol
  when snapshot wire values change; do not extend the public plugin contract.
- Reuse terminal identity, selection, review, history, exit behavior and host
  ownership. Hidden floats must not resize terminals or mark output viewed.
- Share geometry rules between mouse and keyboard. Keep geometry drafts
  separate from live layout and reuse existing drop validation for docked moves.
- Register semantic actions, palette commands, preset bindings, list actions,
  UI-owner actions and hints through existing registries. No physical-key
  special cases for floating commands.
- Audit pane removal, buffer eviction, navigation, splitting, equalization,
  fullscreen/Zen, session attachment, context snapshots and native previews.

## Implementation sequence

1. Review design and integration points with Astra Medium; resolve findings.
2. Implement placement model, visibility/focus and lifecycle with behavior tests.
3. Integrate both frontend snapshots/rendering, pointer routing and terminal
   geometry, including maximized docked panes and hidden floats.
4. Add registered actions/defaults, list conversions and keyboard move/resize.
5. Update user guide, keymap register and UI vocabulary together; add regression
   coverage for remapping, content types, geometry, terminal identity and focus.
6. Iterate Astra Medium implementation reviews and fix substantive findings.
7. Run formatting, core and desktop clippy/tests, guide validation and canonical
   core coverage (89% floor). Report platform checks unavailable locally.
8. Commit, push feature branch and open PR explicitly targeting `dev`, linking
   #193. Move this plan to completed only when implementation is complete.

## Validation

Behavior coverage includes toggle/create distinction, multiple float cycling,
hide/restore geometry and focus, dock conversion of the last pane, stable PTY
identity/no duplicate presentation, terminal exit, all-content navigation,
splitting, fullscreen/Zen layering, tiny screen clamping, topmost pointer hits,
mouse child-input exclusion, move/resize apply/cancel, remapped actions and
private protocol round trips. Frontend coverage must verify opaque float
composition and correct cursor/media occlusion. Fixture storage remains isolated.

## Implementation decisions and review

- Floating placement is a separate ordered collection of ordinary pane IDs;
  the split tree owns docked panes only. Visibility is shared by rendering,
  host observations, Git refresh and terminal activity tracking.
- Floating boundaries are always framed, regardless of the docked pane style.
  Snapshots are ordered back to front; both frontends use topmost whole-pane
  ownership before routing content input. Native media and document previews
  use the same pane order and mask higher panes and native overlays.
- Private bundled protocol version 101 records the overlapping-pane semantics.
  Public plugin DTOs are unchanged.
- Terminal cycling keeps stable membership separately from z-order. A terminal
  moved to a docked pane leaves that membership. Restoring a terminal whose old
  float now shows another buffer preserves that buffer and creates another
  floating presentation, retaining the former geometry where available.
- Geometry previews use captured layout, placement, focus, screen and attachment
  identity; changes cancel stale previews. Docked movement reuses validated
  Alt-drag destinations; floating movement and edge resizing keep their draft
  separate from live terminal sizes until acceptance.
- Astra Medium reviewed the design and successive implementation revisions.
  Findings fixed included native media occlusion, hidden-terminal restoration,
  pointer gesture ownership, sidebar input/cursor occlusion, Git visibility,
  comparison-side selection and terminal membership after content swaps. The
  final focused review reported no remaining concrete blockers.
