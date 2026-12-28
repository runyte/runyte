# Local patch

Source: crates.io `gpui` 0.2.2 by Zed Industries, Inc., Apache-2.0
(`LICENSE-APACHE`, unchanged). Upstream repository:
<https://github.com/zed-industries/zed>. The published archive is copied
as-is except for the changes listed here; `Cargo.toml.orig` and
`.cargo_vcs_info.json` are retained as provenance. Each modified source file
carries a notice at its top.

To audit the copy, compare it with the registry archive:

```sh
diff -r ~/.cargo/registry/src/*/gpui-0.2.2 vendor/gpui
```

The expected differences are the files below, this document, the removed
`examples/` directory and the removed `.cargo-ok` registry marker.

## Removed

- `examples/` (4.8 MB) and the thirty `[[example]]` entries in `Cargo.toml`.
  They are GPUI's own demonstration programs and are not built by Runyte.

## On-demand frames on Linux

GPUI 0.2.2 draws only when the platform asks for a frame: X11 runs a timer at
the display refresh rate for every visible window, and Wayland requests a new
`wl_surface.frame` callback on every frame. A window made dirty by input
therefore waited up to a full refresh interval before it was drawn, and an
idle window kept waking at the refresh rate.

- `src/window.rs`: `WindowInvalidator` can hold a platform wake. It is called
  when the window becomes dirty (`set_dirty(true)` or `invalidate_view` from a
  clean state) and when `Window::on_next_frame` registers a callback. The wake
  only schedules work on the platform event loop; drawing never happens
  re-entrantly inside an entity update.
- `src/platform.rs`: `PlatformWindow::frame_waker` returns that wake. The
  default is `None`, so macOS, Windows and the test platform keep their own
  frame sources unchanged.
- `src/platform/linux/x11/{client,window}.rs`: the periodic refresh timer is
  replaced by a per-window scheduler. A dirty window is drawn on the next
  event-loop iteration (through a `calloop` ping) when no frame was drawn
  during the last refresh interval, and one interval after the previous drawn
  frame otherwise. A wake raised while a frame runs (an animation, a
  next-frame callback, an effect flushed after drawing) is paced from that
  frame's start, so frames never exceed the refresh rate and a self-renewing
  next-frame callback cannot spin. Visibility still gates drawing; a window
  that becomes visible is drawn and presented once. `Expose` schedules a
  presenting frame.
- `src/platform/linux/x11/client.rs`: X events that libxcb queued while GPUI
  waited for a reply are drained after every event-loop iteration. The
  periodic refresh used to drain them on each tick.
- `src/platform/linux/x11/window.rs`: the Vulkan surface uses a dedicated X
  connection. The WSI waits for Present events on the connection it is given,
  from its own thread; on GPUI's connection those waits read input events into
  libxcb's queue without making the socket readable, so the event loop slept
  with key presses pending until unrelated activity woke it.
- `src/platform/linux/wayland/{client,window}.rs`: a dirty window is drawn on
  the next event-loop iteration unless a frame callback is pending, in which
  case the callback draws it. Nothing is drawn before the first configure is
  acknowledged; that configure draws the window, as upstream. A frame callback
  is requested for a frame that is presented, and for a frame during which
  another frame was requested, so such requests wait for the compositor. An
  interactive resize that sets GPUI's resize throttle schedules a frame,
  because only a frame clears the throttle. Every later configure schedules a
  frame as well: GPUI commits the surface when a frame completes, even when
  nothing was drawn, and that commit applies the acknowledgement and window
  geometry of a configure that changed no size.

## On-demand frames on Windows

GPUI 0.2.2 runs a thread that waits for every display refresh and then asks
every window to paint. An idle window therefore woke that thread and the main
thread at the refresh rate, and stayed that way when minimized.

- `src/platform/windows/vsync.rs`: `FRAME_REQUESTS` holds one pending frame
  request for the process. GPUI has one platform per process, and the frame
  thread asks every window to paint, so the request is not per window.
- `src/platform/windows/window.rs`: `frame_waker` raises that request, through
  the `WindowInvalidator` wake described above. Installing the frame callback
  raises it too, for a window that became dirty before it could draw.
- `src/platform/windows/platform.rs`: the frame thread sleeps until a request
  is raised. The first request after an idle period is served at once; while
  requests keep coming they are served one refresh interval apart, so frames
  never exceed the refresh rate and a self-renewing next-frame callback cannot
  spin. The thread looked for a lost graphics device on every refresh; it now
  looks before every frame and once a second while idle.
- `src/platform/windows/events.rs`: restoring a minimized window raises a
  request, because a minimized window has no frame callback and drops the
  requests made meanwhile. `WM_PAINT` from the system still draws a dirty
  window, as before.

## Presentation without changes

- `src/window.rs`: GPUI presents the retained scene again on every frame
  request for one second after any input, to keep variable-refresh displays
  from lowering their rate. `Window::present` re-renders the whole scene on the
  GPU. On platforms that draw on demand a frame is requested only when
  something changed, so the rule is skipped there; platforms with a periodic
  frame source keep it.

## Layout engine version

- `Cargo.toml`: `taffy` is raised from `=0.9.0` to `=0.9.2`. Taffy 0.9.0 requires
  `grid` 0.18, which GHSA-38c5-483c-4qqp affects; 0.9.2 accepts `grid` 1.0.1,
  where it is fixed. Taffy allows any `grid` 1.x, so the workspace `Cargo.lock`
  is what keeps the fixed release. Taffy never calls the affected
  `Grid::expand_rows`, and GPUI compiles against 0.9.2 without source changes.
