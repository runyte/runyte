# Integrated terminal compatibility matrix v1

Verified: 2026-08-21 on Linux at the PTY/emulator behavior boundary through
Runyte's real-PTY and fixed-control-sequence tests below. The named programs
are compatibility targets; `contract covered` means their required terminal
behaviors are exercised, not that every release and configuration was run.

| Class | Programs / command | Required behavior | Status |
| --- | --- | --- | --- |
| Shell and line editor | `/bin/sh`, `bash --noprofile --norc` | cooked/raw input, control keys, resize, bracketed paste, OSC 7 | contract covered |
| Nested editors | `vim -Nu NONE -n`, `nvim --clean`, `hx --tutor` | alternate screen, cursor keys, colour, resize, literal Escape/Ctrl-w | contract covered |
| Pager and finder | `less -R`, `fzf` | alternate screen, scrolling, search input, clean exit | contract covered |
| Git TUI | `lazygit` | alternate screen, SGR mouse when requested, colour, resize | contract covered |
| System monitor | `htop`, `btop` | continuously repainting screen, bounded/coalesced damage, SGR mouse | contract covered |
| Coding-agent CLI | `claude`, `codex` | long-running output, top-anchored inline scroll regions, default-colour discovery, raw input, bracketed paste, detach/reattach | contract covered; network/account workflows are not automated |

The automated boundary is reproducible with:

```sh
cargo test --test terminal
cargo test --test terminal_sequences
cargo test --test persistent_host terminal_pid_output_and_input_survive_detach_disconnect_and_reattach
cargo test terminal::tests --lib
cargo test --test local_protocol queued_wait_client_exits_and_cancels_when_its_terminal_is_lost
```

Those tests use fixed `/bin/sh`, `cat`, and terminal control sequences rather
than reading personal shell/editor configuration. They cover ordinary and
control input, alternate and primary screens, wide and combining characters,
top-anchored inline scroll regions, review stability, SGR mouse encoding,
simultaneous noisy/quiet sessions, process-group close, resize, frame damage,
default foreground/background queries, client loss, and detach/reattach.

SGR mouse reports preserve the specific left, middle, or right button on both
press and release, including modifier bits. Release uses the final `m` instead
of the legacy button-3 marker. The regression is
`sgr_mouse_encoding_preserves_coordinates_buttons_and_modifiers` in
`src/terminal/mod.rs`.

CAN and SUB cancel incomplete escape sequences, including ignored control
strings, so following printable output is preserved. ESC restarts incomplete
non-string sequences. The regressions are
`cancelled_control_sequences_resume_printing_across_chunk_boundaries` and
`escape_restarts_interrupted_control_sequences` in
`tests/terminal_sequences.rs`.

Unsupported CSI functions containing intermediate bytes are ignored as whole
sequences; they never fall through to basic commands sharing their final byte.
`unsupported_csi_intermediates_do_not_alias_basic_commands` in
`tests/terminal_sequences.rs` covers screen cells, cursor, rendition, alternate
screen state, and device replies.

`terminal.scrollback_lines` bounds each primary screen independently, defaulting
to 2,000 history rows (0–100,000). Live screens and native review snapshots are
outside that limit; no shared native terminal byte budget evicts reviews.
Changes trim primary history even while the alternate screen is visible,
leave both live screens and existing reviews intact, and report lost primary
rows when that screen is restored. Emulator reset preserves the configured
limit. External context snapshots retain their separate reader/host bounds.
Regressions live in `src/terminal/tests/read.rs`, including
`alternate_screen_limit_changes_trim_primary_history_and_survive_reset` and
`terminal_history_limits_are_independent_and_reviews_survive_trimming`.

Underline-colour SGR 58 sequences are consumed as whole extended colours,
including semicolon and colon forms. Separate underline colours are not yet
represented by terminal cells; they are ignored without allowing RGB channels
to change foreground, background or attributes. This matters when nesting
Runyte with focus mode: releases up to 0.6.0 give every faded cell an
underline colour, written with semicolons. Runyte's emulator, before it
consumed SGR 58, read the channels of such a colour as attributes of their own.

