# Source provenance

This register records the source and review status of external or generated
material in Runyte. It is intended to survive refactoring and to be updated on
future provenance-audit runs.

This targeted record began with findings confirmed on 2026-07-27 and was
extended for the V7 syntax dependency baseline on 2026-08-08. It is not a
claim that a complete repository-wide provenance audit is finished.

## Register

| Runyte path | External project or producer | Upstream file or artifact | Upstream revision | Class | Confidence | Evidence | Applicable license or status | Notice added | Last reviewed commit | Review date | Unresolved questions |
|---|---|---|---|---|---|---|---|---|---|---|---|
| `src/config.rs` (`github-light`) | projekt0n/github-nvim-theme and its generated GitHub Primer light primitives | `lua/github-theme/palette/github_light.lua`, `primitives/light.lua`, and the generated syntax/editor specs | `c106c9472154d6b2c74b74565616b877ae8ed31d` | B — adapted or translated code | High | The palette, generated spec, color blending, editor groups, and syntax groups were read at the pinned revision. Runyte translates them into its smaller semantic role set and adds mode cursors and jump-label colors. | MIT: copyright (c) 2021 projekt0n̅; generated Primer primitives copyright (c) 2018 GitHub Inc. | `THIRD_PARTY_NOTICES.md` entry and both notices in `licenses/GitHub-Nvim-Theme-MIT.txt` | Working tree based on `c61b03b` | 2026-08-19 | Recompare the palette and generated Primer primitives when updating the pin. |
| `resources/logo/runyte_logo.svg` | None — original work by the project owner | No upstream source work; the SVG is the design source; its 300x300 PNG export is not in the repository | Not applicable | F — no meaningful similarity to an identifiable external source found | High | The owner states the mark is their own Inkscape design. The SVG carries Inkscape editing metadata and an `inkscape:export-filename` of `runyte.png`. It carries no C2PA manifest or any other generative-provenance claim and declares no third-party author. The committed hash is `ad41c19e469103da0c1e4ff53dca3adeb08206d207dd15ac9d26761a57c5cdf2`. The register earlier recorded `57b62be0f987bf4ac4b22679e12ae1dce9f6944831021a13b1f606d627f368c3` for the SVG and listed the PNG export; neither matches the public repository, where the SVG is unchanged since its first commit and the PNG was never committed. | Project owner's own work; covered by the root `LICENSE` with the rest of the repository. | Asset entry in `THIRD_PARTY_NOTICES.md`; file left unchanged | `49435c7` | 2026-08-10 | None identified. This file replaced the AI-generated `logo/R.png` recorded in this register before 2026-08-10; the earlier distribution-rights question no longer applies. |
| `src/syntax/mod.rs` | Helix `tree-house` project | `tree-house 0.4.0` (`highlighter`) and `tree-house-bindings 0.3.2` (`bindings`) crates | `75d213c4033ccf3ea98a5539d7d7c4005d8fb2ea` and `358188cc6693cc7e78ed637b66822401df320803` | E — ordinary dependency use | High | Cargo manifests, lock checksums, crate VCS metadata, and shipped license files; exact details are recorded in `docs/dependency-license-inventory.md`. | MPL-2.0; vendored Tree-sitter C source in the bindings crate carries MIT terms. Runyte keeps all dependency types inside `src/syntax/`. | Exact manifest pins, dependency inventory, and `THIRD_PARTY_NOTICES.md` entry | `fc68a437cc2a1c5d63ad1f63e9401730848c7a29` | 2026-08-08 | Re-audit API, license files, and isolation before either exact pin changes. |
| `src/syntax/grammars.rs` and `src/syntax/queries/` | Tree-sitter grammar repositories | Statically linked grammar crates and query constants enumerated in `docs/dependency-license-inventory.md`; selected Protobuf, Zig, CMake, SQL, and INI query files are copied or adapted locally; other capability queries target the exact registered grammar versions | Per-package revisions recorded in `docs/dependency-license-inventory.md` | E — ordinary dependency use for grammar/query constants; A — adopted upstream query files; B — query files adapted to Runyte's capture or predicate dialect; F — Runyte-authored capability files | High | Cargo manifests and checksums, crate VCS metadata, byte comparison with packaged queries, explicit source/version headers, the Runyte grammar table, and query compilation plus representative behavior tests for every added language. | Grammar and copied-query material is MIT except `tree-sitter-ini` and its fold query, which are Apache-2.0. Runyte-authored files are MPL-2.0. The Kotlin highlight query has the separate Apache-2.0 provenance recorded below. | Per-package dependency inventory, per-file SPDX/source headers, full Apache-2.0 terms, and grouped `THIRD_PARTY_NOTICES.md` entry | Working tree based on `a4ad251` | 2026-08-29 | Eleven audited MIT crate archives omit a top-level license file. Re-audit every local query when its exact grammar pin changes. |
| `tree_sitter_kotlin_sg::HIGHLIGHTS_QUERY` used by `src/syntax/grammars.rs` | nvim-treesitter via `ast-grep/tree-sitter-kotlin` | `queries/kotlin/highlights.scm`, substantially adapted by the Kotlin grammar from the cited upstream query | nvim-treesitter `f8ab59861eed4a1c168505e3433462ed800f2bae`; packaged by Kotlin SG at `1a6f9b1ee1125a7357493eeb95da48d16ac302b4` | E — ordinary dependency use with separately licensed query material | High | The packaged header identifies its source revision and Apache license and mentions removed `#lua-match?` patterns. Exact comparison also finds adaptations to comment, string/interpolation, regex, null, operator, keyword-node, and related patterns; the crate exports the resulting file as `HIGHLIGHTS_QUERY`. | Apache License 2.0 for the adapted highlight query; the Kotlin grammar and generated parser separately declare MIT. | Exact attribution in `THIRD_PARTY_NOTICES.md` and full terms in `licenses/Apache-2.0.txt` | `4a83370` | 2026-08-09 | Re-check the complete adaptation diff, upstream revision, and any upstream NOTICE file on upgrade. |
| `src/syntax/grammars.rs` and `src/syntax/queries/dockerfile/injections.scm` | WharfLab / tree-sitter-containerfile | `tree-sitter-containerfile 0.9.2`, including `queries/highlights.scm` and the Bash subset of `queries/injections.scm` | Archive reports `1df9124b22a72dde8683aab6f762ff4857acfeab` with `dirty: true`; exact archive checksum is in the dependency inventory | E — dependency use; B — reduced injection query | High | Audited crate manifest, query sources, VCS metadata, both license files, and behavior tests | MIT: copyright (c) 2026 WharfLab and copyright (c) 2021 Camden Cheek | `THIRD_PARTY_NOTICES.md` and both texts in `licenses/Tree-Sitter-Containerfile-MIT.txt` | Working tree based on `558f533` | 2026-09-08 | Re-audit the archive and queries when changing the exact pin; the reported revision alone does not reproduce the dirty source tree. |
| `src/syntax/grammars.rs`, `queries/hcl/highlights.scm`, `queries/ruby/locals.scm`, and `queries/php/injections.scm` under `src/syntax/` | Tree-sitter XML, HCL, Ruby, and PHP projects | Exact-pinned crate archives and repository license files for XML 0.7.0, HCL 1.1.0, Ruby 0.23.1, and PHP 0.24.2 | Exact revisions and checksums in `docs/dependency-license-inventory.md` | E — dependency use; B — adapted Ruby/PHP queries; F — Runyte HCL query | High | Audited manifests, query/node sources, VCS metadata, license texts, and syntax behavior tests | HCL grammar Apache-2.0; other grammars and adapted queries MIT; Runyte HCL query MPL-2.0 | `THIRD_PARTY_NOTICES.md`, existing Apache-2.0 text, and XML/Ruby/PHP MIT texts in `licenses/` | Working tree based on `b022d1f` | 2026-09-08 | Re-audit on pin changes; XML and Ruby crate archives omit licenses, so the exact repository texts are retained locally. |
| `src/syntax/grammars.rs` and `src/syntax/queries/elixir/highlights.scm` | `elixir-lang/tree-sitter-elixir` | Exact-pinned `tree-sitter-elixir 0.3.5` crate, including its packaged highlight query | `e2d9e6e0e76b0c436fa48a0b8c32a031d0cbdf49`; checksum in `docs/dependency-license-inventory.md` | E — dependency use; F — Runyte-authored scope repair | High | Audited crate manifest, binding, C parser and scanner, queries, VCS metadata, license, and syntax behavior tests | Grammar and packaged highlights Apache-2.0; local query fragment MPL-2.0 | `THIRD_PARTY_NOTICES.md` and existing `licenses/Apache-2.0.txt` | Working tree based on current public history | 2026-09-23 | Re-audit the query and grammar ABI on pin changes. |

