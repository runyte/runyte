# Test coverage

This register records Runyte's source-based Rust coverage baseline and the CI
floor derived from it. It measures which instrumented code the ordinary test
suite executes; it does not replace review of test quality, platform behavior,
or uninstrumented external programs.

The canonical command is:

```sh
cargo llvm-cov --locked --package runyte
```

## Target measure

Native Windows Phase 1 adds a required MSVC build/lint/test job. Its coverage is
provisional: no native Windows `cargo llvm-cov --locked --package runyte` baseline has
been measured. The coverage badge and 90% enforced floor continue to describe
Linux and macOS. Windows tests do not replace either existing coverage gate.
The required `Native Windows` check passes only when its parts pass: an
integration job (formatting, Clippy, binary, integration and documentation
tests, example builds, and the acceptance steps below) and two shards of the
library unit tests, split by the complementary filters `app::tests::` and
`--skip app::tests::`. Together they build and run every default `cargo test`
target once; [CI scheduling](ci-scheduling.md) records the build settings.

The Windows unit-test shard `rest` separately requires three native clipboard
acceptance tests:
text round-trip, image reads, and isolation between concurrent fixtures.
They are ignored by the ordinary suite because creating named private window
stations requires administrator privileges. The CI step runs each explicitly
with `--ignored --exact` and requires its passing result; a missing or refused
test fails the job. Pure conversion and worker tests remain in the ordinary
suite. Fixtures never fall back to a shared window station or user clipboard.
This privilege requirement belongs to test isolation, not editor clipboard use.

The Windows integration job also requires exact passing results for
`restart_success_replaces_host_and_preserves_protected_state` and
`restart_refuses_detached_policy_without_breakaway_job` in
`tests/windows_session_cli.rs`. A nested breakaway job provisions successful
detached creation inside a fixture-owned kill-on-close job; an unsupported
runner policy fails acceptance. Refusal never counts as replacement evidence.
`successful_saves_have_complete_contents_after_acknowledgement` in
`tests/windows_save_visibility.rs` reports concurrent pathname-open errors and
requires exact contents after each of 128 successful saves. These cases also
run in the ordinary native suite; their reexecuted helper tests are ignored
only to prevent running them outside the owning fixture.

Coverage is measured as the total **Lines** percentage printed by that
canonical command. It is the only current measure that `cargo-llvm-cov` can
enforce directly and identically in a local run and in CI. It is a reported
source-coverage figure, not a claim about how much production-only Rust
source has run: stable Rust still instruments inline `#[cfg(test)]` modules in
the same source files as production code, and `cargo-llvm-cov` cannot exclude
only those portions of a file.

A custom source parser that subtracts test item ranges would introduce a
second, Rust-syntax- and configuration-sensitive coverage implementation that
the compiler does not verify. Runyte therefore does not use such a figure as a
gate. New behavior coverage should preferentially live in standalone files
under `tests/` or existing source subdirectories named `tests`, which
`cargo-llvm-cov` excludes, so adding a test does not itself inflate the
figure. Revisit this decision if stable Rust gains a compiler-owned way to
exclude inline test code from source coverage.

An earlier target of above 95% line coverage was withdrawn on 2026-09-28. The
standard is now to maintain the current coverage. Every change keeps the
canonical result at or above the enforced floor on both
`x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`. New behavior brings its
own tests, so the recorded baselines, about 92% of lines on each target, do
not wear away over time. The floor can still be raised when a new baseline
justifies it; the floor, the CI threshold and the README badge then change
together. The dated entries below that mention the 95% target record progress
toward it before it was withdrawn.

CI uses `cargo-llvm-cov` 0.9.0, publishes the full per-file summary in the job
summary, retains an HTML report as a `rust-coverage-html-<runner>` artifact for
each Linux/macOS runner for 14 days, and fails below 90% total line coverage.
On pull requests, main pushes, manual full runs and nightly dev runs, the
canonical instrumented suite is the test execution inside the existing required
`Gates (ubuntu-latest)` and `Tests (macos-latest)` checks. There is no second
uninstrumented run of the same suite in those jobs. Direct dev/exp pushes run
ordinary Linux tests in the separately named Development checks workflow;
those results do not substitute for the full PR checks. See
[CI scheduling](ci-scheduling.md).

Adding a platform job does not establish a new measured baseline until that job
has passed. The floor is deliberately below
the observed baseline because conditional Linux and macOS code changes both the
instrumented denominator and the paths available to a run on one platform.

## 2026-12-17 — key tables, floor raised to 90%

