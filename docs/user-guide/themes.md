## Themes

Runyte comes with about ninety themes, dark and light, and starts in
`base16`. You can switch themes at any time, and you can write your own in
the configuration file.

### Choosing a theme

#### Try it

1. Press `Space o t`. The theme list opens.
2. Move up and down. Each theme is previewed as you land on it.
3. Press `Tab` to show only dark themes, again for light themes, and again for
   all of them. Type to filter.
4. Press `Enter` to keep the theme, or `Esc` to go back to the one you had.

The theme you choose is saved to `theme:` in the configuration file, so Runyte
starts in it next time.

| How | What it does |
| --- | --- |
| `:theme mocha` | Switch to a theme by name. |
| `Space o t` or `:theme` | Open the theme list. |
| `theme` row in `Space o o` | The same list, from the settings page. |
| `theme: mocha` in the file | Set the theme in the file, then run `:config-reload`. |

```yaml
theme: everforest-dark-medium
```

Whether a theme counts as dark or light depends on its background, so your
own themes are grouped the same way.

### Built-in themes

| Family | Dark | Light |
| --- | --- | --- |
| Ocean | `ocean-dark` | `ocean-light` |
| Ember | `ember-dark` | `ember-light` |
| Neutral | `dark` | `light` |
| Classic | `base16` (default), `gruvbox` | `paper`, `gruvbox-light` |
| Graphite | `graphite-dark` | `graphite-light` |
| Runyte originals | `matrix`, `neon` | |
| Atom and GitHub | `atom-one-dark`, `github-dark`, `github-dark-dimmed`, `github-dark-high-contrast` | `atom-one-light`, `github-light` |
| Catppuccin | `frappe`, `macchiato`, `mocha` | `latte` |
| Everforest | `everforest-dark-hard`, `everforest-dark-medium`, `everforest-dark-soft` | `everforest-light-hard`, `everforest-light-medium`, `everforest-light-soft` |
| Nightfox | `nightfox`, `duskfox`, `carbonfox`, `nordfox`, `nordfox-warm`, `terafox`, `terafox-soft` | `dawnfox`, `dayfox` |
| Ayu | `ayu-dark`, `ayu-mirage` | `ayu-light` |
| Doom | `doom-one` | |
| Dracula | `dracula` | |
| Flexoki | `flexoki-dark` | `flexoki-light` |
| Gruvbox Material | `gruvbox-material-dark` | `gruvbox-material-light` |
| Iceberg | `iceberg-dark` | `iceberg-light` |
| Kanagawa | `kanagawa-wave`, `kanagawa-dragon` | `kanagawa-lotus` |
| Night Owl | `night-owl` | |
| Nord | `nord` | |
| Oxocarbon | `oxocarbon-dark` | `oxocarbon-light` |
| PaperColor | `papercolor-dark` | `papercolor-light` |
| Rosé Pine | `rose-pine`, `rose-pine-moon` | `rose-pine-dawn` |
| Solarized | `solarized-dark` | `solarized-light` |
| Synthwave | `synthwave-84` | |
| Tomorrow | `tomorrow-night`, `tomorrow-night-eighties`, `tomorrow-night-blue`, `tomorrow-night-bright` | `tomorrow` |
| Zenbones | `zenbones-dark`, `zenwritten-dark`, `neobones-dark`, `rosebones-dark`, `forestbones-dark`, `tokyobones-dark`, `seoulbones-dark`, `nordbones-dark`, `nordbones-dark-soft`, `duckbones-dark`, `zenburned-dark`, `kanagawabones-dark` | `zenbones-light`, `zenwritten-light`, `neobones-light`, `rosebones-light`, `forestbones-light`, `tokyobones-light`, `seoulbones-light`, `vimbones-light` |

#### About the themes

Most themes come from well-known editor palettes. A few are Runyte's own.