## Classification key

- **A — Direct copy:** substantially unchanged external material.
- **B — Adapted or translated code:** expressive structure retained through a
  translation, reorganization, or rewrite.
- **C — Close reconstruction with uncertain provenance:** strong similarity
  without enough history to determine its source.
- **D — Behavioral compatibility or inspiration:** shared behavior or public
  interface without copied implementation.
- **E — Ordinary dependency use:** an external package used through its public
  API.
- **F — No meaningful similarity:** no attribution-triggering similarity to an
  identifiable external work was found.

## Audit baseline

- Initial Runyte commit reviewed:
  `32fa579a210396829880d67fcbdfb139c3a757d1`
- Initial review date: 2026-07-27.
- Initial working tree: the MPL-2.0 transition and this provenance record were
  uncommitted at the time of review.
- V7 syntax dependency baseline commit before documentation:
  `fc68a437cc2a1c5d63ad1f63e9401730848c7a29`.
- V7 syntax dependency review date: 2026-08-08.
- Logo replacement commit: the owner's original artwork replaced the
  AI-generated `logo/R.png` on 2026-08-10.
- Files requiring review on the next audit:
  - `resources/logo/runyte_logo.svg`
  - `THIRD_PARTY_NOTICES.md`

On the next audit, compare the logo hash with the register. Also compare the
exact syntax dependency pins, lock checksums, packaged revisions, query paths,
and shipped license files with `docs/dependency-license-inventory.md`.