The `Gates (ubuntu-latest)` check of pull request
[#335](https://github.com/runyte/runyte/pull/335) measured **93.68% total
lines** on `x86_64-unknown-linux-gnu` with the canonical command, after the key
tables redesign ([#329](https://github.com/runyte/runyte/issues/329)). The
`aarch64-apple-darwin` job of the same run failed three tests before it
reported coverage, so no macOS figure exists for this change yet; the last
recorded macOS baseline is the lower of the two targets.

The enforced floor is raised from 89% to 90%. The CI threshold, the policy
test, the README badge and this register change together. Dated entries below
that say the floor is 89% describe the floor at their date.

## 2026-11-27 — composable bindings, stage 4a

Measured on `x86_64-unknown-linux-gnu` with the canonical
`cargo llvm-cov --locked --package runyte` and four test threads. The full
instrumented suite passed with named-mode inheritance, buffer-type role maps,
preset migration and runtime identity for [#132](https://github.com/runyte/runyte/issues/132).

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 171,964 | 185,433 | 92.74% |
| Functions | 15,501 | 16,787 | 92.34% |
| Regions | 262,799 | 285,181 | 92.15% |

The enforced 89% floor remains unchanged. This Linux measurement does not
establish a native macOS or Windows baseline or desktop rendering coverage.

## 2026-11-26 — composable bindings, stage 1

Measured on `x86_64-unknown-linux-gnu` with Rust 1.97.1 and cargo-llvm-cov
0.9.0 using `cargo llvm-cov --locked --package runyte` with four test threads.
The instrumented suite passed after introducing built-in action descriptors
for [#132](https://github.com/runyte/runyte/issues/132), including the frozen
legacy policy contract and descriptor completeness tests.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 169,021 | 182,214 | 92.76% |
| Functions | 15,147 | 16,400 | 92.36% |
| Regions | 258,349 | 280,270 | 92.18% |

The root 89% floor remains unchanged. This Linux measurement does not establish
a new macOS or Windows baseline or measure desktop rendering coverage.

## 2026-11-26 — composable bindings, stage 0

Measured on `x86_64-unknown-linux-gnu` with Rust 1.97.1 and cargo-llvm-cov
0.9.0 using `cargo llvm-cov --locked --package runyte` with four test threads.
The instrumented suite passed after removing the retired Vim interpreter and
its exclusive tests for [#132](https://github.com/runyte/runyte/issues/132).

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 167,832 | 181,011 | 92.72% |
| Functions | 15,139 | 16,391 | 92.36% |
| Regions | 257,707 | 279,641 | 92.16% |

The root 89% floor remains unchanged. This Linux measurement does not establish
a new macOS or Windows baseline or measure desktop rendering coverage.

## 2026-10-30 — configurable UI actions

Measured on `x86_64-unknown-linux-gnu` with Rust 1.97.1 and cargo-llvm-cov
0.9.1 on `feat/configurable-ui-actions` for [#46](https://github.com/runyte/runyte/issues/46).
The canonical root command passed with **162,153 of 175,350 lines (92.47%)**
covered. The separate desktop command below passed with **3,676 of 7,259 lines
(50.64%)** covered:

```sh
cargo llvm-cov --locked --package runyte-native --package runyte-desktop --package runyte-preview \
  --ignore-filename-regex "$PWD/src/" --summary-only --fail-under-lines 40
```

Coverage includes effective UI/scoped/pointer bindings, remap/removal and owner
rollback, physical approval and repeat admission, captured native targets,
continuous media wheel actions and pointer cancellation. Local socket/process
fixtures ran with the access they require. The root 89% and desktop 40% floors
are unchanged. Linux results do not establish macOS/Windows acceptance or
interactive GPU/window coverage.

## 2026-10-29 — MCP read and write permissions

Measured on `x86_64-unknown-linux-gnu` with the uncommitted read and write
permission change on top of `6493093`, Rust 1.97.1 and cargo-llvm-cov 0.9.1,
using the canonical `cargo llvm-cov --locked --package runyte` command and
local socket/process access for integration fixtures.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 156,548 | 169,798 | 92.20% |
| Functions | 14,167 | 15,371 | 92.17% |
| Regions | 241,347 | 263,221 | 91.69% |

Coverage includes grant negotiation and migration, terminal writes, the
delayed revision-checked Enter against a real PTY, and removal of proposals,
nudges and terminal bindings. The ordinary suite, default and native
all-target Clippy with warnings denied, formatting, the native crate tests and
the MCP acceptance suite passed. The 89% floor is unchanged. Windows and macOS
were not run in this Linux environment.

## 2026-10-08 — native window follow-up

Measured on `x86_64-unknown-linux-gnu` with the implementation through `2d85e47`,
Rust 1.97.1 and cargo-llvm-cov 0.9.1, using the canonical
`cargo llvm-cov --locked --workspace` command and local socket/process access for
integration fixtures.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 148,961 | 161,802 | 92.06% |
| Functions | 13,434 | 14,599 | 92.02% |
| Regions | 227,915 | 248,765 | 91.62% |

The full ordinary and instrumented suites passed. Default and native all-target
Clippy passed with warnings denied, and formatting passed. The native binary
suite separately passed 115 tests with three ignored; the ignored real-Poppler
rasterization check was also run and passed. Native-only frontend code is not
part of the canonical default-feature coverage denominator. The 89% floor is
unchanged. macOS coverage was not rerun in this Linux environment.

## 2026-10-03 — exp reliability and performance review

Measured natively on `x86_64-unknown-linux-gnu` at implementation commit
`e97ee3d`, with Rust 1.97.1 and cargo-llvm-cov 0.9.0, using the canonical
`cargo llvm-cov --locked --workspace` command and unrestricted local
socket/process access for integration fixtures.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 145,756 | 158,528 | 91.94% |
| Functions | 13,137 | 14,294 | 91.91% |
| Regions | 222,532 | 243,242 | 91.49% |

The ordinary and instrumented suites each passed 4,538 tests with 54 ignored.
Formatting and all-target Clippy with warnings denied passed. The branch review
added behavior coverage for resource teardown, non-regular file boundaries,
editor and host state consistency, bounded search and presentation, terminal
emulation, and the repaired performance paths. The final run includes bounded
LSP shutdown-frame draining before cancellation; the integration failure that
exposed that follow-up was repaired without excluding its test.

The enforced floor remains 89%; the CI threshold and README badge are unchanged.
Native macOS and Windows validation was not performed locally and remains
subject to the existing CI gates. The branch review and its issue-by-issue
implementation index are in
[`exp_reliability_review_2026_10_03.md`](../reviews/exp_reliability_review_2026_10_03.md).

## 2026-09-30 — reviewed Git workflows and commit network

Measured natively on `x86_64-unknown-linux-gnu` at implementation commit
`9bd991e`, with Rust 1.97.1 and cargo-llvm-cov 0.9.0, using the canonical
`cargo llvm-cov --locked --workspace` command and unrestricted local
socket/process access for integration fixtures.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 142,234 | 154,931 | 91.80% |
| Functions | 12,858 | 14,002 | 91.83% |
| Regions | 216,749 | 237,362 | 91.32% |

The ordinary and instrumented suites each passed 4,325 tests with 41 ignored.
Formatting and all-target Clippy with warnings denied passed. Added coverage
exercises single-branch fetch isolation, simulated and guarded merges, conflict
stages and transactional resolution, exact merge-message ownership, stale and
late results, hook retry, modal key dispatch, responsive review geometry, and
bounded commit-network traversal and navigation.

The enforced floor remains 89%. Native macOS and Windows validation was not
performed locally and remains subject to the existing CI gates.

## 2026-09-29 — editing commands and action bindings

Measured natively on `x86_64-unknown-linux-gnu` with Rust 1.97.1 and
cargo-llvm-cov 0.9.0 using `cargo llvm-cov --locked --workspace`, with
unrestricted local socket/process access for integration fixtures.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 137,309 | 149,236 | 92.01% |
| Functions | 12,432 | 13,510 | 92.02% |
| Regions | 209,202 | 228,689 | 91.48% |

Formatting and warnings-as-errors all-target Clippy pass. The ordinary and
instrumented suites each pass 4,207 tests with 41 ignored. Added behavior
coverage exercises line extension and counts, document and terminal review,
open-line indentation and undo, optional pair insertion/deletion, settings
preview and persistence, action-binding compilation and rollback, physical
dispatch, argument/count handling, macros, input ownership, and live help.

The enforced floor remains 89%. This is a Linux measurement; native macOS
and Windows validation remains CI-owned and was not performed locally.

## 2026-09-25 — macOS PTY, paste, and Git wait regressions

Measured natively on `aarch64-apple-darwin` with Rust 1.97.1 and
cargo-llvm-cov 0.9.0 using `cargo llvm-cov --locked --workspace`, with default
Cargo and test-thread parallelism and unrestricted local socket/process access.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 128,260 | 139,585 | 91.89% |
| Functions | 11,578 | 12,606 | 91.85% |
| Regions | 194,010 | 212,536 | 91.28% |

Formatting and warnings-as-errors all-target Clippy pass. The ordinary and
instrumented suites each pass 3,933 tests with 38 ignored. Three additional
native `local_protocol` stress passes each
pass all 44 ordinary tests, with the existing subprocess fixture ignored.
The instrumented workspace run includes deterministic allocation-time exec
overlap and failure cleanup on macOS, initial PTY sizing and master resize,
explorer clipboard text transported with CR separators, and Git editor wait
completion while a verbose post-commit hook exceeds the PTY output capacity.
The Git fixture now drains its terminal and continues consuming interactive
frames, explicitly verifies save/close, and drops retained slave handles.

The enforced floor remains 89%. This is a native macOS measurement; Linux
coverage remains subject to its existing CI gate. The original historical Git
timeout's precise trigger was not reproduced; deterministic fixture
backpressure was reproduced and corrected without increasing its deadline.

## 2026-09-24 — Plugin contextual help

The Linux x86-64 canonical workspace suite passed at **91.96% total line
coverage** (128,044 of 139,240 lines), above the unchanged 89% floor, with
default Cargo and test-thread parallelism. Formatting, all-target Clippy with
warnings denied, and all 3,929 ordinary tests passed (36 ignored). The public
plugin schema suite passed all 15 cases.

`src/plugin/tests/help_topics.rs` covers topic bounds and streaming decode
limits. `src/workspace/host/tests/plugin_help.rs` covers wire-decoded
registration, `view-help` negotiation and payload charge, topic routing through
publish and header patch, fallback and plugin stop. It also checks that plugin
text in the key table stays unstyled. The renderer tests in `src/help.rs` cover
authored prose, marker escaping and action grouping. The native
`ru-dbviewer` PTY suite exercised `Space ?` against this build. The Windows
target was not built locally; its only change is one test literal.

## 2026-09-22 — Navigator, buffer cleanup and plugin default keys

The Linux x86-64 canonical workspace suite passed with one Cargo job and one
Rust test thread at **91.91% total line coverage** (126,085 of 137,185 lines),
above the unchanged 89% floor. Formatting, all-target Clippy with warnings denied,
and all 3,855 ordinary tests passed (36 ignored). The public plugin schema suite
also passed all 14 cases.

`src/app/tests/session_navigation.rs` covers Unicode column alignment, fuzzy
highlighting and Ctrl-t preview state. `src/app/tests/editing_and_buffers.rs`
covers closing hidden buffers across a picker filter while preserving visible
and unsaved buffers. `src/workspace/host/tests/plugin_aliases.rs` covers negotiated
view defaults, explicit configuration precedence, and refusal of global defaults
and key collisions. The optional `view-default-bindings` extension leaves frozen
wire fixtures unchanged. Native macOS and PostgreSQL were not exercised locally;
this measurement establishes only the Linux baseline.

## 2026-09-21 — Linux PTY descriptor inheritance

For implementation commit `5e30ffb`, native
[CI run 35575280176](https://github.com/runyte/runyte/actions/runs/35575280176)
passed the canonical instrumented workspace suites and the unchanged 89% line
floor on both first-class targets:

| Target | Covered lines | Total lines | Coverage |
| --- | ---: | ---: | ---: |
| Linux x86-64 | 126,018 | 137,092 | 91.92% |
| macOS ARM64 | 126,088 | 137,297 | 91.84% |

The deterministic Linux regression in `src/terminal/tests/pty_descriptors.rs`
forces an unrelated compiled fixture to exec at both PTY allocation boundaries,
checks exact endpoint identity, and covers partial-allocation cleanup. Ordinary
Linux and macOS tests and both repeated lifecycle jobs passed in CI. Local
Linux formatting, denied-warning all-target Clippy, and all 3,851 ordinary tests
passed (36 ignored); test builds used one Cargo job and two test threads.

The local Linux command
`CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=2 cargo llvm-cov --locked --workspace --summary-only --fail-under-lines 89`
also passed at **91.92%** total lines (126,013 of 137,092). The coverage floor,
CI threshold, and README badge remain unchanged.

The macOS allocator is unchanged. Its separate inheritance gap remains open in
[`macos_pty_descriptor_inheritance.md`](../issues/resolved/macos_pty_descriptor_inheritance.md);
passing native behavior and coverage checks does not establish atomic macOS
allocation.

## 2026-09-20 — native plugin path completion

The optional `input-path-completion` extension adds literal local path suggestions
to opted-in text fields. The final Linux x86-64 working-tree run of
`RUST_TEST_THREADS=4 cargo llvm-cov --locked --workspace --summary-only --fail-under-lines 89`
measured **91.92%** total line coverage (125,223 of 136,226 lines). The enforced
89% floor is unchanged. Formatting, all-target Clippy with warnings denied, and
the ordinary Rust suite passed; the latter ran 3,799 tests with 34 ignored.

`src/app/tests/plugin_validation.rs` covers literal spelling, workspace-root
identity after `:cd`, candidate bounds, selection, field navigation, submission,
and invalidation of validation intent. `src/workspace/host/tests/plugin_interaction.rs`
covers feature negotiation before input acquisition; the field checks in
`src/plugin/tests/interaction_validation.rs` reject nontext completion and
malformed authored values. Public schema checks, SDK compatibility checks, and
the frozen Python v1 compatibility check also passed. Frozen artifacts remain
unchanged; the current hello fixture advertises the added optional feature.

The coordinated ru-dbviewer tests passed all nine native PTY cases against the
final local debug host, including live path completion after `:cd` in standalone
and persistent modes. Its separate validation register records plugin coverage
and wire checks. An initial sandboxed host run stalled in a transport test and
failed two process-cleanup tests; the full rerun outside that sandbox with four
test threads passed after updating the current hello fixture. No process or
transport implementation was changed. These are local Linux checks, not macOS
or release-commit acceptance.

## 2026-09-19 — database viewer presentation and full values

The coordinated implementation retains `runyte-1` and negotiates optional action
presentation, top metadata, complete documents and bounded job feedback. Linux
x86_64-unknown-linux-gnu, Rust 1.97.1, passed the canonical workspace command with
`--summary-only --fail-under-lines 89`: **91.91% total lines** (125,130 of
136,147), 91.82% functions and 91.34% regions. Across 37 suites, 3,795 tests passed,
none failed and 34 were ignored. The enforced 89% floor is unchanged.

Coverage includes authored-empty/null feature gates, atomic registration and
metadata accounting, selectable grouped actions, staged documents above 4 MiB
and 10,000 lines, legacy model limits, quota refusal preserving current views,
whole-document search/copy and position restoration. Job-feedback tests cover
pre-reserved error capacity, finished-job eviction, ownership, late completion
without foreground retargeting and finish-before-command-response ordering.
Formatting, denied-warning all-target Clippy and ordinary `cargo test` also pass.
Unix-socket fixtures were run outside the filesystem sandbox after its socket
creation restriction was identified; permission failures are not counted as
passing tests.

Separate compatibility checks passed the schema/SDK suites, frozen `runyte-1`
frames and the inventory-pinned unchanged ru-time checkout: 65 schema-enabled
external tests, both strict native tests, and all 19 bundled demonstration
programs in a real host. Frozen source and fixtures were not rewritten. The
coordinated plugin has its own fresh combined behavior-coverage register.
This result is Linux-only; configured macOS/ARM64 gates and future publication
remain separate evidence.

## 2026-09-19 — negotiated row actions

Measured on `x86_64-unknown-linux-gnu` for optional process-plugin feature
`view-row-actions`, using `cargo llvm-cov --locked --workspace --summary-only
--fail-under-lines 89`. The ordinary and instrumented workspace suites each pass
3,759 tests with 34 existing ignored tests. Formatting and warnings-as-errors
Clippy also pass. The 89% floor is unchanged.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 124,344 | 135,302 | 91.90% |
| Functions | 11,247 | 12,246 | 91.84% |
| Regions | 188,708 | 206,613 | 91.33% |

Coverage exercises optional negotiation, row-list bounds and inheritance,
multiselection intersection, header behavior, menu/palette/primary admission,
stale menu rejection and atomic inline/staged publication. Patch input is checked
before insert/remove or update/overwrite operations can erase an unnegotiated
field or invalid action reference. Base-profile command discovery retains its
view-wide restriction without inspecting row selections. Independent review
reported no remaining actionable findings after these fixes.

Separate Linux conformance checks passed: 11 schema, 11 application, 8 SDK
compatibility, 12 model, 14 Node and 69 Python/Rust/C todo cases. The todo checks
used existing local compiled examples; a fresh C rebuild was unavailable because
json-c development headers were not installed. Frozen-client checks accepted
91 retained plugin frames, 61 current host frames and the unchanged SDK handshake.
The unchanged sibling ru-time suite passed all 65 tests with schema validation
and native editor checks enabled. No ru-time runtime or vendored-client update
was made. The companion ru-dbviewer combined suites passed at 88.11% lines,
including native direct row actions and older-host fallback coverage; its own
validation record lists the platform and database fixtures.

These are local development-source results, not exact-pinned-host CI or published
release evidence. macOS and ARM64 acceptance remain CI gates; this measurement
does not establish a new baseline on either target.

## 2026-09-18 — scoped agent workspace context

Measured on `x86_64-unknown-linux-gnu` for the agent-context implementation
based on `0999b82`, using the canonical `cargo llvm-cov --locked --workspace`.
The ordinary suite passes 3,740 tests with 34 existing ignored tests; the
instrumented suite, formatting and warnings-as-errors Clippy also pass.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 123,895 | 134,916 | 91.83% |
| Functions | 11,208 | 12,210 | 91.79% |
| Regions | 188,017 | 205,997 | 91.27% |

Coverage includes context admission, grants and revocation, bounded reads,
revision-checked edits, native proposal review, cancellable PTY delivery and
real local transport. Python bridge/conformance and external editor acceptance
are separate from Rust line coverage. The 89% floor is unchanged. Native macOS
validation remains in CI; this Linux run does not establish a macOS baseline.

## 2026-09-15 — stable plugin compatibility

Measured on `x86_64-unknown-linux-gnu` at `3fa28b0` with
`cargo llvm-cov --locked --workspace --summary-only --fail-under-lines 89`.
The full instrumented workspace suite passed. Formatting and warnings-as-errors
Clippy also passed. Local socket/process tests require unsandboxed execution;
the sandbox denied a socket operation with `EPERM`.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 120,745 | 131,559 | 91.78% |
| Functions | 10,917 | 11,896 | 91.77% |
| Regions | 183,057 | 200,670 | 91.22% |

Coverage includes stable range admission, atomic registration, duplicate-field
rejection, features/grants, retained diagnostics, worker refusal/reaping and the
ported detached edit/undo and persistent view/job tests. The 89% floor is
unchanged. Native macOS coverage remains required in CI; this Linux run does not
establish it. Python/native external acceptance is recorded in the transition
plan and is outside Rust line coverage.

## 2026-09-13 — plugin command aliases

Measured on `x86_64-unknown-linux-gnu` for the alias implementation based on
`3eea992`, using `cargo llvm-cov --locked --workspace`. Ordinary and instrumented
suites pass 3,616 tests with 33 existing ignored tests. Formatting and
warnings-as-errors Clippy pass, including the separate Rust todo example's
format check.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 120,421 | 131,220 | 91.77% |
| Functions | 10,863 | 11,839 | 91.76% |
| Regions | 182,479 | 200,054 | 91.21% |

Six host regressions in `src/workspace/host/tests/plugin_aliases.rs` cover both
API epochs, double-colon discovery and presentation, quoted arguments, full-name
compatibility, alias collisions and restoration, invalid registration rollback,
and unchanged built-in command identity. All 27 Python conformance suites pass;
eight optional real-mpv cases are skipped because mpv is unavailable locally.
The shared todo suite includes freshly built Python, Rust and C examples.
The separate ru-time plugin passes 35 tests, including real-editor short-command
acceptance against the changed host. The enforced floor remains 89%; this local
measurement does not establish native macOS coverage.

## 2026-09-12 — plain shell filters

Measured on `x86_64-unknown-linux-gnu` for the plain-pipe implementation based on
`2e92262`, using the canonical `cargo llvm-cov --locked --workspace` command.
Ordinary and instrumented suites each pass 3,608 tests with 33 existing ignored
tests. Formatting and warnings-as-errors Clippy pass.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 120,312 | 131,130 | 91.75% |
| Functions | 10,847 | 11,828 | 91.71% |
| Regions | 182,297 | 199,906 | 91.19% |

New regressions cover shell argument handling, bounded concurrent pipe I/O,
timeouts and cancellation, atomic selection replacement, revision and focus
fences, and a real persistent-host pipe completion while detached followed by
reattachment and undo. Process and PTY checks ran outside the sandbox. The
enforced floor remains 89%; this Linux measurement does not establish a native
macOS result.

The review follow-up adds explicit descendant-termination assertions and tests
both sides of the selection-count and input-byte limits. Ordinary and canonical
instrumented suites each pass 3,610 tests with 33 existing ignored tests; formatting
and warnings-as-errors Clippy pass. The Linux canonical result is 91.77% total
line coverage (120,339 of 131,130 lines). The enforced floor remains 89%.

## 2026-09-09 — plugin review fixes and dev integration

Measured on `x86_64-unknown-linux-gnu` at `fc2d4d3`, following review fixes in
`e65c36e` and integration of `dev` at `3862af3`, using Rust 1.97.1 and
cargo-llvm-cov 0.9.0. Formatting and warnings-as-errors Clippy pass. Ordinary
and canonical instrumented suites each pass 3,581 tests with 33 existing
ignored tests. The targeted plugin suite passes all 446 tests.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 119,840 | 130,636 | 91.74% |
| Functions | 10,809 | 11,790 | 91.68% |
| Regions | 181,532 | 199,099 | 91.18% |

New regressions cover stale native-surface input, protection against redirected
confirmation, actionable quit guidance, plugin command availability, bounded
epoch 1 subscription handles and preserved undo grouping after rejected plugin
results. The existing real-helper tests timed out under sandbox restrictions;
the native rerun passed, as did both complete native suites above. The enforced
floor remains 89%. This Linux result does not establish macOS CI completion.

## 2026-09-08 — application acceptance and advertised resources

Measured on `x86_64-unknown-linux-gnu` at `48a906e` plus the application acceptance
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,543 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed. The new real persistent-attachment regression and optional handshake
resource inventory are included. Python/Node conformance is measured separately.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 119,648 | 130,461 | 91.71% |
| Functions | 10,780 | 11,762 | 91.65% |
| Regions | 181,228 | 198,797 | 91.16% |

The enforced floor remains 89%. Native macOS execution of the expanded CI matrix
is still required; this Linux run does not establish its result.

## 2026-09-08 — native provider reload and recovery

Measured on `x86_64-unknown-linux-gnu` at `1ab2335` plus the recovery round,
using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites each
passed 3,541 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 119,627 | 130,425 | 91.72% |
| Functions | 10,778 | 11,760 | 91.65% |
| Regions | 181,210 | 198,759 | 91.17% |

Thirty-three new Rust regressions cover Unicode transaction mapping and inverse
edits, remote-baseline adoption with preserved undo, native choice input and actual
rendered frames, manager-ID completion rendering, stale and expired candidates,
exact prior-write settlement, owner/global quota boundaries, and reservations
retained through cancellation, stop and document closure until actual worker
completion. A retained browser view does not prevent a small document reload.
Ten application/schema checks pass. A native Linux PTY smoke verifies recovery
after restart, all three decisions, subsequent save, undo/redo, clean reload,
visible plugin-ID completion and zero output during two settled idle seconds.
Native macOS and the complete release performance matrix remain outstanding.

## 2026-09-08 — native plugin manager and explicit restart

Measured on `x86_64-unknown-linux-gnu` at `457058b` plus the manager round,
using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites each
passed 3,508 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 118,764 | 129,526 | 91.69% |
| Functions | 10,722 | 11,687 | 91.74% |
| Regions | 180,069 | 197,529 | 91.16% |

Twenty-one new Rust tests cover native manager actions/completion/refresh,
generation fences, immediate quit protection, bounded configuration admission,
actual worker cancellation/reaping and deferred restart after state IO. The
independent saturation case runs eight workers across three generations with
all 128 inbound permits held. Provider tests preserve uncertainty across restart
and check correlated native save success/failure feedback without replacing a
later action. Ten application/schema checks pass. A native Linux PTY smoke
verifies failed/disabled rows, stop/restart, retained unavailable views and state,
dirty provider rebind/save, completed save feedback and zero manager output bytes
over two settled seconds. Native macOS and the complete performance matrix
remain outstanding.

## 2026-09-08 — plugin settings and workspace state

Measured on `x86_64-unknown-linux-gnu` at `62f49c9` plus the settings/state
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,487 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 118,094 | 128,818 | 91.68% |
| Functions | 10,662 | 11,618 | 91.77% |
| Regions | 179,219 | 196,594 | 91.16% |

Thirty-one new Rust tests cover bounded JSON traversal and integer precision,
schema registration rollback and settings ownership, private state storage and
content revisions, cancellation and unknown outcomes, stopped-generation gates,
payload accounting, runtime teardown and quit protection. Sixteen Python state
checks and ten application/schema checks pass. A native Linux PTY smoke verifies
configured defaults, no startup storage IO, private permissions, conditional
save/delete and persistence across editor restart, with zero settled output bytes
over two seconds. Native macOS and the complete application performance matrix
remain outstanding; this smoke is functional evidence.

## 2026-09-08 — continuing activity leases

Measured on `x86_64-unknown-linux-gnu` at `9e2d672` plus the activity round,
using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites each
passed 3,456 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 117,145 | 127,775 | 91.68% |
| Functions | 10,560 | 11,484 | 91.95% |
| Regions | 177,922 | 195,138 | 91.18% |

Fourteen new Rust tests cover bounded leases, renewal/expiry races, cooperative
and missed cleanup acknowledgement, queue failure, real worker/helper lifecycle,
quit/detach guards and owner-labelled health. The catalog transport test now
preserves activity metadata; the native picker regression checks shared column
widths and avoids redundant refreshes. Five Python activity and ten application/
schema checks passed. Native macOS and the complete application performance
matrix remain outstanding. Real deadline and cleanup checks are functional
evidence rather than the release workload gate.

## 2026-09-08 — native handoffs and notifications

Measured on `x86_64-unknown-linux-gnu` at `63d2d5e` plus the handoff round,
using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites each
passed 3,442 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 116,552 | 127,169 | 91.65% |
| Functions | 10,525 | 11,452 | 91.91% |
| Regions | 177,270 | 194,471 | 91.15% |

Twenty-seven new Rust tests cover system-handler validation/admission, unpublished
terminal reader/writer ownership and cleanup, foreground and generation fences,
retained notifications and one-shot idle presentation. Python application/schema
checks (10) and handoff checks (5) passed. A native PTY smoke verified terminal
command execution, terminal survival after plugin stop, retained owner-labelled
notifications and zero terminal output over two settled idle seconds. Browser
launch tests use an injected checked-in stand-in. Native macOS and the complete
application performance matrix remain outstanding; the idle smoke is functional
evidence rather than the release workload gate.

## 2026-09-08 — managed helper processes

Measured on `x86_64-unknown-linux-gnu` at `b7b40c8` plus the managed-helper
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,415 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 115,625 | 126,115 | 91.68% |
| Functions | 10,445 | 11,342 | 92.09% |
| Regions | 176,101 | 193,090 | 91.20% |

Thirty-five new Rust tests cover helper wire/byte-ring bounds, non-reaping exit
observation, startup/write deadlines, reserved terminal delivery under pressure,
late-spawn/runtime-shutdown cleanup, ownership, generation accounting and deferred
close ordering. The existing admission proof now fills the complete 288-slot
queue including helper reservations. Eleven Python checks cover binary SDK I/O,
structural fixtures and the deterministic example. Native PTY start, echo, flood,
EOF and owner-stop checks passed; two settled idle seconds emitted zero terminal
bytes. Process/PTY checks run in the native environment: the ordinary sandbox's
background-descendant lifetime differs. Native macOS and the full application
workload matrix remain pending.

## 2026-09-08 — query and view observations

Measured on `x86_64-unknown-linux-gnu` at `ae90877` plus the query/observation
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,380 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 114,441 | 124,813 | 91.69% |
| Functions | 10,346 | 11,231 | 92.12% |
| Regions | 174,385 | 191,220 | 91.20% |

Thirty-two new Rust tests cover query preconditions and A→B→A races, pending row
actions, stale menus, reliable action admission/FIFO, output-size refusal,
query memory, staged cancellation, viewport splits/wrapping and attachment
lifecycle, baseline seeding, and final-frame cleanup after observer failure.
Eleven Python checks cover SDK query propagation, ordered action callbacks,
structural conformance and the bounded catalog example. The native PTY smoke
passed explicit filtering, pending retention, cancellation, empty-query reset
and viewport/action observations; two settled seconds emitted zero terminal
bytes. Native macOS and the full application workload matrix remain pending.

## 2026-09-08 — richer model publication

Measured on `x86_64-unknown-linux-gnu` at `dd621e3` plus the richer-view
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,348 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 113,744 | 124,095 | 91.66% |
| Functions | 10,297 | 11,181 | 92.09% |
| Regions | 173,481 | 190,276 | 91.17% |

Thirty-six new Rust regressions cover semantic columns and blocks, stable-row
patches, malformed staged decoding, Unicode chunks, immutable model snapshots,
commit-time selections, hidden/split view positions and jump history, cancellation,
source retirement and worker memory accounting. Twelve Python checks exercise
inline/staged publication, exact chunk progress, cleanup, rollback and dashboard
conformance. A native PTY smoke passed row toggles, reordering, 8,000 staged rows
and immutable large-model readback; two settled seconds emitted zero terminal
bytes. Native macOS and the full application workload matrix remain pending.

## 2026-09-08 — asynchronous form validation

Measured on `x86_64-unknown-linux-gnu` at `97a45c0` plus the validation
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,312 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 112,364 | 122,601 | 91.65% |
| Functions | 10,202 | 11,062 | 92.23% |
| Regions | 171,554 | 188,135 | 91.19% |

Twenty-three new Rust tests cover physical submit provenance, whole-form revision
changes, secret opt-in and omission, stale replies, pointer/replay/semantic
cancellation, field focus, masked frames, exact response shapes, request capacity,
timeouts/late replies, owner isolation and secret-safe callback failures. Six
Python checks separately exercise callback isolation, response correlation,
secret-safe errors and the runnable example. A native PTY smoke passed validation
feedback, masking, stale retention, automatic submission and cancellation;
two settled seconds emitted zero terminal bytes. Native macOS and the full
application workload matrix remain pending.

## 2026-09-08 — source subscriptions and fair delivery

Measured on `x86_64-unknown-linux-gnu` at `0f1beac` plus the subscription
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,289 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 111,854 | 122,070 | 91.63% |
| Functions | 10,166 | 11,023 | 92.23% |
| Regions | 170,989 | 187,526 | 91.18% |

Twenty-seven new Rust tests cover atomic subscription admission, baseline and
mutation ordering, coalescing/resynchronization, source closure and discovery,
source ownership, saved baselines, pane targets/selections, view/job metadata,
reserved message/byte capacity, fair producer admission, final drain wakeups and
simultaneous host deadlines. Five Python checks cover ordered baseline callbacks,
resynchronization, unsubscribe, generic event forwarding and bounded callback
isolation from cancellation. Native macOS and the complete application workload
matrix remain pending.

## 2026-09-08 — private binary download staging

Measured on `x86_64-unknown-linux-gnu` at `e586e39` plus the binary staging
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Ordinary and canonical suites
each passed 3,262 tests with 33 ignored. Formatting and warnings-as-errors Clippy
passed; the floor remains 89%.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 110,864 | 121,002 | 91.62% |
| Functions | 10,077 | 10,926 | 92.23% |
| Regions | 169,620 | 186,048 | 91.17% |

Fourteen new Rust tests cover strict staging wire values, private storage and
configured runtime roots, exact binary/empty publication, retained original write
descriptors, confirmation cancellation/collisions, late sealing results, job
retirement, owner-stop accounting, bounded admission and digest failure recovery.
Python transport/UI checks separately exercise streamed downloads and finite-job
callbacks; they are not counted as Rust coverage. Native macOS and the complete
application performance matrix remain pending.

## 2026-09-08 — SFTP example and provider read-cache release

Measured on `x86_64-unknown-linux-gnu` at `3b6bbe2` plus the SFTP round, using
Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical coverage and the full suite each
passed 3,248 tests with 33 ignored. Formatting and warnings-as-errors Clippy passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 110,284 | 120,354 | 91.63% |
| Functions | 10,032 | 10,875 | 92.25% |
| Regions | 168,807 | 185,123 | 91.19% |

Three Rust regressions cover reliable provider cache release on terminal reads,
live identity reuse and failed release delivery. The full provider filter passed
98 tests. Python checks passed schema/SDK (8+9), generic provider (10), browser (7)
and authenticated SFTP/public-wire fixtures (18). Native editor PTY checks passed
browsing, Enter-open, cancelled/confirmed remote saving and comparison, with no
output in two settled seconds. The 89% floor stays unchanged; native macOS and
full application workload measurements remain pending.

## 2026-09-08 — native weaker-provider overwrite confirmation

Measured on `x86_64-unknown-linux-gnu` at `6ee24e2` plus the native overwrite
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical coverage and the full
suite each passed 3,245 tests with 33 ignored. Formatting, warnings-as-errors
Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 110,250 | 120,321 | 91.63% |
| Functions | 10,032 | 10,874 | 92.26% |
| Regions | 168,773 | 185,098 | 91.18% |

Twenty-three behavior tests cover immutable bounded hook previews, native-only
approval, macro/replay refusal, stale/busy contexts, confirmation cancellation,
reserved completion handles, save-close continuations and uncertainty accounting.
The complete provider filter passed 95 tests. Native PTY checks passed cancelled
and confirmed writes, save-close, reopened uploads and rebind, with no output in
two settled seconds. The floor remains 89%; native macOS and full application
workload measurements remain outstanding.

## 2026-09-08 — remote conflict inspection

Measured on `x86_64-unknown-linux-gnu` at `e399acc` plus the remote inspection
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical coverage and the full
suite each passed 3,222 tests with 33 ignored. Formatting, warnings-as-errors
Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 109,799 | 119,836 | 91.62% |
| Functions | 10,009 | 10,849 | 92.26% |
| Regions | 168,200 | 184,470 | 91.18% |

Fourteen behavior tests cover fresh remote comparisons, immutable baselines and
undo, uncertain unavailable sources, stale context/revisions, terminal-covered
panes, snapshot reuse/retirement, handle saturation, bounded admission and read
cleanup. The native PTY example passed native and plugin inspection plus the
save/rebind flow, with no output during two settled seconds. The unchanged 89%
floor remains satisfied; native macOS and complete workload evidence are pending.

## 2026-09-08 — conditional provider saves and reconciliation

Measured on `x86_64-unknown-linux-gnu` at `36fb36f` plus the provider save round,
using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical workspace coverage and the
ordinary full suite each passed 3,208 tests with 33 ignored. Formatting,
warnings-as-errors Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 109,444 | 119,474 | 91.60% |
| Functions | 9,977 | 10,817 | 92.23% |
| Regions | 167,722 | 183,979 | 91.16% |

Behavior tests cover immutable uploaded baselines, native admission and deferred
close, conditional staging, cancellation and unknown outcomes, exact settlement
proofs, requester/provider lifecycle, stale revisions and recovery at saturated
payload quotas. The inherited Git quiet-period test uses an explicit timestamp
instead of depending on a short wall-clock interval under instrumentation.
The native PTY example passed save, save-and-close, reopening uploaded text and
rebind, with no output during two settled seconds. The floor remains 89%; native
macOS and complete application workload measurements remain outstanding.

## 2026-09-08 — provider-backed document opening

Measured on `x86_64-unknown-linux-gnu` at `bb03f2f` plus the provider read round,
using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical workspace coverage and the
ordinary full suite each passed 3,174 tests with 33 ignored. Formatting,
warnings-as-errors Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 108,430 | 118,316 | 91.64% |
| Functions | 9,915 | 10,746 | 92.27% |
| Regions | 166,398 | 182,498 | 91.18% |

Twenty new tests cover remote identity, Unicode/CRLF baseline editing, native and
bundled-client save refusal, absence of local IO/LSP identity, canonical reuse,
version/offset/EOF validation, cancellation and deadline races, provider stop,
foreground changes, handle exhaustion, queue failures and shared control capacity.
The native PTY example opened and edited multi-chunk provider text; a two-second
settled observation emitted no bytes. The floor remains 89%. Native macOS and the
complete application workload measurements remain required before plan completion.

## 2026-09-08 — bounded recursive application filesystem operations

Measured on `x86_64-unknown-linux-gnu` at `f0488bf` plus the recursive filesystem
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical workspace coverage
and the ordinary full suite each passed 3,154 tests with 33 ignored. Formatting,
warnings-as-errors Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 107,679 | 117,546 | 91.61% |
| Functions | 9,866 | 10,692 | 92.27% |
| Regions | 165,515 | 181,578 | 91.15% |

New coverage exercises shallow stat, contained aliases, recursive operation and
confirmation behavior, dirty descendants, depth/count/data/metadata budgets,
unchanged-root descendant revalidation, and growth during copy with staging
cleanup. Native PTY confirmation copied a directory and opened text through stat;
the two-second settled observation emitted no terminal bytes. The floor remains
89%; native macOS validation remains required.

## 2026-09-08 — asynchronous application filesystem apply

Measured on `x86_64-unknown-linux-gnu` at `1c27b77` plus the asynchronous filesystem
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical workspace coverage
and the ordinary full suite each passed 3,142 tests with 33 ignored. Formatting,
warnings-as-errors Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 107,502 | 117,376 | 91.59% |
| Functions | 9,852 | 10,678 | 92.26% |
| Regions | 165,267 | 181,353 | 91.13% |

New regressions cover asynchronous confirmation/application, input during blocked
trash IO, edits during rename, orphan reconciliation and accounting, both mutation
barrier directions, wait/quit/detach, late opens, scratch/view retirement, capacity
exhaustion, outbound startup failure and atomic cancellation phases. A native PTY
smoke confirmed a create, opened text and returned to the retained manager; its
two-second settled observation emitted no terminal bytes. The floor remains 89%;
this Linux evidence does not replace native macOS validation.

## 2026-09-08 — explicit application document lifecycle

Measured on `x86_64-unknown-linux-gnu` at `a4b3804` plus the document lifecycle
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical workspace coverage
and the ordinary full suite each passed 3,132 tests with 33 ignored. Formatting,
warnings-as-errors Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 106,891 | 116,639 | 91.64% |
| Functions | 9,806 | 10,626 | 92.28% |
| Regions | 164,555 | 180,457 | 91.19% |

New regressions exercise asynchronous save baselines, later-edit undo, whitespace
hooks, empty new documents, collisions, cancellation/stop uncertainty, retained
recovery warnings, file observation ordering and pending close/reload/discard/quit
and `--wait` protection. Host-owned cancellation does not depend on plugin
acknowledgement. The floor remains 89%; native macOS validation remains required.

## 2026-09-08 — native application interaction

Measured on `x86_64-unknown-linux-gnu` at `364fa1c` plus the native interaction
round, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Canonical workspace coverage
and the ordinary full suite each passed 3,116 tests with 33 ignored. Formatting,
warnings-as-errors Clippy and both schema/example checkers passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 106,407 | 116,087 | 91.66% |
| Functions | 9,780 | 10,588 | 92.37% |
| Regions | 163,948 | 179,746 | 91.21% |

New host regressions cover Unicode form editing, validation and bounds, secret
masking through private frames, choice filtering/navigation, native confirmation,
foreign dismissal, competing input, detach/stop, cancelled foreground grants and
shared payload reservation/release. A main-loop test verifies input-trace
redaction before and after surface closure. The unchanged floor remains 89%;
native macOS validation is still required before plan completion.

## 2026-09-08 — local file-manager round and application review

Measured on `x86_64-unknown-linux-gnu` at `0731e51` plus the local filesystem
adapter and comprehensive application-review fixes, using Rust 1.97.1 and
cargo-llvm-cov 0.9.0. The canonical `cargo llvm-cov --locked --workspace`
passed 3,108 tests, with 33 ignored, using native local socket/process access.
The ordinary full suite, formatting and warnings-as-errors Clippy also passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 105,891 | 115,525 | 91.66% |
| Functions | 9,754 | 10,558 | 92.38% |
| Regions | 163,249 | 178,991 | 91.21% |

The added host-boundary tests cover revision-bound directory pages, ownership,
release and in-flight limits, actual confirmation/cancellation, collision
revalidation, copy/rename/delete reconciliation, unsaved document reuse and
foreground changes. Review regressions cover static symlink aliases, active and
inactive dirty directory preservation, wrong-kind snapshot deadline isolation,
half-open view selections and chronological job history. The separate Python
checker covers cancellation dispatch while command workers await host replies.

The enforced floor remains 89%. Native macOS coverage and the full application
acceptance matrix remain outstanding; this Linux result does not complete them.

## 2026-09-08 — application API development slice

Measured on `x86_64-unknown-linux-gnu` at base `e86fe54` plus the in-progress
application API, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. The canonical
`cargo llvm-cov --locked --workspace` passed 3,097 tests, with 33 ignored.
Native local socket/process access was required; the sandbox refused an
existing local-client handshake fixture's Unix-socket write. Ordinary tests,
formatting and warnings-as-errors Clippy also passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 105,199 | 114,783 | 91.65% |
| Functions | 9,712 | 10,506 | 92.44% |
| Regions | 162,351 | 177,988 | 91.21% |

New behavior coverage in `src/workspace/host/tests/plugin_applications.rs`
exercises command/job concurrency, cancellation races, ownership and generation
limits, native view publication and stale actions, split selection preservation,
foreground context expiration, hidden-buffer Unicode edits, immutable snapshots,
pane selection preconditions and private-frame rendering of diagnostic roles.
Keyboard-driven cases exercise actual command-palette acceptance in both epochs,
typed arguments and captured buffer/pane handles after focus changes.
Wire conformance and argument/queue tests also live in `src/plugin/`.

Coverage exposed a valid race where an immediately exiting child closes stdin
before the worker writes hello. The worker now labels that IO failure with
plugin context, as it already did stdout/exit failures; the original regression
assertion was retained. The canonical rerun passed.

The enforced floor remains **89%**. This is a Linux development measurement,
not completion of the application plan or a new native macOS measurement.

## 2026-09-07 — experimental process plugins

Measured on `x86_64-unknown-linux-gnu`, at base `ef1bf58` plus the experimental
process plugin slice, using Rust 1.97.1 and cargo-llvm-cov 0.9.0. Both ordinary
`cargo test` and canonical `cargo llvm-cov --locked --workspace` passed 3,079
tests, with 33 ignored. Formatting and warnings-as-errors Clippy passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 103,417 | 112,706 | 91.76% |
| Functions | 9,576 | 10,340 | 92.61% |
| Regions | 159,971 | 175,221 | 91.30% |

New tests in `src/workspace/host/tests/plugins.rs` cover Unicode and multiple
selections, invoking-context capture, active-pane changes, transaction mapping,
single-step undo and preceding insert groups, stale edits including undo to the
same text, closure and read-only results, registration and binding collisions,
grammar-reserved keys, live help/hints and cleanup, monotonic command identities,
subscription baseline/order/unsubscribe/closure/backpressure, queued-stop and
overflow races, isolated process failure and timeout, and completion feedback
that preserves newer input. The persistent-host integration test in
`tests/persistent_host.rs` completes a held plugin result while detached, checks
one process after reattachment, and undoes it in one step. The Python example's
handshake and Unicode multiple-selection transformation were also smoke-tested.

Tests and coverage used normal PTY, process and local-socket access with
`RUNYTE_PARENT_CONTEXT` removed. The 89% floor, CI threshold and README badge
are unchanged. Native macOS validation remains for CI or a macOS host; this
Linux measurement does not supersede the macOS baseline.

## 2026-09-07 — Markdown cursor correspondence

Measured on `x86_64-unknown-linux-gnu`, at base `4b81eea` plus Markdown
cursor correspondence. Both `cargo test` and canonical
`cargo llvm-cov --locked --workspace` passed 3,055 tests, with 33 ignored.
Formatting and warnings-as-errors Clippy passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 102,429 | 111,642 | 91.75% |
| Functions | 9,498 | 10,255 | 92.62% |
| Regions | 158,622 | 173,768 | 91.28% |

New coverage exercises cursor correspondence through block and inline markup,
Unicode, CRLF, escaped table cells, repeated text, page navigation, source
edits and undo, page reuse and closure, removed markup, empty pages, wrapping,
and resize. Tests used normal PTY, process, and local-socket access with
`RUNYTE_PARENT_CONTEXT` removed from the test environment. The enforced 89%
floor is unchanged. Native macOS validation remains for CI or a macOS host.

## 2026-09-07 — rendered table wrapping

Measured on `x86_64-unknown-linux-gnu`, at base `c655304` plus rendered-table
wrapping. Both `cargo test` and canonical
`cargo llvm-cov --locked --workspace` passed 3,047 tests, with 33 ignored.
Formatting and warnings-as-errors Clippy passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 102,142 | 111,374 | 91.71% |
| Functions | 9,471 | 10,229 | 92.59% |
| Regions | 158,116 | 173,296 | 91.24% |

New coverage exercises independent cell wrapping, column allocation, Unicode
and tabs, cache reuse and bounds, unequal-width splits, resize-stable
selections, search and yank across visual breaks, pointer mapping, jump
labels, page and window movement, narrow-pane horizontal overflow, re-render
invalidation, and terminal border alignment. Tests used normal PTY, process,
and local-socket access with `RUNYTE_PARENT_CONTEXT` removed from the test
environment. The enforced 89% floor is unchanged. Native macOS validation
remains for CI or a macOS host.

## 2026-09-07 — soft-wrapped long-line navigation

Measured on `x86_64-unknown-linux-gnu` with cargo-llvm-cov 0.9.0 and Rust
1.97.1, at base `c56eb96` plus cached wrap geometry and bounded snapshot
traversal. Both `cargo test` and canonical
`cargo llvm-cov --locked --workspace` passed 3,033 tests, with 33 ignored.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 101,488 | 110,677 | 91.70% |
| Functions | 9,413 | 10,167 | 92.58% |
| Regions | 157,027 | 172,149 | 91.22% |

New coverage exercises Unicode and tab geometry, reuse across pane widths,
edit/undo/redo invalidation, cloned buffers, both cache bounds, and deep JSON
snapshot text and syntax after resizing. The release-only movement performance
gate remains outside canonical coverage. Runs used normal PTY, process, and
local-socket access. The 89% floor is unchanged; native macOS validation remains
for CI or a macOS host.

## 2026-09-07 — asynchronous initial syntax

Measured on `x86_64-unknown-linux-gnu` with cargo-llvm-cov 0.9.0, at base
`aee17b0` plus asynchronous initial syntax. The canonical
`cargo llvm-cov --locked --workspace` and ordinary `cargo test` both passed
3,029 tests, with 32 ignored. Formatting and warnings-as-errors Clippy passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 101,394 | 110,586 | 91.69% |
| Functions | 9,403 | 10,160 | 92.55% |
| Regions | 156,906 | 172,019 | 91.21% |

Coverage includes deferred startup and later file opening, edits before initial
parsing, generation and language invalidation, save preservation, atomic host
opens, command availability, bounded worker queues, checkpoint reuse, fair
active-document priority, parser failure, shutdown during active work, and
worker-owned tree disposal without holding the request mutex.
The ordinary and canonical suites ran outside the process sandbox for normal
PTY, process, and local-socket behavior. The 89% floor, CI threshold, and README
badge are unchanged. This Linux result does not supersede the macOS baseline;
native macOS validation remains for CI or a macOS host.

## 2026-09-06 — Linux, session navigation

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`x86_64-unknown-linux-gnu`, Linux 7.1.13, at base commit `9750cd0` plus the
session-navigation implementation. The canonical
`cargo llvm-cov --locked --workspace` command passed all 2,959 non-ignored
tests; 31 tests retained their existing ignored declarations. The ordinary
`cargo test` run, `cargo fmt --check`, and warnings-as-errors Clippy also passed.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 99,788 | 109,110 | 91.46% |
| Functions | 9,294 | 10,073 | 92.27% |
| Regions | 154,757 | 170,047 | 91.01% |

Tests and coverage ran outside the filesystem sandbox so local sockets, PTYs,
parent-terminal handoffs, and outer-TUI switching executed normally. Coverage
includes mixed destination focus/history, stale selection handling, strip
geometry, asynchronous directory/inventory navigation, and parent external-editor
completion/cancellation. The enforced 89% floor and README badge are unchanged.
Native macOS validation of this change remains to be run; this Linux measurement
does not supersede the macOS baseline below.

A follow-up Linux run covering attachment-triggered session observation and
inherited external-editor commands passed all 2,962 non-ignored tests, with
31 ignored. Canonical line coverage was 91.52% (99,927 of 109,188 lines), above
the unchanged 89% floor. The test environment removed the invoking terminal's
`RUNYTE_PARENT_CONTEXT` so unrelated CLI fixtures did not address that host;
test-owned persistent terminals supplied their own parent context normally.
Regression coverage includes
`reattachment_refreshes_session_strip_before_the_periodic_observation` and
`integrated_parent_wait_save_routes_return_to_same_live_terminal` in
`tests/local_protocol.rs`, the in-flight observation replacement test in
`src/workspace/catalog.rs`, and editor-command preservation in
`src/terminal/pty.rs`. Formatting and warnings-as-errors Clippy passed too.

A further Linux run at base `7890c21` plus the quit-return and direct numbered
session bindings passed 2,967 tests, with 31 ignored. Canonical line coverage
was 91.54% (100,107 of 109,359 lines), above the unchanged 89% floor. Coverage
includes closing three persistent sessions through one real PTY, returning in
successful-visit order, explicit detach retaining its host, quitting the last
remaining session, all nine direct bindings in Normal/Select, missing numbers,
leader remapping, and scrolling the expanded hint menu. The ordinary suite,
formatting, and warnings-as-errors Clippy passed. Tests again removed the
invoking terminal's `RUNYTE_PARENT_CONTEXT` and ran outside the sandbox;
native macOS validation of this follow-up remains to be run.

A further Linux run at base commit `b047228` plus a behavior-coverage pass over
Git's machine-readable output, clipboard image pasting, and the tutorial's
argument forms passed 3,003 non-ignored tests, with 31 ignored, up from 2,974.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 100,865 | 110,031 | 91.67% |
| Functions | 9,357 | 10,115 | 92.51% |
| Regions | 156,162 | 171,231 | 91.20% |

Against a same-tree run immediately before the added tests (100,741 of 109,984
lines, 91.60%), uncovered lines fell by 77 and covered lines rose by 124. The
denominator rose by 47 because two of the new tests extend inline `#[cfg(test)]`
modules in `src/pasted_image.rs` and `src/git/status.rs`; the rest live in
`tests/git_parsing.rs` and under `src/app/tests/`, which `cargo-llvm-cov`
excludes. The largest direct gains were `app/search_history.rs` (15 lines),
`git/worktree.rs` (12), `app/tutorial_workflows.rs` (10), `pasted_image.rs` (9)
and `git/history.rs` (8, reaching one uncovered line). Three files ended two or
three lines worse than the comparison run in concurrent paths that earlier
passes also recorded as run-to-run variation; the figures above are the net.
Formatting, warnings-as-errors Clippy, and the ordinary suite passed. The
enforced 89% floor and the README badge are unchanged, and this Linux run does
not supersede the macOS baseline below.

A review run on the same toolchain and target, after strengthening the stash
and blame ceiling tests, covered 100,868 of 110,031 lines (91.67%), 9,361 of
10,115 functions (92.55%), and 156,159 of 171,231 regions (91.20%). The tests
now accept exactly the maximum number of records and reject one more. Review
also narrowed test descriptions to their assertions and corrected the motion
dispatch function named in the issue. Both the ordinary and canonical coverage
suites passed 3,003 tests with 31 ignored; formatting and warnings-as-errors
Clippy passed. Runs removed `RUNYTE_PARENT_CONTEXT` and ran outside the sandbox
so test-owned sockets and PTYs were available. The floor remains 89%; macOS
was not remeasured.

## 2026-09-05 — macOS

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`aarch64-apple-darwin`, macOS 26.6.2, at base commit `61cb882` plus the
filesystem-plan milestone 4 test and documentation changes. The canonical
`cargo llvm-cov --locked --workspace` command passed all 2,918 non-ignored
tests; 33 tests remained ignored by their existing declarations.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 97,567 | 106,514 | 91.60% |
| Functions | 9,082 | 9,826 | 92.43% |
| Regions | 151,475 | 166,283 | 91.09% |

This completes native macOS validation for the
[filesystem-plan data-safety plan](../plans/completed/PLAN_FS_PLAN_DATA_SAFETY.md).
The native tests exercised exclusive rename collisions, resource forks,
extended attributes, ACLs, copy errors, and recovery behavior.
`src/fs_plan/platform.rs` reached 100% line coverage (22 of 22 lines), and
`src/fs_plan/staging.rs` reached 97.18% (172 of 177 lines).
The editor regressions also verify partial reconciliation with unsaved buffers
and multiple recovery locations retained in the notification buffer.

The full suite and coverage ran outside the sandbox so Unix-socket tests
executed without sandbox denials or early returns. Two path-completion tests
were adjusted to fit the platform's longer absolute temporary paths in their
test viewports; production rendering was unchanged. The enforced 89% floor
and README badge remain unchanged.

## 2026-09-04 — Linux

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`x86_64-unknown-linux-gnu`. The ordinary non-ignored workspace tests passed
under instrumentation.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 94,920 | 103,687 | 91.54% |
| Functions | 8,811 | 9,551 | 92.25% |
| Regions | 147,167 | 161,695 | 91.02% |

The fresh same-tree baseline before this pass was 94,681 of 103,687 lines
(91.31%), 8,798 of 9,551 functions (92.12%), and 146,828 of 161,695 regions
(90.81%). It is higher than the 2026-09-03 Linux record below, and instruments
more lines, because the tree has moved on since that measurement; the
comparison here is against the fresh run rather than the recorded one.

Every test added by this pass lives in a directory named `tests`, so the
instrumented total did not move: covered lines rose by 239, covered functions
by 13, and covered regions by 339, raising total line coverage by 0.23
percentage points.

The retained tests cover every language-server state the service-health report
can describe for the active buffer — a manager attached under a disabled
policy, a configured server nobody has handshaken with, a ready server and
document, a recognized language with no configured server, and a buffer with no
recognized language — and the syntax row before and after the active buffer has
a tree; the terminal entry points that start a session from a place rather than
from a command line, with the directory each one chooses and the refusals for a
directory view, a row that is not a directory, a row with no entry at all, a
program that cannot start, and a session that has already gone; which terminal
a send of buffer text goes to and each reason it cannot go anywhere, the
freezing of a session's output into a read-only page, the rename refusals and
an unusable name, and the terminal list's rows and details; view alignment at
the top, centre and bottom, the horizontal middle measured against the pane's
width, and soft-wrapped alignment and one-screen-row scrolling in both
directions; the settings registry exhaustively, so that every identity writes
and reads back its own configuration field and no other's, a wrong-typed value
is refused naming what the setting expects, an out-of-range integer and an
unresolvable theme are refused, and only the enumerated types offer values to
choose from; the diagnostic-log page with no logger installed, with an
installed file logger whose header and drained records it shows, with a
degraded status carrying no destination, and with a destination that cannot be
read; and directory transfers refused for a row past the end of a listing, a
row that has never been written, and a row whose name no longer matches the
disk, with a pasted row copied again from its original source.

Two of those needed a boundary of their own. Logging status is process-global —
a logger installs once, and the degraded status a failed installation records
then replaces it — so `tests/log_buffer.rs` reaches all four states in order
inside one test in a binary it owns. The settings sweep is exhaustive over
`SettingId::ALL` rather than a sample because a setting wired to the wrong
configuration field reads back whatever that field still holds, so only the
identity nobody happened to test is wrong.

`app/terminal_workflows.rs` gained 70 covered lines, `settings.rs` 49,
`app/settings_workflows.rs` 42, `app/search_history.rs` 30, `main.rs` 16 and
`directory_buffer.rs` 12. Three files ended one or two uncovered lines worse
than the pass's own baseline (`git_monitor.rs`, `terminal/pty.rs`, `ui.rs`),
which is the run-to-run variation in concurrent paths that earlier passes also
recorded; the figures above are the net.

The largest remaining Linux gaps by uncovered lines are `main.rs` (703),
`app/git_workflows.rs` (691), `app/input.rs` (661), `git/cli.rs` (412),
`app/language_workflows.rs` (356), `workspace/transport.rs` (340), `ui.rs`
(334), `workspace/catalog.rs` (316), `syntax/mod.rs` (294) and
`input_grammar.rs` (269).

The enforced floor and the README badge stay at 89%: the macOS baseline has not
been remeasured on this tree, and the floor has to hold on whichever target CI
measures. The above-95% target has not been reached.

## 2026-09-03 — Linux

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`x86_64-unknown-linux-gnu`. The ordinary non-ignored workspace tests passed
under instrumentation.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 92,757 | 101,629 | 91.27% |
| Functions | 8,635 | 9,378 | 92.08% |
| Regions | 143,837 | 158,476 | 90.76% |

The table above is the result after the third pass recorded below. The first
pass of the day reached 92,357 of 101,629 lines (90.88%), 8,606 of 9,378
functions (91.77%), and 143,119 of 158,476 regions (90.31%); the second
reached 92,621 of 101,629 lines (91.14%), 8,625 of 9,378 functions (91.97%),
and 143,582 of 158,476 regions (90.60%).

The fresh same-tree baseline before that first pass was 92,124 of 101,629 lines
(90.65%), 8,589 of 9,378 functions (91.59%), and 142,834 of 158,476 regions
(90.13%). It is higher than the 2026-09-02 Linux record below because the tree
has moved on since that measurement, so the comparison here is against the
fresh run rather than the recorded one. Every test added by that pass lives in
a directory named `tests`, so the instrumented total did not move at all:
covered lines rose by 233, covered functions by 17, and covered regions by 285,
raising total line coverage by 0.23 percentage points.

Its retained tests cover Markdown's lexical delimiter fallback for pairs that
open and close with the same character, including escaped delimiters and an
escaped backslash before one; the insert-mode `delete-to-line-end` command
across several carets; the path popup's overlay snapshots, its Ctrl-c
dismissal, a system clipboard that refuses the copy, and a copy into a named
register; report scrolling and result-list paging at both ends; the word each
completion kind is displayed with, including the kinds Runyte has no word for;
an asynchronous Git discard that stops at a refused path and reports what it
had already restored; a worktree started from a remote branch that several
local branches track; every named delimiter pair's own inside and around
commands, with backticks pinned in JavaScript because Rust has no syntax for
them; the command palette's line editing and movement between its suggestions;
and the editing of a typed branch-switch confirmation before it matches.

Review corrected the refused-clipboard test, which had asserted on the
transient action feedback a refusal does not set rather than on the status and
retained notification it does.

The continuation pass began from a fresh same-tree run of that tree: 92,359 of
101,629 lines (90.88%), 8,603 of 9,378 functions (91.74%), and 143,125 of
158,476 regions (90.31%). Its tests also live only in directories named
`tests`, so the instrumented total again did not move: covered lines rose by
262, covered functions by 22, and covered regions by 457, raising total line
coverage by 0.26 percentage points to the table above.

That pass added a standalone `tests/terminal_sequences.rs` that feeds fixed
control sequences straight to the emulator: cursor addressing and its screen
and scroll-region bounds, origin-mode addressing and the cursor report, tab
stops and their clearing, character and line insertion, deletion, erasure and
downward scrolling, the saved cursor in both its escape and CSI forms, insert
and autowrap modes, each graphic rendition and its own reset, and the device
attribute and status answers. It is listed in
`terminal-compatibility-v1.md` as part of the reproducible boundary. The
remaining tests cover the word each LSP symbol kind is displayed with,
including a kind Runyte has no word for; a flat workspace-symbol response,
whose container is kept and whose non-file URI is dropped; one ambient Git
snapshot refreshing an open branch list, the staged index view and a per-file
diff in place, with the index heading counting the staged files the snapshot
reported and naming both sides of a rename; the release of a selected-line
partial-stage guard down each of its three endings — a failed preparation and
a stale answer invalidate it, a stage that lands releases it still valid; and
a paste reaching an open finder's query and a filterable list's filter rather
than the buffer behind them.

Six files ended with one or two more uncovered lines than the baseline run
(`file_picker.rs`, `git/service.rs`, `git_monitor.rs`, `main.rs`,
`terminal/pty.rs`, `workspace/lifecycle.rs`); that is the same run-to-run
variation in concurrent paths recorded for earlier passes, and the totals above
are the net.

The third pass began from the second's clean result and reached the table
above: covered lines rose by 136, covered functions by 10, and covered regions
by 255, for a further 0.13 percentage points on an unchanged denominator.

It covers the page and window motions, which are the family measured in screen
rows rather than in document lines and were unexercised in both projections;
every prompt's own prefix, so no two surfaces that share the interaction line
read alike; `:diff-disk`'s refusals for a scratch buffer, a buffer already
being compared, a file that has gone, and a disk version that is no longer
text; a current-line blame's status answer and its refusal of an unattributed
line; a commit search's refusal outside a repository, its asynchronous request,
and the title a page that hit its own ceiling carries; the finder preview pane
drawn for a text file, a directory, a binary file and a file that vanished
between the listing and the read, in both renderers; the buffer-action menu's
title and rows; and terminal review's painting of its matches, its active
match, and a selection, asserted on drawn cell colours because none of it
reaches the plain text the other terminal tests read.

`ui::draw_buffer_actions` was left uncovered deliberately. It runs only when a
file picker and a buffer-action menu are open at once, and the input layer
never produces that pair: the buffer picker is a filterable list, so its action
menu is drawn through the shared overlay snapshot instead. The 32 lines are
retained rather than removed, in line with the rule against changing production
code to shrink the denominator.

Three files ended one to five uncovered lines worse than the pass's own
baseline (`git/cli.rs`, `workspace/host.rs`, `workspace/transport.rs`): the
same run-to-run variation in concurrent paths recorded above.

The largest remaining Linux gaps by uncovered lines are
`app/git_workflows.rs` (712), `main.rs` (711), `app/input.rs` (662),
`git/cli.rs` (417), `app/language_workflows.rs` (347),
`workspace/transport.rs` (341), `ui.rs` (325), `workspace/catalog.rs` (316),
`syntax/mod.rs` (294), and `input_grammar.rs` (269).

The macOS baseline was refreshed after this pass and is recorded below; the
enforced floor and the README badge move from 86% to 89% with it. The 95%
target has not been reached.

## 2026-09-03 — macOS

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`aarch64-apple-darwin` in GitHub Actions run 173, at commit `d2948d9`. The job
verified the host target before measuring, and the ordinary non-ignored
workspace tests passed under instrumentation.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 92,918 | 101,875 | 91.21% |
| Functions | 8,647 | 9,397 | 92.02% |
| Regions | 144,039 | 158,841 | 90.68% |

This supersedes the 2026-09-02 macOS baseline below, which predated the three
test-only passes recorded in the Linux section above and was the number the
86% floor's headroom had been justified against.

macOS covers more lines than Linux and instruments more of them: 92,918 of
101,875 against 92,757 of 101,629. Its total line percentage is nevertheless
the lower of the two, 91.21% against 91.27%, so it is the target that sets the
headroom. The two now differ by 0.06 percentage points, against 0.37 when both
were last measured on one tree.

The enforced floor is raised from 86% to 89%. That leaves 2.21 percentage
points below the lower measured platform — still several times the observed
divergence between the two targets and the run-to-run variation within one of
them — while turning a material regression red far sooner than 86% did. The
README badge states the floor and changes with it.

The above-95% target has not been reached on either target. A 91% floor is not
taken: it would leave 0.21 percentage points on macOS, less than one ordinary
feature landing with its own untested platform-conditional arm.

## 2026-09-02 — macOS

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`aarch64-apple-darwin` in GitHub Actions run 153. The job verified the host
target before measuring, and the ordinary non-ignored workspace tests passed
under instrumentation.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 90,481 | 100,380 | 90.14% |
| Functions | 8,450 | 9,253 | 91.32% |
| Regions | 140,408 | 156,605 | 89.66% |

This is the first macOS measurement after the behavior-focused coverage pass.
It supersedes the 2026-08-30 macOS baseline for current floor decisions and
confirms that total line coverage exceeds 90% on both first-class targets. The
enforced floor is raised from 83% to 86%: this turns a material regression red
while retaining 4.14 percentage points of headroom below the lower measured
platform. The above-95% target has not been reached, and 90.14% leaves too
little platform headroom to make 90% a useful regression gate.

## 2026-09-02 — Linux

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`x86_64-unknown-linux-gnu`. The ordinary non-ignored workspace tests passed
under instrumentation.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 90,688 | 100,194 | 90.51% |
| Functions | 8,456 | 9,238 | 91.53% |
| Regions | 140,743 | 156,351 | 90.02% |

The fresh same-tree baseline before the continuation pass was 90,308 of
100,134 lines (90.19%), 8,438 of 9,234 functions (91.38%), and 140,184 of
156,240 regions (89.72%). The earlier recorded line baseline covered seven
fewer lines because concurrent paths varied between instrumented runs; the
before-and-after comparison here uses the fresh run. Covered lines increased
by 285 while the instrumented total increased by 60, leaving 225 fewer
uncovered lines and raising total line coverage by 0.23 percentage points.

The added tests cover Git cancellation outcomes, unborn-branch pull and rebase
refusals, untracked-branch push remote selection, language-server launch and
JSON-RPC failures, diagnostic clearing, notification filtering, malformed
workspace-edit refusal, repeated local-protocol handshakes, partial and final
wait completion, and standalone path-completion and command-path rendering.
Review replaced fixed-delay LSP assertions with event or wire-message barriers,
made the failed-launch test incapable of executing a stale temporary file,
strengthened file-versus-directory UI assertions, and removed a Git outcome
matrix that enumerated variants without establishing distinct behavior.

The next continuation pass began from a fresh same-tree result of 90,579 of
100,194 lines (90.40%), 8,449 of 9,238 functions (91.46%), and 140,616 of
156,351 regions (89.94%). The clean canonical result above adds 109 covered
lines without changing the denominator, adds seven covered functions and 127
covered regions, and raises line coverage by 0.11 percentage points.

The retained tests cover asynchronous Git log paging, file-diff creation, and
one-shot stash-list creation through service responses; recovery after an LSP
response with the wrong semantic shape; starting-server and relative-document
request refusals before the wire; a reload confirmation overtaken by a host
buffer close; a malformed non-numeric Git history count; and cross-request
wait-buffer isolation without losing either pending request. Review removed a
synthetic repeat-attachment Git test that added no production coverage, routed
the reload race through the host-close boundary, added deterministic LSP wire
barriers and response-token assertions, strengthened the expected Git service
operation checks, and narrowed test names that claimed more than they proved.
The wait-ownership test is retained despite no line-count gain because the
already-covered `ensure!` line hides its newly exercised false condition; its
end-to-end state-integrity assertion is distinct from ordinary wait completion.

The preceding behavior-focused pass had raised its own fresh same-tree Linux
baseline from 89,267 of 99,906 lines (89.35%) to the recorded 90,301 of
100,134 lines (90.18%), a gain of 0.83 percentage points. Its tests exercised
observable refusal, recovery, lifecycle, protocol, picker, Git, LSP, terminal,
and persistent-workspace behavior; coverage-only command and provider sweeps
were removed during review rather than retained for their reported gain.

The enforced floor is 86%. The 95% target has not been reached. The latest
macOS measurement above reached 90.14%, leaving too little headroom for a 90%
cross-platform floor. No post-change macOS measurement exists yet, so the lower
measured platform still provides 4.14 percentage points of headroom above the
floor; neither the floor nor the README badge changes.

## 2026-09-01

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`x86_64-unknown-linux-gnu`. The ordinary non-ignored workspace tests passed
under instrumentation.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 85,649 | 96,014 | 89.20% |
| Functions | 8,085 | 8,902 | 90.82% |
| Regions | 133,747 | 150,380 | 88.94% |

Against a same-toolchain Linux run immediately before the added tests, the
line denominator stayed at 96,014 while covered lines rose by 385, from 85,264
to 85,649 (88.80% to 89.20%). Covered regions rose by 603. The largest direct
line gains were in `app/input.rs` (+163), `protocol/input.rs` (+69, reaching
100%), and `app/git_workflows.rs` (+58); behavior reached through those
boundaries also covered lines in prompt editing, the finder, file picker, host,
transport, and event-loop coordination.

The enforced floor remains 83%. The target has not yet been reached, and the
macOS baseline below predates these tests; a current macOS run is required
before any cross-platform floor increase.

## 2026-08-30

Measured with `cargo-llvm-cov` 0.9.0 and Rust 1.97.1 on
`aarch64-apple-darwin`. The ordinary non-ignored workspace tests passed under
instrumentation.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 78,625 | 93,004 | 84.54% |
| Functions | 7,467 | 8,604 | 86.79% |
| Regions | 123,133 | 145,814 | 84.45% |

The enforced line floor begins at 83%. A later baseline should record the tool,
toolchain, target, covered and total counts, and the reason for changing the
floor.

The README coverage badge states this floor rather than a measured
percentage, so changing the floor means editing the badge in the same
commit.

### Interpretation

`cargo-llvm-cov` excludes standalone files under directories named `tests`, but
stable Rust cannot yet mark every inline `#[cfg(test)]` module as excluded from
coverage. Some inline test code is therefore part of both the instrumented
denominator and the covered count. This baseline is useful for regression
detection within the same setup, but its percentage should not be read as the
share of production-only source that tests execute.


## 2026-10-07 — native-window experiment

Linux canonical `cargo llvm-cov --locked --workspace` (with summary output and
four concurrent test threads) reports 92.01% lines: 148,278 covered of 161,158.
The 89% floor is unchanged. The default-feature suite includes the media command
and asynchronous presentation-boundary regressions. Optional GPUI rendering is
validated separately by native adapter tests and the real-window acceptance
harness; this number does not claim instrumented GUI coverage.

## 2026-10-08 — native-window persistent sessions

Linux `x86_64-unknown-linux-gnu`, Rust 1.97.1, cargo-llvm-cov 0.9.1:
`cargo llvm-cov --locked --workspace --summary-only` with four concurrent test
threads reports 92.04% total line coverage (148,717 covered of 161,582).
The 89% floor is unchanged. Default-feature host tests exercise media capability
handoff, retained projections, and parent-context waits across detach. Optional
native adapter tests and isolated X11 window acceptance separately cover media
presentation, attachment generations, session switching, and close behavior.
This measurement does not claim native GUI or macOS coverage.

## 2026-10-10 — explicit terminal package

The workspace preparation changes the canonical selector from `--workspace`
to `--package runyte`. On Linux x86-64 with Rust 1.97.1 and cargo-llvm-cov
0.9.1, both complete instrumented suites passed. Independent runs measured
150,015/163,044 lines (92.01%) and 150,025/163,044 (92.02%), respectively.
The ten-line execution variation was in asynchronous/process paths. Reporting
both selectors with `--no-run` against the same retained profiles, without
rebuilding, produced exactly identical reports: all 261 file/total rows,
including 150,025/163,044 lines. Package selection changes no measured source.
The enforced terminal floor remains 89%.

## 2026-10-10 — desktop edition baseline

Linux x86-64, Rust 1.97.1, cargo-llvm-cov 0.9.1:

```sh
cargo llvm-cov --locked --package runyte-native --package runyte-desktop \
  --ignore-filename-regex "$PWD/src/" --summary-only
```

The absolute root-source exclusion keeps the shared terminal/editor library
out of the desktop report. The measured files belong only to the two desktop
crates. The ordinary suite passes with 87 adapter tests and three existing
ignored tests; real-window and PDF acceptance run separately.

| Measure | Covered | Total | Coverage |
| --- | ---: | ---: | ---: |
| Lines | 2,297 | 5,255 | 43.71% |
| Functions | 251 | 503 | 49.90% |
| Regions | 3,480 | 8,022 | 43.38% |

The initial desktop line floor is 40%: three percentage points below the
baseline, rounded down. It measures unit-tested desktop code; GPU interaction
and subprocess engine acceptance are not instrumented by this command. The
terminal package separately measures 150,030/163,044 lines (92.02%), and its
89% floor is unchanged. Adding preview to the desktop measurement may raise
the desktop floor, but must not lower it.

The [Linux desktop CI run](https://github.com/runyte/runyte/actions/runs/38059742091/job/114235446250)
on `73dad43` uses cargo-llvm-cov 0.9.0, supported by the pinned installer
action. It measures 2,295/5,255 lines (43.67%), with the same source denominator
and the 40% floor passing. Both Linux and macOS desktop acceptance jobs pass.

## 2026-10-10 — desktop preview integration

The editions Phase 4 shared executable adds `runyte-preview` and real child-process
helper integration tests to the desktop selection:

```sh
cargo llvm-cov --locked --package runyte-native --package runyte-desktop --package runyte-preview \
  --ignore-filename-regex "$PWD/src/" --summary-only --fail-under-lines 40
```

Linux x86-64 with Rust 1.97.1 and cargo-llvm-cov 0.9.1 covers 2,880 of 5,889
lines (**48.90%**). The desktop floor stays **40%**; the terminal package selection
and its **89%** floor remain separate and unchanged. The preview library's
rendering paths are exercised through the actual desktop executable in the
integration suite, including retained frames and one-shot rendering.

The same dependency set's canonical terminal measurement covers 150,018 of
163,044 lines (**92.01%**), above its unchanged 89% floor.