**`graphite-dark` and `graphite-light`** are fully grayscale, inspired by
runyte.com's design. Keywords and calls stand out, comments and strings step
back. Modes, diagnostics, jump labels and Git changes differ only in
brightness, so read their labels and gutter symbols. The sixteen terminal
colours are gray too, but a program that asks for exact RGB or 256-colour
values still gets them.

**`ocean-dark` and `ocean-light`** share one palette, taken from a breaking
wave: deep water for the background, the wave's turquoise for the accent,
foam and sky for the light tones. Both are soft on purpose - text reads at
8.6:1 against the background, the same as `terafox-soft`. Modes are turquoise
Normal, coral Insert, apricot Select, indigo Command and orchid Replace.

**`ember-dark` and `ember-light`** are Runyte's branded pair: red on a
neutral gray. Modes are green Normal, red Insert, pink Select, purple Replace
and blue Command. They are the only built-in themes that set `command`, so
command names in the palette are blue.

**`dark` and `light`** are the neutral pair, a plain readable option for each
kind of terminal.

**`matrix`** is a green-phosphor theme: almost black with a green cast, and
a ladder of greens. Blue is rare on purpose, so functions, directories and
Command mode stand out. Only errors and one-key jump labels are red.

**`neon`** looks like a heads-up game menu: a near-black ground, red for
structure (borders, keywords, errors, the resting caret), cyan for what you
act on (calls, directories, the Insert caret), and acid green for strings.

