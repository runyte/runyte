# Benchmarks

Independent harnesses measure Runyte against programs people already use, so
that a change in Runyte's numbers can be separated from a change in the machine.

- **`startup.py`** — demonstrated readiness to edit on ordinary editor binaries,
  plus file-loaded and syntax-ready milestones in separate instrumented runs.
  This supplies the README's editor comparison.
- **`run.py`** — when a terminal editor first emits shared document content,
  how long it then takes to quit, and what it costs while sitting idle, with
  Neovim and Helix measured the same way. Recorded in
  [`context/reference/startup-performance.md`](../context/reference/startup-performance.md).
- **`editions.py`** — readiness, quit and idle cost across the terminal and
  desktop editions and the editor, ide and mux modes. See
  [editions and modes](#editions-and-modes).
- **`interaction_latency.py`** — settled native editing in IDE/mux with a
  text or PDF companion pane, measured through calibrated glyph pixels on an
  isolated KWin/Xwayland display. **`interaction_pty.py`** supplies a separate
  decoded-PTY baseline. See [interaction latency](#interaction-latency) and the
  [measurement register](../context/reference/interaction-performance.md).
- **`session_navigation.py`** — persistent attachment and unchanged-screen cost
  with one or several sessions, a hidden strip, and noisy output in another
  session. It uses the same fixed PTY geometry and capability replies, isolated
  temporary configuration/storage, a 32-second observation warm-up, and at least
  one complete 15-second discovery interval per idle window. CPU sums the TUI
  and persistent hosts; noisy child CPU is excluded. Cold host start ends at
  the initial About pane's first output; warm attachment ends at the restored
  document's first output. These are presentation timings, not editing-readiness
  or syntax-completion measurements. Run after builds/tests finish:
  `python3 benchmarks/session_navigation.py --runs 3 --json /tmp/session-navigation.json`.
- **`context_access.py`** — disabled context access, remembered access with no
  readers, and a noisy integrated terminal with two concurrent bounded readers.
  Measures demonstrated startup editing, 10-second idle/activity CPU and output,
  and individual native edits while reads continue. See [context access](#context-access).
- **`fuzzy.py`** — what the picker's fuzzy path ranking costs and whether it
  puts the same candidates at the top of the list as fzf, on the same
  candidates. Recorded in
  [`context/reference/fuzzy-matching.md`](../context/reference/fuzzy-matching.md).
  Its own section is [below](#fuzzy-matching-against-fzf).
- **`terminal_grid.py`** — isolated insert/delete/scroll stress comparison of
  the actual terminal grid at a selected Git revision against the working tree.
  After `cargo build --locked --lib`, run
  `python3 benchmarks/terminal_grid.py --runs 5 --json /tmp/terminal-grid.json`.
  The default baseline is the parent of `d26624a`, before the character-shift
  optimization. The harness compiles both grid modules with
  `rustc --edition=2024 -O`, using the newest existing `unicode_width` debug
  library artifact. It fills each grid outside the timed region, verifies
  identical final text, discards one warm-up, and alternates measurement order.
  The character case runs four insert/delete pairs of 16,000 columns on a
  32,768-column, one-row screen. The row case runs one scroll-up, scroll-down,
  insert-line and delete-line operation of 16,000 rows on a one-column,
  32,768-row screen without history. These extreme supported shapes expose
  algorithmic scaling; they do not measure ordinary terminal throughput or
  PTY/rendering latency. Output reports median (min–max) milliseconds; JSON
  retains every sample, source hashes, baseline commit, platform and compiler.
- **`diff_filler.rs`** — compares the former backward scan with the current
  diff viewport row lookup, using the working tree's actual diff modules.
  Build instructions are in the file. Each sample maps the shorter side near
  the end of a one-million-line inserted block 100 times; construction is
  outside the clock, one warm-up is discarded, and five samples alternate
  order. Both algorithms must return the same preceding row. This isolates
  filler lookup cost, without measuring alignment or end-to-end scrolling.

- **`directory_plan.py`** — unchanged filesystem-plan scaling at 2,048, 8,192
  and 16,384 temporary files, compiling the actual baseline and current Unix
  modules with `rustc -O`. After `cargo build --locked --lib`, run
  `python3 benchmarks/directory_plan.py --runs 5 --json /tmp/directory-plan.json`.
  Snapshot reads and input cloning are outside the measured interval. The
  harness checks empty plans, discards one warm-up and alternates measurement
  order. JSON retains samples, source hashes, compiler and platform. This
  measures planning, rather than file I/O or interactive editor latency.

- **`navigation_target.py`** — actual URL inference with growing unmatched
  punctuation suffixes and repeated URL prefixes under a punctuation caret.
  Run `python3 benchmarks/navigation_target.py --runs 5 --json /tmp/navigation.json`.
  Both source versions compile with `rustc -O`, return identical targets,
  discard one warm-up and alternate order. JSON retains all samples, source
  hashes, compiler and platform. These adversarial rows expose algorithmic
  scaling; they do not represent ordinary navigation or rendering latency.

- **`transaction_mapping.py`** — actual transaction offset mapping at 2,000,
  10,000 and 20,000 cursors. Run
  `python3 benchmarks/transaction_mapping.py --runs 5 --json /tmp/transaction-mapping.json`
  after `cargo build --locked --lib`. Each cursor checks both offset
  associations; transaction construction is outside the timed interval.
- **`scoped_search.py`** — actual scoped-search functions at 2,000, 10,000 and
  20,000 selection regions, with two matches per region. Run
  `python3 benchmarks/scoped_search.py --runs 5 --json /tmp/scoped-search.json`
  after `cargo build --locked --lib`. Both versions must return identical
  ranges. These two harnesses compile the measured source with `rustc -O`, use
  existing debug dependency artifacts, discard one warm-up and alternate
  measurement order. JSON retains samples, source hashes, compiler and platform.
  They isolate mapping and search costs rather than end-to-end input latency.

The harnesses generate their inputs from a fixed seed into `.work/`, which is
ignored by Git. Deleting `.work/` is safe; the next run rebuilds everything in it.

Recorded startup samples are retained under [`results/`](results/) so the
published medians and ranges can be checked without repeating a timing run.

# Interaction latency

Build release binaries before measuring, and wait for builds and other CPU-heavy
work to finish. The desktop harness requires Linux, KWin, Xwayland, D-Bus,
libX11 and libXdamage. It creates its own virtual display and uses targeted
`XSendEvent` input; it does not use XTEST or the person's desktop display.

```sh
benchmarks/.work/venv/bin/python benchmarks/interaction_latency.py \
  --samples 40 --rounds 3 --json /tmp/interaction-native.json
benchmarks/.work/venv/bin/python benchmarks/interaction_pty.py \
  --runs 40 --json /tmp/interaction-pty.json
```

Run the commands sequentially. Both use 120×40 cells, an isolated workspace
and user-storage directories, disabled LSP, two side-by-side panes, and the
same 100-line plain-text editing fixture. Each timed operation inserts one
leading space or deletes it with BackSpace, with 200 ms before the next key.
The native cases vary IDE/mux and a text/PDF companion; the PTY cases have a
text companion. Add `--sides text,pdf,terminal` for a synthetic terminal that
refreshes 30 rows once per second. That case verifies visible companion changes
across the measured loop; its samples are not synchronized to terminal refreshes.
The PDF fixture must visibly render before timing begins.
Whole-file saves verify the edit and restored document outside timing.

For a terminal companion, `--refresh-before 0,4,8,12,16,20` replaces the 1 Hz
refresh with ones the harness triggers that many milliseconds before the keys of
every other pair. The pairs between them have no refresh, and each sample
records its own value, so a refresh's effect on a key can be read directly. The
offset counts from the trigger; drawing the refresh takes a few milliseconds
more.

Compare two builds with many short processes rather than a few long ones. Which
cores the scheduler gives a process moves its median by up to two milliseconds
for as long as it lives, so 20 alternating passes of 15 pairs separate builds
that four passes of 40 cannot, and a difference smaller than the one between
identical passes is not a result.

Native timing ends when `XGetImage` observes a calibrated glyph shape beyond
the caret. PTY timing ends at exact decoded cells in a completed synchronized
frame, including Python decoding overhead. Neither measures physical display
scanout, and the PTY endpoint excludes terminal-emulator rendering entirely.
Do not subtract these endpoints to claim native rendering overhead.

Native rounds rotate case order and retain all insertion/deletion samples,
summary percentiles, binary hashes, and failures. A quiet-machine check precedes
each case in both harnesses; by default it aborts if CPU usage does not fall below one
logical core within 60 seconds. This is a precondition check, not continuous
proof of an uncontended machine. Samples within a case share one process; tail
percentiles from small samples are descriptive, not stable population estimates.

Use `--paint-timing` in a **separate** native run to retain CPU cell-paint traces.
Those cover the timed editing loop, excluding setup and save verification;
they do not identify per-key GPU or compositor costs. These settled plain-text
tests do not establish burst-typing, syntax-update, arbitrary terminal workloads, large-file,
Wayland-native, or macOS latency.

The paint trace also reports preparation, backgrounds and glyph-stage time,
actual segment cache rebuilds/replays, and grid-diff time. The glyph stage includes
cursor painting and loop overhead; segment counts are not glyph or layer counts.
Grid timing includes the enabled diagnostic's bookkeeping. Keep these runs
separate from clean input-latency samples.

For a same-binary topology experiment, `--full-width-text-rows` sets the
development-only `RUNYTE_NATIVE_FULL_WIDTH_TEXT_ROWS` switch. It combines text
scenes across pane boundaries only when the entire frame has no media or preview.
The default remains pane-row segmentation. This changes cache work, background
merging and cursor fallback extent together; it does not isolate layer cost.

CPU component measurements must also run serially, in release mode, after all
builds and other tests finish:

```sh
cargo test --release --lib terminal_damage_shell_benchmark -- --ignored --nocapture --test-threads=1
cargo test --release --lib typing_frame_pipeline_benchmark -- --ignored --nocapture --test-threads=1
cargo test --release -p runyte-native retained_snapshot_cow_draw_measurement -- --ignored --nocapture --test-threads=1
python3 benchmarks/gpui_replay.py
```

The GPUI helper prepares a temporary standalone copy and prints build/run commands.
It preserves real scene/geometry code and the release profile, removing only the
unused upstream test dependency graph. Its binary checks scene equivalence before
timing clear plus replay against the original algorithm. It does not replace the
upstream test suite or rendered-pixel checks. Component costs must not be added or
subtracted from separate end-to-end runs to attribute all input latency.

Compare pane-row pixels against a preserved baseline release binary:

```sh
benchmarks/.work/venv/bin/python benchmarks/pane_pixels.py \
  --before /tmp/runyte-before --after target/release/runyte-desktop \
  --json /tmp/pane-pixels.json
```

The fixture checks styled terminal text (including boundary-adjacent italic icons,
emoji and decorations), a finder crossing the companion pane, and the restored
scene, beside text, PDF, PNG and an HTML document preview. It compares fixed
body pixels exactly and verifies media and the overlay appeared. Both binaries use the same fixture path;
titles/status rows are excluded. Mismatches write diagnostic PNGs beside the
JSON. This checks the available Linux fonts; it does not establish appearance
with missing fallback fonts, other font metrics, or other platforms.

# Startup milestones

```sh
python3 -m venv benchmarks/.work/venv
benchmarks/.work/venv/bin/pip install -r benchmarks/requirements.txt
cargo build --release --locked
benchmarks/.work/venv/bin/python benchmarks/startup.py --runs 10 \
  --json benchmarks/.work/startup-samples.json
```

To check the first-open readiness path against a built editor, including the
isolated configuration and whole-file save verification for text and Lua:

```sh
RUNYTE_BENCH_BINARY=target/release/runyte benchmarks/.work/venv/bin/python \
  -m unittest discover -s benchmarks -p test_startup.py
```

The JSON retains every measured sample and binary hashes. The Markdown report
gives median and min–max; an incomplete sample invalidates that cell and makes
the command fail. One warm-up per editor, fixture, and measurement mode is
discarded. Editor order rotates each round to reduce fixed-order bias. These
are warm-cache launches, not cold-boot disk measurements. Run on an otherwise
idle machine, after builds finish; background compilation can dominate these
small timings. Do not discard slow successful samples.

All three milestones start immediately before the PTY fork, but readiness and
internal milestones come from **separate processes**. They must not be
subtracted from each other as if they were stages of one recorded launch.

| Milestone | Completion evidence |
| --- | --- |
| File loaded | The complete decoded document is in the editor's native text buffer. Neovim reports `BufReadPost`; Helix reports after constructing `Document` from the loaded rope; Runyte reports `InitialBufferOpened`. |
| Syntax ready | The initial whole-document Lua parse has completed. Neovim's normal parse returns or calls its completion callback with an error-free root reaching the fixture's final newline; Helix has successfully constructed `Syntax`; Runyte's background worker successfully constructs the initial document syntax tree. Plain text is reported as not applicable. |
| Ready to edit | After the first document line appears, the harness sends `i` followed by one space. At the recorded starting position of `local function scan_0`, it must now see ` local function scan_0`. It waits for any synchronized-update frame to end, then records the timestamp. |

Readiness uses the normal editor binaries with no internal probes. The harness
does not wait for terminal silence or syntax completion before typing. After
the timed interval, it saves to a temporary path, verifies that the result is
exactly the original **whole file** with one leading space, and requires a
successful quit. An echoed key, status message, unchanged buffer, truncated
file, or crash cannot pass verification. The original fixture is never saved
over. Save and quit costs are outside the readiness value; `run.py` still
measures quitting an unchanged document separately.

This is demonstrated editing readiness for one insertion near the start of a
file, including the harness's screen decoding and input/output round trip. The
single whitespace edit keeps Lua valid, triggers no additional grammar, and
avoids accumulating the cost of multiple typed characters. It does not
identify the earliest instant the editor could have accepted queued
input, test every editing command, or measure physical terminal presentation.
Syntax readiness means a completed parse, not highlighting every off-screen
line, language-server readiness, or absence of later background work. The Lua
fixtures trigger no injected languages.

## Quitting before initial syntax

`early_syntax_quit.py` opens the large Lua fixture, decodes the first document
frame, and immediately sends `:q` plus Enter from its initial Normal mode.
It measures from sending that command until successful process exit, without
waiting for terminal quiet. With the optional instrumented binary, it also
reports how many initial parses completed before exit; the stock binary makes
no parser-completion claim.

```sh
benchmarks/.work/venv/bin/python benchmarks/early_syntax_quit.py --runs 10 \
  --runyte-probe benchmarks/.work/runyte-probe/target/release/runyte \
  --json benchmarks/.work/early-syntax-quit.json
```

This complements `run.py`'s settled-document quit measurement. It does not
prove the worker started before the quit command; deterministic worker tests
hold an active parse to verify shutdown never joins it.

## Instrumented file-loading and parsing measurements

The Neovim probe is loaded with `--cmd` in internal runs only. It observes the
normal parser's synchronous return or asynchronous completion callback without
requesting a parse or changing that choice. It obtains the Lua parser at
`BufReadPost`, so probe initialization and callback overhead are part of the
instrumented result.

Helix and Runyte need disposable release builds. The supplied patches add only
milestone observations; they are not changes to the distributed editors. The
Helix patch is based on `a05c151b` (25.07.1); the Runyte patch targets the asynchronous initial-syntax implementation in
this repository. The historical `8c0bcba` measurement used the earlier inline
observation site. Recheck the observation sites if either patch
needs adapting to a later source revision.

From the Runyte repository root, with a Helix checkout available:

```sh
mkdir -p benchmarks/.work/runyte-probe benchmarks/.work/helix-probe
git archive HEAD | tar -x -C benchmarks/.work/runyte-probe
git -C /path/to/helix archive a05c151b | tar -x -C benchmarks/.work/helix-probe
git apply --directory=benchmarks/.work/runyte-probe benchmarks/runyte-milestones.patch
git apply --directory=benchmarks/.work/helix-probe benchmarks/helix-milestones.patch
cp benchmarks/milestone_probe.rs benchmarks/.work/runyte-probe/src/benchmark_probe.rs
cp benchmarks/milestone_probe.rs benchmarks/.work/helix-probe/helix-view/src/benchmark_probe.rs
cargo +1.97.1 build --manifest-path benchmarks/.work/runyte-probe/Cargo.toml \
  --release --locked --features startup-timing
HELIX_DISABLE_AUTO_GRAMMAR_BUILD=1 cargo +1.97.1 build \
  --manifest-path benchmarks/.work/helix-probe/Cargo.toml --release --locked
benchmarks/.work/venv/bin/python benchmarks/startup.py --runs 10 \
  --runyte-probe benchmarks/.work/runyte-probe/target/release/runyte \
  --helix-probe benchmarks/.work/helix-probe/target/release/hx \
  --helix-runtime /path/to/installed/helix/runtime \
  --json benchmarks/.work/startup-samples.json
```

Use fresh extraction directories and a committed source revision containing the
updated probe patch. Syntax completion is observed on the worker; the optional
startup trace records when the first current tree is applied, which may follow
the first document frame. Neither enqueueing work nor a failed parse counts.
Use fresh extraction directories. The runtime must match the Helix source and
contain its Lua grammar and queries; the recorded Linux run used
`/usr/lib64/helix/runtime`. The same runtime is used for stock and instrumented
Helix. Without a probe build, internal cells say unavailable; first text is
never substituted. Missing Lua syntax events fail rather than becoming zero.

Internal events contain timestamps on the shared system wall clock, captured
before appending to a fresh temporary event file. The harness compares elapsed
wall and monotonic time and rejects a clock jump greater than 5 ms. File-loaded
event I/O and probe code add overhead before the syntax event; these are
instrumented application timings, not isolated parser microbenchmarks. Stock
and probe builds can also differ because of compiler or packaging choices.
Record their source revisions, build profiles, runtime, compiler, and hashes
with the result. Use stock-binary readiness for the README comparison.

Verification:

```sh
benchmarks/.work/venv/bin/python -m unittest discover -s benchmarks
```

# Editions and modes

```sh
cargo build --release --locked -p runyte -p runyte-desktop
TMPDIR=/tmp benchmarks/.work/venv/bin/python benchmarks/editions.py \
  --runs 10 --idle-runs 5 --json benchmarks/.work/editions.json
```

Every cell applies the readiness contract above: from before the launch until a
one-character edit is visible in a completed frame, with a later whole-file save
proving it was a real edit. Quit is timed from the final key of `:q!`, or of
`:detach` in mux, after that save.

| Column | Launch | Measured path |
| --- | --- | --- |
| `editor` | `--editor FILE` | No workspace services |
| `ide` | `--ide FILE` | Workspace services, which start after the first editable frame |
| `mux-cold` | `--mux` | Starts a new host, waits for the About pane, then `:open FILE` |
| `mux-warm` | `--mux` | Reattaches to a running host that already holds the document |

`--mux` takes a workspace rather than a file, so a cold launch includes the
command that opens the document. Each mux sample uses its own host, stopped
afterwards. Editor and ide are measured separately because ide starts Git,
plugins, the context endpoint and the session catalog; the readiness numbers
may be close, but the background work is not the same.

**Desktop display.** Windows open on an isolated `kwin_wayland --virtual
--xwayland` compositor with its own D-Bus session and X display, so nothing
appears on the person's desktop and a window cannot reach the real session bus.
It needs KWin, Xwayland, libX11 and libXdamage on Linux. The window draws
through the machine's real Vulkan driver, unlike the Xvfb and lavapipe setup of
`tests/native_window.py`. The harness sends keys with `XSendEvent` and takes
Shift from `XkbLockModifiers`. It must not use XTEST: KWin routes that through
an input-capture portal needing interactive consent, and on the headless
private bus the portal's backends abort repeatedly and leave coredumps.

**Desktop observation.** The discarded launch for each cell learns the pixels of
the edited document row before and after the edit. Later samples poll only that
row with `XGetImage` and compare the shape of the glyphs, so highlighting that
arrives after the first frame neither delays nor falsifies the match. Readback
sees presented frames, so desktop readiness includes waiting for the display's
next frame, and compositor cost is not included in CPU.

**Idle.** Windows of 16 seconds span the 15-second session observation. CPU is
the client's process tree plus any persistent host, as a percentage of one
logical CPU. The last column counts PTY reads for the terminal edition and
X Damage notifications, meaning repaints, for the desktop edition.

**Shared machines.** Each round waits until no more than `--max-busy-cores`
logical CPUs are in use across the machine, and the JSON records every wait and
whether it timed out. This holds rounds back during builds; it does not make a
loaded machine equivalent to an idle one, so prefer running when nothing else
is scheduled.

**Failed detaches.** A mux window that does not exit within three seconds of
`:detach` is recorded as `detach_failed` and listed in the quit column instead
of being dropped. That sample's readiness remains valid, because its save was
already verified.

# Startup, quit and idle

## Running

```sh
benchmarks/run.py                  # every editor found, all fixtures
benchmarks/run.py --only runyte    # Runyte alone; no external editors needed
benchmarks/run.py --runs 20        # startup/quit samples; default 10
benchmarks/run.py --idle-runs 7    # independent idle windows; default 5
benchmarks/run.py --no-idle        # skip the idle window
benchmarks/run.py --fixtures long.txt,long.lua
```

Output is Markdown shaped for the results document. Python 3.9 or newer, Linux or
macOS; the idle measurement reads `/proc` and is Linux-only.

Runyte is taken from `target/release/runyte` when that exists and from `PATH`
otherwise. Build it first — a debug binary is not a meaningful measurement:

```sh
cargo build --release
```

Missing editors are skipped with a note rather than failing the run, so
`benchmarks/run.py` is useful on a machine that has none of the others.

## What is measured

**First document content emitted.** Time starts immediately before the
pseudo-terminal fork. The harness records when a stable token from the first
fixture line is emitted in the raw terminal stream. It detects that token across
operating-system read boundaries, so terminal capability exchanges, terminal
setup, and loading presentations cannot be mistaken for document content.
A sample counts only if the process subsequently reaches the quiet guard; an
editor that emits the marker and then exits or crashes is reported as incomplete
rather than as a fast startup.

This metric is deliberately named for exactly what the harness observes. It
does not decode the terminal stream or prove that the rest of the screen has
been presented, test whether the editor accepts input, inspect editor internals,
or wait for work that produces no terminal output. For Runyte, the product's
startup ordering permits document text to appear before its initial syntax
parse finishes; syntax completion is measured separately.

**First terminal byte, diagnostic only.** The harness retains the time of the
first byte for diagnosing changes within one editor, but prints it outside the
comparative startup table. Depending on the editor that byte may be an invisible
capability query, terminal setup, a loading presentation, or document drawing.
Those events are not equivalent, so first-byte figures must not be used to rank
editors or described as time to a usable frame. Separately, Runyte's startup
ordering draws a stable, document-free `Opening workspace…` presentation before
it emits document content; the first-byte diagnostic does not identify which
write begins that presentation.

After document content appears, the harness waits until every subsequent output
byte has been followed by 250 ms of quiet before sending the quit command. This
settlement guard is not reported as startup performance: delayed cursor and
capability redraws make it an unreliable proxy for the first document frame.

**Quit time.** After terminal output settles, the harness sends
<kbd>Escape</kbd> <kbd>:</kbd> <kbd>q</kbd> <kbd>!</kbd> <kbd>Enter</kbd> and
records the time from the final keystroke until the editor process exits. The
artificial pauses used to make the sequence behave like real keyboard input are
excluded. Each editor therefore receives the same request to abandon the same
unchanged document; no editor-specific save, plugin, or persistence workflow is
included. Quit medians come from the same samples as startup. A row is reported
as `no measured exit` unless every sample accepts the full command, terminates
before the deadline, exits successfully, and follows settled terminal output,
rather than taking a median of a successful subset or treating a crash as a
fast quit.

**Idle cost.** With a document open and no input, CPU is sampled from `/proc`
over ten seconds, counting the editor and every process it spawned, alongside
the number of times it wrote to the screen. The report gives the median and
range from five independent windows, each using a fresh editor process, so an
intermittent nonzero sample remains visible even when the median is zero. A
fully event-driven editor reports zero for both. `--idle-runs` changes the
sample count and accepts three or more; the report is marked incomplete instead
of taking a median from a subset if any editor exits before its whole window
finishes. Linux process accounting includes both descendants still live at a
sample boundary and the cumulative ticks of children reaped within the window,
so short-lived helpers do not disappear between samples.

CPU sampling is unavailable where `/proc` is absent, including macOS, and is
reported that way rather than as a fabricated zero. Screen writes remain
portable and are still aggregated there.

The idle document is opened inside a Git repository, because that is where an
editor is normally opened and because repository polling is a plausible source
of idle work that would otherwise go unmeasured.

## Fixtures

Generated from a fixed seed into `.work/fixtures/` on first run, and ignored by
Git. They are generated rather than copied from the repository so that a result
does not change when Runyte's own source does. Deleting `.work/` is safe; the
next run rebuilds everything in it.

The matrix is one document at four sizes, written twice. Every editor measured
here has the same single tree-sitter Lua grammar enabled for `.lua`, and no
editor claims a language for `.txt`. The startup metric does not wait for that
parse to complete. Readiness also does not establish equal background work:
large-file handling remains at each editor's defaults.

| Size | Lines | On disk |
| --- | ---: | ---: |
| short | 500 | 17 kB |
| medium | 5,000 | 171 kB |
| long | 50,000 | 1.7 MB |
| huge | 500,000 | 17.5 MB |

| Fixture | Varies |
| --- | --- |
| `short.txt` | First content from a small document with no language assigned. |
| `medium.txt` | The same event from a realistic working file. |
| `long.txt` | The same event from a large file. |
| `huge.txt` | The same event from a 500,000-line file. |
| `short.lua` | First content from the byte-identical small file with Lua assigned. |
| `medium.lua` | The same language-assigned event from a realistic working file. |
| `long.lua` | The same event where editors' choices about drawing before or after a large parse are visible. |
| `huge.lua` | The same event with Lua assigned to the 500,000-line file. |

**The `.txt` and `.lua` files of a size are byte-identical.** Only the extension
differs. The difference between their first-content timestamps therefore shows
how assigning a language affects that output event. It is not the complete
language or parser cost: an editor may emit document text and finish parsing or
highlighting later. The `.txt` file is Lua source that no editor recognises as
such, which makes it a control rather than a second document.

Reading the two axes:

- Across a pair, the difference shows how language assignment affects time to
  the shared output event. It says nothing about later silent work.
- Down a column, the same output event at ten, a hundred, and a thousand times
  the size shows how document size affects time to that event.

The Lua fixture contains no comments, long strings, or calls recognized by any
editor's Lua injection query. All three editors therefore use the Lua grammar
alone. That keeps the setup controlled, but does not imply that parsing has
finished when the marker is emitted.

Rust, Markdown and JSON fixtures were measured previously and have been removed.
Neovim bundles parsers for a fixed short list that does not include Rust, so its
`.rs` figures were regular-expression highlighting of one screen against two
editors parsing the whole document. Markdown is two grammars driven through
injections rather than one, so it reported how the editors compare on Markdown
specifically rather than on source. Both are kept in
[`context/reference/startup-performance.md`](../context/reference/startup-performance.md)
as history and neither is measured now.

## Reading the results

**The startup rows compare one shared output event, not equal completed work.**
Each editor receives the same bytes and the harness timestamps the same token,
but an editor can emit that token before or after parsing, highlighting, or
becoming interactive. The supported cross-editor claim is therefore only that
one editor emitted the shared document content earlier than another. It is not
evidence that the editor was ready, finished more work, or is globally faster.

The fixture configuration is still controlled and recorded:

- The `.lua` rows — Neovim, Helix and Runyte all ship and enable a Lua parser,
  and the fixture triggers no editor's injection queries.
- The `.txt` rows — no editor claims a language.

To check what an editor is actually doing, open the fixture and ask it. For
Neovim:

```sh
nvim --headless FIXTURE \
  -c 'lua local b=vim.api.nvim_get_current_buf()
      print(vim.treesitter.highlighter.active[b] ~= nil, vim.bo.syntax)' -c q
```

`true` with an empty `syntax` is a tree-sitter parse; `false` with a syntax name
is the regular-expression fallback.

**Comparisons of one editor against its own earlier numbers use the same event**
as long as the fixtures, harness, and machine are unchanged. Ordinary run
variation still applies; a small difference is not automatically a code
improvement.

Absolute values are machine-specific. Record the machine alongside any result
set that will be compared against another.

## Harness notes

Two properties of the environment are part of the measurement rather than
incidental to it, and both produced wrong numbers before they were handled.

**Capability queries are answered.** Every editor here emits some combination of
DA1, DA2, the kitty keyboard query, DECRQM mode queries, DSR and OSC colour
requests around its first draw, and at least one will not draw at all until it
gets a reply. The harness replies as a modern xterm would, including during
teardown — an unanswered query at exit reads as a slow quit.

**Keystrokes are staggered.** Writing `ESC : q ! CR` as one block is parsed by
crossterm-based editors as Alt-`:`, because the escape and the byte after it
arrive in the same read. The harness sends the escape alone and pauses, which is
what a keyboard looks like. Quit time begins at the final carriage return, after
this stagger.

Editors run with isolated `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`,
`XDG_DATA_HOME`, and `HOME` directories under `.work/`, so no personal
configuration, plugins, cache, or state can enter the measurement. The shared
setup writes a Runyte configuration with `lsp.enable: false`, so readiness,
internal milestones, quit, and idle runs require no workspace permission
answer and start no language servers. Syntax highlighting remains enabled.
Version probes use the same environment and run from the fixture directory,
keeping any diagnostic file out of the repository root. Neovim additionally runs with
`-n -i NONE` so swap and shada are explicitly outside the startup and quit
measurements. Packaged editor runtimes and grammars remain available; a result
set must still confirm parser availability as described above.

# Fuzzy matching against fzf

`benchmarks/fuzzy.py` is a second, independent harness. It measures what
Runyte's picker ranking costs and whether it puts the same candidates at the
top of the list as fzf does, on the same candidates.

```sh
cargo build --release --example fuzzy_filter
benchmarks/fuzzy.py                    # every size and query
benchmarks/fuzzy.py --sizes medium     # one corpus size
benchmarks/fuzzy.py --runs 15          # more timing samples; default 7
benchmarks/fuzzy.py --no-fzf           # Runyte alone
```

Results are recorded in
[`context/reference/fuzzy-matching.md`](../context/reference/fuzzy-matching.md).

## How the two sides are made comparable

fzf is an interactive program, but `fzf --filter=QUERY` is not: it reads
candidates on standard input and writes its matches to standard output, best
first. `examples/fuzzy_filter.rs` presents `FuzzyMatcher` behind the same
command line, ordering its results the way `file_match_order` orders the
picker's. Both programs are then handed byte-identical bytes on standard input,
and the comparison is between two complete filters rather than between two
functions chosen because they looked alike.

The example is benchmark scaffolding. Nothing in the editor uses it, and it is
excluded from the published crate.

## What the timing columns are

**runyte** and **fzf** are whole processes: start, read the corpus, filter,
write the answer, exit. Nothing is subtracted. A derived "matching only" figure
for fzf would have to be invented rather than measured, and one taken by
differencing against an empty-query run would also difference away the cost of
writing a different number of result lines.

**runyte rank only** is ranking alone, timed inside the process across
`--repeat` passes and reported as their median. It excludes process start,
reading standard input and writing the answer. This isolates scoring and
sorting on candidates already in memory. It is not the editor's query-to-results
latency: the example ranks sequentially, while the editor's `rank_entries` can
divide scoring across available cores above 2,048 candidates. The editor sorts
the merged results on one thread and also coordinates discovery, query updates,
and presentation.

Reading the two together also says what is not being measured. Where the
whole-process figures are close but the rank-only figure is much smaller, most
of both numbers is input handling, and the standard-input path being compared
there is the example's, not the editor's.

**fzf, one thread** is the same fzf run under `GOMAXPROCS=1`. fzf matches on
available cores; the Runyte benchmark filter scores and sorts on one thread.
This column controls matching parallelism; it does not isolate algorithm cost
from process startup, input/output, sorting, or differences in matching
semantics. The editor's parallel scoring is not exercised by this benchmark.

`FZF_DEFAULT_OPTS`, `FZF_DEFAULT_OPTS_FILE` and `FZF_DEFAULT_COMMAND` are
removed from the environment. Any of them can change fzf's scheme, tiebreak or
matching algorithm, which would make a recorded result impossible to reproduce
anywhere else. fzf otherwise runs with `--scheme=path`, because the corpus is
paths; `--scheme default` is available through `--scheme`.

## What the agreement table is

Three questions that fail separately:

- **match set** — whether the two programs consider the same candidates to
  match at all, ignoring order. This is a property of the filter.
- **top N shared** — how many of one program's first N results appear anywhere
  in the other's first N. This is a property of the ranking, and it is what
  decides whether a person sees the file they wanted without scrolling.
- **same first** — whether the same candidate is first. This is what someone
  who types and presses <kbd>Enter</kbd> without looking gets.

Where the first results differ, the top five from each side are printed, so a
disagreement can be read rather than only counted.

The empty query is measured for timing but left out of the agreement table.
Neither program ranks it — fzf echoes its input order and Runyte's picker sorts
by path — so comparing those two orders would report a ranking disagreement
where no ranking happened.

## Corpus

Generated by `corpus.py` from a fixed seed into `.work/fuzzy/`, and ignored by
Git, for the same reason the startup fixtures are: a benchmark whose input is
Runyte's own tree reports a different number every time that tree changes.

| Size | Candidates |
| --- | ---: |
| small | 1,000 |
| medium | 10,000 |
| large | 100,000 |

The paths are shaped like a source repository rather than drawn from random
strings, since both matchers here are tuned for paths. Segments come from a
small vocabulary, so names repeat across directories and a short query has many
plausible answers to choose between — which is the case a ranking disagreement
shows up in.

**Directories are candidates, not just the files under them**, because that is
what the picker ranks: typing a folder name and being offered the folder is the
ordinary way to reach what is inside it. They are spelled without a trailing
separator, which is how `path_text` spells them for the matcher; the slash in
the picker is added when the row is drawn. Leaving them out once produced a
recorded result claiming Runyte ranked `src` badly, when the editor puts the
`src` directory first.

Directories are grown as a tree rather than drawn per file, so that roughly ten
files share each one, as they do in Runyte's own tree. A generator that gave
every file a fresh chain would both invert that ratio and leave no directory
query able to match more than a file or two.

A synthetic corpus is a controlled input, not a claim about any real tree. A
disagreement seen here is worth confirming against a real checkout, which
`git ls-files` will pipe into either program directly.

## Query shapes

Each row isolates a different part of a score: the empty query as a floor, one
character as the widest possible match set, a directory segment, a scattered
acronym, a query spanning a word separator, a whole basename, a path with the
separator typed, two whitespace-separated terms, and a query nothing matches.

No query uses `^`, `$`, `!`, `'` or `|`. Those are fzf's extended-search
operators and Runyte has no equivalent, so such a query would compare fzf's
syntax against Runyte reading the character literally — not a disagreement
about fuzzy matching.

# Related

`tests/performance.rs` holds in-process budgets for large-document operations.
Those are assertions that fail in CI; the harnesses here are measurements that
are run deliberately and whose results are recorded by hand.

# Plugin comparison

`plugins.py` compares retained release binaries with plugins disabled and with
quiescent plugins, then exercises the application workloads through actual
native input and the public extension API:

```sh
python3 benchmarks/plugins.py --before /path/to/retained/base/runyte \
  --applications --json /tmp/plugin-comparison.json
```

Build both binaries and finish tests before measuring. `--after` selects the
current binary. Enabled workloads now require stable `runyte-1` and a host in
`>=0.3.0, <0.7.0`; during the pre-release cutover, use the explicitly versioned
candidate described in [plugin conformance](../docs/plugins/conformance.md).
Historical result files retain the protocol labels and measurements they recorded. The harness requires at least ten startup samples and three
independent idle windows of at least ten seconds. Representative startup fixtures
are `short.txt`, `medium.lua` and `long.lua`; workload windows use `medium.lua`.
Linux `/proc` supplies CPU accounting, including live descendants and cumulative
reaped-child CPU. This harness requires Linux with `pidfd_open` and Python
`signal.pidfd_send_signal`: cleanup pins the measured host and descendants,
verifies their exit and can stop those exact identities if normal shutdown fails.
Python and `pyte` come from the environment running the harness.
All generated documents, configuration, runtime state and host inventory live in
isolated temporary directories; only the requested JSON artifact is retained.

First document output, demonstrated editing, accepted registration and a usable
native application view are distinct observations. Terminal matching reads decoded
cells and waits for synchronized frames to finish. Palette commands are submitted
only after their exact query is visible. A settled screen alone never establishes
workload readiness. The artifact retains raw samples, binary hashes, medians,
ranges and p95; a failed setup or incomplete window fails the run and preserves
its failure instead of reporting a zero-cost sample.
`screen_bytes` counts observed output bytes; `pty_read_chunks` counts harness
reads, not editor write syscalls. Zero bytes still proves a silent observation
window. Uppercase samples additionally execute a tiny transformation probe, undo
it and restore the measured document to prove that the shipped example is live.

With `--applications`, the checked-in `plugin_workload.py` provides a visible view,
a canonical 4 MiB model with 10,000 stable rows, a finite job while detached,
a noisy host-managed helper and descendant, and repeated maximum-size model
publication. Workload checkpoints prove host admission and progress. Idle windows
begin after 2.5 seconds of settlement; screen output during an active publication
workload is measured separately from the zero-write quiescent target. Detached
windows have no frontend, so their screen-write value is unavailable rather than
zero.

Input latency measures one exact document edit through its completed terminal
frame while the helper or model publisher is active. The full saved document is
then compared with the original plus the measured insertions. A quiet second
plugin is also invoked beside the busy owner. Untimed deterministic spacing
spans multiple publication cycles; bounded acknowledgement/output histories must
prove progress inside the measured input phase. A detached job is checked again
through the same host after the timed window, so a crashed worker cannot pass as
quiet work. These are measurements on the
recorded machine, including harness decoding, not portable absolute CI limits
or physical display/audio timings. The target is below 16 ms p95, with any
miss requiring investigation before the application plan's release gate closes.

## Context access

Builds and tests must finish before this serial measurement begins:

```sh
cargo build --release --locked
python3 benchmarks/context_access.py --runs 3 --window 10 --latency-count 40 \
  --json /tmp/context-access.json
```

The Python interpreter needs `benchmarks/requirements.txt`. CPU measurement
currently requires Linux `/proc`. Pure fixture and isolation checks run with:

```sh
python3 -m unittest discover -s benchmarks -p test_context_access.py
```

Each sample owns a short temporary workspace and all configuration, cache,
runtime, home, and context-storage paths. Enabled samples seed a private bridge
identity and an exact canonical-root read grant using the documented storage
encoding; they never change a person's grants. Disabled samples assert that
context storage was not created. No sample grants buffer edits or terminal
proposals. The noisy program is a fixed `/bin/sh` command, never a generated
executable. Native editor shutdown and exact process identity checks clean up
its terminal child.

The three cases rotate order across rounds. All successful samples, including
slow ones, are retained. `demonstrated_startup_ms` runs from the PTY fork through
one leading space appearing in the document's completed synchronized frame;
the complete saved file must match afterward. `first_document_ms` is a separate
presentation observation, not syntax readiness. The fixed short Lua fixture
matches the other startup harnesses. These are warm-cache launches.

After a 2.5-second settling period, each case measures at least ten seconds.
`editor_cpu_percent` counts Runyte itself; `tree_cpu_percent` additionally counts
its PTY child and descendants. Python reader and harness CPU are excluded.
`screen_bytes` and `pty_read_chunks` measure TUI output, not system-call counts.
The noisy case keeps its terminal running while the editor document is visible;
two separately authenticated readers each request bounded terminal tails about
20 times per second. Read counts and changing revisions prove progress during
both the exact observation window and exact native input phase; successful-read
timestamps and revisions are retained for each phase, excluding warm-up and
saved-file verification. Negative CPU deltas invalidate a sample. This is a controlled
load, not a maximum-throughput claim.

Every case measures 40 individual insertions by default, with deterministic
60–81 ms spacing outside the timed intervals. Each latency ends only when the
exact edited marker appears in a completed synchronized frame. A final saved
file must equal the complete original plus all insertions. The JSON retains
all timings, output totals, read-progress counts, geometry, and binary hash;
it contains no credentials, fixture paths, or terminal contents. An incomplete
sample makes the command fail and leaves `complete: false` in its output.

## Configuration export and large keymaps

```sh
cargo bench --bench config_export
```

This in-process release benchmark measures configuration loading, compilation
of both fast-pane-key variants, and validated export at 0, 1, 1,400, and
65,536 explicit assignments. Each result is the median of three samples after
a warm-up. Compilation retains both variants together, as startup does. A
final case measures rejection of 65,536 mutually conflicting assignments.
All exported files live in a temporary directory removed after the sample.

The default-only case has no active `keys` section and skips configured
compilation. Export includes serialization, prospective validation, and file
replacement; load does not include keymap compilation. These component timings
are not end-to-end editor readiness measurements. Stop other builds before
collecting comparison-quality results.

## Embedded preset initialization

Build the cold-process phase probe with:

```sh
cargo build --release --locked --features startup-timing --example preset_startup
./target/release/examples/preset_startup
```

Each invocation initializes the default semantic keymap once and prints JSON
nanoseconds for typed YAML parsing, program/metadata construction, the existing
lookup-index build, and total initialization. Run a fresh process per sample;
discard one warm-up and report the median and range of ten further invocations.
The isolated preset cost is `yaml_ns + program_ns`; index construction predates
the YAML migration. Phase clocks exist only with `startup-timing` enabled.
Use an ordinary release binary with `startup.py` to measure editing readiness;
do not compare this phase probe's total directly with PTY readiness.

The serial CI performance job enables `startup-timing` and runs
`embedded_preset_construction_stays_bounded`. Five fresh child processes report
parse + program time; their median must stay within a generous 15 ms ceiling.
This is a regression guard, separate from decision 39's readiness comparison.

## Configured keymap reload

`cargo run --features startup-timing --example config_reload` emits JSON lines
for an empty key configuration, the stock graph without default text keys
(`keys.preset: null` with only the way out of each mode it requires), and the
native preview fixture's four pane keys. Each fresh process measures preset
initialization, direct configured compilation, first and repeated application
construction, a real semantic `:config-reload` after adding F6 to a running preview configuration,
and a second unchanged reload. The repeated application construction measures
the in-process memo hit; direct compilation always bypasses the memo. The empty
case keeps its empty key configuration. Compilation, repeated construction and reload
also report the time spent in mode-flow validation; subtract it from the total
to inspect the remaining work. The fixture owns temporary configuration and
isolated startup storage. This measures synchronous editor work, not frontend
repaint latency. Use the same build profile and alternate baseline/current
processes after a discarded warm-up for comparisons.

The ignored `configured_reload_stays_responsive` test in `tests/performance.rs`
guards both changed-binding and unchanged reloads in release builds.

To measure cross-process verification explicitly, pass `--verified-cache DIR`
to the compiled `config_reload` example, using a fixture-owned temporary
directory. This also includes the Vim acceptance fixture with defaults on and
off, and the shipped `keys.preset: vim` (`vim-preset`). Run once with an
absent directory for a miss and again with the same directory for a hit; each
invocation is a fresh process. `--verification-baseline` runs the same expanded
case set without any store injection for miss-overhead comparisons.
`app_flow_ns` distinguishes skipped flow work
from the in-process memo. Direct compilation still verifies on every invocation.
The ordinary invocation does not read or write any verification store. Delete
only the fixture's marker between alternating cold/warm pairs. Record the build
profile, target, machine load, and all samples; these synchronous construction
measurements do not replace frontend readiness measurements.

`verified_keymaps.py --binary PATH --profile debug --runs 10 --json OUTPUT`
automates a discarded warm-up and ten fresh-process baseline/miss/hit rounds,
alternating whether the baseline precedes or follows each miss/hit pair. It
retains raw samples, machine load and the binary hash. Use the same command
with the release example and `--profile release`. All marker storage is owned
by a temporary directory removed after the run.

`verified_keymap_readiness.py --baseline BASE --candidate NEW --profile release
--runs 10 --json OUTPUT` uses ordinary CLI binaries and the existing decoded-PTY
edit-and-save contract to compare startup readiness for Vim with defaults on and
off. It alternates baseline/miss/hit rounds, verifies that a hit never rewrites
the marker, and isolates all configuration, cache and account selectors. Its
baseline is the pre-cache `3125a4fc` build; compile both binaries in the same
profile. Run after compilation and other CPU-heavy work finishes. This harness
requires the same `pyte` environment as `startup.py`. `--cases vim-preset`
adds the shipped Vim-style preset; that case has no older binary to compare
with, so its baseline is the candidate binary with the default Runyte keys,
and its miss and hit columns show the preset's own cold and warm cost.
