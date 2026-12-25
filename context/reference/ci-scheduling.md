<!-- SPDX-License-Identifier: MPL-2.0 -->
# CI scheduling

| Event | Checks |
| --- | --- |
| PR targeting main, dev or exp | Full CI and Desktop edition; the lifecycle burn-in only when the pull request changes a lifecycle path |
| Push to main | Full CI and Desktop edition on the exact pushed commit, always with the lifecycle burn-in |
| Push to dev or exp | Development checks on Linux: formatting, Clippy and ordinary tests |
| Manual CI or Desktop edition dispatch | Full selected workflow on the selected ref; a CI dispatch always includes the lifecycle burn-in |
| Manual Development checks dispatch | Slim checks on the selected ref, with development-only check names |

The legacy `feat/windows-support` push still runs full CI. Full checks retain
Windows acceptance, performance budgets, plugin contracts and frozen
compatibility, installers, release/MSRV builds, desktop packaging and GUI
acceptance. They include both 10× lifecycle stress jobs on every push and
manual dispatch, and on a pull request under the condition described in
[Lifecycle burn-in](#lifecycle-burn-in). Main push checks are required by the
release procedure; PR results cannot replace them.

Pushes to dev and exp don't test macOS. Pull requests do, so a macOS failure
after a direct push shows up in the next pull request from that branch.

Nothing runs on a schedule. The nightly CI and Desktop edition runs against dev
were removed on 2026-12-18: GitHub started them hours late, inside the working
day, where their macOS jobs competed with pull request checks for the Free
plan's five concurrent macOS runners, and their results went unread.

Development check names differ from the required PR check names. A successful
slim run must not stand in for a full merge check. Both ordinary and instrumented
core tests select the root `runyte` package; desktop tests remain separate.
On full runs, Linux and macOS coverage execute the core tests once inside the
existing required Gates and Tests jobs, retaining the canonical measurement,
89% floor, summary and HTML reports. Coverage and ordinary-test caches have
separate keys; LLVM instrumentation remains in cargo-llvm-cov's own target tree.

Each full run resolves its commit to one SHA before its jobs begin, and every
repository checkout in that run uses that SHA for the source under test. Jobs
that use repository CI helpers separately check out `.github` from
`github.workflow_sha` into an ignored `.ci-tools` directory, so the helpers
never rewrite the tested source or its own packaging tests.

Plugin conformance builds and tests an uninstrumented, default-feature debug
host once per OS. The frozen-plugin and advisory ru-time jobs consume only that
executable from the same workflow run and OS artifact, after conformance passes.
The manifest verifies source revision, version, OS/architecture, build kind and
SHA-256 before installing the binary. No target directory, instrumented object,
release binary or cross-run artifact is shared. Artifacts expire after one day;
a later rerun of consumers alone may require rerunning conformance to regenerate
them. Producer reruns replace the same-run artifact. Consumers keep independent
plugin checkouts and assertions, and do not restore Rust compilation caches.

This dependency removes six redundant host builds but makes consumers wait for
both conformance matrix entries. Assess elapsed time together with queue time
and runner minutes: fewer builds do not necessarily shorten a run whose critical
path is Native Windows.

## Lifecycle burn-in

The two `Lifecycle stress` jobs repeat four process and PTY integration suites
ten times, on Linux and on macOS. They are not required checks. Across 11 runs
they took a median of 18.9 runner minutes on macOS and 12.6 on Linux, about
31.5 per run ([#324](https://github.com/runyte/runyte/issues/324)).

| Event | Burn-in |
| --- | --- |
| Push that starts CI, including every push to main | Always |
| Manual CI dispatch | Always, on any selected ref |
| Pull request | Only when the pull request changes a lifecycle path |

The lifecycle paths are the `LIFECYCLE_PATHS` list in the `source` job of
`.github/workflows/ci.yml`, which is the only copy. It names the workflow
itself, the build inputs, the sources that own processes, PTYs, persistent
sessions and the local transport, the test support and fixtures, and the four
suites. An entry that ends with a slash is a directory and covers everything
below it; any other entry is one file.

The `source` job compares the merge commit under test with its base parent, so
the whole pull request counts rather than its latest push, and a rename counts
at both its old and its new path. The comparison needs two commits of history,
which is why that job checks out with `fetch-depth: 2`.

The decision fails open. The burn-in is skipped only when the `source` job
reports `false`, which it does only for a pull request whose comparison
succeeded and listed no lifecycle path. Any other event, a comparison Git
cannot make, a failure of the deciding step and a missing answer all run the
burn-in. A skipped burn-in appears as a skipped `Lifecycle stress` check.

Of the 18 pull requests merged into main from 2026-12-10 to 2026-12-19, 7
change no lifecycle path and would have skipped the burn-in. A lifecycle
regression that enters through a path outside the list is found by the main
push run, after the merge. To burn in a pull request that skipped it, dispatch
CI manually on its branch; that run tests the branch head, not the merge
commit.

`.github/scripts/test_ci_policy.py` requires every entry to exist, so a module
that moves must take its entry with it. Review the list when process, PTY or
transport ownership moves to a module it does not name.

## Native Windows

The required `Native Windows` check is a short Ubuntu job that passes only when
every Windows part passed ([#159](https://github.com/runyte/runyte/issues/159)).
The parts run in parallel on `windows-latest`, each with a 60-minute limit:

- `Native Windows integration`: formatting, the keymap build identity check,
  Clippy, the binary, integration and documentation tests, the example builds,
  and the restart, MCP and language-server acceptance steps.
- `Native Windows unit tests (app)` and `(rest)`: the library unit tests, split
  by the complementary libtest filters `app::tests::` and
  `--skip app::tests::`, so each test runs in exactly one shard. A shard that
  runs no test fails. The `rest` shard also runs the clipboard acceptance.

Before the split, one job ran all of this in sequence. Successful runs on
2026-12-08 and 2026-12-09 took 51–67 minutes, of which the library unit-test
binary took up to 28. Runner speed varied by about 1.8 times for the same
commit.

Test runs keep the native resource envelope: one Cargo build job and two test
threads (`CARGO_BUILD_JOBS=1`, `RUST_TEST_THREADS=2`). By the maintainer's
decision for #159, the Clippy and compile-only (`--no-run`) steps of the
Windows jobs build with `CARGO_BUILD_JOBS=4`. These steps run no test, and the
steps that do keep the job-level envelope. The Windows jobs also build with
`line-tables-only` debug information, as agent builds do. Neither setting has
been measured on Windows CI yet. Check the first runs for linker memory
failures and for the compile step times; if linking runs out of memory, fall
back to two build jobs.

## Performance budgets

The `Performance` jobs run every release budget with one command, from the one
test target `tests/performance.rs`
([#324](https://github.com/runyte/runyte/issues/324)). The release profile
links with LTO, and a second command with another test target or feature set
builds the crate again. The incremental reparse budget used to run that way,
from `tests/syntax.rs` and without the `startup-timing` feature. In 11
successful pull request runs from 2026-12-11 to 2026-12-19, that step took a
median 7.2 minutes on macOS and 4.3 on Linux, 11.5 runner minutes per run, for
a test that ran for under a second. The saving from removing the step is
expected to be close to those figures and has not been measured yet.

## Rust caches

The repository's Actions cache has a 10 GB budget and evicts the least recently
used entries beyond it. A pull request's cache is scoped to its merge ref, where
no other run can restore it, so caches are saved only by runs on `main`: pushes
and dispatches. Pull requests into `dev` restore `main`'s
entries. The Windows jobs share one cache key, saved by the integration job
only. Development checks never run on `main`, so they save from `dev` pushes.

The desktop workflow's Windows job, `native (windows-latest)`, keeps no cache
([#362](https://github.com/runyte/runyte/issues/362)). Measured on 2026-12-25:
the cache held 9.58 GiB of the 10 GiB budget, and the two Linux desktop
caches alone were 3.4 and 2.5 GiB. Over the last 30 runs of the desktop
workflow, the uncached Windows job had a median of 14.4 minutes (six runs,
12.1 to 17.6), against 18.7 minutes for `native (macos-15)`, 24.2 for
`native (ubuntu-24.04)` and 25.9 for `native (ubuntu-24.04-arm)` with their
caches. The Windows job is not what the workflow waits for, and its cache
would evict one of the others. Reconsider when the budget or the job changes.
The job is a required check on `main` since the same day.