**Nightfox themes** use the palettes from
[Nightfox](https://github.com/EdenEast/nightfox.nvim). `nordfox-warm` is
`nordfox` with brighter dimmed text and warmer selections. `terafox-soft` is
Runyte's own: `terafox` with text lowered from 13.1:1 to 8.6:1 contrast, for
long reading without glare.

**Zenbones themes** use the palettes from
[Zenbones](https://github.com/zenbones-theme/zenbones.nvim), including their
own selection colours. `nordbones-dark-soft` is Runyte's own: `nordbones-dark`
with text lowered from 10.6:1 to 7:1 contrast. Zenbones' `randombones` is not
included.

**`atom-one-light`** follows Atom's
[One Light UI](https://github.com/atom/one-light-ui) and
[One Light syntax](https://github.com/atom/one-light-syntax) palettes.
**`github-light`** follows projekt0n's
[GitHub Theme for Neovim](https://github.com/projekt0n/github-nvim-theme).
`github-dark` is GitHub's default dark palette, `#0d1117`.

**Imported themes** keep their upstream background, text, syntax and
terminal colours. Runyte adds what upstream has no equivalent for: the
primary selection, mode carets and jump labels. Where a selection, caret or
notification colour would be hard to see, Runyte adjusts it until it stands
out. A few keep upstream's quirks on purpose: `solarized-light` text is below
4.5:1 even on white, `oxocarbon-*` put their blue in the terminal's red slot,
and `oxocarbon-light` has comments darker than its text.

In most other built-in themes, modes are blue Normal, red Insert, neon green
Replace, orange Select and purple Command. Runyte's original themes pair a
cool secondary selection with a warm primary one. Directories are usually
dark blue in light themes and a lighter blue in dark ones.

### Writing a custom theme

Define a theme under `themes`, then select it with `theme`:

```yaml
theme: midnight

themes:
  midnight:
    background: "#10131a"
    foreground: "#d8dee9"
    accent: "#88c0d0"
    syntax:
      comment: "#65737e"
      keyword: "#b48ead"
      string: "#a3be8c"
```

Every field is optional. A field you leave out takes a fixed default or
borrows another role's colour - the [theme colour
reference](themes.md#theme-colour-reference) says which. A custom theme is
listed, previewed and sorted into dark or light just like a built-in one.

You can also keep each theme in its own file, `themes.d/<name>.yaml`, beside
the configuration. See [Themes, presets and macros in their own
files](configuration.md#themes-presets-and-macros-in-their-own-files).

A theme that sets most roles:

```yaml
theme: midnight

themes:
  midnight:
    background: "#10131a"
    foreground: "#d8dee9"
    muted: "#65737e"
    whitespace: "#292c33"
    accent: "#88c0d0"
    command: "#8be9fd"
    cursor_normal: "#ff5555"
    cursor_insert: "#ff79c6"
    cursor_replace: "#39ff14"
    cursor_select: "#ffb86c"
    cursor_secondary: "#d8dee9"
    cursor_command: "#bd93f9"
    directory: "#8be9fd"
    destination_file: "#d8dee9"
    destination_explorer: "#8be9fd"
    destination_generated: "#65737e"
    destination_scratch: "#5fd7e7"
    destination_terminal: "#8ddb8c"
    selection: "#2e3440"
    selection_primary: "#694b37"
    fuzzy_match_secondary: "#2e3440"
    fuzzy_match_primary: "#694b37"
    error: "#bf616a"
    warning: "#d08770"
    info: "#a3be8c"
    jump_label_immediate: "#ff5555"
    jump_label_primary: "#5fd7e7"
    jump_label_secondary: "#4ab7c6"
    change_added: "#8ddb8c"
    change_modified: "#d2a8ff"
    change_removed: "#ff7b72"
    diff_added: "#185435"
    diff_removed: "#642830"
    diff_changed: "#51316f"
    syntax:
      comment: "#65737e"
      keyword: "#b48ead"
      markup.heading: "#88c0d0"
      markup.italic: "#b48ead"
      markup.raw: "#a3be8c"
      string: "#a3be8c"
```

### Colour values

A colour is either `#rrggbb` or one of the terminal colour names `black`,
`red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, `grey` and
`dark-grey`.

Runyte keeps every colour as exact RGB and adapts it to your terminal when it
draws:

| Terminal advertises (`COLORTERM` or `TERM`) | Colours drawn |
| --- | --- |
| True colour | The exact palette |
| 256 colours | Nearest xterm cube or grayscale entry |
| Anything less | Nearest basic ANSI colour |

The same applies to programs running in terminal panes. With 256 colours,
pane and popup backgrounds that would land on the same entry are nudged
apart, so you can still tell them apart. In a persistent session, each
attached client adapts the theme to its own terminal, so attaching from a
terminal with fewer colours does not change the workspace theme.

### Terminal ANSI colours

Terminal panes use the theme's sixteen ANSI colours, so a shell or `ls`
matches the rest of the editor. Switching theme recolours output that is
already on screen. To use your outer terminal's palette instead, turn off
`editor.terminal_theme_colors` in `Space o o`. Only colours 0-15 are
replaced. Colours 16-255 and exact RGB stay as the program asked, within your
terminal's colour depth.

A custom theme can set any of the sixteen under `terminal`: `black`, `red`,
`green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, and each name with a
`bright_` prefix. Unknown names and invalid colours are errors. Inside a
theme definition:

```yaml
terminal:
  red: "#e65c57"
  bright_red: "#f08a92"
```

#### What you get when you leave them out

The normal colours, in the order above, take `muted`, `error`, `change_added`,
`warning`, `directory`, `change_modified`, `accent` and `foreground`. The
bright colours take the same roles moved 12% toward white on a dark theme, or
toward black on a light one. Derived colours are moved further toward black or
white until they reach 3:1 contrast with the background. Colours you set are
used exactly, and setting a normal colour does not change its bright partner.

Bundled third-party themes start from their upstream terminal palettes, and
low-contrast entries are moved toward white or black to reach 3:1. Runyte's
own themes derive theirs from the roles above.

A theme with a `reset` background still uses its palette, but Runyte cannot
know the real background, so it cannot promise contrast. Turn the setting off
in that case. Named colours and `reset` in a program's output keep their
usual terminal meaning. Programs cannot read or change the palette with OSC 4.

### Theme colour reference

"Default" is what an omitted field becomes: a fixed colour, or another role's
colour.

The fixed defaults suit dark backgrounds. A light custom theme should set
`selection`, `change_*`, `diff_*` and `jump_label_*` itself, as well as the
base colours.

Setting `warning`, `info`, `change_*` or `diff_*` to `null` uses a fallback
instead of the fixed default. `warning` borrows `change_modified`, and `info`
borrows `change_added` (then terminal yellow and green). `change_*` use the
terminal's green, magenta and red. `diff_*` leave lines unfilled, so only the
gutter marks show the comparison.

#### Base colours

| Role | Colours | Default |
| --- | --- | --- |
| `background` | Ground of the active pane | `#181818` |
| `foreground` | Ordinary text | `#d8d8d8` |
| `muted` | Dimmed interface text | `#585858` |
| `accent` | Pane and popup borders, headings | `#7cafc2` |
| `command` | Command names in the command palette | `accent` |
| `directory` | Directory entries in explorers (files use `foreground`) | `accent` |
| `whitespace` | The `·`, `→`, and `¬` markers | A dim step off `background`, or `muted` if `background` is `reset` |

#### Mode carets

Each one colours the primary caret and the status line's mode label in its
mode.

| Role | Mode | Default |
| --- | --- | --- |
| `cursor_normal` | Normal | `accent` |
| `cursor_insert` | Insert | `error` |
| `cursor_replace` | Replace | Saturated neon green, darker on light grounds. Neon magenta if another mode colour is green. |
| `cursor_select` | Select | `warning` |
| `cursor_command` | Command | `info` |
| `cursor_secondary` | Secondary carets in a multi-selection | `foreground` |

With [`editor.native_cursor`](the-screen.md#the-cursor), your terminal draws the
primary caret in its own colour. The mode colours then apply to the status line
label, and to the caret while a prompt, a list, or the directory tree has the
keyboard.

The primary caret keeps its mode colour in a multi-selection. If your
terminal would draw `cursor_secondary` the same as the primary caret, Runyte
picks another colour.

#### Selections and matches

| Role | Colours | Default |
| --- | --- | --- |
| `selection` | Secondary ranges in a multi-selection | `#383838` |
| `selection_primary` | The primary range and ordinary Select-mode ranges | `selection` |
| `fuzzy_match_secondary` | Individual characters of a scattered fuzzy match | `selection` |
| `fuzzy_match_primary` | A contiguous fuzzy match | `selection_primary` |

By default, `Space s` matches use the same two colours as selections.

#### Git and comparisons

| Role | Colours | Default |
| --- | --- | --- |
| `change_added` | Git gutter mark, added lines in a diff buffer, and count columns in the changed-file list | `#8ddb8c` |
| `change_modified` | Git gutter mark | `#d2a8ff` |
| `change_removed` | Git gutter mark, removed lines in a diff buffer, and count columns in the changed-file list | `#ff7b72` |
| `diff_added` | Line background, side-by-side comparison | `#185435` |
| `diff_removed` | Line background, side-by-side comparison | `#642830` |
| `diff_changed` | Line background, side-by-side comparison | `#51316f` |

`change_*` are strong mark colours. `diff_*` are background tints, dark on
dark themes and light on light ones, so text stays readable. Every built-in
theme uses the same high-contrast green, purple and red here, so a change
looks the same everywhere. `atom-one-dark` and `solarized-dark` use their own
row tints, because their text cannot be read on the shared ones.

#### Destination types

These colour the TYPE column of the Navigator, the buffer list and the
terminal list.

| Role | Type | Default |
| --- | --- | --- |
| `destination_file` | `[file]` | `foreground` |
| `destination_explorer` | `[explorer]` | `directory` |
| `destination_generated` | Generated pages such as `[config]` or `[help]` | `muted` |
| `destination_scratch` | `[scratch]` | `jump_label_primary` |
| `destination_terminal` | `[terminal]` | `change_added` |

The STATE column reuses other roles:

| State | Role |
| --- | --- |
| `[+]` | `change_modified` |
| `[STALE]`, `bell` | `warning` |
| `[RO]`, `exited` | `muted` |
| `unread` | `info` |

#### Notification colours

| Role | Colours | Default |
| --- | --- | --- |
| `error` | Error headings and counts | `#ab4642` |
| `warning` | Warning headings and counts | `#dc9656` |
| `info` | Information headings and unread counts | `#a1b56c` |

#### Jump labels

These colour the `gw` (goto-word) labels.

| Role | Colours | Default |
| --- | --- | --- |
| `jump_label_immediate` | One-key labels for nearby targets. After the first key of a two-key label, the matching second keys move to their target cells in this colour. | `error` |
| `jump_label_primary` | First character of a two-key label | `#5fd7e7` |
| `jump_label_secondary` | Second character of a two-key label | `#4ab7c6` |
| `jump_text_muted` | Ordinary text in the active pane while labels are shown, and every pane while a command prompt is open | `muted` |

Built-in themes use one neon-cyan hue for both characters of a two-key
label, with the second darker on dark backgrounds and lighter on light ones.
The Zenbones light themes use a darker pair, and the mid-gray
`seoulbones-dark` and `zenburned-dark` a brighter one. `light` and `paper` use
lighter grays for `jump_text_muted`.

Text is also dimmed while a prompt is open - `:`, search, rename and other
prompts where you type - but not while a key such as `g` or `Space` waits for
the next one. Carets keep their colours, and the prompt and its completion
list are never dimmed. To turn this off, set `editor.command_mode_dim: false`.

The look of `gw` is inspired by
[`smoka7/hop.nvim`](https://github.com/smoka7/hop.nvim). Runyte's
implementation is independent.

#### Accepted but unused

`status_background` and `status_foreground` are accepted for compatibility.
The status line is drawn on `background` with `foreground` text.

### Syntax colours

`syntax` maps highlight scopes to colours:

```yaml
themes:
  midnight:
    syntax:
      keyword: "#b48ead"
      string: "#a3be8c"
      markup.heading: "#88c0d0"
```

| Kind | Scopes |
| --- | --- |
| Code | `attribute`, `comment`, `constant`, `constructor`, `function`, `keyword`, `label`, `namespace`, `number`, `operator`, `property`, `punctuation`, `string`, `tag`, `type`, `variable` |
| Markdown | `markup.heading`, `markup.bold`, `markup.italic`, `markup.link.text`, `markup.link.url`, `markup.list`, `markup.quote`, `markup.raw`, `markup.strikethrough` |
| Diagnostics | `diagnostic.error`, `diagnostic.warning` |

A scope you leave out uses `foreground`, except the two diagnostic scopes,
which use `error` and `warning`. An unknown scope name is a configuration
error. A tree-sitter capture uses the longest scope that starts it, so
`keyword.control.return` takes the `keyword` colour. Built-in themes colour
every Markdown scope.

Some Markdown scopes also carry a text style, in rendered pages and in the
source alike. The style belongs to the scope, so a theme only picks the
colour:

| Scope | Attribute |
| --- | --- |
| `markup.bold`, `markup.heading` | bold |
| `markup.italic` | italic |
| `markup.link.url` | underline |
| `markup.strikethrough` | crossed out |

### Derived colours

A few colours are computed from the theme, so every theme gets them:

- **Popups** - pickers, choice lists, the command palette, action menus, key
  hints and language-server popups - use a background one small step off
  `background`: lighter on dark themes, darker on light ones.
- **Inactive panes** use a background halfway between `background` and the
  popup background.
- A theme whose `background` is `reset` leaves the background to the
  terminal. Runyte cannot step off a colour it doesn't know, so popups keep the
  same background.

<!-- navigation -->
[Contents](README.md) · [Previous: Action reference](actions-reference.md) · [Next: Commands](commands.md)