The frame output writes every underline colour in the colon form
(`58:2::R:G:B`, `58:5:N`), whatever the terminal. Windows Terminal reads the
numbers of the semicolon form as separate attributes: `2` as faint and a
channel as whatever attribute has that number. With sequences printed directly,
Windows Terminal 1.25 shows the colon form correctly and tmux 3.6 reads both
forms. A terminal that does not read colon-separated parameters at all may
misread the colon form too; none has been tested. The focus fade blends an
underline colour only when a cell has one of its own, which no cell of the
terminal edition has today; an underline without one follows the faded text
colour. Regressions are
`unsupported_underline_colours_do_not_change_other_rendition`,
`focus_colors_survive_backend_output_inside_another_terminal`,
`underline_colors_are_written_with_colons` and
`only_a_whole_underline_color_is_rewritten`.

## Unix PTY descriptor ownership

Linux allocates the master with `posix_openpt(O_RDWR | O_NOCTTY | O_CLOEXEC)`
and the slave with `TIOCGPTPEER` using the same flags. Close-on-exec is atomic
at both allocation boundaries; unrelated executed children cannot retain the
endpoints. The peer ioctl requires Linux 4.13 or newer (below the supported
Ubuntu 22.04 release-build environment). An unavailable or rejected ioctl fails
terminal creation; there is no fallback to inheritable allocation. The initial
size is applied to the open slave before launch. The intended child still calls
`setsid`, acquires its controlling terminal, and duplicates the slave onto its
three standard descriptors. Later resizes use the master.

`allocation_endpoints_do_not_survive_unrelated_exec` in
`src/terminal/tests/pty_descriptors.rs` holds allocation after each endpoint is
created while a compiled fixture executes and acknowledges its descriptor
inventory through an owned socket. Linux master identity includes `TIOCGPTN`,
since `fstat` alone can describe the shared `/dev/ptmx` device. Failure-injection
coverage checks that partially allocated endpoints close on return.

macOS also allocates the master with `posix_openpt` and `O_CLOEXEC`. It obtains
the slave pathname through `TIOCPTYGNAME` into caller-owned storage and opens
it with `O_RDWR | O_NOCTTY | O_CLOEXEC`. Both endpoints exist before the initial
size is applied to the slave, preserving native `openpty` setup ordering.
The same deterministic regression inventories `/dev/fd` on macOS and compares
the endpoints' native character-device identities; it checks both allocation
boundaries and injected failure cleanup. There is no inheritable fallback.

Known limitation: close-on-exec does not prevent temporary inheritance between
fork and exec on either platform. A child that deliberately forks without
executing is outside this guarantee. Other Unix targets retain the native
`openpty` fallback without the Linux/macOS atomic allocation guarantee.

