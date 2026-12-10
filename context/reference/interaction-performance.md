# Settled interaction performance

## 2026-12-08 — Attached typing and terminal refreshes

Tracking: [#111](https://github.com/runyte/runyte/issues/111) and
[#114](https://github.com/runyte/runyte/issues/114). The
[raw artifact](../../benchmarks/results/interaction-2026-12-08.json) holds every
sample, per-pass summaries, the stage trace and binary hashes. The machine is
the one below, now on Linux 7.3.6-arch1-2, on mains power with the `powersave`
governor and 41–54 °C before each measured pass. "Before" is `7293e591`; "after"
adds the change described here. Nothing was built or tested during a pass, though
desktop applications stayed open; other processes used a median of 0.07 cores,
and at most 0.5, just before a timed case. No successful sample is excluded.

### Spread between identical passes

A pass is one fresh process. Attached PTY medians of identical passes range from
5.07 to 7.32 ms (standard deviation 0.63 ms), standalone ones from 4.28 to
5.05 ms (0.26 ms). The processor has four faster and six compact cores;
restricting the editor and its host to the faster four lowers the attached
deviation to about 0.1 ms, so most of the spread is probably where the scheduler
puts the processes. Four long passes per build therefore could not separate
them. The comparisons below use many short passes, alternating between builds.
A ± is 1.96 standard errors of the difference between the means of pass medians,
which is too narrow where there are only a few passes.

### The attached gap

Before, six alternating passes of 40 pairs gave these pooled figures:

| Endpoint | Action | Standalone median / p95 | Attached median / p95 | Median gap |
| --- | --- | ---: | ---: | ---: |
| PTY | insert | 4.75 / 5.62 | 6.06 / 7.62 | 1.31 |
| PTY | delete | 4.85 / 6.00 | 6.22 / 7.73 | 1.37 |
| native | insert | 5.46 / 6.83 | 6.53 / 7.86 | 1.07 |
| native | delete | 5.53 / 6.71 | 6.67 / 7.84 | 1.14 |

Every keystroke sent a complete frame: 31,682 bytes beside a text pane, and
236,600 beside a terminal, whose cells are sent one by one. A separate
instrumented build traced each stage of a key, two passes per column, in median
microseconds. "Rows" is the same build sending only what changed, in 1,412 bytes
(the fixture returns to the saved text at every other key, so each one also
sends the title's unsaved marker):

| Stage | Frame, text | Rows, text | Frame, terminal | Rows, terminal |
| --- | ---: | ---: | ---: | ---: |
| Client encodes and sends the key | 71–75 | 52–69 | 71–74 | 69–72 |
| Host wakes and decodes it | 118–127 | 78–101 | 95–128 | 103–118 |
| Host loop wakes | 80–89 | 56–66 | 77–102 | 65–88 |
| Convert to wire values | 15–16 | 15–16 | 38–39 | 36–38 |
| Compare with the last frame, or clone | 18–20 | 17 | 27 | 341–394 |
| Queue it and wake the connection task | 81–84 | 36–37 | 71–128 | 40–61 |
| Encode JSON | 182–198 | 27–30 | 995–1,004 | 33–38 |
| Write to the socket | 35–37 | 11–14 | 254–342 | 17–23 |
| Client wakes and reads the rest | 104–106 | 36–40 | 23–26 | 47–66 |
| Decode JSON | 557–564 | 68–69 | 1,739–2,015 | 78–82 |
| Clone for later deltas | 27–28 | 27–28 | 28–36 | 45–48 |
| Client loop wakes | 77–86 | 42–49 | 74–120 | 81–112 |
| Convert to core values | 73–78 | 49–60 | 96–115 | 101–110 |

Encoding and decoding JSON is about half of the sum of these stages beside text,
and about three quarters beside a terminal. Cloning, conversion and coalescing
are small. The wake-ups together cost a few hundred microseconds, of which
sending less removes only part. Comparing an unchanged terminal's cells is the
cost of the smaller message.

Three stages happen in standalone mode too: dispatch (about 250), preparing the
frame (about 570) and drawing in the client. Drawing beside text took 638–648
with complete frames and 327–448 with rows; beside a terminal, 890–932 and
876–983. Nothing in the change accounts for the drop beside text, so the trace
must not be used as a measure of the gain.

### Change

`EditorDamage`, which already carried cursor movement, now also carries an edit;
see private protocol version 105 in
[process boundaries](process-boundaries.md). Its comparison of two panes is now
exhaustive: it had not looked at a pane's preview, compact style or separator,
which only the revision check had kept from mattering while typing. A key that
repaints most rows, scrolls or changes mode still sends a complete frame. So do
typing while a document preview is open, an edit that arrives with new terminal
output, and a change in the window's own shortcuts or in whether character keys
bypass them, as when a command waits for a character. The exact base,
coalescing, bounds and idle wake-ups are unchanged.

Review after the measurements added two things that do not change what a key
sends: a client ignores an update older than the frame it shows, and the rest of
the frame is compared exhaustively too.

Milliseconds, pooled median / p95. Standalone typing does not use this code and
is the control:

| Endpoint | Mode, companion | Passes each | Insert before → after | Delete before → after | Difference in medians, insert / delete |
| --- | --- | ---: | ---: | ---: | ---: |
| native | attached, terminal | 8 | 8.29 / 11.00 → 6.16 / 8.29 | 8.44 / 9.86 → 6.17 / 7.61 | −2.25 ± 0.37 / −2.25 ± 0.40 |
| native | attached, text | 8 | 6.58 / 7.73 → 5.59 / 7.12 | 6.65 / 8.14 → 5.95 / 7.76 | −0.90 ± 0.60 / −0.73 ± 0.46 |
| native | standalone, text | 3 | 5.14 / 6.73 → 5.10 / 6.24 | 5.39 / 6.54 → 5.45 / 6.48 | −0.07 ± 0.65 / −0.12 ± 0.70 |
| PTY | attached, terminal | 6 | 8.61 / 11.04 → 6.28 / 7.41 | 8.77 / 10.98 → 6.21 / 7.66 | −2.87 ± 1.11 / −2.89 ± 1.03 |
| PTY | attached, text | 20 | 5.95 / 7.72 → 5.24 / 6.98 | 5.99 / 7.86 → 5.28 / 6.89 | −0.94 ± 0.34 / −0.73 ± 0.34 |
| PTY | standalone, text | 8 | 4.82 / 5.66 → 4.90 / 5.82 | 4.84 / 5.77 → 5.04 / 5.86 | +0.13 ± 0.15 / +0.20 ± 0.23 |
| PTY | standalone, terminal | 2 | 4.50 / 5.30 → 4.96 / 5.74 | 4.63 / 6.45 → 5.01 / 6.65 | +0.39 ± 0.29 / +0.36 ± 0.08 |
| PTY, faster cores | attached, text | 8 | 5.12 / 5.83 → 4.53 / 5.26 | 5.20 / 6.66 → 4.74 / 5.56 | −0.60 ± 0.10 / −0.47 ± 0.10 |
| PTY, faster cores | standalone, text | 8 | 4.00 / 4.77 → 4.09 / 4.73 | 4.07 / 5.27 → 4.04 / 4.82 | +0.05 ± 0.14 / −0.05 ± 0.16 |
| PTY, faster cores | attached, completion list | 6 | 5.63 / 6.36 → 5.19 / 5.65 | 5.54 / 6.45 → 5.05 / 5.63 | −0.46 ± 0.16 / −0.46 ± 0.24 |

The standalone control beside a terminal rose by almost 0.4 ms in code the
change does not touch. It has two passes per build, too few for its ± to mean
much, and the control on the faster cores did not move. A difference of that
size without the restriction is therefore not a result. That includes the
completion list's −0.45 ± 0.43 / −0.33 ± 0.45 ms in twelve such passes.

Beside a PDF, attached medians were 6.14 → 6.10 (insert) and 5.93 → 6.27
(delete) in one pass each, which shows nothing either way. In the topology runs
below, PDF and text medians are alike, so the PDF gain is kept. The remaining
attached gap beside text, between pooled medians at one endpoint, is 0.2–0.7 ms.

### Terminal refreshes

Pane-row scenes were compared with `--full-width-text-rows` in the "after"
binary: four passes each, alternating, 30 pairs per case.

| Standalone + terminal | Pane rows, pooled | Full-width rows, pooled | Pane rows, p95 per pass | Full-width rows, p95 per pass |
| --- | ---: | ---: | ---: | ---: |
| Insert median / p95 | 4.92 / 6.62 | 5.44 / 6.78 | 6.17, 6.52, 16.42, 7.02 | 7.47, 12.10, 6.78, 7.06 |
| Delete median / p95 | 5.19 / 6.44 | 5.47 / 6.54 | 5.89, 6.44, 6.74, 13.99 | 6.63, 6.59, 6.39, 6.54 |

No difference shows beyond the spread, so scene topology is not the cause. (A PDF
pane draws the same way with and without the option, and its standalone medians
still differed by 0.37 ms between the two sets.) A terminal does add a
tail, with either: 20 of its 960 keys took more than 9 ms, up to 22.9 ms, and
none of the 1,920 beside text or a PDF did. Triggering the refresh a known time
before the key (`--refresh-before`, three passes of each topology) shows why.
Both topologies agree within 0.7 ms at every offset; these are the pane-row
medians:

| Refresh before the key, ms | none | 0 | 4 | 8 | 12 | 16 | 20–40 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Standalone | 5.55 | 5.51 | 17.13 | 12.80 | 8.45 | 4.14 | 2.81–3.10 |
| Attached | 6.29 | 22.15 | 19.02 | 15.11 | 11.36 | 7.30 | 3.64–3.88 |

At 0 the refresh and the key race, so the median says little. Standalone, 15 of
18 keys took 3.8–6.2 ms and three took 19.8–20.5; attached, five took 5.2–6.1 ms
and 13 took 18.4–24.2.

A key that arrives within one 60 Hz interval of a drawn refresh waits for the
rest of it: the vendored GPUI draws at most one frame per refresh interval
(`schedule_frame` in `vendor/gpui/src/platform/linux/x11/client.rs`). At one
refresh a second, 1–2% of randomly timed keys meet that wait, close to the share
over 9 ms. It explains the keys of 9–23 ms measured here. It predates pane-row
scenes (`cd6f2fdd`) and keeps drawing and wake-ups bounded. Nothing was changed:
drawing sooner would mean two frames within one refresh interval, to save at
most one interval for about one key in fifty.

It does not explain the difference in p95 reported in November. In
[those samples](../../benchmarks/results/pane-rows-2026-11-10.json), standalone
beside a terminal, the pane-row build, which was slower, has no key over 9 ms;
the one clear collision, 15.8 ms, is in the other. A pass's p95 is the second
slowest of 30 keys, and there were two passes per build. The pane-row build's
differ from each other about as much as the builds do: 7.58 and 5.45 ms for
insertion and 6.60 and 4.47 for deletion, against 4.77–4.80 and 5.12–5.29 in the
other. So it looks like spread between passes. It did not reappear above,
although that compares topologies in one binary, not the two builds, and cannot
exclude a small effect.

The offsets also show that a key shortly after a refresh is about 2.5 ms faster
than one after 200 ms of idleness. The likely reason is processor wake-up and
frequency, which would be part of every settled figure here.

### Benchmark shutdown failures

The failures of 11 November were probably the detach race of
[#108](https://github.com/runyte/runyte/issues/108). Both binaries were built
from a branch without its fix (`656e1de4`, merged the day before), and the
symptom is the same: the window stays open on its error page, so the fixture
sees no exit. Four of 31 attached cases failed then. With the fix, none of this
run's 98 attached native cases did, 24 of which were only for this check, so the
harness is unchanged. The old source was not rebuilt to confirm the cause.

### Limits

XSendEvent to XGetImage on an isolated KWin/Xwayland display, and decoded PTY
cells including Python decoding; neither is physical scanout, and the two must
not be subtracted. Plain text, LSP disabled, 120×40. Native Wayland, macOS and
Windows were not measured.

The 0.4.5 release was also compared with "before" in standalone typing beside
text; a negative figure means 0.4.5 was faster, insert / delete. At the PTY the
difference was −0.74 ± 0.41 / −0.63 ± 0.36 ms in four passes each, and
+0.06 ± 0.20 / −0.22 ± 0.15 ms with both on the faster cores, in six. Natively,
in three, it was 0.00 ± 0.45 / +0.27 ± 0.54 ms. Deletion at the PTY excludes zero
both times, so it may have slowed by about 0.2 ms since; the other figures do not
agree. The release comes from a different build environment, and neither a
regression nor its absence is established.
Native figures are higher than November's for both, which points to the machine
rather than the editor.

## 2026-11-11 — Component fixes and validation

Tracking: [transport and copies #111](https://github.com/runyte/runyte/issues/111),
[scene replay #112](https://github.com/runyte/runyte/issues/112),
[row preparation #113](https://github.com/runyte/runyte/issues/113), and
[terminal typing tails #114](https://github.com/runyte/runyte/issues/114).
The [component artifact](../../benchmarks/results/interaction-followup-2026-11-11.json)
retains samples, quiet checks, stage traces and provenance. These are component
measurements. The production comparison below supplies the later end-to-end results.

The terminal-damage shell comparison unnecessarily cloned both panes before
discarding their terminal fields. An exhaustive borrowed comparison preserves
fallback and title handling. In a same-binary release comparison, median shell
cost fell from 44.932 to 0.419 microseconds for one 120×40 terminal, and from
487.487 to 0.599 microseconds for four 240×80 terminals. Dimensions are per
terminal; each fixture also contains an unchanged document sibling. Ordinary
document typing rejects this delta path earlier. Its synthetic response clone
cost was only 3.939–8.357 microseconds, so transport ownership is unchanged.

Recorded GPUI primitives already passed clipping and retain their bounds and
masks. Replaying them inside an active layer can reuse that layer's order without
repeating the intersection. The experimental implementation passed semantic
comparisons and reduced clear-plus-replay time for 4,800 synthetic glyphs from
119.339/126.380/138.750 to 72.286/80.320/94.154 microseconds for 1/2/4 partitions
per row. The production implementation shares primitive insertion code; its
post-refactor clear-plus-replay medians are 153.230 → 100.297,
114.789 → 78.688, and 128.544 → 95.021 microseconds for 1/2/4 partitions
(26–35% less CPU time). These within-case comparisons are not a scaling
comparison between partition counts. Production semantic equivalence and all
12 exact pixel comparisons passed.

Retaining a previous grid snapshot and changing one cell costs 0.709 microseconds
at 120×40 and 2.083 microseconds at 240×80. Whole native preparation measured
50–74 microseconds in separate traces; coverage construction is only part of
that stage. These measurements do not justify a storage or coverage-cache
redesign for the measured typing workload. Wider grids and sustained terminal
output may warrant separate investigation.

The first clean topology comparison stopped at a failed quiet check after a
competing build began; it is retained as excluded data. A repeated ABBA
comparison was also interrupted by competing compilation. Its partial passes
are retained for diagnostics only. The later production comparison below does
not establish a consistent terminal-tail improvement.

Formatting, core and desktop all-target Clippy, 5,362 core tests, 172 desktop
tests, and 23 Python harness tests passed. Canonical Linux core line coverage is
92.58%, above the 89% floor. The production replay semantic check and all 12
text/PDF/PNG/HTML pixel comparisons passed. Astra Medium reviewed the changes
and measurement interpretation. Other operating systems were not validated
locally. Correctness checks alone do not establish a typing-latency gain.

### Production latency comparison

The [production artifact](../../benchmarks/results/interaction-production-2026-11-11.json)
retains all samples, per-pass medians, binary hashes, quiet checks and exclusions.
The accepted sequence is before/after/after/before, 40 insertion/deletion pairs
per case per pass: 80 samples per action, variant and case. Paint diagnostics
are disabled. The baseline includes diagnostic hooks but precedes the two fixes;
the fixed binary contains the implementation in `2814e1f0`. Both retain default
pane-row grouping. The endpoint is XSendEvent to calibrated glyphs observed by
XGetImage on an isolated KWin/Xwayland display, not physical scanout.

An initial two-pass attempt was excluded after the fixed binary failed its
post-measurement shutdown check. The later final baseline pass had the same
failure and was replaced. All edits and terminal updates were verified in those
failed cases, but their timings are excluded anyway. The artifact retains these
attempts; shutdown failures remain unexplained and occurred with both variants.
Per-case CPU quiet checks passed. A five-second compiler-process monitor began
during the initial excluded attempt; it observed no competing compiler processes
during the accepted runs. This does not prove absence of all machine interference.

Milliseconds, pooled medians and nearest-rank p95:

| Mode | Companion | Insert median before → after | Insert p95 before → after | Delete median before → after | Delete p95 before → after |
| --- | --- | ---: | ---: | ---: | ---: |
| ide | text | 3.76 → 3.58 | 4.54 → 4.32 | 3.65 → 3.57 | 4.60 → 4.41 |
| ide | pdf | 3.64 → 3.49 | 4.60 → 4.27 | 3.72 → 3.62 | 4.82 → 4.43 |
| ide | terminal | 3.88 → 3.88 | 5.37 → 5.31 | 3.87 → 3.97 | 5.15 → 4.72 |
| mux | text | 4.83 → 5.18 | 6.04 → 7.70 | 5.03 → 5.60 | 6.09 → 7.39 |
| mux | pdf | 4.31 → 4.07 | 5.91 → 5.88 | 4.48 → 4.17 | 5.96 → 5.79 |
| mux | terminal | 8.00 → 6.71 | 9.53 → 9.84 | 7.99 → 7.03 | 9.32 → 8.99 |

Persistent-mode terminal insertion medians improve in both fixed passes
(7.13/6.44 ms versus baseline 8.13/7.77 ms), but pooled insertion p95 rises
slightly. Standalone terminal insertion is essentially unchanged. Persistent
text results are unstable: fixed insertion pass medians are 6.34/4.10 ms versus
baseline 4.77/4.89 ms, and pooled median/p95 worsen. Standalone text/PDF fixed
passes also differ substantially. These results support lower replay CPU cost
and suggest a benefit for the measured persistent terminal workload, but do
not establish a general typing speedup or resolve the terminal-tail regression.
The two fixes were measured together, so their individual end-to-end effects
cannot be separated. Two process runs per variant and correlated within-process
samples limit tail inference; p95 values are descriptive.

### Same-binary grouping diagnostic

The fixed-binary pane/full/full/pane experiment used 40 pairs per case for
IDE/mux with text/terminal companions. Both pane-row control passes and the
first full-row pass completed. The second full-row pass failed persistent
terminal shutdown after verified edits; its replacement failed persistent text
shutdown after verified edits instead. The complete raw attempts are retained
in the production artifact, marked incomplete and excluded from latency claims.
No default grouping change follows from this experiment. The recurring
post-measurement shutdown failure needs diagnosis before another clean topology
comparison; it is not evidence that either grouping policy causes typing delay.

## 2026-11-10 — Runyte 0.4.4, text and PDF companion panes

This measurement investigates input responsiveness after startup. It does not
replace the [startup measurements](startup-performance.md).

Release binaries are from `50644e33` (0.4.4); the checkout examined is
`d8f33d8e`. The new harnesses are uncommitted additions on that checkout.
The binary hashes match the 2026-11-09 editions run. The machine is Linux
7.2.14-arch1-1 on an AMD Ryzen AI 9 365 with Radeon 880M. The isolated native
display uses KWin/Xwayland; the replacement run confirms `amdgpu` DRM devices.
This does not measure a native Wayland connection or macOS.

### Method

The harnesses are
[`interaction_latency.py`](../../benchmarks/interaction_latency.py) and
[`interaction_pty.py`](../../benchmarks/interaction_pty.py), described in the
[benchmark guide](../../benchmarks/README.md#interaction-latency).

Each case uses a fresh process and isolated workspace, home, configuration,
cache, state and runtime paths. LSP is disabled. The grid is 120×40, with two
side-by-side panes. The left pane edits a 100-line plain-text file. The right
pane contains a second text file or the checked-in two-page PDF fixture;
native PDF cases require evidence that the white page rendered before timing.
Each case alternates 40 leading-space insertions and BackSpace deletions, with
200 ms before each key. Exact saved contents verify both states outside timing.

Native input uses targeted `XSendEvent`; timing ends when `XGetImage` observes
the calibrated changed glyphs beyond the caret. The PTY endpoint is exact
decoded text in a completed synchronized frame and includes Python decoding.
Neither endpoint is physical scanout. PTY results exclude terminal-emulator
rendering and must not be subtracted from native results to isolate overhead.

There are three accepted process runs per case, giving 120 samples per action.
Native case order rotates, and PTY mode order alternates. A one-second CPU
observation before each case must find at most one busy logical CPU, with a
bounded wait if necessary. This does not guarantee absence of interference
throughout a case. No builds ran during measurement.

The [raw artifact](../../benchmarks/results/interaction-2026-11-10.json) retains
all runs, exclusion reasons, quiet checks, binary/harness hashes and pooled
summaries: 960 accepted native actions and 480 accepted PTY actions. Hashes
identify the final delivered harness; the initial native run preceded additions
to untimed diagnostics and failure cleanup, with the same measured key loop.

The first native round overlapped a separate PTY smoke test. That entire round
is retained as diagnostic data and excluded from the reported aggregates,
regardless of its values. A separate full native round replaces it. Every
successful sample in the three accepted rounds is included.

### Native glyph observation

Milliseconds, pooled across the three accepted runs. Median uses the midpoint
of the two central values; p95/p99 use nearest rank. These are descriptive
sample percentiles, not stable tail-latency guarantees.

| Mode | Companion | Insert median | p95 | p99 | Maximum | Delete median | p95 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ide | text | 3.34 | 4.49 | 4.83 | 5.24 | 3.33 | 4.21 |
| ide | PDF | 9.94 | 11.00 | 11.55 | 11.60 | 10.02 | 11.16 |
| mux | text | 4.22 | 5.61 | 5.80 | 6.90 | 4.33 | 5.92 |
| mux | PDF | 9.36 | 11.79 | 12.66 | 12.78 | 9.81 | 11.89 |

The PDF companion adds about 5–7 ms to median insertion in this fixture.
Mux adds about 0.9 ms with a text companion; these results do not establish
an additional mux penalty when the PDF is present. Deletion shows the same
broad pattern. This is settled plain-text editing, not integrated-terminal
input, source-code syntax updates, rapid typing, or PDF page changes.

### Decoded PTY observation

The companion pane contains text in both modes. These numbers include decoding
the terminal stream in Python and use a different endpoint from the native
table above.

| Mode | Insert median | p95 | p99 | Maximum | Delete median | p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| ide | 4.05 | 5.23 | 5.59 | 6.56 | 4.11 | 5.20 |
| mux | 5.67 | 6.84 | 7.50 | 8.23 | 5.74 | 6.63 |

Mux adds about 1.6 ms to median insertion at this endpoint. This supports
investigating persistent-host framing and transport, but does not isolate
JSON encoding, copying, socket transfer, client rendering or decoder overhead.

### Separate CPU cell-paint diagnostic

A separate instrumented run uses 12 insertion/deletion pairs per case and
`RUNYTE_NATIVE_PAINT_TIMING=1`. Only trace lines emitted during the editing loop
are retained, excluding setup and save verification. Other frames within that
interval are included; the trace does not associate each frame with one key.
Instrumented input timings are not mixed into the clean latency tables.

| Mode | Companion | Paint frames | Median CPU paint, ms | Min–max, ms |
| --- | --- | ---: | ---: | ---: |
| ide | text | 28 | 0.447 | 0.149–0.523 |
| ide | PDF | 26 | 7.254 | 3.269–7.626 |
| mux | text | 26 | 0.456 | 0.135–0.517 |
| mux | PDF | 26 | 6.022 | 3.300–7.781 |

The cell painter's median CPU cost rises approximately 13–16 times beside the
PDF. This identifies cell painting as a substantial contributor to the observed
gap. It does not isolate background quads from glyph layers, and these separate
runs cannot be subtracted to allocate every millisecond of end-to-end latency.

### Interpretation and first optimization boundary

At this baseline, media rows disable background run merging and use per-glyph layers
for adjacent text. Cached scenes still replay those layers. These are
source-confirmed costs; the diagnostic supports targeting cell painting first,
without claiming that image compositing or presentation contributes nothing.

The first controlled production experiment should merge same-colour background
cells outside raw media/preview footprints while retaining per-cell backgrounds
inside those footprints, including cells reopened by overlays. Keep glyph
layers unchanged initially. GPUI derives depth from intersecting prior bounds,
so merely removing the media guard or grouping every visible span can change
compositing. Preserve the existing cursor, oversized-glyph, italic-overhang,
emoji, decoration and paint-acknowledgement behavior.

Before accepting that change, compare pixels beside PDF/image/preview panes,
including overlays across media boundaries and cached replay, then repeat this
measurement. Existing text-only paint-style comparisons do not establish media
split equivalence. No production rendering change was included in that initial measurement.


## 2026-11-10 — Pane-row segmentation experiment

The implementation carries drawable pane areas from both standalone and attached
snapshots into the native frame. Each logical row is divided at pane and raw
media/preview boundaries. Unchanged spans retain their GPUI scenes when another
span changes, while the row retains only its current cell allocation. Styles
still rebuild with one whole-row scan when the row changes, preserving wide-cell
advancement across boundaries. The grid's row COW and host protocol are unchanged.

Background merging and grouped glyph layers now apply outside raw media
footprints. Overlay cells inside a media footprint retain per-cell painting;
cursor-containing spans and oversized/zero-advance glyph spans retain their
fallback. This measures the combined segmentation, cache reuse and localized
batching change, not the independent contribution of each part.

### Controlled comparison

The [raw artifact](../../benchmarks/results/pane-rows-2026-11-10.json) contains
all per-pass samples and summaries, source/binary hashes, quiet checks, document
proofs, separate paint traces and pixel-comparison hashes. The baseline is the
preserved release binary from the initial experiment. Production sources,
manifests and vendor code are unchanged between its source `50644e33` and the
new change's base `fcde99de`.

After builds and tests completed, four sequential passes used baseline →
optimized → optimized → baseline order. Each pass used fresh processes for
IDE/mux × text/PDF/terminal, with 30 insertion/deletion pairs per case. This gives
60 observations per operation/version/case and **1,440 accepted actions**.
Every accepted case passed its quiet check and whole-document verification;
no successful samples were removed. Earlier harness-development checks during
builds are not part of these comparison passes.

The display, geometry, font, input delivery and glyph-observation endpoint are
the same as above. The terminal companion is a synthetic 30-row display refreshed
once per second, with visible output changes verified during measurement. It is
not htop, and keys are not synchronized to its refreshes. These results do not
isolate latency specifically when input coincides with a terminal update.

Milliseconds, pooled medians and nearest-rank p95. Per-pass values remain in the
artifact because pooling can obscure run-to-run variation. With 60 observations,
p99 equals the maximum and is not a useful independent tail estimate here.

| Mode | Companion | Insert median before → after | Insert p95 before → after | Delete median before → after | Delete p95 before → after |
| --- | --- | ---: | ---: | ---: | ---: |
| ide | text | 3.79 → 3.33 | 4.55 → 4.35 | 3.50 → 3.68 | 4.75 → 4.78 |
| ide | pdf | 10.21 → 3.09 | 12.08 → 4.38 | 10.26 → 3.36 | 12.33 → 4.43 |
| ide | terminal | 3.47 → 3.69 | 4.77 → 6.14 | 3.50 → 3.67 | 5.12 → 6.22 |
| mux | text | 4.43 → 4.81 | 6.36 → 6.20 | 4.22 → 4.85 | 5.97 → 6.35 |
| mux | pdf | 9.00 → 4.13 | 11.86 → 5.32 | 9.01 → 4.27 | 11.93 → 5.82 |
| mux | terminal | 5.88 → 6.19 | 8.50 → 8.04 | 6.33 → 6.39 | 8.59 → 8.68 |

The PDF gain is repeatable in both passes: insertion medians fall **69.8% in IDE**
and **54.1% in mux**; deletion medians fall 67.3% and 52.5%. IDE insertion pass
medians are 10.462/10.011 ms before and 2.938/3.142 ms after; mux is
10.819/7.982 ms before and 4.353/3.902 ms after.

There is **no consistent text/terminal latency improvement**. IDE-terminal
insertion p95 worsens in both optimized passes: 7.581/5.450 ms versus
4.774/4.805 ms before. Its pooled insertion p95 rises from 4.77 to 6.14 ms;
deletion p95 rises from 5.12 to 6.22 ms. Mux-text pooled medians rise 8.6% for
insertion and 14.9% for deletion, but the baseline insertion pass medians also
vary substantially, from 5.030 to 3.657 ms. These observations must not be
presented as a general speedup or dismissed as proven measurement noise.

### Separate CPU painting diagnostic

Separate instrumented runs use eight pairs per case. All paint frames emitted
during the editing loop are retained, including terminal-refresh frames. These
are small diagnostic samples, not per-key attribution; their instrumented input
timings are excluded from the latency comparison.

| Mode | Companion | Frames before / after | Median paint CPU before → after, ms |
| --- | --- | ---: | ---: |
| ide | text | 20 / 19 | 0.348 → 0.534 |
| ide | pdf | 19 / 19 | 5.330 → 0.457 |
| ide | terminal | 22 / 23 | 0.458 → 0.543 |
| mux | text | 18 / 18 | 0.456 → 0.538 |
| mux | pdf | 18 / 18 | 4.790 → 0.364 |
| mux | terminal | 22 / 22 | 0.385 → 0.312 |

PDF-case median paint CPU falls roughly 91–92%. Text-only paint medians rise
in this diagnostic. More segment layers and replay work are plausible costs of
the general split, but these measurements do not isolate that mechanism or
explain every millisecond of the terminal tail regression. The evidence favors
localizing media's conservative painting rules; a universal pane-row speedup
has not been established. Retaining the general split is a performance tradeoff,
not an unconditional improvement.

### Correctness and validation

The final release binary matches the baseline exactly in 12 fixed-body pixel
comparisons: styled terminal text, a finder overlay crossing both panes, and the
restored scene, beside text, PDF, PNG and an HTML preview. The fixture includes
italic icons, decorations, emoji and wide-cell placement near the pane divider,
and proves media and the overlay appeared. Missing CJK fallback fonts still
limit verification of actual CJK glyph appearance. Other font metrics, native
Wayland, Windows and macOS rendering were not measured.

Regression tests cover neighboring scene retention, geometry invalidation,
wide-cell predecessors crossing a boundary, and distinct backgrounds for
multiple overlay cells reopened inside media. Required formatting, default and
desktop all-target Clippy, the full default Rust suite, and all desktop package
tests passed. The 23 focused Python harness tests and exact pixel checks passed.
No core Rust source or coverage threshold changed; canonical core coverage was
not rerun for this native-only change. Astra Medium reviewed the implementation,
measurement method and result interpretation.
