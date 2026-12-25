# Desktop edition window on Windows

Status: active. Tracking issue:
[#283](https://github.com/runyte/runyte/issues/283). Steps 1 to 8 below are
merged to `main` (#352). Dead keys and input methods followed
([#354](https://github.com/runyte/runyte/issues/354)), then media in a session
window ([#355](https://github.com/runyte/runyte/issues/355)). Still open, each
with its own issue under #283: the CI job's cache (#362), an installer (#363)
and how an input method's composition is shown (#370). Idle processor use
(#360) is resolved by drawing on demand, CI opens a window with the
acceptance harness (#356), and the release archive (#357) is a zip with a
launcher.

The [editions plan](../completed/PLAN_EDITIONS_AND_EXTENSIONS.md) left a
Windows desktop edition out of scope and said it needs its own plan. This is
that plan. It started as an experiment: get `runyte-desktop --window` to open
a working GPUI window on Windows, then close the gaps listed below. Current
behavior is recorded in the
[desktop edition reference](../../reference/desktop-edition.md#windows--2026-12-24).

## Starting point (2026-12-24)

- `Edition::window_refusal` in `src/cli/edition.rs` refuses `--window` for the
  desktop edition on Windows; `src/cli.rs` calls it at two sites.
- The vendored GPUI 0.2.2 (`vendor/gpui`) retains its Windows backend
  (Direct3D 11, DirectWrite). The local patches touch Linux frame scheduling
  and shared scene code only; `PlatformWindow::frame_waker` defaults to `None`
  on Windows, so GPUI's own frame source applies there.
- `crates/runyte-native` compiles out its `arboard` clipboard on Windows and
  returns no system clipboard from `Window::system_clipboard`.
- `crates/runyte-native/src/helper.rs` owns helper cleanup through Unix
  process groups only. `pdf.rs::restrict_helper` and the preview helper's
  memory cap use `setrlimit`, so on Windows the helpers run without resource
  limits.
- `icon.rs` installs a window icon on Linux (X11) and macOS only.
- `libc` is an unconditional dependency of `runyte-native`; its uses are
  already inside `cfg(unix)`.
- No CI job builds `runyte-desktop` on Windows. The first local build showed
  that the three desktop crates compile for `x86_64-pc-windows-msvc` without
  source changes.
- The standalone loop in `src/cli.rs` read its input from the console reader
  on Windows whether or not a window was attached, and a bare launch or
  `--mux` took the console-only persistent path before reaching the window.

## Sequence

1. Build `runyte-desktop` for `x86_64-pc-windows-msvc` and fix compile errors
   in the desktop crates.
2. Lift the Windows refusal and open a window: first paint, typing, resize,
   close.
3. Integrated terminals (ConPTY) inside the window.
4. Clipboard: text first, then images.
5. Helper ownership and limits for PDF and document preview.
6. Window and executable icon.
7. Persistent-session (mux) attachment from a window.
8. Tests, CI job, user-guide and reference updates.

All eight steps are done; see the decisions and the validation record.
Packaging, installers and code signing are out of scope of this plan's first
delivery: on Windows the desktop edition is built from source.

## Decisions

Each entry records what was decided and why. Later entries may revise earlier
ones; revise in place and keep the date.

- **2026-12-24 — Experiment before parity.** Work proceeds on `exp` toward a
  working window first. The refusal is lifted on `exp` as soon as a window
  opens, even while the gaps below remain, because nothing on `exp` ships.
  Merging beyond `exp` requires steps 3–8.
  *Revised the same day:* with steps 3–8 done and the window accepted in
  hands-on use by the maintainer, the work is proposed for `main` as one pull
  request from `feat/windows-desktop`. `exp` was identical to `main` when the
  work started, so nothing else rides along.
- **2026-12-24 — Keep GPUI 0.2.2 and its Windows backend.** No GPUI upgrade or
  alternative backend is considered unless the vendored backend fails in a way
  a local patch cannot reasonably fix. Any Windows patch to `vendor/gpui` is
  recorded in `vendor/gpui/RUNYTE-PATCH.md`.
- **2026-12-24 — No new dependencies without approval.** The port reuses what
  the workspace already has (`windows` APIs reachable through existing
  dependencies, `src/windows_process.rs`, `src/clipboard/windows.rs`). A
  needed new dependency is raised with the maintainer first, as `AGENTS.md`
  requires.
- **2026-12-24 — Clipboard through the existing Windows clipboard code.** The
  window should supply the terminal edition's native Windows clipboard
  (`src/clipboard/windows.rs`) rather than enabling `arboard` on Windows, to
  keep one Windows clipboard implementation. To be confirmed against the code
  when step 4 starts.
- **2026-12-24 — Helpers must be owned and limited before untrusted input is
  accepted as supported.** PDF and preview helpers on Windows need a job
  object for tree cleanup and memory/CPU limits equivalent to the Unix
  `setrlimit` values. Until then, media and preview on Windows are
  experimental and must not be documented as supported.
- **2026-12-24 — One input source type on every platform.** `cli::window::Events`
  is no longer Unix-only. Its terminal variant wraps the Crossterm reader on
  Unix and `tui::windows_input::EventStream` on Windows, and the standalone
  loop uses the same frame-identity, admission and deferral calls everywhere.
  For a terminal those calls return the values the Windows loop hard-coded
  before, so the terminal edition's behavior on Windows is unchanged.
- **2026-12-24 — The window is standalone-only on Windows for now.**
  *Superseded the same day by the next entry.* A bare `--window` stayed
  standalone even under `mode: mux`, and `--window --mux` was refused.
- **2026-12-24 — A window attaches to Windows sessions through the existing
  Windows client.** `tui/windows_frontend.rs` was a console-only client. It now
  takes the same `cli::window::Surface` and `Events` the standalone loop uses,
  and an optional `WindowFrontend`. With a window it draws host frames into the
  window surface, sends a presentation acknowledgement (`FrameDrawn`) for each
  painted frame, reports the frame an input was made against, asks the host
  for an input barrier when the window requests one and adopts the frame the
  host answers with, and turns the window's close request into `Detach`. With a
  console its behavior is unchanged: the values it used to hard-code are what
  the terminal variants of those calls return. No second client was written,
  and the host protocol is unchanged. `--window --mux` and a bare `--window`
  under `mode: mux` now start or attach to a session.
- **2026-12-24 — A window does not take the parent-client route.** A terminal
  launch inside a session asks the client that owns the terminal to switch
  sessions. A window is a frontend of its own, so `--window` skips that route
  on Windows and attaches by itself. The host still allows one interactive
  client per session and refuses the window while another is attached.
- **2026-12-24 — No native media in a session window yet.** Superseded on
  2026-12-25 by the entry "A session window shows media" below. The Windows host
  ignores a client's `native_media` capability and has no media requests,
  views or actions, and the Windows client announces `native_media: false`. In
  a window attached to a session an image or PDF therefore opens as it does
  in a terminal ("Open with"), and `:preview` has no native pane. Standalone
  `ide` and `editor` windows show media. Closing the gap is host work
  (`cli/windows_host`), left for a follow-up.
- **2026-12-24 — Alt-F4 belongs to the platform on Windows.** The window does
  not forward Alt-F4 to the editor, so the system turns it into a close
  request, which reaches the editor as the same guarded quit the title bar's
  button makes. Before this the editor received it as an unbound key and the
  window stayed open. The key cannot be bound in the window on Windows.
- **2026-12-24 — Helpers are owned by a job object, and the PDF helper limits
  itself.** `src/helper_job.rs` (public, Windows only) provides the job:
  kill-on-close, no breakaway, optional per-process committed-memory and
  user-time limits. `helper::Process` creates the job before starting a helper,
  assigns the child, and terminates the job on drop. Because assignment follows
  process start, and the PDF helper begins work from its arguments, that helper
  also applies the same limits to itself in `restrict_helper` through a nested
  job, as it calls `setrlimit` on Unix. Limits: PDF 1 GiB and 15 s; preview
  2 GiB and no time limit, because one preview helper serves many requests.
  The memory limit is on committed memory, not address space, so it is not
  identical to `RLIMIT_AS`. The code lives in the main crate because
  `windows-sys` is already its dependency; `runyte-native` gains none.
- **2026-12-24 — Helpers start with `CREATE_NO_WINDOW`.** A helper started
  from a window must not open a console of its own.
- **2026-12-24 — Clipboard needed no change.** With no window clipboard
  supplied, `clipboard::live_clipboard` falls back to the terminal edition's
  Windows clipboard. Ctrl-Shift-v into a terminal and Ctrl-Shift-c from a
  buffer were exercised against the real clipboard. Image copy from a media
  pane is unverified.
- **2026-12-24 — PDFs are binary to Git.** `.gitattributes` gains
  `*.pdf binary`. With `core.autocrlf=true`, Git converted the line endings of
  `crates/runyte-native/src/tests/fixtures/two_pages.pdf` on checkout (937
  bytes in the repository, 982 on disk), which invalidated its
  cross-reference offsets. Hayro then rejected it, failing
  `pdf::tests::hayro_renders_the_authored_fixture_and_extracts_real_words` and
  `pdf_helper_returns_a_real_page_before_editor_startup`, and the same file
  showed the Poppler-fallback error in the window.
- **2026-12-24 — User documentation is unchanged for now.** *Superseded the
  same day:* the window was accepted in hands-on use, so `README.md`,
  `INSTALLATION.md` and the user guide now describe the Windows window as
  available from a source build, with its limits. The README platform table
  marks x86-64 Windows 11 as in hands-on use, at the maintainer's request.
- **2026-12-24 — The executable icon is a resource written by the build
  script, with no new dependency.** GPUI's Windows backend loads icon resource
  1 from the executable. `crates/runyte-desktop/build.rs` writes a compiled
  resource file (`.res`) holding the 16 to 256 pixel PNGs from
  `contrib/packaging/icons` as `RT_ICON` entries and one `RT_GROUP_ICON` with
  id 1, and passes it to the MSVC linker, which accepts `.res` input directly.
  PNG-compressed icon images are valid since Windows Vista. No resource
  compiler and no build dependency is involved. The manifest (DPI awareness
  and the rest) already comes from GPUI's own build script. GNU-toolchain
  targets get no icon; they are not a supported build.
- **2026-12-24 — The executable stays a console program and releases a
  console of its own.** `runyte-desktop.exe` also runs in a terminal and as
  its own helper, so it keeps the console subsystem. When it opens a window
  and its console has no other process attached (a launch from the desktop),
  it calls `FreeConsole` before the window opens. A launch from a shell keeps
  the shell's console. The console window is visible for a moment on a
  desktop launch; removing that needs a separate launcher or a GUI-subsystem
  executable and belongs with packaging.
- **2026-12-24 — AltGr characters are typed text.** Windows reports AltGr as
  Ctrl+Alt, and GPUI 0.2.2 never recognizes it as AltGr (its layout check
  compares an identifier that still holds its terminating NUL), so it delivers
  a Ctrl+Alt keystroke together with the character the layout assigns. The
  adapter used the key and dropped the character, which lost every Polish
  diacritic. `translate_key` now treats a Ctrl+Alt keystroke that carries a
  layout character as that character, on Windows only. A Ctrl+Alt chord with
  no character stays a chord. A binding on Ctrl+Alt plus a key that the active
  layout assigns to AltGr cannot fire there, as in other Windows programs.
- **2026-12-24 — The shader compiler is found in any installed SDK.** A
  release build compiles the Direct3D shaders with `fxc.exe`. GPUI looked on
  `PATH` and in SDK 10.0.26100 only. `vendor/gpui/build.rs` now takes the
  newest SDK under `Windows Kits\10\bin` that has the compiler; the patch
  record lists the change.
- **2026-12-24 — CI builds and tests the desktop crates on Windows without a
  dependency cache.** `native-window.yml` gains a `windows-latest` job:
  clippy, tests, a debug build and `tests/native_pdf.py`. It restores and
  saves no cache because the repository's Actions cache is at its budget. It
  is not a required check. No window is opened on CI: there is no Windows
  window acceptance harness (`tests/native_window.py` is X11-only).
- **2026-12-24 — One pull request per issue, each from `main`.** The Windows
  window (#283), the PATH and EDITOR documentation (#348) and the CI latency
  work (#324) are independent, so they are separate branches from `main`, not
  a stack.
- **2026-12-24 — Local builds run cargo directly on Windows.** `contrib/agent`
  depends on Perl `flock` and POSIX process groups and does not run on
  Windows. On a Windows development machine a single session runs `cargo`
  directly, one build at a time. This is a local exception, not a change to
  the rule for Linux and macOS.
- **2026-12-25 — Character keys belong to the platform's text input on
  Windows.** GPUI offers a key press to the application first and passes only
  an unhandled press to `TranslateMessage`, which is what combines a dead key
  with the next letter and what starts an input method's composition. The
  adapter handled every press, so neither worked, and Caps Lock was ignored
  because GPUI computes a key's character without it. The adapter now leaves
  a press unhandled when it types a character (no modifier, Shift, or AltGr;
  not Space or a named key) and remembers the key event it would have sent.
  When the text arrives through the input handler, text equal to what the
  press types by itself is forwarded as that remembered event, so ordinary
  typing, modifiers and key repeat are unchanged. One other character was
  composed and is forwarded as a key, so it acts as one in Normal mode. Longer
  text, an input method's commit, is pasted as on the other platforms. Chords
  never wait for a character message. With an input method on, its
  composition takes the keys in every mode, as in a terminal.
- **2026-12-25 — Frames are drawn on demand on Windows.** An idle window
  woke about 240 times a second, visible or minimized, because GPUI's frame
  thread asked every window to paint on every display refresh. The vendored
  backend now uses the wake that the Linux patch added to GPUI's core: a
  window that becomes dirty raises a request, and the frame thread sleeps
  until one arrives. The request is one per process, not per window, because
  the frame thread already paints every window and GPUI has one platform per
  process. The lost-device check, which ran on every refresh, runs before
  every frame and once a second while idle; a check on demand only would
  leave a window that lost its device stale until the next input. Figures are
  in the [desktop reference](../../reference/desktop-edition.md).
- **2026-12-25 — A session window shows media.** The Windows host now does
  what the Unix host does with a client's `native_media` capability
  ([#355](https://github.com/runyte/runyte/issues/355)). The Windows client
  announces it when it drives a window, for the first session and for every
  session a switch or a return reaches. On attachment the host sets the
  editor's native-media state from it and defers plugin presentation to the
  frames the window acknowledges; when the interactive client disconnects it
  clears both. So a console that attaches after a window gets the terminal's
  view of a retained media buffer, and a window that attaches after a console
  shows the pane again. The host applies `MediaNavigate`, `MediaView`,
  `MediaPages` and `DismissDocumentPreview` for a window and drops them
  without an error for a console, and it sends the editor's view requests
  (`MediaAction`) ahead of the frame they name. The client forwards what the
  window reports on every window event and hands each `MediaAction` to the
  window. The session protocol is unchanged: every message already existed and
  the shared transport already carried it. Applying the four requests and
  building the view requests moved to `cli/host_requests.rs`, which both hosts
  call, and `cli/attachment.rs` is now built on Windows as well. Three smaller
  things follow the Unix host with it. `FrameDrawn` from a window is a paint
  acknowledgement; input from a window that needs the person to have seen the
  current frame, such as a plugin approval, is dropped when it was made
  against an older one; and the host's health reports a window attachment as
  `window: true` with `drawn`, where it used to report every client as a
  console ([#356](https://github.com/runyte/runyte/issues/356) waits on
  `drawn`). A console attachment behaves as before. Opening launch targets in
  an already attached window (`OpenLaunchTargets`) is still not served on
  Windows; that is separate from media.
- **2026-12-25 — The window acceptance on Windows posts messages to its own
  window and reads that window's pixels.**
  ([#356](https://github.com/runyte/runyte/issues/356))
  `tests/native_window_windows.py` needs only Python. It sends characters as
  `WM_CHAR` and Enter and Esc as key messages, and reads the client area with
  `PrintWindow`, which returns the Direct3D content without focus, on a
  desktop in use and on a hosted runner. It therefore never moves the
  pointer, takes focus or touches the clipboard. The cost is what it does
  not cover: the system's own translation of key presses (layouts, dead
  keys, input methods), pointer input and the clipboard stay hands-on
  checks. Characters are posted, not key presses, because GPUI translates a
  posted key press to a character message that is queued behind keys posted
  after it; real presses cannot be overtaken that way.
  - *The host is started by the harness on CI.* A window starts its host
    outside every job object, and a runner step's job forbids that. With
    `--own-host` the harness starts `--serve --detached-host` itself, as the
    host's Rust tests do. The detached launch is then covered only by a run
    on a desktop.
  - *Readiness is the session list.* The harness waits for the attachment
    that the session list reports as a drawn window, which the Windows host
    reports since #355.
  - *It detaches before it stops the session.* Stopping a session with a
    window attached leaves that window on an error page
    ([#385](https://github.com/runyte/runyte/issues/385)).
- **2026-12-25 — The release archive is a zip with a launcher, unsigned.**
  ([#357](https://github.com/runyte/runyte/issues/357)) The archive
  `runyte-desktop-<tag>-x86_64-pc-windows-msvc.zip` holds the desktop
  executable as `runyte.exe`, the name the terminal archive uses, so the two
  archives give one command; `Runyte Desktop.exe`; the notices and the user
  guide. It has no `runed.exe`: the plain editor comes with the terminal
  archive.
  - *A launcher, not a GUI-subsystem editor.* The editor also runs in a
    terminal, where it must keep its console, and Windows decides the
    subsystem per executable. `Runyte Desktop.exe` is the
    `runyte-app-launcher` binary that the macOS bundle already uses, built
    for the GUI subsystem: it starts the editor beside it with `--window`,
    without a console and with the user's home folder as the working folder,
    passes its arguments on, and does not wait. A start from Explorer or a
    shortcut therefore shows no console window, not even briefly. A failure
    to start the editor is shown in a message box, because the launcher has
    no console to print to. It accepts `runyte-desktop.exe` beside it as
    well, so it works from a build directory.
  - *No signature.* The maintainer decided to publish the zip unsigned and
    without an installer. SmartScreen may ask before the first run; the
    installation guide says so. An installer with shortcuts and a file
    association is [#363](https://github.com/runyte/runyte/issues/363).
  - *Release job.* `release.yml` builds and checks the archive on
    `windows-latest` for a tag whose launcher source supports Windows, so
    older tags can still be published again without it. The check unpacks
    the zip and runs `check_package.py`, which drives the window acceptance
    against the packaged editor and through the launcher.

## Open questions

- Where an input method's candidate list opens and how its composition is
  shown ([#370](https://github.com/runyte/runyte/issues/370)).
- Packaging: an installer with a shortcut and a file association
  ([#363](https://github.com/runyte/runyte/issues/363)), and code signing.
- File arguments to a window launch in `mux` mode
  ([#387](https://github.com/runyte/runyte/issues/387)).
- A session stopped from outside while a window is attached
  ([#385](https://github.com/runyte/runyte/issues/385)).

## Validation record

### 2026-12-24 — first window on Windows

Windows 11 Home 26200, GTX 1050 and Intel UHD 630, MSVC 14.41, Windows SDK
10.0.22621, Rust 1.97.1, debug build. Driven with synthetic key input and
screen captures of the real window; state, account and local-data roots were
redirected with the `RUNYTE_TEST_*` fixture variables and an explicit
temporary `--config`.

- `--window --editor FILE`: first paint with bundled fonts and syntax
  highlighting; insert, `:w` (file contents verified on disk), `:q!`.
- `--window --ide FILE`: workspace status and Git branch shown; `:terminal`
  starts `cmd.exe` through ConPTY; typed commands run and their output is
  drawn; a second terminal opens.
- Clipboard: Ctrl-Shift-v pastes system clipboard text into a terminal;
  Ctrl-Shift-c copies the selection to the system clipboard.
- A PNG opens in an `[image]` pane and is drawn. A PDF with a standard font
  opens in a `[pdf]` pane and is rasterized by the helper. `:preview` of a
  Markdown buffer is drawn by the `--helper preview --serve` child, and that
  child exits when the window closes.
- Maximize and restore re-lay out the grid; a click places the caret on the
  clicked cell; the wheel scrolls; Ctrl-= enlarges the font.
- The first-run language-server permission prompt appears and takes input.
- `python tests/native_pdf.py --binary …\runyte-desktop.exe` passes with
  Poppler absent, before and after the helper job changes.
- A startup refusal (project state inside per-user storage) shows the error
  view; Alt-F4 closes it.
- Alt-F4 on an editor window closes it after the change above; `:qa!` with
  running terminals is refused, as designed.

Automated: `cargo fmt --check` passes. Clippy with warnings denied passes for
`--all-targets` and for the three desktop crates with `--all-targets`.
`cargo test -p runyte-native` passes 156 tests with 4 ignored,
`-p runyte-desktop` passes 7 and `-p runyte-preview` passes 18. In the main
crate, `cargo test -p runyte --lib` ran 5,531 tests with 67 ignored: 5,524
passed and 7 failed, and all 7 pass when rerun as described next.

- Four shell-filter tests (`pipe::windows::tests::failures_bounds_and_whole_job_budget`
  and three in `workspace::host::pipe::tests`) failed only in the parallel
  run on this 8-thread machine; both modules pass serially (20 passed).
- Three `cli::windows_frontend_acceptance::native_*` tests failed with
  `detached host configured layout changed before publication` because the
  test shell was itself running inside a Runyte terminal and its children
  inherited `RUNYTE_INTERNAL_WINDOWS_LAYOUT` and `RUNYTE_PARENT_CONTEXT`.
  With those variables removed, all three pass. A test run started from
  inside a Runyte session on Windows must clear them; the fixtures do not.

Not yet exercised on Windows at that point: drag resize, IME, high-DPI
changes, pointer selection in media and previews, image clipboard, persistent
sessions, a launch without a console, release builds, the main crate's
integration tests, and any window acceptance harness (`tests/native_window.py`
is X11-only). The next entry covers most of these.

### 2026-12-24 — sessions, icon, console, input and clipboard

Same machine and method. Processes that start a detached host were launched
outside the test shell's job object, which forbids breakaway and otherwise
makes host start fail with "cannot create detached host under the current
process/job policy".

- The maintainer used the window hands-on and accepted it; a copy with
  `Space c y` was pasted into another program.
- `--window --mux`: starts a detached host and attaches; a buffer edit and an
  integrated terminal work; Alt-F4 closes the window and the host stays; a
  second window reattaches and shows the same terminal; maximize and restore
  re-lay out; `:qa!` ends the window and the host. An image opens the "Open
  with" picker, as recorded under the decisions.
- Icon: the title bar shows the Runyte icon, and the shell's icon lookup for
  the executable returns it.
- Console: a window started with a console of its own has none afterwards,
  while a control console program keeps its console. In that window Git
  status is shown, `:terminal` starts `cmd.exe`, and no stray console window
  appears.
- AltGr: `zażółćąęśńź€` typed with left Ctrl plus right Alt, as a keyboard
  sends it, and with plain Ctrl+Alt, is inserted and saved correctly. Before
  the fix every such character was dropped.
- Dead key: the Polish layout's tilde followed by `a` inserts `~a`, not `ą`.
  Recorded as an open question.
- Resizing through several sizes down to an odd one re-lays out the grid; the
  window ran at 125% scaling (120 DPI).
- Image clipboard: a Shift-dragged region of an image pane copied with `y`
  reports "Copied image region", and the system clipboard then holds an image
  of the region's size.

Automated, on the final tree: `cargo fmt --check` passes. Clippy with warnings
denied passes for `--all-targets` and for the three desktop crates.
`cargo test -p runyte-native -p runyte-desktop -p runyte-preview` passes 157
tests with 4 ignored, 7 and 18. `cargo test -p runyte --lib` ran the 5,600
unit tests with the inherited session variables removed: all passed except
five shell-filter tests (`pipe::windows::tests::failures_bounds_and_whole_job_budget`
and four in `workspace::host::pipe::tests`), which again failed only in the
parallel run; both modules pass serially (20 passed). The change does not
touch that code. The new session-window acceptance test passes, and the
three `native_*` acceptance tests pass. The CI policy tests pass except the
POSIX file-mode test of the plugin host helper, which cannot pass on Windows.

Release build: `cargo build --release --locked -p runyte-desktop` succeeds in
about 29 minutes on the development machine, with Windows SDK 10.0.22621 and
no `fxc.exe` on `PATH`, so the shader compiler was found through the patched
lookup. The release window opens in `ide` mode, saves an edit that includes
AltGr letters, and runs a command in an integrated terminal. The executable is
about 105 MiB.

CI on the pull request: the new `native (windows-latest)` job passed in about
18 minutes without a cache. The Windows integration job caught one thing the
local runs had skipped: `tests/input_boundary.rs` lists the source files that
may name the terminal input library, and the scripted window of the new
acceptance test was not on the list. It is now; every other integration test
target passed there.

Not exercised locally: the main crate's integration tests under `tests/`
(CI runs them), per-monitor DPI changes, input methods, and any window on CI.

### 2026-12-25 — scaling changes, dead keys and input methods

Scaling. A `--window --ide` window was moved between a 125% monitor and a
150% one, twice in each direction, and resized on the 150% one, by
`SetWindowPos` without input. The window's DPI followed (120 and 144), the
client area scaled by 1.2 with the same text grid, and captures at each stop
show sharp text and intact borders. Typing after a change was not checked.

Text input, with the change above, in a debug build driven by synthesized key
presses on the Polish (programmers) layout and with the Microsoft Japanese
IME:

- Before the change: `n i h o n g o`, Space, Enter with the IME open typed
  `nihongo`. The same keys in a plain text widget produced `日本語`.
- After it, one Insert-mode run saved `abcąZą~x` and `日本語`: plain letters,
  AltGr-a, Shift-z, the dead tilde followed by `a`, the dead tilde followed
  by Space, and the IME composition committed with Enter.
- In Normal mode `f` followed by the dead tilde and `a` selected up to the
  first `ą`, and `d` deleted that selection.
- 216 characters sent 4 ms apart arrived complete and in order.
- With the IME open in Normal mode, `j` opened the candidate list instead of
  moving the cursor.
- The candidate list opened at the window's top-left corner in every case.

Not exercised: Caps Lock, a terminal pane, the command line, a session
window, and any input method other than the Japanese one.

### 2026-12-25 — media in a session window

A debug build opened a window on a session (`--window --mux DIRECTORY`,
detached host, temporary configuration and state). It was driven by messages
posted to that window and read back from captures of the window itself:

- `:open photo.png` showed the image fitted to the pane; `+` twice zoomed it
  from 332% to 519%.
- `:open paper.pdf` (two pages) showed page 1; PageDown showed page 2 and the
  status line counted it; `+` zoomed the page from 60% to 75%.
- `:preview` on a Markdown buffer showed the rendered document, and `i`
  returned to the source, where typed text arrived.
- The session list reported the attachment as `"window": true, "drawn":
  true`.
- After the window was closed with the image active, the session ran on
  with no attachment. A second window showed the image again and was again
  reported as a drawn window.

Not exercised by hand: pointer input in a media pane (Ctrl-wheel, panning),
a console attached between the two windows (the scripted acceptance test
covers it with a ConPTY console), a plugin view or approval prompt in a
session window now that presentation is deferred there, and a release
build.

### 2026-12-25 — the window acceptance

`tests/native_window_windows.py` ran against a debug build with media in a
session window (#355) in place, so its readiness wait used the session
list's drawn window:

- From a process outside every job object, with the window starting its
  host detached: the standalone and session scenarios passed.
- From a shell whose job forbids breakaway, with `--own-host`: both passed.
  Without `--own-host` that shell fails at the detached launch, as a runner
  step does.
- Before #355 the same scenarios passed three times in a row with a
  readiness wait that did not ask for the drawn report.
- On a hosted `windows-latest` runner the standalone scenario passed
  (workflow run 51777314568, before `--own-host` existed; the session
  scenario failed there at the detached launch).

Not exercised: the `--own-host` session scenario on a hosted runner; the
pull request's own run is the first.

### 2026-12-25 — the release archive

A debug build of `runyte-desktop` with the `app-launcher` feature was laid
out with `contrib/packaging/package.py windows` and checked. A copy zipped
and unzipped with the commands the release job uses passed the layout,
version and PDF checks as well.

- `check_package.py --window` accepted the layout, `runyte.exe --version`
  and the PDF helper, and ran the window acceptance against the packaged
  `runyte.exe`: the standalone, session and launcher scenarios passed, once
  from outside every job object with a detached host and once with
  `--own-host` from a shell whose job forbids breakaway.
- In the launcher scenario `Runyte Desktop.exe` was started with `--ide`
  and a file name. It exited with status 0, a window owned by the packaged
  `runyte.exe` appeared, no console window appeared in the following 1.5 s,
  and text typed in the window was saved to the named file.

The launcher check first failed: in `ide` mode the editor said the named
file was outside its own folder. The folder was compared in its resolved,
extended-length spelling against the file's typed path. The comparison now
ignores that prefix and ASCII case on Windows; the same refusal would have
met a file dropped on the launcher or passed by "Open with".

With `--mux` and a file name the launcher's window showed "persistent
attachment does not accept file targets or --init". The Windows client
refuses targets before it connects and the Windows host does not serve the
request that opens them after attachment, which the Unix host has
([#387](https://github.com/runyte/runyte/issues/387)). The installation
guide states the limit.

Not exercised: the release job itself (it runs for a tag), a release build
of the archive, a start by double-click in Explorer, a file dropped on the
launcher by hand, and SmartScreen on a downloaded copy.