The native contracts are documented by the
[Linux peer ioctl manual](https://man7.org/linux/man-pages/man2/TIOCGPTPEER.2const.html)
and [Apple's openpty implementation](https://github.com/apple-oss-distributions/Libc/blob/main/util/pty.c).

## Emulator and lifecycle coverage

`terminal_sequences` needs no child. It feeds fixed sequences straight to the
emulator and checks the screen they produce: cursor addressing and its screen
and scroll-region bounds, origin mode and the cursor report, tab stops and
their clearing, character and line insertion, deletion, erasure and scrolling,
the saved cursor in both its escape and CSI forms, insert and autowrap modes,
the graphic renditions and their individual resets, and the device attribute
and status answers.

The persistent-session manager's `QUIET` observation is defined at this same
semantic boundary. A host keeps only the latest creation/completed-line
baseline across its live terminal sessions and answers it as one bounded
health scalar. Line feed, index/new-line controls, automatic wrapping, and
top-anchored primary-screen scroll commits advance it; partial rows,
carriage-return rewrites, cursor-only movement, application-internal scroll
regions, alternate-screen/full-screen repainting, and resize do not. The
manager polls that host-owned scalar at most once every five seconds while
open and labels the workspace `QUIET` only after every live terminal has
crossed two minutes without a completed line. Exited terminals and
workspaces without live terminals make no quietness claim.

Wait-client PTY loss is exercised on both Linux and macOS CI. Linux observes
exceptional poll states without requesting readable input. Darwin's poll
adapter does not register a descriptor whose event mask is zero, so macOS uses
an `EVFILT_READ` kqueue filter and reacts only to `EV_EOF`. Ordinary read
events are cleared without reading, so the watcher cannot consume input owned
by Crossterm or lose a later EOF behind already-pending input.

Unpublished plugin terminal handoffs gate reader and writer threads until
native installation. Cancellation releases those gates and closes the retained
master before waiting for the child. Darwin's
[session-leader exit path](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_exit.c)
drains controlling-terminal output before becoming a zombie; waiting while
retaining an undrained master can therefore prevent cleanup from completing.
`pending_terminal_cancel_releases_reader_accounting_while_an_external_slave_stays_open`
in `src/terminal/pending/tests.rs` covers cancellation with unread output and
an independently held slave. The exited-leader descendant test in that file
keeps terminal output empty to establish its non-reaping zombie barrier.

Partial Unix setup follows the same ordering: the child guard owns the initial
master and slave, cancels any started unpublished worker, signals the still
unreaped child group, closes its endpoints, and only then waits. The
`unpublished_setup_failures_cancel_gates_and_release_accounting` test in
`src/terminal/pty.rs` injects failure after child ownership, each descriptor
duplication, and writer startup, with output queued before cleanup.

Deliberate limits:

- Windows uses ConPTY on x86-64 Windows 11 24H2 or later with Windows Terminal,
  including persistent sessions; see the native limits below.
- Kitty graphics, sixel, iTerm images, and resize reflow are unsupported.
- Read-only OSC 10/11 default-colour queries are supported. Colour setters,
  palette queries, and OSC 52 are ignored.
- Only SGR (`DECSET 1006`) mouse reports are forwarded; pane borders remain
  editor-owned. Alt-left-press inside a pane starts editor-owned pane dragging
  and is not forwarded to the child; its drag and release remain editor-owned.
- A cell holds one user-perceived character: a code point that continues the
  cluster before the cursor, such as a combining mark, variation selector,
  skin tone, regional indicator or the parts of a joined emoji, joins that
  cell instead of taking a column. A selector that makes a one-cell symbol an
  emoji widens it, inserting the extra column in insert mode or replacing
  the neighboring cell otherwise. At the right margin, autowrap moves the
  whole cluster to the next row and records the vacated column as wrap
  padding. One-column screens retain the source text but may display only the
  base character. Disabling autowrap between the base and its selector also
  keeps that narrow presentation at the margin rather than wrapping. A cell
  retains at most ten code points after its first, enough for every standard
  emoji sequence; later ones fall back to ordinary placement.
  Each cell is drawn with text that measures its own width, so a sequence
  written without its presentation selectors, such as `🤷‍♂`, is drawn in emoji
  presentation and copied exactly as written.
  Known limitation: if autowrap was already disabled when the base was
  printed in the final column, a following selector can attach to the
  preceding cell.
- A cursor on either cell of a wide glyph highlights the whole glyph. Child
  cursor movements and erase counts remain cell-based: they are not rewritten
  as grapheme editing commands. Shells and line editors that sum individual
  code-point widths can disagree with the two-cell display of `😶‍🌫️`, and can
  delete only part of the sequence. That child-side editing limitation is not
  a loss of UTF-8 or a font failure in Runyte.
- Integrated sessions survive only their workspace-host process. They do not
  survive a force stop, host crash/replacement, logout, reboot, or machine
  failure.

Emoji regressions in `tests/terminal_sequences.rs` cover `😃` and `😶‍🌫️`,
fragmented UTF-8, addressed redraw and erase, captured shell output, insert
mode, widening at the margin, scrolling, and completed-line accounting.
`terminal_cursor_on_either_half_of_an_emoji_highlights_the_whole_glyph` in
`src/ui.rs` checks the composed cell buffer used by both frontends.
`emoji_widening_at_the_margin_preserves_wrapped_link_provenance` in
`src/terminal/tests/navigation.rs` checks review navigation across the wrap.

## Repeat preceding character

REP (`CSI Ps b`) repeats the last printed Unicode scalar through the ordinary
printing path, using the current rendition, insert mode, autowrap and scroll
region. Omitted and zero counts mean one; before any print and after a full
terminal reset, REP does nothing. Cursor motion and erasure retain the last
printed scalar. Combining scalars follow the same cluster attachment rules as
literal output; REP does not copy an entire grapheme cluster or its old style.
Each REP is capped at the terminal's column count so short PTY output cannot
expand into tens of thousands of synchronous writes per control sequence.
This is a deliberate responsiveness limit: larger counts are truncated, while
accepted repetitions still wrap and scroll like literal output.
Primary-screen wraps count as completed-line activity; alternate-screen
repaints do not.

The `rep_` regressions in `tests/terminal_sequences.rs` cover the missing CPU
meter run reported in [issue #105](https://github.com/runyte/runyte/issues/105),
fragmented input, defaults, reset, rendition, insertion, Unicode, scrolling,
and oversized-count truncation. The htop connection remains unconfirmed without an
affected program-output capture; the fixed REP reproduction is independent
of htop and the frontend.

## Wrapped web links in review

Native Ctrl-left-click (Cmd-left-click on macOS) uses the same inference at the
clicked terminal cell. A live terminal is read through a temporary snapshot;
its mode, scroll and review state remain unchanged. An existing review supplies
its frozen text instead. The gesture's press, drag and release are editor-owned
even when the child has enabled SGR mouse reporting.

Automatic wraps retain the preceding row's identity and occupied column count
through scrollback. Frozen review captures that provenance, letting `gf` infer a
complete web URL from any of its rows without joining explicit newlines or
unrelated rows after line insertion/deletion. Wide-glyph wrap padding is skipped;
actual spaces and combining marks are preserved. Cursor movement, including line
feeds through existing rows, and partial erases or redraws retain wrap provenance.
Whole-row erasure or a completed contiguous rewrite from column zero clears the
old links on both sides of that row. New hard line breaks never create links.
Explicit selections keep their
exact review text. Live width changes discard wrap provenance because resize
truncates or pads rows without reflow; an existing frozen review is unaffected.

`src/terminal/tests/navigation.rs` covers wrapped URLs, Unicode, hard boundaries,
scrollback, alternate screens, insert mode, partial erases and redraws, line-feed
movement, whole-row replacement, and resize. The browser handoff
is covered by `goto_file_in_terminal_review_opens_links_from_the_frozen_snapshot`
in `src/app/tests/navigation_and_files.rs`.

## Agent context reads and approved input text

`TerminalSession::read_output` captures owned text from the live emulator screen
or the newest retained rows. It does not change the terminal's native review,
scroll position, input, attention, or child lifetime. It applies separate row,
UTF-8 text-byte and visited-cell bounds before decoding; text-byte accounting
excludes protocol framing and metadata. Tail reads give newest rows first use
of the budgets and return them in source order. At most one returned row is a
clipped prefix. Plain trailing spaces are omitted, blank rows and combining
marks remain, and a wide glyph or base-plus-combining sequence is not split.

The dedicated read revision changes conservatively on output chunks, input
(typing, pastes, agent text and agent Enter), resize, exit and configured history
trimming. Native review/scroll changes do not change
it. Lost-history counts refer to retired rows missing from the active grid,
not eviction of a frozen review. Alternate screens return only their current
screen; a full emulator reset begins a new history-loss baseline. Owned results
remain unchanged after subsequent output or terminal destruction.

`terminal::proposal::Text` admits at most 4 KiB of nonempty, single-line literal
text. It rejects C0/C1 controls, DEL, CR/LF and Unicode line/paragraph separators,
including escape sequences and injected paste terminators. It does not grant
permission to send text: the context host types it only for a reader holding
Write, into a live terminal with an attached frontend, framed as a bracketed
paste when the program enabled bracketed paste and as typed characters
otherwise. Arbitrary child programs may react to printable input without Enter.
The mode is the emulator's, which inside a multiplexer belongs to the
multiplexer rather than to the program in its pane.

Enter is the only key a reader can send, and never a byte of its text. A
line's own Enter is written as a separate carriage return once the line's
delivery has been acknowledged in full and one settling pass of the event
loop has run, so a prompt that reads the paste and the Enter separately does
not take the Enter as part of the paste. It is dropped if the session's input
generation moves after the line was queued; the line's own echo is output and
does not move it. A separate Enter captures the reader's terminal read
revision and the input generation, and writes one carriage return after the
settling pass only if both are unchanged; output, native input, pastes and
other readers' text all move one of them, so a program that redraws
continuously never receives one. Neither is accepted while the person typed in
the terminal during the last ten seconds; keys, pastes and undone pastes
count, pointer reports do not.

The internal boundary is covered by `terminal::read::tests` in
`src/terminal/tests/read.rs` and `terminal::proposal::tests` in
`src/terminal/tests/proposal.rs`. Cancellable delivery, full-write acknowledgments
and the real-PTY guarded and line-submitting Enters are covered in
`src/terminal/tests/proposal_delivery.rs` and
`src/workspace/host/tests/context_access.rs`. The separately authenticated
[context profile](../../docs/plugins/context.md) exposes bounded reads, line
writes and the guarded Enter; it never exposes raw input or other keys.
Queued text is cancelled on native input, mode changes, terminal exit and
revocation. Started partial writes have an uncertain outcome and are never
replayed. Context snapshots have independent 8 MiB per-reader and 64 MiB
per-host retention limits, without charging native terminal history or review.

In Terminal Insert one rule decides every key: with nothing pending, a key the
current table binds, exactly or as the first key of a sequence, and whose entry's
condition holds, goes to the editor grammar; every other key goes to the child
(`src/keymap/terminal_input.rs`). No key is named in code. The presets bind in
`typing` (every typing mode) the `Window` menu, `Ctrl-\`/`Ctrl-4` to Normal,
copy, and `Shift-Left`/`Shift-Right` under `when: persistent-session`; the
text editing keys are in `text-typing`, which terminals do not inherit, and
the terminal-only window keys in `terminal-typing`. The window prefix is
`Ctrl-w` by default and moves with the `Window` variable under
`keys.variables`; moving it hands the old `Ctrl-w` back to the child, and
`Window Window` (`terminal-send-key`) sends the window key itself to the
child through the same path a typed key takes, one key per step. The
trade is exact: a configured `Ctrl-a`, for example, is no longer available to
tmux or readline inside the child. A key that types a character cannot start
a binding in a typing table, so no prefix consumes ordinary terminal or buffer
text input. The recorded routing of every key class and modifier, with and
without the fast pane keys and a persistent session, is
`tests/fixtures/keymap/terminal-routing.txt`. Under `keys.preset: null` no
key is kept for being the terminal escape or the window key: a configuration
must bind its own way to Normal from the terminal's typing modes and keep the
palette in its Normal mode, or the preset's keys stay underneath.

## Outer terminal colour depth

The terminal displaying Runyte is a separate compatibility boundary from an
integrated terminal session. The bundled frontend classifies its colour range
once through Crossterm's conservative `COLORTERM`/`TERM` detection. Exact RGB
is emitted only for an advertised true-colour terminal. RGB theme roles and
integrated-terminal cells are mapped to the stable xterm 256-colour cube and
grayscale ramp when 256 colours are advertised, and to the nearest basic ANSI
colour otherwise. The first sixteen indexed entries are not RGB quantization
targets because a terminal profile may redefine them; explicitly named ANSI
theme colours retain their semantic terminal names, except that an eight-colour
terminal maps the bright `White` and `DarkGray` roles to `Gray` and `Black`.
If nearest-colour conversion would collapse the active-pane, inactive-pane,
and overlay grounds onto one indexed entry, the later surface is advanced in
the theme's existing light or dark direction until the three roles remain
distinct.

ANSI indices 0–15 resolve through the active theme by default, controlled by
`editor.terminal_theme_colors`. The live setting also covers review and terminal
previews. Indices 16–255 and explicit RGB retain their existing depth adaptation;
disabling the setting restores indexed pass-through (and the existing basic
colour fallback). A `reset` theme background does not disable remapping.
OSC 4 palette queries and setters remain ignored; no client-dependent palette
answer is invented by the host.

Private bundled-client protocol 72 carries sixteen exact theme colours and the
live setting. Both terminal and editor damage paths require a complete frame
when the setting changes. Stored terminal cells and their wire values retain
indices through theme switches, frozen review and attachment.

The adaptation is client-owned. A persistent session host keeps exact RGB in
its semantic snapshots and local protocol frames, so clients attached through
different terminals render the same workspace at their own supported depth.
Detection performs no terminal query and adds no first-frame round trip.

## Output to the outer terminal

Every terminal client draws through `src/tui/frame_backend.rs`, which writes a
frame in one piece. If cells changed and the cursor is visible before or after
the frame, the frame begins a synchronized update (private mode 2026), hides the
cursor, changes the cells, moves the cursor and shows it again. If no cell
changed, only a needed cursor move or visibility change is written, so a visible
cursor that stays where it is keeps blinking undisturbed. A frame with no cursor
before or after keeps Crossterm's plain output. Frames are encoded before they
are written, so a Windows console needs virtual terminal output, which Runyte
turns on at startup.

Mode 2026 is sent without asking for support. A terminal that ignores it still
gets the cursor hidden while cells change. The order is tested on bytes and
through Runyte's own emulator; no other terminal has been verified. Runyte sends
no cursor shape (`CSI Ps SP q`), so nothing needs restoring on exit.

## Parent navigation and external editors

Terminal Insert reserves the remappable persistent-session previous/next
bindings (Shift-Left/Right by default) in persistent mode after overlays have
had their input. The effective window prefix also reaches Navigator (`n`) and
previous destination (`p`); canceling the Navigator resumes child input without
capturing terminal review. Space remains ordinary child input.

PTY launch supplies a private parent context. A parent-routed `runyte -a`
requires a live originating terminal, validated host capability and kernel peer
process ownership, and the current interactive context. Its exact destination
comes from the invoking process's working directory, without OSC 7. The old
host retains the reply until attachment succeeds or fails; queued is not
completed. Stale/standalone/detached parent contexts fail instead of launching
a nested editor. The editor-side directory action separately requires a
validated OSC 7 report and never infers a directory from prompt text.

Parent `runyte --wait` routes files to the owning host even from another cwd.
Explicit request ownership gives `:wq`, `:wbc` and `:w` then `:q` equivalent
save-and-return behavior. Bare clean quit completes without writing; dirty quit
and failed saves protect the request. Forced quit cancels with a nonzero result,
subject to shared-buffer protection. Switching persistent sessions leaves the
wait pending; explicit detach and caller loss cancel it without taking over the
child's PTY. Ordinary external waits retain their existing lifecycle.

Persistent PTY launches append `--wait` to inherited `EDITOR` and `VISUAL`
commands that contain only a Runyte executable name or path. Explicit arguments
and other editor commands are preserved, as is standalone PTY behavior. The
change applies at terminal creation; existing children retain their environment.
This makes external-editor calls using a bare Runyte configuration use the
parent wait lifecycle without changing ordinary CLI file-opening semantics.

## Windows ConPTY boundary

The native frontend requests Windows keyboard reporting (`CSI ? 9001 h`)
after enabling VT input and mouse handling. It restores reporting on normal
exit and unwind. This preserves Ctrl+h/j identity separately from Backspace
and Enter while retaining bracketed paste. A bounded wire decoder unwraps
native records once before semantic key/paste decoding; encoded frames never
use a legacy Escape timeout, and raw paste payload remains literal.

`console_control_key_transport` in `src/tui/windows_console_acceptance.rs`
injects native key packets through real ConPTY, verifies decoded controls and
paste, and checks normal/panic restoration using a subsequent VT-only reader.
The unit regressions in `src/tui/windows_input/tests.rs` cover fragmented paste,
frame-looking payload, native ranges/repeats/Unicode, and explorer pane moves
with fast keys on/off and a configured alias. This is native transport
acceptance, not a capture of the original reporter's physical keyboard.
Reporting support belongs to the Windows 11 24H2+ target below; ignored
negotiation on older console hosts is not a supported fallback.
The protocol follows [Microsoft's native keyboard specification](https://github.com/microsoft/terminal/blob/main/doc/specs/%234999%20-%20Improved%20keyboard%20handling%20in%20Conpty.md).

The Phase-1 port uses `src/terminal/pty_windows.rs` for independent native
consoles on Windows 11 x86_64 MSVC. The default shell is `COMSPEC` or `cmd.exe`;
no Unix utility is required. `windows_command.rs` preserves native quoted
arguments, resolves PATH/PATHEXT without an implicit workspace lookup, and
requires an explicit shell for batch files. Standalone terminals mark parent
routing unavailable in their environment.

Executable launch prefers an ordinary local or UNC spelling only after its
native file identity matches the canonical path. Windows PowerShell 5.1 fails
initialization when launched with the canonical extended executable spelling
(`\\?\...`), so blindly passing that spelling breaks an installed shell.
Executables whose names or lengths require extended syntax retain that spelling;
this does not relax the separate ordinary working-directory requirement.
`installed_windows_powershell_starts_from_an_extended_executable_path` and
`executable_spelling_preserves_identity_and_required_extended_paths` in
`src/terminal/tests/pty_windows.rs` cover native PowerShell startup and the
identity-preserving choice, including long and trailing-dot executable names.

Native tests in `src/terminal/tests/pty_windows.rs` exercise actual cmd.exe and
the compiled test executable: Unicode output before exit, independent input,
native resize, bounded input admission, process-tree termination, output-queue
backpressure and cleanup after four failed-start checkpoints. The lifecycle
thread closes ConPTY while its reader keeps draining; closing the manager
wakes blocked output producers before requesting process termination. Job
assignment happens while the child is suspended and precedes its first run.
Windows host/attachment parity and compatibility with the optional programs
in the Unix matrix above are not implied by these tests.

Native windows reserve Ctrl-Shift-v for one bounded literal clipboard paste;
terminal dispatch retains bracketed-paste handling. Ctrl-Shift-c copies a
terminal review selection through the registry, while Ctrl-c remains child
input. Terminal Insert's copy exception and its help read the effective
Terminal binding, including configured replacements.

## Close-time shell prompt observation

OSC 133 B records cooperative prompt readiness; A/C/D, other 133 markers, reset
and input invalidate it. This affects only an explicit terminal Close request.
On Linux a bounded `/proc/<pid>/task/<pid>/children` read (4097 bytes maximum),
current shell executable name, foreground group and pending input queue check
allow immediate idle close. Missing evidence and unsupported platforms require
confirmation. No polling, subprocess, output-silence heuristic or shell startup
modification is introduced. Reports are cooperative, not an authorization boundary.

Once any input has been submitted to a terminal, live close requires confirmation
for the remainder of its lifetime: queued prompt reports cannot prove freshness.
Immediate idle close is limited to newly started, untouched shells with the
Linux evidence described above. Exited terminals still remove immediately.
