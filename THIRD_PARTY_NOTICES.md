# Third-party notices

This document records external material incorporated into Runyte, along with
any asset whose provenance or distribution status should remain visible. It
supplements, but does not replace, the root `LICENSE`.

## Desktop edition compatibility patches

This section applies only to the desktop edition.

`vendor/proc-macro-error2` contains version 2.0.1 under MIT OR Apache-2.0,
with both upstream license texts. `vendor/block` contains version 0.1.6 by
Steven Sheldon, declared MIT in its upstream package manifest; that release
does not ship a separate license file. Each directory's `RUNYTE-PATCH.md`
records its source and the local Rust compatibility corrections. These
dependencies are used only by the desktop edition’s GPUI frontend.

`vendor/gpui` contains GPUI 0.2.2 by Zed Industries, Inc. under Apache-2.0,
with its upstream `LICENSE-APACHE`. Its `RUNYTE-PATCH.md` lists the removed
example programs and the modified files, which carry a modification notice.
The changes schedule Linux frames on demand. The vendored files keep their
Apache-2.0 license and are not relicensed under Runyte's MPL-2.0.

`vendor/stylo_derive` retains Stylo's MPL-2.0 source headers and metadata from
crates.io version 0.22.0 (<https://github.com/servo/stylo>). Four generated
successful formatting results explicitly name `std::fmt::Error` so Stylo can
compile alongside GPUI's structured logging dependencies. Provenance and removal
conditions are in `vendor/stylo_derive/RUNYTE-PATCH.md`.

`vendor/xattr` contains version 0.2.3 by Steven Allen under MIT OR Apache-2.0
(<https://github.com/Stebalien/xattr>), with both upstream license texts. The
two modified files carry a modification notice. One change lets the crate
compile with current `libc` releases on Linux; the other replaces a deprecated
type alias on macOS. `vendor/xattr/RUNYTE-PATCH.md` records both and the
removal condition.

## Built-in color themes

Runyte incorporates palette values from the projects below into the built-in
themes defined in `src/config.rs`. Runyte maps those values onto its own editor,
syntax, selection, Git, and diff roles; it does not embed or execute the
upstream theme implementations.

`src/config/terminal_palette.rs` also incorporates terminal palettes from the
same revisions: Zenbones `extras/alacritty/*.toml`, Nightfox
`extra/{nordfox,terafox}/alacritty.toml`, Everforest's terminal mapping in
`colors/everforest.vim`, the GitHub themes' `black` through `cyan` base/bright
roles, Gruvbox's normal/bright terminal colours, and Base16's standard ANSI
mapping. Runyte adjusts entries below 3:1 contrast on its theme background;
custom overrides bypass this adjustment. Runyte variants reuse their parent
palette. These values are data only; no upstream implementation runs at startup.

Themes in `src/config/imported.rs` and the variants at the end of
`src/config/nightfox.rs` share one role mapping. Unless a section below says
otherwise, their background, text, and syntax colours are upstream's. Runyte
moves mode carets and notification colours below 3:1 and one-key jump labels
below 4.5:1 toward legibility, replaces a selection ground that upstream leaves
too close to the background, or that its text cannot be read on, with a
palette-local tint, and supplies its own primary selection and dimmed-text
colours where those are needed. Their terminal tables come from the sources
named below.

The `dark`, `light`, and `paper` built-in themes are Runyte-authored palettes.
The audit found no third-party source material requiring a notice for those
three themes.

### GitHub

Project: GitHub Theme for Neovim

Author: projekt0n̅

Source:
<https://github.com/projekt0n/github-nvim-theme/tree/c106c9472154d6b2c74b74565616b877ae8ed31d>

Upstream revision: `c106c9472154d6b2c74b74565616b877ae8ed31d`

License: MIT; copyright (c) 2021 projekt0n̅. The generated Primer
primitives incorporated upstream carry a separate MIT notice, copyright (c)
2018 GitHub Inc.

Runyte's `github-light`, `github-dark`, `github-dark-dimmed`, and
`github-dark-high-contrast` themes map the upstream palette and syntax
specification (`github_dark_default` for `github-dark`) onto Runyte's
presentation roles and add their own mode-specific cursors and jump-label
colors. Both upstream MIT notices are preserved in
`licenses/GitHub-Nvim-Theme-MIT.txt`.

### Base16 Default Dark

Project: Base16 Default Dark, maintained in Tinted Theming schemes

Original scheme author: Chris Kempson

Source:
<https://github.com/tinted-theming/schemes/blob/fdca32a0d14ec80ad83a78a9ccb85592ca6cb9e1/base16/default-dark.yaml>

Upstream revision: `fdca32a0d14ec80ad83a78a9ccb85592ca6cb9e1`

License: MIT; copyright (c) 2022 Tinted Theming

Runyte's `base16` theme uses the Default Dark palette for its principal editor
and syntax colors. Runyte adds its own mode cursors, jump labels, selection
distinction, and diff backgrounds. The exact upstream license text is
preserved in `licenses/Base16-Default-Dark-MIT.txt`.

### Gruvbox

Project: Gruvbox

Author: Pavel Pertsev (`morhetz`)

Source:
<https://github.com/morhetz/gruvbox/blob/5d15b2765f59754d7ac263c88a0f6e3e58124951/colors/gruvbox.vim>

Upstream revision: `5d15b2765f59754d7ac263c88a0f6e3e58124951`

License: MIT/X11, as declared by the upstream README and `package.json`

Runyte's `gruvbox` and `gruvbox-light` themes use colors from Gruvbox's canonical
dark and light palettes and assign them to Runyte editor and syntax roles.
Runyte supplies its own selection and diff-background tints. The upstream repository does not contain
a standalone license file or a copyright year; `licenses/Gruvbox-MIT.txt`
therefore records the named author, the upstream license declaration, and the
complete standard MIT terms without inventing a year.

### Everforest

Project: Everforest

Author: sainnhe

Source:
<https://github.com/sainnhe/everforest/blob/85a86eb62409e3ec88713bff3d1b9d7374e112e4/autoload/everforest.vim>

Upstream revision: `85a86eb62409e3ec88713bff3d1b9d7374e112e4`

License: MIT; copyright (c) 2019 sainnhe

Runyte's six `everforest-dark-*` and `everforest-light-*` themes use
Everforest's hard, medium, and soft background variants and its dark and light
foreground palettes. Runyte maps those colors to its presentation roles and
uses deliberately darker purple shades for small jump-label text in the light
variants. The exact upstream license text is preserved in
`licenses/Everforest-MIT.txt`.

### Catppuccin

Project: Catppuccin Palette

Author: Catppuccin

Source:
<https://github.com/catppuccin/palette/blob/07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd/palette.json>

Upstream revision: `07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd`

License: MIT; copyright (c) 2021 Catppuccin

Runyte's `latte`, `frappe`, `macchiato`, and `mocha` themes use Catppuccin's
canonical palette values. Runyte shares one role mapping across the four
flavours and adds palette-local selection and diff-background tints. The exact
upstream license text is preserved in `licenses/Catppuccin-MIT.txt`.

The ANSI tables additionally follow the [Alacritty port](https://github.com/catppuccin/alacritty/tree/f6cb5a5c2b404cdaceaff193b9c52317f62c62f7),
under the same Catppuccin MIT notice.

### Atom One Light

The ANSI hues use Atom's [One Light syntax palette](https://github.com/atom/one-light-syntax/blob/d84579027410c576086dfca14d934c4bd74b0438/styles/colors.less),
revision `d84579027410c576086dfca14d934c4bd74b0438`. Atom publishes syntax
colours rather than a sixteen-slot terminal table; Runyte maps its monochrome
and syntax hues into normal and bright slots. The MIT notice, copyright (c)
2016 GitHub Inc., is preserved in `licenses/Atom-One-Light-MIT.txt`.

### Nightfox

Project: Nightfox

Author: James Simpson (`EdenEast`)

Sources:

- <https://github.com/EdenEast/nightfox.nvim/tree/4dacd3f0185a2227bdf3b6c0975a8f0bf87cac9a/lua/nightfox/palette>; and
- <https://github.com/EdenEast/nightfox.nvim/tree/4dacd3f0185a2227bdf3b6c0975a8f0bf87cac9a/extra>.

Upstream revision: `4dacd3f0185a2227bdf3b6c0975a8f0bf87cac9a`

License: MIT; copyright (c) 2021 James Simpson

Runyte's `nordfox`, `nordfox-warm`, `terafox`, `nightfox`, `duskfox`, `carbonfox`,
`dawnfox`, and `dayfox` themes map the corresponding Nightfox palette and
syntax-spec values to Runyte roles and add Runyte-specific
selection and diff-background tints. The exact upstream license text is
preserved in `licenses/Nightfox-MIT.txt`.

### Atom One Dark

Project: Atom One Dark Syntax and One Dark UI

Author: GitHub Inc.

Sources:

- <https://github.com/atom/one-dark-syntax/blob/9c96f4454362267ac45322063e193ccf9d2debb1/styles/colors.less>
- <https://github.com/atom/one-dark-syntax/blob/9c96f4454362267ac45322063e193ccf9d2debb1/styles/syntax-variables.less>
- <https://github.com/atom/one-dark-ui/blob/18c2143d41e17b337fff6dc7024562c4d999be17/styles/ui-variables.less>

Upstream revisions: `9c96f4454362267ac45322063e193ccf9d2debb1`, `18c2143d41e17b337fff6dc7024562c4d999be17`

License: MIT; copyright (c) 2016 GitHub Inc. (syntax) and 2014 GitHub Inc. (UI)

Runyte's `atom-one-dark` theme maps the upstream HSL syntax palette onto its roles, mirroring `atom-one-light`, and takes its error, warning, and success colours from the UI palette. Atom publishes no terminal table, so Runyte maps the monochrome and syntax hues into the ANSI slots. The exact upstream license text is preserved in
`licenses/Atom-One-Dark-MIT.txt`.

### Ayu

Project: ayu-colors

Author: Konstantin Pschera

Sources:

- <https://github.com/ayu-theme/ayu-colors/blob/c6e86054896ef10c69ba899dc11fdad0e004d4d3/themes/dark.yaml>
- <https://github.com/ayu-theme/ayu-colors/blob/c6e86054896ef10c69ba899dc11fdad0e004d4d3/themes/mirage.yaml>
- <https://github.com/ayu-theme/ayu-colors/blob/c6e86054896ef10c69ba899dc11fdad0e004d4d3/themes/light.yaml>
- Generated values from the `ayu` npm package, version 9.1.0, built from those files

Upstream revision: `c6e86054896ef10c69ba899dc11fdad0e004d4d3`

License: MIT; copyright (c) Konstantin Pschera

Runyte's `ayu-dark`, `ayu-mirage`, and `ayu-light` themes use the resolved syntax, surface, and terminal colours of those schemes. The exact upstream license text is preserved in
`licenses/Ayu-MIT.txt`.

### Doom One

Project: doom-themes

Author: Henrik Lissner

Sources:

- <https://github.com/doomemacs/themes/blob/a59202912ad55014e53a685eee6cd94130bdd4fd/themes/doom-one-theme.el>
- <https://github.com/doomemacs/themes/blob/a59202912ad55014e53a685eee6cd94130bdd4fd/doom-themes-base.el>

Upstream revision: `a59202912ad55014e53a685eee6cd94130bdd4fd`

License: MIT; copyright (c) 2016-2026 Henrik Lissner

Runyte's `doom-one` theme maps the Doom One palette and its universal syntax classes onto Runyte's roles. The terminal table follows the upstream `ansi-color-*` and `ansi-color-bright-*` faces. The exact upstream license text is preserved in
`licenses/Doom-Themes-MIT.txt`.

### Dracula

Project: Dracula for Vim and Dracula for Alacritty

Author: Dracula Theme

Sources:

- <https://github.com/dracula/vim/blob/c689958744a93851b870e17ede7e9cbd28bc7cf8/autoload/dracula.vim>
- <https://github.com/dracula/vim/blob/c689958744a93851b870e17ede7e9cbd28bc7cf8/colors/dracula_base.vim>
- <https://github.com/dracula/alacritty/blob/c8a3a13404b78d520d04354e133b5075d9b785e1/dracula.toml>

Upstream revisions: `c689958744a93851b870e17ede7e9cbd28bc7cf8`, `c8a3a13404b78d520d04354e133b5075d9b785e1`

License: MIT; copyright (c) 2016 and 2018 Dracula Theme

Runyte's `dracula` theme uses the free Dracula palette; Dracula PRO is a separate product and is not used. The exact upstream license text is preserved in
`licenses/Dracula-MIT.txt`.

### Flexoki

Project: Flexoki

Author: Steph Ango

Sources:

- <https://github.com/kepano/flexoki/blob/8d723bac4a9ac46adfdf99d42155286977aac72a/vscode/Flexoki-Dark-color-theme.json>
- <https://github.com/kepano/flexoki/blob/8d723bac4a9ac46adfdf99d42155286977aac72a/vscode/Flexoki-Light-color-theme.json>
- <https://github.com/kepano/flexoki/blob/8d723bac4a9ac46adfdf99d42155286977aac72a/alacritty/flexoki-dark.toml>
- <https://github.com/kepano/flexoki/blob/8d723bac4a9ac46adfdf99d42155286977aac72a/alacritty/flexoki-light.toml>

Upstream revision: `8d723bac4a9ac46adfdf99d42155286977aac72a`

License: MIT; copyright (c) 2023 Steph Ango

Runyte's `flexoki-dark` and `flexoki-light` themes take editor and syntax colours from the VS Code themes and terminal colours from the Alacritty themes. The exact upstream license text is preserved in
`licenses/Flexoki-MIT.txt`.

### Gruvbox Material

Project: Gruvbox Material

Author: sainnhe

Sources:

- <https://github.com/sainnhe/gruvbox-material/blob/11d779b26a9ab2b3db8c22c6ac9fb6e8ed4fea79/autoload/gruvbox_material.vim>
- <https://github.com/sainnhe/gruvbox-material/blob/11d779b26a9ab2b3db8c22c6ac9fb6e8ed4fea79/colors/gruvbox-material.vim>

Upstream revision: `11d779b26a9ab2b3db8c22c6ac9fb6e8ed4fea79`

License: MIT; copyright (c) 2020 sainnhe

Runyte's `gruvbox-material-dark` and `gruvbox-material-light` themes use the medium background and the default `material` foreground palette, with the upstream terminal mapping. The exact upstream license text is preserved in
`licenses/Gruvbox-Material-MIT.txt`.

### Iceberg

Project: Iceberg

Author: cocopon

Sources:

- <https://github.com/cocopon/iceberg.vim/blob/23835d5ed696436f716cbfdb56a93a7850fe3b18/colors/iceberg.vim>

Upstream revision: `23835d5ed696436f716cbfdb56a93a7850fe3b18`

License: MIT; copyright (c) 2014 cocopon

Runyte's `iceberg-dark` and `iceberg-light` themes map the generated Vim highlight groups and terminal colours onto Runyte's roles. The exact upstream license text is preserved in
`licenses/Iceberg-MIT.txt`.

### Kanagawa

Project: Kanagawa

Author: Tommaso Laurenzi

Sources:

- <https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/lua/kanagawa/colors.lua>
- <https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/lua/kanagawa/themes.lua>
- <https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/extras/alacritty/kanagawa_wave.toml>
- <https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/extras/alacritty/kanagawa_dragon.toml>
- <https://github.com/rebelot/kanagawa.nvim/blob/bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3/extras/alacritty/kanagawa_lotus.toml>

Upstream revision: `bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3`

License: MIT; copyright (c) 2021 Tommaso Laurenzi

Runyte's `kanagawa-wave`, `kanagawa-dragon`, and `kanagawa-lotus` themes follow the upstream semantic theme tables and Alacritty terminal palettes. The exact upstream license text is preserved in
`licenses/Kanagawa-MIT.txt`.

### Night Owl

Project: Night Owl

Author: Sarah Drasner

Sources:

- <https://github.com/sdras/night-owl-vscode-theme/blob/cc291eba7976b20d7c66bde6883c27b902196b07/themes/Night%20Owl-color-theme.json>

Upstream revision: `cc291eba7976b20d7c66bde6883c27b902196b07`

License: MIT; copyright (c) 2018 Sarah Drasner

Runyte's `night-owl` theme maps the VS Code workbench, token, and terminal colours onto Runyte's roles. The exact upstream license text is preserved in
`licenses/Night-Owl-MIT.txt`.

### Nord

Project: Nord, Nord Vim, and Nord Alacritty

Author: Sven Greb

Sources:

- <https://github.com/nordtheme/nord/blob/1cef71605416a222e57225b544540ce0fcec18d4/src/nord.css>
- <https://github.com/nordtheme/vim/blob/f13f5dfbb784deddbc1d8195f34dfd9ec73e2295/colors/nord.vim>
- <https://github.com/nordtheme/alacritty/blob/9949642f3903e8fcb62bfc03f09410e3d78440c2/src/nord.yaml>

Upstream revisions: `1cef71605416a222e57225b544540ce0fcec18d4`, `f13f5dfbb784deddbc1d8195f34dfd9ec73e2295`, `9949642f3903e8fcb62bfc03f09410e3d78440c2`

License: MIT; copyright (c) 2016-present Sven Greb

Runyte's `nord` theme uses the Nord palette, Nord Vim's syntax mapping and brightened comment colour, and the Nord Alacritty terminal table. The same MIT text covers all three repositories. The exact upstream license text is preserved in
`licenses/Nord-MIT.txt`.

### Oxocarbon

Project: Oxocarbon

Author: Riccardo Mazzarini

Sources:

- <https://github.com/nyoom-engineering/oxocarbon.nvim/blob/cd6523a0836d6e8ee823d343149fd06c7b71fdde/lua/oxocarbon/init.lua>

Upstream revision: `cd6523a0836d6e8ee823d343149fd06c7b71fdde`

License: MIT; copyright (c) 2022 Riccardo Mazzarini

Runyte's `oxocarbon-dark` and `oxocarbon-light` themes map the upstream base palette and terminal slots onto Runyte's roles, including upstream's assignment of its blue to the ANSI red slot. Upstream derives the gray steps by blending in HSLuv; Runyte stores the resulting gray values. The exact upstream license text is preserved in
`licenses/Oxocarbon-MIT.txt`.

### PaperColor

Project: PaperColor Theme

Author: Nikyle Nguyen

Sources:

- <https://github.com/NLKNguyen/papercolor-theme/blob/0cfe64ffb24c21a6101b5f994ca342a74c977aef/colors/PaperColor.vim>

Upstream revision: `0cfe64ffb24c21a6101b5f994ca342a74c977aef`

License: MIT; copyright (c) 2015-2020 Nikyle Nguyen

Runyte's `papercolor-dark` and `papercolor-light` themes use the upstream default theme's `color00`-`color15` slots as their terminal table and its syntax assignments for code. The exact upstream license text is preserved in
`licenses/PaperColor-MIT.txt`.

### Rosé Pine

Project: Rosé Pine for Neovim

Author: Rosé Pine

Sources:

- <https://github.com/rose-pine/neovim/blob/ff483051a47e27d84bdef47703538df1ed9f4a47/lua/rose-pine/palette.lua>
- <https://github.com/rose-pine/neovim/blob/ff483051a47e27d84bdef47703538df1ed9f4a47/lua/rose-pine.lua>

Upstream revision: `ff483051a47e27d84bdef47703538df1ed9f4a47`

License: MIT; copyright (c) 2023 Rosé Pine

Runyte's `rose-pine`, `rose-pine-moon`, and `rose-pine-dawn` themes use the upstream palettes, highlight assignments, and terminal mapping. The exact upstream license text is preserved in
`licenses/Rose-Pine-MIT.txt`.

### Solarized

Project: Solarized

Author: Ethan Schoonover

Sources:

- <https://github.com/altercation/solarized/blob/62f656a02f93c5190a8753159e34b385588d5ff3/README.md>
- <https://github.com/altercation/solarized/blob/62f656a02f93c5190a8753159e34b385588d5ff3/gedit/solarized-dark.xml>

Upstream revision: `62f656a02f93c5190a8753159e34b385588d5ff3`

License: MIT; copyright (c) 2011 Ethan Schoonover

Runyte's `solarized-dark` and `solarized-light` themes use the published sixteen-colour table for both the palette and the terminal slots, with syntax roles following the gedit scheme. `solarized-dark` carries its own row tints in side-by-side comparisons, because its text cannot be read on Runyte's shared ones. The exact upstream license text is preserved in
`licenses/Solarized-MIT.txt`.

### Synthwave '84

Project: Synthwave '84

Author: Robb Owen

Sources:

- <https://github.com/robb0wen/synthwave-vscode/blob/ecfa2fe1279f7233663fa3f98a96e6756000567b/themes/synthwave-color-theme.json>

Upstream revision: `ecfa2fe1279f7233663fa3f98a96e6756000567b`

License: MIT; copyright (c) 2019 Robb Owen

Runyte's `synthwave-84` theme maps the VS Code workbench, token, and terminal colours onto Runyte's roles. Upstream's terminal table omits black and white; Runyte fills them from the comment and foreground colours. The exact upstream license text is preserved in
`licenses/Synthwave-84-MIT.txt`.

### Tomorrow

Project: Tomorrow Theme

Author: Chris Kempson

Sources:

- <https://github.com/chriskempson/tomorrow-theme/tree/ccf6666d888198d341b26b3a99d0bc96500ad503/vim/colors>
- <https://github.com/chriskempson/tomorrow-theme/tree/ccf6666d888198d341b26b3a99d0bc96500ad503/Atom>
- <https://github.com/chriskempson/tomorrow-theme/tree/ccf6666d888198d341b26b3a99d0bc96500ad503/iTerm2>

Upstream revision: `ccf6666d888198d341b26b3a99d0bc96500ad503`

License: MIT; copyright (c) 2011 Chris Kempson

Runyte's `tomorrow`, `tomorrow-night`, `tomorrow-night-eighties`, `tomorrow-night-blue`, and `tomorrow-night-bright` themes use the Vim palettes, the role assignments of the Atom themes, and the iTerm2 terminal colours. The exact upstream license text is preserved in
`licenses/Tomorrow-MIT.txt`.

### Zenbones

Project: Zenbones

Author: Michael Chris Lopez

Source:
<https://github.com/zenbones-theme/zenbones.nvim/tree/8304d8df9b823ff11e103afa62f38c39f534abe6>

Upstream revision: `8304d8df9b823ff11e103afa62f38c39f534abe6`

License: MIT; copyright (c) 2022 Michael Chris Lopez

Runyte's 19 concrete `*-light` and `*-dark` Zenbones variants map every light
and dark palette supported by the named upstream colorschemes onto Runyte's
presentation roles. The values come from the upstream generated Vim highlight
groups. `randombones` is a runtime selector over those colorschemes and
supplies no separate palette, so Runyte does not expose it as a theme. The
exact upstream license text is preserved in `licenses/Zenbones-MIT.txt`.

## Syntax highlighting and language grammars

Runyte statically links the following syntax implementation crates from the
Helix `tree-house` project:

- `tree-house 0.4.0`, revision
  `75d213c4033ccf3ea98a5539d7d7c4005d8fb2ea`; and
- `tree-house-bindings 0.3.2`, revision
  `358188cc6693cc7e78ed637b66822401df320803`.

Both crates declare the Mozilla Public License 2.0. The complete MPL-2.0 text
is included in the repository's root `LICENSE`. The bindings crate also vendors
Tree-sitter C source under the MIT License, with copyright (c) 2018 Max
Brunsfeld.

Runyte also statically links these grammar crates and uses their available
highlight, injection, or locals queries. HCL uses a Runyte-authored highlight
query because its crate ships none:

- `tree-sitter-bash 0.25.1`;
- `tree-sitter-c 0.24.2`;
- `tree-sitter-c-sharp 0.23.5`;
- `tree-sitter-cmake 0.7.4`;
- `tree-sitter-containerfile 0.9.2`;
- `tree-sitter-cpp 0.23.4`;
- `tree-sitter-css 0.25.0`;
- `tree-sitter-elixir 0.3.5`;
- `tree-sitter-go 0.25.0`;
- `tree-sitter-hcl 1.1.0`;
- `tree-sitter-html 0.23.2`;
- `tree-sitter-ini 1.4.0`;
- `tree-sitter-java 0.23.5`;
- `tree-sitter-javascript 0.25.0`;
- `tree-sitter-json 0.24.8`;
- `tree-sitter-kotlin-sg 0.4.1`;
- `tree-sitter-lua 0.5.0`;
- `tree-sitter-make 1.1.1`;
- `tree-sitter-md 0.5.3`;
- `tree-sitter-proto 0.5.0`;
- `tree-sitter-php 0.24.2`;
- `tree-sitter-python 0.25.0`;
- `tree-sitter-rust 0.24.2`;
- `tree-sitter-ruby 0.23.1`;
- `tree-sitter-sequel 0.3.11`;
- `tree-sitter-swift 0.7.3`;
- `tree-sitter-toml-ng 0.7.0`;
- `tree-sitter-typescript 0.23.2`;
- `tree-sitter-xml 0.7.0`;
- `tree-sitter-yaml 0.7.2`; and
- `tree-sitter-zig 1.1.2`.

Each grammar crate declares the MIT License except `tree-sitter-ini 1.4.0`,
`tree-sitter-hcl 1.1.0`, and `tree-sitter-elixir 0.3.5`, which declare Apache-2.0. The supporting
`tree-sitter-language 0.1.7` crate declares MIT. Package repositories, exact upstream revisions, Cargo checksums,
and the query material used by Runyte are recorded in
`docs/dependency-license-inventory.md`.

Runyte carries attributed query files from these exact releases under
`src/syntax/queries/`: the `tree-sitter-proto` highlight query; the Bash-only
subset of `tree-sitter-containerfile` injections; PHP HTML and heredoc injections
adapted to preserve body children and omit the unbundled PHPDoc grammar; Ruby
locals adapted to name their definition highlight scope, isolate Ruby scopes,
cover loop/exception/pattern bindings, and preserve explicit method-call
highlighting; indentation queries adapted from `tree-sitter-sequel`, `tree-sitter-zig`,
`tree-sitter-cmake`, and `tree-sitter-proto`; fold queries from
`tree-sitter-zig`, `tree-sitter-cmake`, `tree-sitter-proto`, and
`tree-sitter-ini`; and highlight queries from `tree-sitter-zig` and
`tree-sitter-cmake` adapted to replace unsupported predicates and unmapped
editor helper captures. Those files retain the upstream MIT or Apache-2.0 SPDX
identifier. The complete Apache-2.0 text is preserved in
`licenses/Apache-2.0.txt`. The packaged Elixir archive includes the Apache-2.0
license and no separate NOTICE file; its highlight query is used through the
crate constant. Runyte's additional Elixir captures are MPL-2.0.

Copyright notices present in the audited crate archives include:

- Copyright (c) 2017 Max Brunsfeld (`tree-sitter-bash`);
- Copyright (c) 2014 Max Brunsfeld (`tree-sitter-c`);
- Copyright (c) 2014 Max Brunsfeld (`tree-sitter-javascript`);
- Copyright (c) 2018 Max Brunsfeld (`tree-sitter-css`);
- Copyright (c) 2014 Max Brunsfeld (`tree-sitter-go`);
- Copyright (c) 2017 Ayman Nadeem (`tree-sitter-java`);
- Copyright (c) 2019 fwcd (`tree-sitter-kotlin-sg`);
- Copyright (c) 2014-2023 Max Brunsfeld, Damien Guard, Amaan Qureshi, and
  contributors (`tree-sitter-c-sharp`);
- Copyright (c) 2026 WharfLab and copyright (c) 2021 Camden Cheek
  (`tree-sitter-containerfile`, with both license files shipped in the crate);
- Copyright (c) 2025 Uy Ha (`tree-sitter-cmake`);
- Copyright (c) 2024-2025 Mohammad Ashar Khan (`tree-sitter-proto`);
- Copyright (c) 2017 Josh Vera, GitHub, and copyright (c) 2019 Max Brunsfeld,
  Amaan Qureshi, Christian Frøystad, Caleb White (`tree-sitter-php`);
- Copyright (c) 2016 Max Brunsfeld (`tree-sitter-python`);
- Copyright (c) 2017 Maxim Sokolov (`tree-sitter-rust`);
- Copyright (c) 2021 alex-pinkus (`tree-sitter-swift`); and
- Copyright (c) 2019-2021 Ika and copyright (c) 2024 tree-sitter-grammars
  contributors (`tree-sitter-yaml`).

Both `tree-sitter-containerfile` MIT license texts are preserved in
`licenses/Tree-Sitter-Containerfile-MIT.txt`.

The `tree-sitter-xml 0.7.0` and `tree-sitter-ruby 0.23.1` archives declare MIT
but omit their repository license files. At their packaged revisions those
licenses carry copyright (c) 2023 ObserverOfTime and copyright (c) 2016 Rob Rix,
respectively. The exact texts are preserved in
`licenses/Tree-Sitter-XML-MIT.txt` and `licenses/Tree-Sitter-Ruby-MIT.txt`.
The PHP crate's license is preserved in `licenses/Tree-Sitter-PHP-MIT.txt`.

The `tree-sitter-html 0.23.2` archive declares MIT but omits its repository
license file. The license at its packaged revision carries copyright (c) 2014
Max Brunsfeld. Release assembly must obtain and preserve that license text
deliberately.

The `tree-sitter-java 0.23.5` archive likewise declares MIT but omits its
repository license file. The license at its packaged revision carries
copyright (c) 2017 Ayman Nadeem. Release assembly must obtain and preserve
that license text deliberately.

### Kotlin highlight query

The `queries/highlights.scm` distributed in `tree-sitter-kotlin-sg 0.4.1`
states that it is based on nvim-treesitter's Kotlin highlight query at
revision `f8ab59861eed4a1c168505e3433462ed800f2bae`:

<https://github.com/nvim-treesitter/nvim-treesitter/blob/f8ab59861eed4a1c168505e3433462ed800f2bae/queries/kotlin/highlights.scm>

The packaged header describes removal of patterns using `#lua-match?`. An
exact comparison with the cited revision also finds substantial
grammar-specific adaptations to comment, string/interpolation, regex, null,
operator, keyword-node, and related patterns. The adapted highlight query
remains under the Apache License 2.0. The complete license text is preserved
in `licenses/Apache-2.0.txt`; the query's source and revision remain in its
compiled crate constant and in `docs/source-provenance.md`.

The MIT permission notice and warranty disclaimer shipped by those projects
applies to their respective code and MIT-licensed query material. The Kotlin
highlight query described above is instead covered by Apache-2.0. Release
assembly must preserve the applicable upstream copyright and license text;
this notice is a source inventory and does not replace those license files.

## Language-server root markers

The default project-root marker lists in `src/lsp/root.rs` are taken from the
`roots` entries of Helix's `languages.toml`
(<https://github.com/helix-editor/helix>), for the languages Runyte
highlights, with Helix's glob patterns left out. Helix is licensed under the
Mozilla Public License 2.0, whose complete text is the repository's root
`LICENSE`. The workspace and server-root search in `src/project_root.rs` and
`src/lsp/root.rs` follows the behavior of Helix's `find_workspace_in` and
`find_lsp_workspace`; it is an independent implementation and contains no
Helix source code.

## Project assets

### Runyte logo

File:

- `resources/logo/runyte_logo.svg`, SHA-256
  `ad41c19e469103da0c1e4ff53dca3adeb08206d207dd15ac9d26761a57c5cdf2`.

The logo is an original design drawn by the project owner in Inkscape. It is
not AI-generated, and it incorporates no third-party artwork. The SVG is the
source. It carries no C2PA manifest or any other generative-provenance claim.
A 300x300 PNG export of it, `runyte.png`, is not part of the repository.

The asset is the project owner's own work and is covered by the root
`LICENSE` along with the rest of the repository. It is SVG artwork and has
not been given a textual SPDX header.

This entry supersedes the AI-generated `logo/R.png` that this file replaced.

## Desktop edition frontend dependencies

This section applies only to the desktop edition. It links GPUI 0.2.2, Zed Industries' Rust UI
framework, under Apache-2.0. Source: <https://github.com/zed-industries/zed>;
published crate: <https://crates.io/crates/gpui/0.2.2>. A locally patched copy
is built from `vendor/gpui` (see above). The adapter is Runyte-authored and does
not incorporate Zed editor code or its widget library.

Image decoding uses the `image` crate (MIT OR Apache-2.0); temporary PDF
raster storage uses `tempfile` (MIT OR Apache-2.0); frontend wakeups use
`async-channel` (MIT OR Apache-2.0). Resolved transitive versions are recorded
in `Cargo.lock`. Upstream license notices accompany their crate distributions.

The Linux window-icon adapter uses `x11rb` (MIT OR Apache-2.0) for bounded
X11 property reads and the `_NET_WM_ICON` property. Its artwork derives from
the repository's Runyte logo, without incorporating third-party icon artwork.

PDF rendering defaults to Hayro, hayro-interpret and hayro-syntax 0.8.0
(Apache-2.0 OR MIT), with the permissively licensed Vello CPU renderer and
Hayro image/color/CMap dependencies recorded in `Cargo.lock`.
Source: <https://github.com/LaurenzV/hayro>, revision
`ea9c81dc70cde40c64205986fdcfcd481fe934d8`. Retained notices in
`licenses/hayro/` include Hayro's MIT license; its upstream NOTICE with Apache
2.0 terms for adaptations from PDFBox, pdf.js and the png crate; PDFium/Foxit
BSD terms for embedded standard-font substitutes; Adobe BSD terms for embedded
CMaps; and CC0 terms for the CGATS color profile. These are unmodified upstream
assets included through the pinned crate distributions.

Fallback rasterization invokes separately installed Poppler utilities through
argument vectors. Poppler is neither linked nor bundled by Runyte.
The two-page PDF test fixture in `crates/runyte-native/src/tests/fixtures/` is
Runyte-authored, containing solid-color rectangles and short Helvetica text samples.

The optional native frontend also uses `roxmltree` (MIT OR Apache-2.0) to read
bounded Poppler word coordinates and `arboard` (MIT OR Apache-2.0) for native
image clipboard ownership. GPUI 0.2.2's Linux clipboard publishes text only;
image-region copying therefore uses arboard's Rust X11/Wayland backend.

## Bundled native font

Native builds embed four unmodified JetBrainsMono Nerd Font faces (Medium,
Medium Italic, Bold, Bold Italic), from Nerd Fonts v3.4.0 / JetBrains Mono
2.304, under SIL OFL 1.1. Copyright 2020 The JetBrains Mono Project Authors;
Nerd Fonts copyright Ryan L McIntyre. Sources, exact hashes, and redistribution
terms are recorded in `assets/fonts/jetbrains-mono/README.md`; retained licenses
and glyph-set attributions are in `licenses/jetbrains-mono/`. The fonts keep
their own license and are not relicensed under Runyte's MPL-2.0.

The native build carries a compatibility-patched copy of proc-macro-error2 2.0.1
(MIT OR Apache-2.0) under `vendor/proc-macro-error2`. See its LICENSE-MIT,
LICENSE-APACHE and RUNYTE-PATCH.md for provenance and the single source change.


## Desktop edition document preview helper

This section applies only to the desktop edition. The `crates/runyte-preview`
library, linked into the desktop executable and run in an isolated helper, uses
[Blitz](https://github.com/DioxusLabs/blitz) at
`74fe1abf090732524c86d96e6cdb6f95d8f8d6dc` (MIT OR Apache-2.0),
AnyRender/Vello CPU, Pulldown-cmark (MIT), Syntect (MIT), and their locked
transitive dependencies. Blitz integrates Stylo (MPL-2.0), Taffy, Parley and
usvg. Their upstream license terms remain applicable when distributing the
desktop edition. The engine shares the workspace `Cargo.lock` and is not linked
into the terminal edition. Its `preview.css` is original Runyte MPL-2.0 code; no GitHub CSS
has been copied.
