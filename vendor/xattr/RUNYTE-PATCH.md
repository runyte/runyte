# Local compatibility patch

Source: crates.io `xattr` 0.2.3 by Steven Allen, MIT OR Apache-2.0 (written
`MIT/Apache-2.0` in its manifest), with both upstream license texts. Upstream
repository: <https://github.com/Stebalien/xattr>. The published archive is
copied as-is except for the changes listed here; `Cargo.toml.orig` and
`.cargo_vcs_info.json` are retained as provenance. The archive's `.cirrus.yml`,
`.travis.yml` and `.gitignore` are left out. Each modified source file carries
a notice at its top.

GPUI 0.2.2 brings this crate on Unix through `gpui_http_client` 0.2.2 and
`zed-async-tar` 0.5.0-zed. The latter requires `xattr` 0.2, and 0.2.3 is the
last release of that line.

## Changes

- `src/sys/mod.rs`: on Linux and Android the crate's own `ENOATTR` constant
  takes its value from `libc::ENODATA`. `libc` 0.2.190 removed `ENOATTR` on
  these two systems, after deprecating it with the advice to use `ENODATA`,
  so `xattr` 0.2.3 no longer compiles there. `zbus` 6.9.0, which the desktop
  edition needs because of RUSTSEC-2026-0724 (see
  `vendor/gpui/RUNYTE-PATCH.md`), requires `libc` 0.2.191 or later through
  `zruntime` and `zocket`. The other supported systems keep `libc::ENOATTR`.
- `src/sys/linux_macos/macos.rs`: `u32` stands in place of `libc::uint32_t`,
  a deprecated alias for the same type. Cargo shows the warnings of a crate
  built from a path, which it hides for a registry crate. Neither change
  suppresses a lint.

`tests/main.rs` is kept as published. Cargo does not build the tests of a
patched dependency, so Runyte does not run it.

Remove this patch when the desktop dependency graph no longer contains
`xattr` 0.2.
