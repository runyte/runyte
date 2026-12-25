# Native desktop integration

For edition selection, system dependencies and installation, start with
[INSTALLATION.md](../../INSTALLATION.md). This guide covers desktop registration,
package construction and macOS signing.

Desktop packages contain one editor executable with PDF and document preview
helpers linked into it. Build it from the checkout:

```sh
cargo build --release --locked -p runyte-desktop
```

The packaging tool uses this existing binary. The desktop crates share the
workspace lockfile. Ordinary terminal builds do not compile the preview engine.

## Linux

The release workflow builds desktop archives for Linux x86-64 and ARM64:
`runyte-desktop-v<version>-<target>.tar.xz`, where `<target>` is
`x86_64-unknown-linux-gnu` or `aarch64-unknown-linux-gnu`. Both use Ubuntu 24.04
(glibc 2.39 or newer), separately from the terminal archives and curl installer.
They require the native runtime libraries and a working Vulkan driver described
in [INSTALLATION.md](../../INSTALLATION.md#linux-desktop-dependencies). Both architectures run the same window/preview
acceptance before publication.

Extract the archive to its final location and run `./runyte --window --editor`. Preview runs through the packaged executable. From that extracted directory, register a desktop launcher:

```sh
python3 contrib/packaging/package.py linux --binary ./runyte
```

To construct the same directory layout from a checkout:

```sh
python3 contrib/packaging/package.py linux --binary target/release/runyte-desktop \
  --output /tmp/runyte-desktop
```

`--output` must name a new directory. The package includes the editor,
`runed`, notices, the installation and user guides, icons and the desktop registration script.

Register the launcher and icon for the current desktop account:

```sh
python3 contrib/packaging/package.py linux --binary target/release/runyte-desktop
```

The helper writes `com.runyte.Runyte.desktop` under
`${XDG_DATA_HOME:-~/.local/share}/applications` and SVG/PNG icons into the
matching `icons/hicolor` directories. It refreshes desktop/icon caches when
the standard cache tools are installed. `--data-dir <directory>` selects a
different installation root, useful for packaging and isolated checks. The
launcher stores the binary's absolute path; register it again after moving
the binary. It opens `--window --graphical-launch`, accepting file arguments. An escaped
absolute `Path=` records the effective account’s home directory rather than
trusting inherited `HOME`. Register again after changing that account path. Running
`runyte --window` directly follows the configured `mode`, as a bare `runyte` does.

On Wayland, the desktop finds the icon through this installed entry and the
window's matching application ID. Install it before opening a fresh window.
GPUI 0.2.2 has no Wayland toplevel-icon setter, so an unregistered executable
can still receive the compositor's generic icon. Desktop grouping and the
places where icons appear remain compositor policy.

On X11, Runyte also sets `_NET_WM_ICON` for its own window, independently of
desktop registration. The bounded, single startup scan matches both process
ID and window class. It does not poll, write desktop files or alter another
application's icon. Failure leaves the editor usable.

## macOS

On a Mac, build both slices with the macOS 11 deployment floor, then combine
both the editor and its native launcher:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --locked \
    -p runyte-desktop --features app-launcher --bins --target "$target"
done
mkdir -p target/universal
for binary in runyte-desktop runyte-app-launcher; do
  lipo -create "target/aarch64-apple-darwin/release/$binary" \
    "target/x86_64-apple-darwin/release/$binary" -output "target/universal/$binary"
done
python3 contrib/packaging/package.py macos --binary target/universal/runyte-desktop \
  --launcher target/universal/runyte-app-launcher --output /tmp/Runyte.app
python3 contrib/packaging/check_package.py /tmp/Runyte.app
```

Both inputs must contain ARM64 and x86-64 slices. Acceptance checks both
executables' deployment floor with `vtool` and rejects non-system dynamic
libraries with `otool`, including accidental Homebrew links.

The helper refuses to replace an existing bundle. It copies the editor into `Contents/MacOS`, alongside the
native `RunyteLauncher` launcher, relative `runed` link, ICNS icon and project/dependency/font notices. The launcher changes to the account home, selects
`--window --graphical-launch`, forwards its original directory for relative file
arguments, and starts the editor with the account's
[login shell environment](#login-shell-environment). It then appends
`/opt/homebrew/bin` and `/usr/local/bin` to `PATH` when they are absent, so the
usual Poppler installations remain discoverable from Finder. Fonts are embedded in the binary. The bundle has identifier
`com.runyte.Runyte`, `CFBundleExecutable = RunyteLauncher`, a macOS 11 minimum, and
declares its icon through `CFBundleIconFile`. A leading Finder `-psn_*` argument
is discarded; other arguments remain intact.

This is an unsigned local-development bundle, not a notarized distribution.
Bundle structure and resources are tested on Linux; Finder/Dock icon behavior
and the native macOS window remain to be verified on macOS. Every window launch
sets the running application's Dock and Cmd-Tab icon from the embedded ICNS,
including terminal, `runed` and source-build launches. An unbundled launch keeps
the executable name in the menu bar and switcher; the executable file's Finder
icon is unchanged. Manual acceptance must check the Dock and Cmd-Tab icons for
these launch forms and for `Runyte.app`. Finder file-open events are not
integrated; open documents inside the editor or pass paths when invoking the bundled binary from a terminal.

## Windows

On x86-64 Windows 11, build the editor and its launcher, then lay out the
folder that a release compresses into
`runyte-desktop-vX.Y.Z-x86_64-pc-windows-msvc.zip`:

```powershell
cargo build --release --locked -p runyte-desktop --features app-launcher --bins
python contrib\packaging\package.py windows --binary target\release\runyte-desktop.exe `
  --launcher target\release\runyte-app-launcher.exe --output $env:TEMP\runyte-desktop
python contrib\packaging\check_package.py $env:TEMP\runyte-desktop --window
```

The helper refuses to replace an existing folder. It copies the editor as
`runyte.exe`, the name the terminal edition and the user guide use, and the
launcher as `Runyte Desktop.exe`, with the documentation, the example
configuration, the PowerShell wrapper and the project, dependency and font
notices. A zip archive holds no links and the editor is large, so there is no
`runed.exe` copy; `runyte --editor` is the same program.

The editor is a console program, because it also runs in a terminal. Started
from Explorer it would show a console window before its own. The launcher is
a program of the graphical subsystem that starts the editor beside it with no
console window, in the account's home folder, with `--window
--graphical-launch` and its original directory for relative file arguments,
and then exits. It looks for `runyte-desktop.exe` first, the editor's name in
a build directory, where `runyte.exe` is the terminal edition, and then for
`runyte.exe`. A launch it cannot complete shows a message box, as it has no
console to write to.

`check_package.py` rejects missing and extra files, runs the packaged editor's
version and PDF checks, and with `--window` runs
`tests/native_window_windows.py` against the packaged editor and launcher: a
standalone window, a session window, and a launch through the launcher that
must open the window with no console window. Add `--own-host` in a shell or
CI step whose job object forbids the detached session host a window starts.
The executables are unsigned.

## Login shell environment

LaunchServices starts an application with launchd's environment, which no
login startup file has touched: `~/.zprofile`, `/etc/zprofile` (and with it
`path_helper`), `~/.bash_profile` and the like never ran. Before it starts the
editor, the launcher therefore runs the account's shell as an interactive login
shell (`-l -i -c`) in the account home and takes its environment. Everything
the editor starts inherits it: integrated terminals, a persistent session host,
language servers and Git discovery. A terminal then shows what a new
Terminal.app window would.

- The shell is `$SHELL` when it names an executable, otherwise the account's
  shell from the user database; `SHELL` is set to it when it was missing.
  `sh`, `bash`, `zsh`, `ksh`, `mksh`, `oksh`, `dash`, `yash` and `fish` are
  asked. The C shells and unrecognized shells are not, and keep the inherited
  environment.
- Startup files run with stdin and stderr closed, in a process group of their
  own, with `RUNYTE_RESOLVING_ENVIRONMENT=1` set so they can skip work only an
  interactive session needs. Only output between two random delimiters is
  read, at most 2 MiB of it.
- A shell that has not reported its environment within 3 seconds is killed
  with its process group. Any failure leaves the inherited environment in use
  and notes the reason on the launcher's stderr; no value is ever logged.
- `TERM`, `COLORTERM`, `XDG_RUNTIME_DIR`, the shell's own `PWD`, `OLDPWD`,
  `SHLVL` and `_`, and any `RUNYTE_*` variable the launcher inherited keep
  their inherited value, set or unset. A `RUNYTE_*` variable only a startup
  file sets is kept.
- The window appears only after the capture, so a slow startup file delays it
  by as long as the shell takes, up to the timeout. See the
  [startup register](../../context/reference/startup-performance.md).
- A running persistent session host keeps the environment it started with;
  `:session-stop` or `runyte --session-restart` picks up changed startup files.
  Launches from a shell, and the Linux desktop entry, are unchanged.

## Graphical startup

Both launchers honor the configured `mode`: IDE and mux open the home workspace,
while `mode: editor` keeps ordinary file opening without workspace services,
including new files beneath nonexistent directories. With file arguments in
IDE or mux, workspace discovery starts from the first file’s directory (or a directory
argument itself). Every relative file argument is resolved against the original
launcher directory before this choice. Terminal launch behavior is unchanged.

A graphical mux launch starts or attaches its workspace host, then opens the
files through its authenticated native attachment. Initial caret positions,
duplicate paths, and native media follow the same rules as standalone windows.
Targets are sent once; switching or reconnecting does not reopen them or reset
carets. An already attached interactive client still prevents a second attachment.

Startup refusals, including root workspace modes, unusable state storage and
invalid configuration, stay in the native window until close. Invalid
configuration uses default presentation settings; no replacement editor or
workspace services are started after refusal. If the platform cannot create a
window, the diagnostic remains on stderr. Finder file-open Apple Events remain
outside this integration.

Manual macOS acceptance remains required: launch from Finder into the account
home in each configured mode, check an integrated terminal’s directory and
that a variable exported only from `~/.zprofile` reaches it, close
and relaunch mux to verify the same retained host, and verify editor mode and a
retained startup refusal. Headless bundle checks do not establish these results.

## macOS distribution tools

The release workflow signs, notarizes and staples `Runyte.app` and the disk
image itself, from Developer ID and App Store Connect credentials held in
encrypted repository secrets; the
[release runbook](../../context/reference/releasing.md#macos-signing-secrets)
describes them. The same tools work on a Mac whose login keychain holds a
Developer ID Application identity and a notarytool profile, for example to
check a packaging change before tagging:

```sh
python3 contrib/packaging/sign_macos.py app --dry-run \
  --identity "Developer ID Application: Example (TEAMID)" --notary-profile runyte-notary /tmp/Runyte.app
python3 contrib/packaging/package.py dmg --app /tmp/Runyte.app --output /tmp/Runyte-VERSION.dmg
python3 contrib/packaging/sign_macos.py dmg --dry-run \
  --identity "Developer ID Application: Example (TEAMID)" --notary-profile runyte-notary /tmp/Runyte-VERSION.dmg
python3 contrib/packaging/sign_macos.py verify --dry-run /tmp/Runyte.app /tmp/Runyte-VERSION.dmg
```

Replace the example identity/version and omit `--dry-run` to sign. `--identity`
also accepts the certificate's SHA-1 hash, and `--keychain PATH` confines the
identity and profile lookups to one keychain file, as the workflow does with its
temporary keychain. The scripts never obtain credentials from files or
environment variables. Rejected notarization fetches the submission log and
fails before stapling. The disk-image tool refuses an existing output, stages
`Runyte.app`, `Applications` → `/Applications`, `README.md` and `INSTALLATION.md`, then creates a UDZO
image. CI checks each image by mounting it read-only and detaching. Manual
quarantine, Finder, window, PTY, PDF, preview and update acceptance is still
needed for the first signed release and after packaging or signing changes,
as specified in the release runbook.

## Artwork and checks

`resources/logo/runyte_logo.svg` remains the source of the mark. Generated desktop icons
retain its charcoal fill and geometry, with a light rounded backplate to
preserve contrast on dark panels. Regenerate with Python and `rsvg-convert`:

```sh
python3 contrib/packaging/render_icons.py
python3 -m unittest discover -s contrib/packaging -p 'test_*.py'
cargo test -p runyte-native --lib icon
```

`check_package.py` runs the real document engine from the packaged helper:

```sh
python3 contrib/packaging/check_package.py /tmp/runyte-desktop
# Use a dedicated X11 display: the test owns its clipboard.
xvfb-run -a -s '-screen 0 3200x1800x24' \
  python3 contrib/packaging/check_package.py /tmp/runyte-desktop --window
```

The release job runs this against the extracted archive before upload. The window
check invokes `:preview` through the packaged editor, exercising internal helper
launch, rendering, scrolling, selection/copy and return to source. In a persistent
session it also switches workspaces and reattaches a window.
Native CI also constructs a macOS bundle and runs its headless engine checks;
this does not establish macOS window acceptance.

The X11 acceptance harness in `tests/native_window.py` checks the real
`WM_CLASS` and `_NET_WM_ICON` properties, including the expected ARGB colors.
Run it only on an isolated display, as described in the native-window record.

The platform contracts are the [desktop entry specification](https://specifications.freedesktop.org/desktop-entry/latest-single/),
the [XDG application ID](https://wayland.app/protocols/xdg-shell#xdg_toplevel:request:set_app_id),
the [X11 icon property](https://specifications.freedesktop.org/wm/latest/ar01s05.html)
and Apple's [bundle structure](https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/BundleTypes/BundleTypes.html).
