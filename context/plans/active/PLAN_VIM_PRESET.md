# Vim-style preset

Tracking: [#182](https://github.com/runyte/runyte/issues/182).
Delivery: [PR #207](https://github.com/runyte/runyte/pull/207), targeting `dev`.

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
