# Installing Runyte

Choose an edition, install it, then set up your shell. For editor commands and
configuration, see the [user guide](docs/user-guide/README.md).

- [Choose an edition](#choose-an-edition)
- [Terminal edition](#terminal-edition): Linux/macOS install script, archives, Cargo and [Windows](#windows)
- [Desktop edition](#desktop-edition): Linux archives and the macOS disk image
- [Build from source](#build-from-source): package names and system dependencies
- [Shell and external-editor setup](#shell-and-external-editor-setup): `PATH`,
  `EDITOR` and `VISUAL` on [Linux](#linux-setup), [macOS](#macos-setup) and
  [Windows](#windows-setup)
- [Optional tools](#optional-tools)
- [Update or uninstall](#update-or-uninstall)

## Choose an edition

The **terminal edition** provides the editor, terminal UI, Git, language
services, integrated terminals, plugins and MCP. The **desktop edition** adds
the window, native clipboard, image/PDF viewing and document preview. It also
provides the terminal frontend, so you can use one desktop installation for both.

| | Terminal edition | Desktop edition |
| --- | --- | --- |
| Platforms | Linux, macOS, Windows 11 | Linux, macOS; Windows 11 from source |
| Prebuilt archives | Linux/macOS x86-64 and ARM64; Windows x86-64 | Linux x86-64 and ARM64; macOS universal (Apple silicon and Intel) |
| Linux archive requirement | glibc 2.35 or newer | glibc 2.39 or newer; Vulkan driver and desktop libraries |
| Source-build toolchain | Rust 1.89 or newer and a C compiler | Current stable Rust, at least 1.92; platform dependencies below |
| Approximate executable size | 56 MB | 107 MB |

Sizes are stripped Linux x86-64 release measurements, not download sizes. Linux
release archives target glibc. Alpine and musl are not supported. The desktop
edition targets macOS 11 or later. Releases after v0.4.1 include a universal
`Runyte.app`, signed with a Developer ID and notarized by Apple, as a disk
image and as an archive. Windows requirements are [listed below](#windows).

**Both distributions install an executable named `runyte`.** Run
`runyte --version` to see its version and edition. `runyte --window` opens the
desktop window. Without `--window`, either edition runs in a terminal.

Cargo package names describe how the source is organized:

| Package | Role | Build output |
| --- | --- | --- |
| `runyte` | Shared editor core and terminal-edition executable | `target/release/runyte` |
| `runyte-desktop` | Desktop executable, including the terminal frontend, window and internal helpers | `target/release/runyte-desktop` |
| `runyte-native` | Library for the window, clipboard, media and PDF helpers | No standalone program |
| `runyte-preview` | Library for the document-preview engine | No standalone program |

The desktop build has a different filename so both editions can coexist in
`target/`. Desktop packaging installs that executable as `runyte`. You do not
install the native or preview libraries separately.

## Terminal edition

### Install script (Linux and macOS)

On x86-64 or ARM64 Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/runyte/runyte/main/install.sh | sh
```

Run the same command again to update. The script selects the release for your
machine, verifies its SHA-256 checksum, and installs `runyte` in `~/.local/bin`
without sudo. It also creates `runed -> runyte` unless an unrelated `runed`
already exists. It does not change configuration or shell startup files. A
failed download, checksum or extraction leaves the existing editor intact. If
the `runyte` it would replace is the desktop edition, the script updates the
desktop edition instead. `--terminal` switches that installation to the
terminal edition. `--desktop` installs the [desktop
edition](#install-script-desktop-edition).

You need `curl`, `tar` with xz support, `sha256sum` or `shasum`, and standard Unix
utilities. Some distributions package xz separately as `xz-utils` or `xz`.
Linux requires glibc 2.35 or newer. The macOS terminal binaries are unsigned
and unnotarized. The script does not change Gatekeeper settings.

To inspect the script and select a version or install directory:

```sh
curl -fsSL https://raw.githubusercontent.com/runyte/runyte/main/install.sh -o install.sh
less install.sh
sh install.sh --version X.Y.Z --install-dir "$HOME/.local/bin"
```

Replace `X.Y.Z` with a release version. Leave out `--version` for the latest
release. Use an absolute install directory and keep that directory when
updating. Historical archive names are supported. The installer refuses a
symlink or directory at the destination `runyte` path. The exception is an
absolute link into a `Runyte.app`, such as the one it creates for the macOS
desktop edition.

### Release archives

Download the archive for your edition, OS and CPU, together with `SHA256SUMS`,
from [GitHub Releases](https://github.com/runyte/runyte/releases).

| Platform | Terminal archive name |
| --- | --- |
| Linux x86-64 | `runyte-terminal-vX.Y.Z-x86_64-unknown-linux-gnu.tar.xz` |
| Linux ARM64 | `runyte-terminal-vX.Y.Z-aarch64-unknown-linux-gnu.tar.xz` |
| macOS Intel | `runyte-terminal-vX.Y.Z-x86_64-apple-darwin.tar.xz` |
| macOS Apple silicon | `runyte-terminal-vX.Y.Z-aarch64-apple-darwin.tar.xz` |
| Windows x86-64 | `runyte-terminal-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

Replace `X.Y.Z` with the release version. Older releases use the `runyte-`
prefix instead of `runyte-terminal-`.

Compute the downloaded archive's digest with `sha256sum ARCHIVE` on Linux,
`shasum -a 256 ARCHIVE` on macOS, or `Get-FileHash -Algorithm SHA256 ARCHIVE`
in PowerShell. Compare the complete digest with that archive's entry in
`SHA256SUMS`. These checks show the file matches the release manifest. They are
not independent signatures.

Extract the archive in a place you intend to keep. It unpacks into one
directory named after the release, such as
`runyte-terminal-X.Y.Z-x86_64-unknown-linux-gnu`, which contains `runyte`,
`runed`, configuration examples and licence material. Add that directory to
`PATH`, or link the executables into a directory already on `PATH`, as the
[setup steps](#shell-and-external-editor-setup) for your system describe. On
Windows, use the [Windows steps](#windows). On macOS, terminal executables are
unsigned and unnotarized.

### Install with Cargo

Install [Rust through rustup](https://rustup.rs/) and a C compiler. You need
Rust 1.89 or newer. The C compiler builds the bundled Tree-sitter grammars. On
Windows, use the MSVC toolchain described [below](#windows).

```sh
cargo install runyte --locked
```

Keep `--locked` to use the dependency versions tested with the release. Cargo
installs the terminal edition as `~/.cargo/bin/runyte` by default. It does not
install the desktop edition or a `runed` link. See
[quick edits](#quick-edits-and-optional-shell-integration) to add the link.

### Windows

The terminal edition supports x86-64 Windows 11 24H2 or later in Windows
Terminal. Download and verify the Windows ZIP, then extract it. The ZIP holds
one folder named after the release, such as
`runyte-terminal-X.Y.Z-x86_64-pc-windows-msvc`, and `runyte.exe` and
`runed.exe` are inside that folder. Move the folder to a stable location under
a name without the version, such as `C:\Tools\Runyte`, so that
`C:\Tools\Runyte\runyte.exe` exists and the location stays the same when you
update.

Add the folder that contains `runyte.exe` to your user `PATH`, following the
[Windows setup](#windows-setup) steps. Then open a new terminal and run
`runyte --version`.

The executables are unsigned. The ZIP includes `runyte.exe` and `runed.exe`, but
does not bundle the x64 Microsoft Visual C++ runtime (`VCRUNTIME140.dll`). If
needed, install the [x64 Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist).

Source builds and Cargo installation need Rust 1.89 or newer with the MSVC
toolchain, Visual Studio Build Tools with C++ support, and the Windows SDK.
From a source checkout:

```powershell
cargo build --release --locked
.\target\release\runyte.exe --editor README.md
```

See [Windows support](docs/user-guide/install-and-run.md#windows-support) for feature differences
and validation limits.

## Desktop edition

Prebuilt desktop packages are published for Linux, macOS and x86-64
Windows 11. The Windows archive starts with the first release after 0.6.0;
for 0.6.0, build the desktop edition from source, as
[Windows desktop build](#windows-desktop-build) describes.

### Install script (desktop edition)

The [install script](#install-script-linux-and-macos) installs the desktop
edition with `--desktop`:

```sh
curl -fsSL https://raw.githubusercontent.com/runyte/runyte/main/install.sh | sh -s -- --desktop
```

Later runs of the same script, with or without `--desktop`, update the desktop
edition, because the script keeps the edition it finds installed. Pass
`--terminal` to switch back.

- **Linux:** the script checks for glibc 2.39 or newer and the window's XCB and
  XKB libraries (in the loader cache or `LD_LIBRARY_PATH`) before downloading.
  It then installs `runyte` and `runed` in `~/.local/bin`, as for the terminal
  edition. With Python 3 it also registers the launcher and icons for your
  desktop account, as described below. Without Python 3, `runyte --window`
  still works.
- **macOS 11 or later:** the script checks that the downloaded app has the
  Runyte release team's Developer ID signature and passes Gatekeeper. It
  installs `Runyte.app` in `~/Applications` and links `~/.local/bin/runyte` to
  the app's executable. To choose another directory, use
  `--app-dir /absolute/path`, for example `--app-dir /Applications`. Updates
  replace the app in the directory it was installed in. If the new app cannot
  be put in place, the previous one is restored. Switching back with
  `--terminal` leaves the app in place.

If the script cannot tell which edition an existing `runyte` is, because its
`--version` fails, it asks you to choose with `--desktop` or `--terminal`.

### Linux release archives

Download `runyte-desktop-vX.Y.Z-x86_64-unknown-linux-gnu.tar.xz` or
`runyte-desktop-vX.Y.Z-aarch64-unknown-linux-gnu.tar.xz` from
[GitHub Releases](https://github.com/runyte/runyte/releases). Verify the checksum
as described under [release archives](#release-archives).

The archives require glibc 2.39 or newer (for example, Ubuntu 24.04), a graphical
desktop and a working Vulkan driver. The window uses Fontconfig, FreeType, XCB,
XKB and Wayland libraries. The [Linux dependency lists](#linux-desktop-dependencies)
below include these libraries together with the tools needed for source builds.

Extract into a permanent directory, then run these commands from that directory:

```sh
./runyte --version
./runyte --window --editor
python3 contrib/packaging/package.py linux --binary ./runyte
```

The last command registers the launcher and icons for your desktop account. It
needs Python 3. Registration supplies the window icon on Wayland. It records
the executable's absolute path, so register again if you move the installation.
The launcher opens your account home in the configured mode. IDE and mux use
the home workspace with integrated terminals. In these modes, file arguments
choose the first file’s directory for workspace discovery. Editor mode keeps
ordinary file opening. To select persistent mode explicitly, launch
`runyte --window --mux` from the project directory instead.

Add the extracted directory to `PATH`, or link its `runyte` and `runed` into
`~/.local/bin`. Keep the package's documentation, licences and registration
files. PDF and document-preview helpers are included in the editor executable.
There is no separate helper to install.

### macOS

Download `Runyte-X.Y.Z.dmg` from [GitHub
Releases](https://github.com/runyte/runyte/releases). It runs on Apple silicon
and Intel Macs with macOS 11 or later. Open it, drag `Runyte` onto
`Applications`, then eject the image. Launch Runyte from Finder, Launchpad or
Spotlight. It opens your home directory in the configured mode. IDE and mux use
the home workspace with integrated terminals. `mode: editor` keeps editor mode.
The app is signed with a Developer ID and notarized, so macOS asks only its
usual first-launch confirmation. To update, replace `/Applications/Runyte.app`
with the newer one the same way.

The same app is published as
`runyte-desktop-vX.Y.Z-universal-apple-darwin.tar.xz`, listed in `SHA256SUMS`.
The [install script](#install-script-desktop-edition) installs it with
`--desktop` and puts `runyte` on your `PATH`.

To build the app yourself instead, use the [macOS build dependencies](#macos-desktop-dependencies) and
[desktop build command](#build-from-source). The [packaging guide](contrib/packaging/README.md#macos)
explains how to create a universal unsigned `Runyte.app` with its launcher and
icons. An unsigned local bundle is not a signed release download.

Copying the app from the disk image installs no `runyte` command. Without
one, a shell cannot start Runyte, and `EDITOR='runyte --wait'` has nothing to
run. So create the command-line links as part of the installation. For an app
in `/Applications`:

```sh
mkdir -p "$HOME/.local/bin"
ln -s /Applications/Runyte.app/Contents/MacOS/runyte "$HOME/.local/bin/runyte"
ln -s /Applications/Runyte.app/Contents/MacOS/runyte "$HOME/.local/bin/runed"
```

Use a free destination for each link, or deliberately replace an older
installation first. Then add `~/.local/bin` to `PATH` and set `EDITOR`, as the
[macOS setup](#macos-setup) steps describe. The install script creates these
links itself, so an app installed with `--desktop` needs only the `PATH` step.

### Windows release archive

Download `runyte-desktop-vX.Y.Z-x86_64-pc-windows-msvc.zip` from [GitHub
Releases](https://github.com/runyte/runyte/releases) and verify the checksum
as described under [release archives](#release-archives). It runs on x86-64
Windows 11. Extract it to a permanent folder such as `C:\Tools\Runyte`. The
folder holds two programs:

- `Runyte Desktop.exe` opens the window, with no console window. Start it
  from Explorer, pin it to Start or the taskbar, or make a shortcut to it.
  It opens your home folder in the configured mode. A file dropped on it or
  opened with it is opened in the window in `ide` mode, the default, and in
  `editor` mode. With `mode: mux` such a launch is refused for now
  ([#387](https://github.com/runyte/runyte/issues/387)); open the file from
  inside the window.
- `runyte.exe` is the editor. It runs in a terminal like the terminal
  edition, and `runyte --window` opens the window from a shell. Add the
  folder to your user `PATH` to use it. Keep both programs in the same
  folder: `Runyte Desktop.exe` starts the `runyte.exe` beside it.

The archive has no `runed.exe`; use `runyte --editor`. The programs are
unsigned, so Windows may ask for confirmation before the first start. The
archive does not bundle the x64 Microsoft Visual C++ runtime; see
[Windows](#windows) if it is missing. There is no installer yet. To update,
replace the folder's contents with a newer archive; to uninstall, delete the
folder.

[The window on Windows](docs/user-guide/install-and-run.md#windows-support)
lists what works differently there.

## Build from source

Clone the repository and enter it, or use an existing checkout:

```sh
git clone https://github.com/runyte/runyte.git
cd runyte
```

To build a particular release, check out its `vX.Y.Z` tag before building.
The checkout's `rust-toolchain.toml` pins the development toolchain, which rustup
selects automatically. The terminal package's minimum supported Rust version is
1.89. Desktop builds require at least 1.92. Install the platform dependencies
below before building the desktop edition.

Choose one build:

```sh
# Terminal edition
cargo build --release --locked
./target/release/runyte --editor README.md

# Desktop edition (Linux or macOS)
cargo build --release --locked -p runyte-desktop
./target/release/runyte-desktop --window --mux
```

`./build.sh --release --locked` wraps `cargo build --bins` for the terminal
edition. It forwards additional Cargo arguments. Omit `--release` for a debug
build, whose executable is under `target/debug/`.

The Cargo workspace shares one lockfile. Resolving it can fetch the pinned
Blitz/Taffy Git dependencies even for a terminal-only build. The terminal
package does not compile or link those engines. The published crates.io package
has no desktop dependencies.

### Linux desktop dependencies

These lists include build tools and window libraries. A terminal-only source
build needs Rust and a C toolchain, without the window dependencies.

**Debian / Ubuntu:**

```sh
sudo apt update
sudo apt install build-essential pkg-config cmake clang \
  libfontconfig1-dev libfreetype6-dev libxcb1-dev libx11-xcb-dev \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libssl-dev \
  libvulkan1 mesa-vulkan-drivers
```

**Fedora:**

```sh
sudo dnf install gcc gcc-c++ pkgconf-pkg-config cmake clang \
  fontconfig-devel freetype-devel libxcb-devel libX11-devel \
  libxkbcommon-devel libxkbcommon-x11-devel wayland-devel openssl-devel \
  vulkan-loader mesa-vulkan-drivers
```

**Arch Linux:**

```sh
sudo pacman -Syu --needed base-devel pkgconf cmake clang fontconfig freetype2 \
  libxcb libx11 libxkbcommon libxkbcommon-x11 wayland openssl \
  vulkan-icd-loader
```

You also need the Vulkan driver appropriate for your GPU. The Debian/Ubuntu
and Fedora commands include Mesa's drivers. NVIDIA users should use their
distribution's matching NVIDIA driver. On Arch, install `vulkan-radeon` for AMD
or `vulkan-intel` for Intel. For other distributions, consult the
[upstream GPUI/Linux build guidance](https://zed.dev/docs/development/linux).

### macOS desktop dependencies

Install [Xcode](https://apps.apple.com/us/app/xcode/id497799835), launch it once,
and install its macOS components. GPUI compiles Metal shaders, so desktop builds
need full Xcode in addition to the command-line tools. With
[Homebrew](https://brew.sh/) installed:

```sh
xcode-select --install  # If the command-line tools are not installed yet.
sudo xcode-select --switch /Applications/Xcode.app/Contents/Developer
sudo xcodebuild -license
xcodebuild -downloadComponent MetalToolchain
brew install cmake pkgconf
```

If the build reports `cannot execute tool metal due to missing Metal Toolchain`,
run `xcodebuild -downloadComponent MetalToolchain`, then retry. See the
[upstream macOS build guidance](https://zed.dev/docs/development/macos) for Xcode
setup details. Terminal-only builds need the command-line C toolchain, not the
Metal toolchain.

### Windows desktop build

The desktop edition builds for x86-64 Windows 11 with the MSVC toolchain. The
window has had less hands-on use there than on Linux. Install:

- the stable Rust MSVC toolchain, Visual Studio Build Tools with C++ support,
  and the Windows SDK, as for the [terminal edition](#windows);
- Python 3, which one dependency's build script runs. The `python.exe` alias
  that opens the Microsoft Store does not count.

A release build compiles the window's shaders with `fxc.exe` from the Windows
SDK, and finds the newest installed SDK by itself. If the build reports
`Failed to find fxc.exe`, set `GPUI_FXC_PATH` to that file.

```powershell
cargo build --release --locked -p runyte-desktop
.\target\release\runyte-desktop.exe --window --ide
```

To install the build, copy `target\release\runyte-desktop.exe` to a folder on
your user `PATH` under the name `runyte.exe`. It also runs in a terminal, so
it can replace a terminal-edition `runyte.exe`. Started from the desktop, for
example through a shortcut whose target ends in `--window`, it briefly shows a
console window and then closes it.

The release archive avoids that console window with a second program. To
build it too, add `--features app-launcher --bins` to the build command and
copy `target\release\runyte-app-launcher.exe` into the same folder, under any
name; the archive calls it `Runyte Desktop.exe`. It starts the
`runyte-desktop.exe` or `runyte.exe` beside it with `--window`. The
[packaging guide](contrib/packaging/README.md#windows) builds the whole
archive folder.

[The window on Windows](docs/user-guide/install-and-run.md#windows-support)
lists what works differently there.

### Install a source build

For the terminal edition, Cargo can build and install from the checkout:

```sh
cargo install --path . --locked
```

For the desktop edition on Linux or macOS, install the release executable under
the distribution name `runyte`. These commands choose `~/.local/bin`:

```sh
mkdir -p "$HOME/.local/bin"
install -m 0755 target/release/runyte-desktop "$HOME/.local/bin/runyte"
```

This destination becomes your desktop installation. Check for an existing copy
before replacing it. The desktop edition also provides terminal operation. Add
a `runed` link if wanted, as described below.

On Linux, register the installed executable and icons from the checkout:

```sh
python3 contrib/packaging/package.py linux --binary "$HOME/.local/bin/runyte"
```

Registration adds a desktop launcher. It does not copy the executable. To build
a complete directory package or macOS app instead, use the
[packaging guide](contrib/packaging/README.md).

## Shell and external-editor setup

Two things remain after installing: make the `runyte` command available on
`PATH`, and point `EDITOR` and `VISUAL` at it. Git and external-editor
requests, such as `Ctrl-g` in Codex or Claude Code, then open in Runyte. Follow
the steps for your system:

- [Linux setup](#linux-setup)
- [macOS setup](#macos-setup)
- [Windows setup](#windows-setup)

Each has four steps: add Runyte to `PATH`, set the variables, restart what kept
the old environment, and check the result.
[External-editor requests in a persistent session](#external-editor-requests-in-a-persistent-session)
then applies to every system.

### Linux setup

1. **Add Runyte to `PATH`.** The install script puts `runyte` and `runed` in
   `~/.local/bin`, or in the directory given with `--install-dir`. It does not
   edit shell startup files, and it prints a reminder when that directory is
   not on `PATH`. For a release archive, use the directory that holds
   `runyte`. Cargo installs into `~/.cargo/bin`, which rustup's shell setup
   normally makes available.

   In Bash or Zsh, add this line to `~/.bashrc` or `~/.zshrc`:

   ```sh
   export PATH="$HOME/.local/bin:$PATH"
   ```

   In fish, add this line to `~/.config/fish/config.fish`:

   ```fish
   set -gx PATH "$HOME/.local/bin" $PATH
   ```

2. **Set `EDITOR` and `VISUAL`.** In Bash or Zsh, in the same file:

   ```sh
   export EDITOR='runyte --wait'
   export VISUAL='runyte --wait'
   ```

   In fish:

   ```fish
   set -gx EDITOR 'runyte --wait'
   set -gx VISUAL 'runyte --wait'
   ```

3. **Restart what kept the old environment.** Open a new shell, and restart
   agents that are already running. A running program keeps the environment it
   started with. A persistent session normally needs no restart: each new
   integrated terminal starts your shell, which reads its startup file again.
   Restart the session as well if you set the variables in a file that only
   login shells read, such as `~/.profile`. See
   [stopping and restarting](docs/user-guide/workspaces-and-persistent-sessions.md#stopping-and-restarting).

4. **Check.** In a new shell:

   ```sh
   command -v runyte
   runyte --version
   printf '%s\n' "$EDITOR" "$VISUAL"
   ```

   The first command prints the copy your shell finds, which matters if you
   have used more than one installation method. If `--window` is refused,
   check that this copy reports the desktop edition. The last command prints
   `runyte --wait` twice. Then
   [check from a persistent session](#check-from-a-persistent-session).

### macOS setup

1. **Add Runyte to `PATH`.** The install script creates `runyte` and `runed`
   in `~/.local/bin`, or in the directory given with `--install-dir`. For the
   desktop edition, `runyte` there is a link into `Runyte.app`. The script
   does not edit shell startup files. An app copied from the disk image has no
   `runyte` command until you create the [command-line links](#macos). Create
   them first: the remaining steps need the command.

   Then add the directory to `PATH` in the startup file of your shell:

   | Shell | Startup file |
   | --- | --- |
   | Zsh, the macOS default | `~/.zshrc` |
   | Bash | `~/.bash_profile` |
   | fish | `~/.config/fish/config.fish`, with the fish lines from the [Linux setup](#linux-setup) |

   ```sh
   export PATH="$HOME/.local/bin:$PATH"
   ```

   Terminal opens login shells, and a Bash login shell reads
   `~/.bash_profile` but not `~/.bashrc`. If you already keep settings in
   `~/.bashrc`, load that file from `~/.bash_profile`:

   ```sh
   [ -r ~/.bashrc ] && . ~/.bashrc
   ```

2. **Set `EDITOR` and `VISUAL`** in the same file:

   ```sh
   export EDITOR='runyte --wait'
   export VISUAL='runyte --wait'
   ```

3. **Restart what kept the old environment.** Open a new Terminal window or
   tab, and restart agents that are already running. A running program keeps
   the environment it started with.

   With Zsh or fish, a persistent session normally needs no restart: each new
   integrated terminal starts your shell, which reads its startup file again.
   An integrated terminal is not a login shell, though. Bash there reads
   `~/.bashrc`, not `~/.bash_profile`, and otherwise inherits the environment
   of the session. If the variables are set only in `~/.bash_profile`, restart
   the session too.

   `Runyte.app` started from Finder, Launchpad or Spotlight takes its
   environment from your login shell when it starts, and a running session
   keeps the environment it started with. After changing a startup file, quit
   the app and, in `mux`, restart its session before opening the app again.
   See
   [stopping and restarting](docs/user-guide/workspaces-and-persistent-sessions.md#stopping-and-restarting).

4. **Check.** In a new shell:

   ```sh
   command -v runyte
   runyte --version
   printf '%s\n' "$EDITOR" "$VISUAL"
   ```

   The first command prints the copy your shell finds. If `--window` is
   refused, check that this copy reports the desktop edition. The last command
   prints `runyte --wait` twice. Then
   [check from a persistent session](#check-from-a-persistent-session).

### Windows setup

Windows has no shell startup file that every terminal reads. Store the
settings as persistent user variables instead, so that programs started
afterwards receive them.

1. **Add Runyte to the user `PATH`.** Use the folder that contains
   `runyte.exe`: `C:\Tools\Runyte` if you followed the
   [Windows installation](#windows). Cargo installs into
   `%USERPROFILE%\.cargo\bin`, which rustup normally adds to `PATH` itself.

   In the Windows settings:

   1. Open the Start menu, type `environment variables`, and choose **Edit
      environment variables for your account**.
   2. Under **User variables**, select `Path` and choose **Edit**.
   3. Choose **New**, enter the folder, and confirm both dialogs with **OK**.

   If the list has no `Path`, choose **New** under **User variables** instead,
   and enter `Path` as the name and the folder as the value.

   Or in PowerShell, after replacing the folder in the first line:

   ```powershell
   $runyteDir = 'C:\Tools\Runyte'
   $entries = @([Environment]::GetEnvironmentVariable('Path', 'User') -split ';' | Where-Object { $_ })
   if ($entries -notcontains $runyteDir) {
       [Environment]::SetEnvironmentVariable('Path', (($entries + $runyteDir) -join ';'), 'User')
   }
   ```

   These commands change only the user `Path` and add the folder once. They
   write the existing entries back with references such as `%USERPROFILE%`
   expanded.

2. **Set `EDITOR` and `VISUAL` as user variables.** In PowerShell:

   ```powershell
   [Environment]::SetEnvironmentVariable('EDITOR', 'runyte --wait', 'User')
   [Environment]::SetEnvironmentVariable('VISUAL', 'runyte --wait', 'User')
   ```

   The settings dialog from step 1 can create the same two variables. Setting
   `$env:EDITOR` in a PowerShell `$PROFILE` is not enough: it reaches only
   PowerShell sessions that load the profile. A bare `:terminal` in Runyte
   starts `%COMSPEC%`, normally `cmd.exe`, which does not read the profile.

3. **Restart what kept the old environment.** A running program keeps the
   environment it started with and passes it on to the programs it starts.
   Restart all three of these:

   - **The shell.** Open a new terminal. Shells that were already open keep
     the old values.
   - **The persistent session.** Its host keeps the environment it started
     with, and each new integrated terminal inherits that environment. If a
     session is running, restart it from the new terminal, in the project
     directory, then attach:

     ```powershell
     runyte --session-restart
     runyte --mux
     ```

     A restart refuses while the session has unsaved buffers or programs
     running in its terminals. See
     [stopping and restarting](docs/user-guide/workspaces-and-persistent-sessions.md#stopping-and-restarting).
   - **The agent.** Start it again in an integrated terminal of the restarted
     session.

4. **Check.** In the new terminal, in PowerShell:

   ```powershell
   Get-Command runyte
   runyte --version
   $env:EDITOR
   $env:VISUAL
   ```

   `Get-Command` shows the copy that PowerShell finds, and both variables
   print `runyte --wait`. If a terminal opened after the change still lacks a
   value, close every terminal window and open one again.

   Then, in an integrated terminal of the restarted session, which runs
   `cmd.exe` unless you chose another shell:

   ```bat
   where runyte
   echo %EDITOR%
   echo %VISUAL%
   ```

   `cmd.exe` prints `%EDITOR%` unchanged when the variable is not set. The
   session then still has the old environment, so repeat step 3. Finally,
   [check from a persistent session](#check-from-a-persistent-session).

### External-editor requests in a persistent session

For editing inside the parent Runyte instance, start a **persistent session**
in your project, then launch the agent inside an integrated terminal:

```sh
runyte --mux           # terminal frontend, either edition
runyte --window --mux  # window frontend, desktop edition
```

Codex/Claude Code's `Ctrl-g` external-editor request then opens the file as a
buffer in that persistent session. `:wbc` writes and closes the buffer, restores
the terminal and lets the caller resume. `:w` alone saves but keeps the request
pending. Standalone IDE mode, including `--window` without `--mux` under the
default configuration, does not support this parent-routed workflow.

Use `--wait` in `EDITOR`, without adding `--window`: it routes the request to
the existing persistent session. Either edition can send that request, but all
clients and the host must use the same Runyte version. Using one desktop
installation for both avoids selecting different versions.

Write `runyte --wait` in full, as the steps above do. On Linux and macOS, a new
terminal in a persistent session adds `--wait` to an inherited `EDITOR` or
`VISUAL` whose whole value is `runyte` or a path to it. On Windows nothing is
added. On every system, `runed` and a `runyte` command with options are left
unchanged.

If you run directly from a build directory, use its actual executable path:

```sh
export EDITOR='/absolute/path/to/runyte/target/release/runyte-desktop --wait'
export VISUAL="$EDITOR"
```

Replace the example path. If it contains spaces, quote the executable path
inside the variable too. Shell aliases are not a substitute for an executable
on `PATH`.

For Git specifically, you can also set:

```sh
git config --global core.editor 'runyte --wait'
```

See [external editor requests](docs/user-guide/workspaces-and-persistent-sessions.md#external-editor-requests---wait)
for completion, cancellation and ordinary-shell behavior.

#### Check from a persistent session

1. In the project directory, start `runyte --mux`.
2. Open an integrated terminal with `:terminal`.
3. Print the variable in that terminal: `echo "$EDITOR"`, or `echo %EDITOR%`
   in `cmd.exe`. It prints `runyte --wait`.
4. Run `runyte --wait FILE` there, with an existing file. The file opens as a
   buffer in the same session and covers the terminal. `:q` finishes the
   request and brings the terminal back.
5. Start the agent in that terminal and press `Ctrl-g`. The prompt opens the
   same way, and `:wbc` writes it and returns to the agent.

If a second Runyte starts inside the terminal pane instead, that terminal does
not have `runyte --wait` in `EDITOR`. See
[Why does `Ctrl-g` open a second Runyte?](docs/faq.md#why-does-ctrl-g-open-a-second-runyte)

### Quick edits and optional shell integration

`runed` is the same executable launched in standalone editor mode, equivalent
to `runyte --editor`. The install script and release archives provide it. After
Cargo installation, add it on Unix with:

```sh
ln -s runyte "$HOME/.cargo/bin/runed"
```

For a desktop source build installed in `~/.local/bin`, use that directory
instead. On Windows, `runed.exe` is a copy of `runyte.exe`.

For standalone edits outside a persistent session, you can choose
`EDITOR=runed` and `VISUAL=runed` instead of the setup above. Do not choose
them for programs that run in the integrated terminals of a persistent
session, such as an agent. `runed` never connects to a session and refuses
`--wait`, so each request from such a program, including `Ctrl-g`, starts a
second, standalone Runyte inside the terminal pane. Use `runyte --wait` there.
For system files on Unix, use `SUDO_EDITOR=runed` with `sudoedit`.

Optional conveniences are `alias ru=runyte` in Bash/Zsh or `Set-Alias ru runyte`
in PowerShell. To let `:quit-here` change the calling shell's directory, use the
wrappers in the [shell directory guide](docs/user-guide/workspaces-and-persistent-sessions.md#change-the-shell-directory-on-exit).
On Windows, keep [runyte.ps1](contrib/runyte.ps1) at a stable location and
dot-source it from `$PROFILE`. The wrapper is tested with Windows PowerShell
5.1. PowerShell 7 has not been validated.

## Optional tools

- **Git:** install `git` and make it available on `PATH` for Git features.
- **Language servers:** install the servers for your languages separately;
  see [language-server setup](docs/lsp/README.md).
- **Terminal clipboard on Linux:** install `wl-clipboard`, `xclip`, or `xsel`.
  The desktop edition also supplies a native clipboard integration.
- **PDF fallback:** Hayro is built into the desktop executable. Poppler is
  optional, for documents the built-in renderer can't handle. Install
  `poppler-utils` on Debian/Ubuntu or Fedora, or `poppler` on Arch or through
  Homebrew. Its `pdfinfo`, `pdftoppm`, and `pdftotext` commands must all be on
  `PATH`.
- **Fonts:** the terminal edition uses your terminal emulator's font. The
  desktop window and its document preview include JetBrainsMono Nerd Font. You
  don't need to install a font. See its [licences and
  attribution](licenses/jetbrains-mono/README.md).

Window controls, media navigation and document preview are covered in the
[desktop user guide](docs/user-guide/files-and-buffers.md#desktop-edition).

## Update or uninstall

Update the same way you installed. Run the terminal install script or
`cargo install runyte --locked` again, replace a manually downloaded package,
or rebuild and install from source. The install script keeps the edition it
finds, so it updates a desktop installation it made, or a desktop `runyte`
executable in its install directory. A `runyte` link into a `Runyte.app`,
including the disk-image link shown under [macOS](#macos), counts as a desktop
installation. The script updates that app where it is and makes `runed` a link
to `runyte`. It refuses other symlinks, such as one to a manually extracted
Linux archive.

Save your work and restart running editors and persistent hosts after an update
so every process uses the same version. If you have multiple installations,
check `command -v runyte` and `runyte --version` again. Re-register a Linux desktop
launcher if its executable path changed.

To uninstall a script installation, remove its `runyte` executable and `runed`
link from the install directory. For the macOS desktop edition, also remove its
`Runyte.app`. For Cargo, run `cargo uninstall runyte` and remove a manually
created `runed` link. For a manual package or app, remove its directory and any
command-line links you created. If you registered a Linux launcher, remove
`com.runyte.Runyte.desktop` from
`${XDG_DATA_HOME:-~/.local/share}/applications` and its `com.runyte.Runyte`
icons from that data directory's `icons/hicolor` tree. Remove shell profile
entries you added if you no longer need them. Configuration is kept separately.
Its locations are in the [configuration
guide](docs/user-guide/configuration.md#configuration).
