## Panes

A **pane** is a part of the screen that shows one thing: a file, a terminal,
a directory, a Git list and so on. Split the screen into as many panes as you
like, the way you split windows in Vim or panes in tmux. A pane can also float
above the others, which is handy for a quick terminal or a scratch note.

#### Try it

1. Open a file and press `Space w v`. The pane splits in two, side by side,
   both showing the same file.
2. Press `Space f` and open another file in the new pane.
3. Press `Space w h` to move to the left pane and `Space w l` to come back.
4. Press `Space w z`. The pane fills the screen with its text centred. Press it
   again to go back.
5. Press `Ctrl-w p`. A floating pane with a scratch buffer opens above the
   layout. Press `Ctrl-w p` again to hide it.
6. Press `Space w c` to close the pane you are in. The file stays open.

### Pane keys

Pane commands live under `Space w`. `Ctrl-w` is the second spelling, familiar
from Vim. It also works in Insert and Replace modes for `h/j/k/l`, `H/J/K/L`,
`x`, `n`, `p`, `P` and `a`, so `Ctrl-w l` moves right without leaving Insert.
A terminal adds `v/s` and `f/z` (see
[Terminals](terminals.md#terminal-insert-mode)).

| Key | Action |
| --- | --- |
| `Space w v` / `Space w s` (`Ctrl-w v/s`) | Split side by side / stacked |
| `Space w h/j/k/l` (`Ctrl-w h/j/k/l`) | Move to the pane on the left, below, above, right |
| `Ctrl-h/j/k/l` | The same without a prefix, when `editor.fast_pane_keys` is on |
| `Space w w` | Go to the next pane, floating panes included |
| `Space w x` (`Ctrl-w x`) | Swap contents with the pane you were in before, and follow the content |
| `Space w H/J/K/L` (`Ctrl-w H/J/K/L`) | Move the pane to the left, bottom, top or right edge, full height or width |
| `Space w c` (`Ctrl-w c`) | Close the pane; a floating pane is hidden |
| `Space w o` (`Ctrl-w o`) | Close every other pane |
| `Space w =` | Even out pane sizes |
| `Space w f` (`Ctrl-w f`) | Toggle fullscreen |
| `Space w z` (`Ctrl-w z`) | Toggle Zen |
| `Ctrl-w p` / `Ctrl-w P` | Show or hide floating panes / open a new one |
| `:vsplit [path]` / `:hsplit [path]` (`:split`) | Split side by side / stacked, optionally opening a file |
| `:wc` (`:window-close`) | Close the pane; the last pane is never closed this way |
| `:resize` / `:move` / `:merge` | Resize, move or extend the pane from the keyboard |
| `:zen-left` / `:zen-right` | Toggle Zen with the text against the left / right side |

The key-hint popup after `Space w` lists every pane command.

### Splitting

A split shows the same thing in both panes:

- A file shows the same buffer twice. Edits appear in both.
- A directory shows the same listing on the same row. Navigate the new
  pane elsewhere and it gets a listing of its own.
- A terminal is the exception, because it is never shown twice. It stays
  where it is, and the new pane opens the working directory, as `Space E`
  would.

Closing a pane never closes its content. Buffers and terminal sessions stay
open, and you can bring them back with `Space f`, `Space b b` or `Space t t`.

### Fast pane keys

Set `editor.fast_pane_keys: true` to move between panes with a bare
`Ctrl-h/j/k/l`, as many tmux users do. It works in Normal, Select, Insert, and
in a live terminal.

It is off by default because those keys already mean something:

| Key | Normally |
| --- | --- |
| `Ctrl-j` | Insert a newline (Insert mode) |
| `Ctrl-k` | Delete to the end of the line (Insert mode) |
| `Ctrl-h` | `Backspace`, in most terminal programs |
| `Ctrl-l` | Clear the screen, in most terminal programs |

With the setting on, a program in a terminal never receives those four keys.
The `Space w` and `Ctrl-w` spellings keep working. In the explorer, the real
`Backspace` and `Enter` keys still navigate and open.

### Moving panes with the mouse

Drag a border to resize. Hold Alt and drag inside a pane to move it. A thick
**drop outline** shows where it will land when you let go:

- On the outer edge of the layout (two columns or one row), it takes that
  whole edge.
- On the outer quarter of another pane, it splits that pane.
- In the middle of another pane, the two swap contents.

Alt-drag on a floating pane docks it. The outline shows the same places,
found among the docked panes beneath it: an outer edge of the layout, or the
outer quarter of a docked pane. The middle of a pane is not a place for it.
The pane stays floating, where it was, until you let go on one of those
places. Letting go anywhere else, or pressing `Esc`, leaves it floating.

`:move` does the same from the keyboard. Arrows or `h/j/k/l` step through the
places the pane could go, including where it is now. `Enter` applies, `u`
undoes a step, `Esc` cancels. Inside a terminal, Alt-drag belongs to Runyte
even if the program asked for the mouse. Panes can't be moved or docked
while fullscreen or Zen is on. On a floating pane, `:move` still moves it
freely.

#### Extending a pane

Hold Shift and Alt when you start a drag to **extend** the pane instead. Drag
past one of its sides, and that side snaps to the far edge of the pane under
the pointer. Let go to apply it, or press `Esc` to cancel.

Neighbours shrink to make room. Panes that would be covered, or cut into
pieces, close as with `:wc`. Their buffers and terminal sessions stay open.

For example, starting with `AA / BC` (A on top, B and C below):

- extending C upward gives `AC / BC`
- extending B right gives `AC / BB`
- extending B upward leaves B filling the editor

`:merge` is the keyboard version. Arrows or `h/j/k/l` grow the pane over the
neighbour on that side, and the interaction line names the panes that would
close. `u` or `Backspace` undoes a step, `Enter` applies, `Esc` cancels.

### Resizing

Drag a border with the mouse, or use `:resize` from the keyboard.

#### Keyboard resize preview

`:resize` shows a preview of the layout with the selected edge highlighted.
For example, `:resize`, ten presses of `l` and `Enter` move the right edge ten
columns.

| Key | Action |
| --- | --- |
| `Tab` / `Shift-Tab` | Pick the next / previous edge, clockwise; the right edge comes first |
| `h/l` or `Left`/`Right` | Move a vertical edge one column |
| `k/j` or `Up`/`Down` | Move a horizontal edge one row |
| `H/J/K/L` or Shift+arrows | Extend the pane in that direction, as Shift-Alt-drag does |
| `u` | Undo a change (up to 256) |
| `Enter` / `Esc` | Apply / discard everything |

Keys move the edge itself, so moving a left edge right makes the pane
narrower. The directory tree's right edge can be resized here too. `:resize`
replaces the old `:resize-left`, `:resize-right`, `:resize-top` and
`:resize-bottom` commands.

#### Equalizing

`Space w =` evens out the splits. Every pane gets the same width, then every
pane in a column gets the same height. Only the borders move, never the
arrangement.

<a id="docked-and-floating-panes"></a>

### Floating panes

Ordinary panes are docked: they share the split layout. **Floating panes**
sit above it and don't rearrange it. They can show anything a docked pane can.

| Key or command | Action |
| --- | --- |
| `Ctrl-w p` (`:floating-toggle-all`) | Hide every visible floating pane; if none is visible, show the ones last hidden together; if there are none, open a scratch one |
| `Ctrl-w P` (`:floating-new`) | Open a new floating pane with a scratch buffer |
| `Ctrl-w c` (`:floating-hide`) | Hide the focused floating pane |
| `:floating-hide-all` | Hide all floating panes |
| `:floating` | Hide the focused floating pane, or show and focus the topmost one |
| `:floating-open` | Open the active buffer in a new floating pane |
| `:float` / `:dock` | Make the active pane floating / docked |
| `Space w w` | Cycle through visible panes, docked and floating; hidden ones are skipped |

For floating terminals, see [Terminals](terminals.md#floating-terminals).

A floating pane starts centred, at about 80% of the editor area. Hiding or
closing it keeps its content and size, and `Ctrl-w p` twice brings back the
same arrangement. Splitting a floating pane opens another floating pane. The
Navigator's `Tab` menu can float a buffer too.

Drag a floating pane's title to move it. Drag a border or corner to resize
it. Alt-drag it to [dock it at a place you choose](#moving-panes-with-the-mouse);
`:dock` docks it beside the pane you used last. `Ctrl-w f` or `Ctrl-w z`
maximizes it. Floating panes always have full frames, and they work above a
fullscreen or Zen pane.

If you are used to older versions: `Ctrl-w w` no longer cycles panes
(`Space w w` does), and `Ctrl-w p` used to run `previous-destination`. You can
bind them again under `keys`, for example `pane-next` on `Ctrl-w w` (see
[Custom key bindings](custom-key-bindings.md)). In a program,
`pane-floating-open` can change the mode, so each later step must work in
every mode.

### Zen and fullscreen

Both make the active pane fill the editor. They differ in what happens to the
text:

| | `:zen` (`Space w z`) | `:fullscreen` (`Space w f`) |
| --- | --- | --- |
| Text width | Centred, up to `editor.zen_width` (100) cells | Unchanged, as in the split |
| With only one pane | Works, because it narrows the text | Does nothing and says `only one pane` |
| Pane title tag | `[zen]` | `[fullscreen]` |

- Pressing the same key again restores the exact layout you had. Buffers,
  selections and undo history are untouched.
- The two share one state. Asking for the other one switches to it.
- A terminal in Zen gets the centred width and the full height, and the
  program inside is told about its new size. Existing output is not reflowed.
- Both cover the directory tree for the moment, and Zen also hides the session
  strip.
- Leave Zen or fullscreen before rearranging the split layout.

#### Zen on one side

`:zen-left` and `:zen-right` are Zen with the text against the left or the
right side of the pane instead of in the centre. The text has the same width,
up to `editor.zen_width` cells, and the blank space is all on the other side.

| Command | Text column | Pane title tag |
| --- | --- | --- |
| `:zen` | Centred | `[zen]` |
| `:zen-left` | Against the left side | `[zen-left]` |
| `:zen-right` | Against the right side | `[zen-right]` |

- Each command is a toggle. Run it again to restore the layout you had.
- Running another Zen command, or `:fullscreen`, switches to that one.
- Everything else is as in `:zen`. They work with one pane and in a terminal,
  hide the session strip, and use the whole width when the pane is narrower
  than `editor.zen_width`.
- Line numbers and change marks stay at the left edge of the pane.
- Neither has a default key. Bind the actions `toggle-zen-left` and
  `toggle-zen-right` to add one (see
  [Custom key bindings](custom-key-bindings.md)):

```yaml
key-tables:
  text-normal:
    bind:
      F7: toggle-zen-left
      F8: toggle-zen-right
```

The same two lines work in the `terminal-normal` and `terminal-insert` tables.

### Compact panes

Set `editor.pane_style: compact`, or choose **Pane style** on the settings page
(`Space o o`), to win back the frame around panes. The default, `framed`, draws
full borders.

In compact style each pane keeps a tinted title strip. Side-by-side panes
share one separator column, and stacked panes are separated by the lower
pane's title strip. Drag either one to resize. The setting affects docked
panes only.

![Four Runyte panes in compact style: a Rust file, a directory listing, the Git changed-file list, and btop running in a terminal.](https://runyte.com/images/screenshots/compact-grid.webp)

<!-- navigation -->
[Contents](README.md) · [Previous: Files and buffers](files-and-buffers.md) · [Next: Terminals](terminals.md)