- Layout differs from 0.9.0 in three ways. An absolutely positioned child is
  measured first and then laid out with its final size, so content inside a
  child without a fixed size sees that size. A flex item with auto margins on
  its cross axis is no longer stretched. A bounds check in grid placement is
  corrected.

`Cargo.toml.orig` and the packaged `Cargo.lock` still name the original versions:
the first is provenance, and Cargo does not read the lock of a path dependency.
Drop this change when GPUI itself requires a Taffy release without the affected
`grid`.

## D-Bus crates on Linux

GPUI 0.2.2 reaches D-Bus through `zbus` 5, by way of `ashpd` 0.11 (desktop
portals) and `oo7` 0.5 (the desktop keyring). RUSTSEC-2026-0724 affects every
`zbus` release before 6.9.0: a message with a header field that `zbus` does not
know cuts the program off from the bus.

- `Cargo.toml`: `ashpd` is raised from 0.11 to 0.14.3, the first line of
  releases built on `zbus` 6. Its `async-std` feature no longer exists; the
  `async-io` feature takes its place, and the portals GPUI uses are named as
  features (`file_chooser`, `open_uri`, `settings`). With `async-io`, `zbus`
  drives a connection from a helper thread of its own, so the calls still work
  under GPUI's executors.
- `Cargo.toml`: `oo7` is removed. Its releases built on `zbus` 6 (0.7.x)
  require Rust 1.95, the desktop crates declare 1.92, and Runyte stores no
  credentials through GPUI.
- `src/platform/linux/platform.rs`: `write_credentials`, `read_credentials` and
  `delete_credentials` return an error that says credential storage is not
  supported. Nothing in Runyte calls them.
- `src/platform/linux/platform.rs`: `ashpd` 0.14 has its own `Uri` type in
  place of `url::Url`. A URI to open is checked by `ashpd::Uri::parse`, which
  only rejects an empty string, one without a colon and one that starts with a
  colon. The URI is no longer normalised: the portal, and the opener programs
  tried after it, receive the string as given. A URI that the file chooser
  returns is turned into a path by `portal_file_path`, which parses it with
  the same `url` crate as before, reached through `http_client::Url`. One that
  names no local file is left out, as before; one that does not parse is left
  out too, where it used to fail the whole answer.

GPUI 0.3.0 does not help here: its Linux platform crate requires `ashpd` 0.13,
which is still built on `zbus` 5. Drop this change when GPUI itself requires
`ashpd` and `oo7` releases built on a `zbus` without the advisory; restore the
keyring calls then if Runyte has come to need them. As with Taffy,
`Cargo.toml.orig` and the packaged `Cargo.lock` still name the original
versions.

`zbus` 6.9.0 requires `libc` 0.2.191 or later, which `xattr` 0.2.3 does not
compile against on Linux. GPUI brings `xattr` through its HTTP client, so the
workspace builds `xattr` from the patched copy in `vendor/xattr`; see
`vendor/xattr/RUNYTE-PATCH.md`.

## Build hygiene

- `src/taffy.rs`: two float literals are written as `f32`. The compiler already
  inferred `f32` through a fallback that is being phased out; behaviour is
  unchanged. As a path dependency, GPUI's warnings are no longer capped, and
  the native CI build requires a warning-free build.

Remove this patch when upstream GPUI draws on demand on Linux and Windows, or
replace it with a fork if further GPUI changes accumulate.

## Shader compiler lookup on Windows

A release build compiles the Direct3D shaders with `fxc.exe` from the Windows
SDK. GPUI 0.2.2 looks for it in `GPUI_FXC_PATH`, on `PATH`, and then in SDK
version 10.0.26100 only, so a machine with any other SDK version failed with
`Failed to find fxc.exe` outside a developer command prompt.

- `build.rs`: the last step uses the newest SDK version under
  `Windows Kits\10\bin` that has the compiler for the build machine's
  architecture. The first two steps are unchanged.

## Native cell scene reuse

- `src/window.rs`: `SceneCache` and `Window::paint_cached_scene` expose a
  draw-only subset of GPUI's existing previous-scene replay. Runyte uses it for
  unchanged cell rows, avoiding repeated raster-bound and sprite-atlas lookups.
  Each handle contains only indices into the immediately preceding window frame;
  no extra scene, glyph layout, or texture is retained. Window identity, frame
  generation, scale, clipping and opacity must match. The caller
  also verifies row content and placement. Replay recalculates draw order using
  the current scene, preserving original layer operations. Input handlers,
  element states and layout registrations must not be placed inside this cache.
  The normal input handler and frame acknowledgement remain outside it.

The scheduling patch and the draw-only replay API are independent. Removing the
Linux scheduling changes after an upstream update must retain the replay API
until Runyte's cell painter has an equivalent upstream interface.

## Layered scene replay

- `src/scene.rs`: recorded primitives inside an active destination layer reuse
  their existing nonempty clipping result. Their stored bounds and content mask
  are unchanged; the layer supplies the new draw order. Unlayered primitives and
  layer starts retain bounds-tree insertion. A shared insertion helper still
  assigns fresh path IDs, populates typed draw arrays, and records operations
  for subsequent frames. This does not reuse old draw-order values.
- `src/scene/replay_tests.rs`: compare production replay with the original replay
  algorithm for masks, nested/empty layers, destination depth, every Linux
  primitive type, path IDs, and subsequent-frame semantics. An ignored CPU-only
  release benchmark alternates both implementations in one binary. The temporary
  standalone runner is prepared by `benchmarks/gpui_replay.py`; it does not add
  GPUI or its test dependencies to the Runyte workspace.
