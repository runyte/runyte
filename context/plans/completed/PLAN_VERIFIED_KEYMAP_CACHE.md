# Remember clean keymap flow verification across processes

Status: implementation completed 2026-12-04 in
[PR #204](https://github.com/runyte/runyte/pull/204); validation completed and
archived 2026-12-06.
Tracking: [#203](https://github.com/runyte/runyte/issues/203).

## Problem and prerequisites

Configured keymaps still pay for flow verification on the first construction
in each process. [#198](https://github.com/runyte/runyte/pull/198) reduces retained
binding duplication and [#201](https://github.com/runyte/runyte/pull/201) reuses an
unfiltered analysis within a compilation and makes traversal deterministic.
[#202](https://github.com/runyte/runyte/pull/202) adds a bounded in-process memo,
complete diagnostic identity, and order-sensitive configuration equality.
Build on those changes; do not reimplement them here.

The [performance register](../../reference/startup-performance.md) records the
current measurements. Repeated construction and fresh-process startup are
separate measurements. A memory memo does not remove fresh-process flow work.

## Selected identity and scope

The selected build identity is package version plus Git commit, captured in
`build.rs`, with version alone when packaged sources have no Git checkout.
The configuration input is the merged configuration after fragments. Retain the
accepted limitation that uncommitted compiler edits in a development build may
reuse a marker from the same commit; deleting the marker file forces verification.
Do not replace this choice with executable timestamps or a whole-tree source hash.
Register Cargo rebuild dependencies for Git HEAD, the resolved ref and packed refs,
including linked-worktree Git metadata. Test that changing only the commit updates
the embedded identity; watching source or user-guide files alone is insufficient.

A marker means every raw flow result was empty, across both fast-pane variants,
every retry, and every fallback. It does not mean merely that the final accepted
keymap has no errors. A failure discarded by fallback still prevents recording.
Only flow analysis may be skipped. Construction, structural validation, command
palette reachability, missing-exit checks, bounded programs, diagnostic attribution,
and plugin/runtime behavior keep their existing paths.

## Flow checking seam

Introduce an internal `FlowCheck` with `Verify { ran, clean }` and `Trusted`.
Verification records `ran` and accumulates `clean &= raw_failures.is_empty()`
before filtering or attributing failures. Recording requires `ran && clean`.
Trusted checks return an empty flow result.

Thread the same check through configured compilation, named-mode application,
retry loops, missing-way-out and deferred-policy recursive compilation, and
preset-graph fallback. Both fast-pane variants use the same accumulated check.
Public compiler functions remain verifying wrappers. Direct compiler tests and
settings validation keep verifying; a disk hit must never implicitly alter them.

Integrate with the analysis reuse from #201: consuming a remembered analysis
must contribute its raw failures to the verification state. Audit every flow
call site and fallback, and test that rejected intermediate candidates prevent
a marker even when the final fallback succeeds.

Share the existing predicate for configurations that may run flow rather than
maintaining a second copy. Configurations that cannot run flow skip store I/O
and hashing.

## Private bounded store

A top-level `src/verified_keymaps.rs` owns I/O, outside the keymap model. Model it
on `lsp_trust` and reuse `private_storage`. Provide a constructor under the
existing per-user cache root and an explicit-directory constructor for fixtures.

The key is SHA-256 over a versioned domain separator, a target-platform namespace,
build identity, separators, and the merged `Config::to_yaml()` representation.
Presets vary by target OS, so a shared cache directory must not transfer a Linux
verification to macOS or Windows. This namespaces the selected version-plus-commit
identity rather than replacing it; verify the target namespace covers every
compile-time choice that can change flow semantics. Serialization failure means
no key and ordinary verification. Before implementation, prove this representation
preserves every flow-relevant input and nested mapping order. Equivalent key
spellings can normalize to one key, with the first entry winning; order-insensitive
mapping equality is insufficient. Diagnostic locations remain in the process memo
identity; trusted compilation still generates diagnostics from current locations.

The file is `<cache_root>/keymaps/verified`, with header
`runyte-verified-keymaps 1` followed by at most 64 lowercase 64-digit hexadecimal
keys, newest first. Bound reads to 8 KiB. Invalid headers, malformed entries,
oversize files, or private-storage ownership/type/link failures are misses.
A missing directory stays absent on lookup. Hits never write.

Recording is best-effort: reread the existing bounded file, treat corruption as
empty, put the new key first without duplicates, retain 64 entries, and atomically
replace the file using private storage. Concurrent writers may lose one another's
new records; that only causes another verification. Do not introduce a lock or
make startup fail because the cache is unavailable. Verify Windows replacement
behavior in native CI. The store is runtime state, never repository context.

## Production injection and memo interaction

Add an explicitly injected optional store to startup configuration, defaulting to
`None` and excluded from serialization. Only production CLI/host startup selects
the per-user cache root. `App` retains the injected store across reloads, since
reloading configuration recreates skipped fields. Ordinary constructors, headless
APIs, unit tests and benchmarks have no ambient storage access.

On an in-process memo miss, compute a key only when flow may run, consult the
injected store, compile both variants with one verification state, and record only
a clean verification. A memory hit needs no disk access. Store identity must not
change compiled semantics; a memo entry created without storage may safely avoid
recording until a later cold process. Do not reuse a previous cache key across a
configuration reload or retain file paths from a different injected store.

Subprocess fixtures isolate configuration, cache, state, runtime and account-home
paths using repository helpers, including the debug Windows/macOS state selectors.
Store tests and fresh-process probes use explicit temporary directories. Do not
write or read the person's cache while testing.

## Validation and measurements

- Store: round-trip; 64-entry eviction/order; duplicate recording; corrupt header,
  entry and oversize inputs; non-regular/unsafe paths; missing directory remains
  absent after lookup; unwritable store falls back; changed build identity misses.
- Equivalence: verifying and trusted construction yield identical diagnostics,
  exported YAML and dispatch for Vim, no-select, configured bindings and custom
  mode graphs, in both fast-pane variants. Include order-sensitive duplicates,
  clean retry/fallback paths, and changed source locations. Trusted equivalence
  applies only to marker-eligible configurations; configurations with an intermediate
  raw failure must stay verifying. Test platform namespace separation and Git
  identity freshness even when no source or guide file changes.
- Recording: any raw failure in either variant or intermediate candidate prevents
  recording. No-flow configurations never create the store. A fresh process
  verifies and records once, then a second process trusts the same fixture.
  Bypass the process memo explicitly when testing disk behavior.
- Keep direct compiler and changed-reload performance tests cold. Add an explicit
  trusted path to the benchmark rather than silently warming existing tests.
- Run formatting, core and desktop Clippy/tests, canonical Linux/macOS coverage
  at or above the existing 89% floor, and native Windows storage tests.
- Record ten alternating fresh-process cold/warm samples in debug and release on
  x86-64 and ARM. Include Vim defaults-on/off, direct compile, first construction,
  reload, and startup readiness with an isolated cache root. Cache misses must
  stay within 5% of the uncached readiness baseline. Record load and raw samples
  under `benchmarks/results/`, with a dated performance-register entry.
- Compare acceptance-test and CI Gates duration over at least three runs; measure
  retained memo/store size and build-identity rerun cost.

## Implementation sequence and documentation

First review this proposal and its identity/equivalence proof. Then introduce the
flow-check seam with verifying behavior unchanged, followed by store tests,
build identity, explicit CLI injection, equivalence tests, and measurements.
Keep code, regression tests and relevant documentation together.

When implemented, document the remembered checks and deletion path in the
custom-key-bindings guide, list the runtime file in configuration storage roots,
and add the store's architecture and injection rule to `AGENTS.md`. Keep new
behavior out of the user guide until implemented. GitHub owns issue status;
move this plan through the repository lifecycle as decisions and delivery occur.

Lazy fast-pane compilation, unrelated flow/index optimization, blocked TUI
SIGTERM handling, and remaining Vim-preset gaps are separate work. This proposed
plan does not authorize those changes.

## Implementation audit (2026-12-04)

The disk identity uses `Config::to_yaml`, which serializes the merged `keys`,
`modes` and `buffer-types` values without sorting their `serde_yaml::Mapping`
entries. The order-sensitive duplicate-binding regression checks distinct hashes
for reversed nested entries. Selecting-motion values are serialized; authored
locations, macro conflict explanations and macro errors affect diagnostics only
and remain in the process memo identity. `named::configure_graph` uses source
locations only for diagnostic attribution, not graph semantics. Public compilation
still applies those diagnostics on a trusted flow path.

The target triple namespaces OS-dependent presets and action parsing as well as
architecture. The feature conditionals in keymap construction and flow checking
only instrument startup timing; they do not change accepted flow. The configured
compiler's only raw-flow entry points are the named candidate check and the two
preset-graph checks; all three now share the same accumulator, including recursive
missing-exit and deferred-policy retries. Preset fixture validation stays verifying.

The build-identity probe exercises the production build script in a temporary Cargo
package and verifies commit-only changes in ordinary and linked worktrees, packed
refs, detached HEAD and packaged fallback inside an unrelated parent checkout.

## Validation status (2026-12-04)

The local core library suite passed (4,852 tests, 18 ignored), followed by the
complete integration suite after updating the compiler role-use inventory.
Core and desktop Clippy passed with warnings denied; desktop tests passed
(176 tests, four ignored). Formatting, guide links, store regressions and the
build-identity probe passed. The probe also asserts that unchanged ordinary,
packed-ref and packaged builds do not rebuild their executable. Absent metadata
paths must not be Cargo dependencies: the initial PR run rebuilt on each
lifecycle invocation and exhausted the job deadline despite passing tests.

Linux x86-64 and Linux ARM64 debug/release construction and readiness
measurements are recorded in the
[performance register](../../reference/startup-performance.md); cold misses
stayed within the 5% readiness bound on both. PR #204 merged after its
cross-platform CI passed. Three-run acceptance/CI duration comparisons,
retained memo/store size and build-identity rerun cost remain outstanding,
and this plan remains active until they are recorded.

## Completion (2026-12-06)

The outstanding measurements are recorded in the
[performance register](../../reference/startup-performance.md) (2026-12-06).
Over six CI runs before PR #204 and nine after it, no job became slower; the
cache cannot take credit for the decrease, because CI fixtures start with
empty cache roots and so measure misses. The store holds at most 4,186 bytes
at 64 entries, and the process memo eight compilations. A commit-only change
recompiles the `runyte` crate through `RUNYTE_BUILD_ID`: about 10 s in debug
and about 3–4 minutes in release on a 20-thread x86-64 machine. The accepted
limitation stands: uncommitted compiler edits in a development build can reuse
a marker recorded for the same commit.
