// SPDX-License-Identifier: MPL-2.0

use std::ops::Deref;

use crate::{
    app::{App, CompletionSource, FrameGeometry, MaximizedView, Mode, PromptKind},
    config::{Color as RunyteColor, Theme, ThemeAppearance},
    diff::Change,
    git::{CountKind, DiffLine, LineChange},
    key_hints::{KeyHintRow, KeyHintState, key_hint_description, key_hint_keys, key_hint_layout},
    layout::Rect,
    snapshot::{
        DirectoryTreeRowSnapshot, DirectoryTreeSnapshot, EditorSnapshot, OverlayAction,
        OverlayKind, OverlayLayout, OverlayPreview, OverlaySnapshot, PaneSnapshot, RowSize,
        SnapshotRow, StatusSnapshot, TextRole, TextRunKind,
    },
    terminal::{Cell as TerminalCell, TerminalView},
    workspace::HostFrame,
};
use ratatui::{
    Frame,
    layout::{
        Alignment, Constraint, Direction, Layout as TuiLayout, Margin, Position as ScreenPosition,
        Rect as TuiRect,
    },
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, HighlightSpacing, List, ListItem, ListState, Paragraph,
        StatefulWidget, Wrap,
    },
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::notification::{NotificationCounts, NotificationSeverity};

/// Ratatui's resolved copy of a Runyte theme.
///
/// Conversion happens once at the start of a frame. Everything below this
/// adapter uses terminal colors, while `App` and `Config` retain only
/// frontend-independent values.
struct TuiTheme {
    native_defaults: bool,
    color_depth: TerminalColorDepth,
    terminal: [ratatui::style::Color; 16],
    terminal_theme_colors: bool,
    background: ratatui::style::Color,
    /// The ground behind panes that do not own input, halfway toward the
    /// overlay ground so the three layers remain visually ordered.
    inactive_background: ratatui::style::Color,
    /// The ground every floating overlay paints on, one step off
    /// `background`. Derived from the theme rather than sent with it, so an
    /// attached client separates a host's overlays the same way a standalone
    /// session separates its own.
    overlay_background: ratatui::style::Color,
    foreground: ratatui::style::Color,
    muted: ratatui::style::Color,
    whitespace: ratatui::style::Color,
    jump_text_muted: ratatui::style::Color,
    accent: ratatui::style::Color,
    /// Command names in the command palette, which the theme names apart from
    /// `accent` so a palette need not answer the pane border's colour.
    command: ratatui::style::Color,
    cursor_normal: ratatui::style::Color,
    cursor_insert: ratatui::style::Color,
    cursor_replace: ratatui::style::Color,
    cursor_select: ratatui::style::Color,
    cursor_command: ratatui::style::Color,
    cursor_secondary: ratatui::style::Color,
    directory: ratatui::style::Color,
    destination_file: ratatui::style::Color,
    destination_explorer: ratatui::style::Color,
    destination_generated: ratatui::style::Color,
    destination_scratch: ratatui::style::Color,
    destination_terminal: ratatui::style::Color,
    selection: ratatui::style::Color,
    selection_primary: ratatui::style::Color,
    fuzzy_match_secondary: ratatui::style::Color,
    fuzzy_match_primary: ratatui::style::Color,
    error: ratatui::style::Color,
    warning: ratatui::style::Color,
    info: ratatui::style::Color,
    jump_label_immediate: ratatui::style::Color,
    jump_label_primary: ratatui::style::Color,
    jump_label_secondary: ratatui::style::Color,
    change_added: ratatui::style::Color,
    change_modified: ratatui::style::Color,
    change_removed: ratatui::style::Color,
    diff_added: Option<ratatui::style::Color>,
    diff_removed: Option<ratatui::style::Color>,
    diff_changed: Option<ratatui::style::Color>,
    syntax: Vec<Option<ratatui::style::Color>>,
}

impl TuiTheme {
    #[cfg(test)]
    fn new(theme: &Theme) -> Self {
        Self::with_color_depth(theme, TerminalColorDepth::TrueColor)
    }

    fn with_color_depth(theme: &Theme, color_depth: TerminalColorDepth) -> Self {
        let color = |value| to_tui_color_for(value, color_depth);
        let background = color(theme.background);
        let inactive_background = distinct_surface_color(
            theme.inactive_background(),
            color_depth,
            theme.appearance(),
            &[background],
        );
        let overlay_background = distinct_surface_color(
            theme.overlay_background(),
            color_depth,
            theme.appearance(),
            &[background, inactive_background],
        );
        let mut resolved = Self {
            native_defaults: false,
            color_depth,
            terminal: theme.terminal.map(color),
            terminal_theme_colors: true,
            background,
            inactive_background,
            overlay_background,
            foreground: color(theme.foreground),
            muted: color(theme.muted),
            whitespace: color(theme.whitespace),
            jump_text_muted: color(theme.jump_text_muted),
            accent: color(theme.accent),
            command: color(theme.command),
            cursor_normal: color(theme.cursor_normal),
            cursor_insert: color(theme.cursor_insert),
            cursor_replace: color(theme.cursor_replace),
            cursor_select: color(theme.cursor_select),
            cursor_command: color(theme.cursor_command),
            cursor_secondary: color(theme.cursor_secondary),
            directory: color(theme.directory),
            destination_file: color(theme.destination_file),
            destination_explorer: color(theme.destination_explorer),
            destination_generated: color(theme.destination_generated),
            destination_scratch: color(theme.destination_scratch),
            destination_terminal: color(theme.destination_terminal),
            selection: color(theme.selection),
            selection_primary: color(theme.selection_primary),
            fuzzy_match_secondary: color(theme.fuzzy_match_secondary),
            fuzzy_match_primary: color(theme.fuzzy_match_primary),
            error: color(theme.error),
            warning: color(theme.warning),
            info: color(theme.info),
            jump_label_immediate: color(theme.jump_label_immediate),
            jump_label_primary: color(theme.jump_label_primary),
            jump_label_secondary: color(theme.jump_label_secondary),
            change_added: color(theme.change_added),
            change_modified: color(theme.change_modified),
            change_removed: color(theme.change_removed),
            diff_added: theme.diff_added.map(color),
            diff_removed: theme.diff_removed.map(color),
            diff_changed: theme.diff_changed.map(color),
            syntax: theme.syntax.iter().map(|value| value.map(color)).collect(),
        };
        let primary_cursors = [
            resolved.cursor_normal,
            resolved.cursor_insert,
            resolved.cursor_replace,
            resolved.cursor_select,
            resolved.cursor_command,
        ];
        if primary_cursors
            .iter()
            .any(|primary| same_terminal_color(resolved.cursor_secondary, *primary))
            || same_terminal_color(resolved.cursor_secondary, resolved.background)
        {
            // Indexed and basic palettes can merge two distinct RGB roles.
            // Pick a visible neutral first, then another free terminal colour.
            let candidates = match theme.appearance() {
                Some(ThemeAppearance::Light) => [
                    ratatui::style::Color::Black,
                    ratatui::style::Color::Blue,
                    ratatui::style::Color::Red,
                    ratatui::style::Color::Magenta,
                    ratatui::style::Color::Cyan,
                    ratatui::style::Color::Green,
                    ratatui::style::Color::Yellow,
                    ratatui::style::Color::Gray,
                ],
                _ => [
                    ratatui::style::Color::Gray,
                    ratatui::style::Color::Yellow,
                    ratatui::style::Color::Cyan,
                    ratatui::style::Color::Green,
                    ratatui::style::Color::Magenta,
                    ratatui::style::Color::Blue,
                    ratatui::style::Color::Red,
                    ratatui::style::Color::Black,
                ],
            };
            if let Some(candidate) = candidates.into_iter().find(|candidate| {
                !same_terminal_color(*candidate, resolved.background)
                    && !primary_cursors
                        .iter()
                        .any(|primary| same_terminal_color(*candidate, *primary))
            }) {
                resolved.cursor_secondary = candidate;
            }
        }
        resolved
    }

    fn syntax_color(&self, scope: crate::syntax::Scope) -> Option<ratatui::style::Color> {
        self.syntax.get(scope.index()).copied().flatten()
    }

    fn cursor(&self, mode: Mode) -> ratatui::style::Color {
        match mode {
            Mode::Insert => self.cursor_insert,
            Mode::Replace => self.cursor_replace,
            Mode::Select => self.cursor_select,
            Mode::Command | Mode::List => self.cursor_command,
            Mode::Normal => self.cursor_normal,
        }
    }

    fn pane_background(&self, active: bool) -> ratatui::style::Color {
        if active {
            self.background
        } else {
            self.inactive_background
        }
    }

    fn status_style(&self) -> Style {
        Style::default().fg(self.foreground).bg(self.background)
    }

    fn mode_status_style(&self, mode: Mode) -> Style {
        Style::default().fg(self.background).bg(self.cursor(mode))
    }
}

/// Resolve explicit terminal colours to their RGB appearance.
fn terminal_color_rgb(color: ratatui::style::Color) -> Option<[u8; 3]> {
    use ratatui::style::Color;
    Some(match color {
        Color::Reset => return None,
        Color::Black => xterm_color(0),
        Color::Red => xterm_color(1),
        Color::Green => xterm_color(2),
        Color::Yellow => xterm_color(3),
        Color::Blue => xterm_color(4),
        Color::Magenta => xterm_color(5),
        Color::Cyan => xterm_color(6),
        Color::Gray => xterm_color(7),
        Color::DarkGray => xterm_color(8),
        Color::LightRed => xterm_color(9),
        Color::LightGreen => xterm_color(10),
        Color::LightYellow => xterm_color(11),
        Color::LightBlue => xterm_color(12),
        Color::LightMagenta => xterm_color(13),
        Color::LightCyan => xterm_color(14),
        Color::White => xterm_color(15),
        Color::Rgb(red, green, blue) => [red, green, blue],
        Color::Indexed(index) => xterm_color(index),
    })
}

fn same_terminal_color(left: ratatui::style::Color, right: ratatui::style::Color) -> bool {
    terminal_color_rgb(left) == terminal_color_rgb(right)
}

/// Keeps Runyte's three semantic grounds distinct after indexed conversion.
///
/// Two nearby RGB surfaces can share their nearest xterm entry even though
/// their exact colours are visibly ordered. Only a collision is moved, and it
/// continues in the theme's existing direction away from the active pane.
fn distinct_surface_color(
    mut source: RunyteColor,
    color_depth: TerminalColorDepth,
    appearance: Option<ThemeAppearance>,
    occupied: &[ratatui::style::Color],
) -> ratatui::style::Color {
    let mut converted = to_tui_color_for(source, color_depth);
    let Some(appearance) = appearance.filter(|_| color_depth == TerminalColorDepth::Indexed) else {
        return converted;
    };
    for _ in 0..8 {
        if !occupied.contains(&converted) {
            return converted;
        }
        source = source.stepped_off(appearance, 0.04);
        converted = to_tui_color_for(source, color_depth);
    }
    converted
}

/// Colour range the outer terminal says it can display.
///
/// This belongs to the bundled frontend rather than to `Theme`: persistent
/// hosts retain exact RGB values, while each attached client adapts the same
/// semantic frame to the terminal it is currently using.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalColorDepth {
    Basic,
    Indexed,
    TrueColor,
}

impl TerminalColorDepth {
    /// Classifies a color count detected by the bundled terminal frontend.
    pub fn from_color_count(colors: u16) -> Self {
        match colors {
            u16::MAX => Self::TrueColor,
            256.. => Self::Indexed,
            _ => Self::Basic,
        }
    }

    fn rgb(self, red: u8, green: u8, blue: u8) -> ratatui::style::Color {
        match self {
            Self::TrueColor => ratatui::style::Color::Rgb(red, green, blue),
            Self::Indexed => ratatui::style::Color::Indexed(nearest_xterm_color(red, green, blue)),
            Self::Basic => nearest_basic_color(red, green, blue),
        }
    }
}

fn color_distance(left: [u8; 3], right: [u8; 3]) -> u32 {
    left.into_iter()
        .zip(right)
        .map(|(left, right)| {
            let difference = i32::from(left) - i32::from(right);
            difference.unsigned_abs().pow(2)
        })
        .sum()
}

/// Maps exact RGB onto xterm's stable 6×6×6 cube or grayscale ramp.
///
/// The first sixteen palette entries are deliberately excluded because a
/// terminal profile may redefine them. The cube and grayscale entries are the
/// portable part of an advertised 256-colour terminal.
fn nearest_xterm_color(red: u8, green: u8, blue: u8) -> u8 {
    const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let component = |value: u8| -> usize {
        CUBE_LEVELS
            .iter()
            .enumerate()
            .min_by_key(|(_, level)| u8::abs_diff(value, **level))
            .map(|(index, _)| index)
            .unwrap_or_default()
    };
    let cube = [component(red), component(green), component(blue)];
    let cube_rgb = [
        CUBE_LEVELS[cube[0]],
        CUBE_LEVELS[cube[1]],
        CUBE_LEVELS[cube[2]],
    ];
    let cube_index = 16 + 36 * cube[0] + 6 * cube[1] + cube[2];

    let average = (u16::from(red) + u16::from(green) + u16::from(blue)) / 3;
    let gray = usize::from(average.saturating_sub(8).saturating_add(5) / 10).min(23);
    let gray_level = 8 + gray as u8 * 10;
    let gray_rgb = [gray_level; 3];
    if color_distance([red, green, blue], gray_rgb) < color_distance([red, green, blue], cube_rgb) {
        232 + gray as u8
    } else {
        cube_index as u8
    }
}

fn nearest_basic_color(red: u8, green: u8, blue: u8) -> ratatui::style::Color {
    use ratatui::style::Color as TuiColor;

    const COLORS: [(TuiColor, [u8; 3]); 8] = [
        (TuiColor::Black, [0, 0, 0]),
        (TuiColor::Red, [128, 0, 0]),
        (TuiColor::Green, [0, 128, 0]),
        (TuiColor::Yellow, [128, 128, 0]),
        (TuiColor::Blue, [0, 0, 128]),
        (TuiColor::Magenta, [128, 0, 128]),
        (TuiColor::Cyan, [0, 128, 128]),
        (TuiColor::Gray, [192, 192, 192]),
    ];
    COLORS
        .into_iter()
        .min_by_key(|(_, candidate)| color_distance([red, green, blue], *candidate))
        .map(|(color, _)| color)
        .unwrap_or(TuiColor::Reset)
}

#[cfg(test)]
fn to_tui_color(color: RunyteColor) -> ratatui::style::Color {
    to_tui_color_for(color, TerminalColorDepth::TrueColor)
}

fn to_tui_color_for(color: RunyteColor, color_depth: TerminalColorDepth) -> ratatui::style::Color {
    use ratatui::style::Color as TuiColor;

    match color {
        RunyteColor::Reset => TuiColor::Reset,
        RunyteColor::Black => TuiColor::Black,
        RunyteColor::Red => TuiColor::Red,
        RunyteColor::Green => TuiColor::Green,
        RunyteColor::Yellow => TuiColor::Yellow,
        RunyteColor::Blue => TuiColor::Blue,
        RunyteColor::Magenta => TuiColor::Magenta,
        RunyteColor::Cyan => TuiColor::Cyan,
        RunyteColor::White if color_depth == TerminalColorDepth::Basic => TuiColor::Gray,
        RunyteColor::White => TuiColor::White,
        RunyteColor::Gray => TuiColor::Gray,
        RunyteColor::DarkGray if color_depth == TerminalColorDepth::Basic => TuiColor::Black,
        RunyteColor::DarkGray => TuiColor::DarkGray,
        RunyteColor::Rgb(red, green, blue) => color_depth.rgb(red, green, blue),
    }
}

/// Frame-local adapter that shadows `App::theme` with its converted palette
/// and otherwise delegates to the application facade.
struct TuiApp<'a> {
    app: &'a App,
    theme: TuiTheme,
}

impl<'a> TuiApp<'a> {
    fn with_color_depth(app: &'a App, theme: &Theme, color_depth: TerminalColorDepth) -> Self {
        let theme = TuiTheme::with_color_depth(theme, color_depth);
        Self { app, theme }
    }
}

impl Deref for TuiApp<'_> {
    type Target = App;

    fn deref(&self) -> &Self::Target {
        self.app
    }
}

/// Converts Ratatui's frame partition into frontend-independent geometry.
pub fn frame_geometry(screen: TuiRect) -> FrameGeometry {
    let [editor_area, global_status_line, interaction_line] = TuiLayout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(screen);
    FrameGeometry {
        screen: from_tui_rect(screen),
        editor: from_tui_rect(editor_area),
        status: from_tui_rect(global_status_line),
        message: from_tui_rect(interaction_line),
    }
}

// How every selectable row says it is the selected one, kept together
// because the two renderers below drifted apart on it once already. Three
// separable signals: a marker in a reserved gutter, a background that runs
// the whole row, and the per-character emphasis that the other two never
// repaint. `context/reference/ui-vocabulary.md` names them.

/// The marker drawn in a selected row's gutter.
const SELECTION_MARKER: &str = "▸ ";

/// What an unselected row puts in the gutter instead. Every row of a
/// marker-using list pays for the gutter, selected or not, so a label never
/// shifts sideways as the selection moves; the two must therefore stay the
/// same width, which `the_selection_marker_reserves_its_gutter_on_every_row`
/// checks.
const SELECTION_GUTTER: &str = "  ";

/// The style that distinguishes the selected row, everywhere one is drawn.
///
/// Background only, deliberately. Ratatui paints `highlight_style` over the
/// finished row with `Buffer::set_style`, which patches rather than replaces,
/// so a foreground here also repainted the per-character emphasis
/// underneath: the accent on a row's mnemonic letter, and the fuzzy-match
/// highlights that say why a candidate matched. The background says *which*
/// row is selected; emphasis says *what about it*. Neither can overwrite the
/// other and still be read.
fn selection_style(theme: &TuiTheme) -> Style {
    Style::default().bg(theme.selection)
}

/// The gutter marker, in the accent the overlay borders already use.
///
/// Returned styled rather than as a bare string so a Ratatui list draws the
/// same marker the hand-built snapshot rows do: `highlight_style` carries no
/// foreground any more, so an unstyled symbol would inherit the list's body
/// colour and the two renderers would disagree again.
fn selection_marker(theme: &TuiTheme) -> Line<'static> {
    Line::from(Span::styled(
        SELECTION_MARKER,
        Style::default().fg(theme.accent),
    ))
}

/// Trims one row's spans to the width it has, then squares off a selected
/// row by padding the remainder with its own background.
///
/// Snapshot overlay rows share a paragraph with the overlay's message, which
/// still has to wrap. Fitting each row here keeps that wrap from ever
/// reaching one, which matters twice over: a wrapped row takes two lines out
/// of a height budget that is counted in rows, and its selection background
/// stops wherever the text happens to end instead of squaring off the
/// column. A Ratatui list truncates its items for the same reason, so this
/// is also what keeps the two renderers agreeing about a row too long to
/// show.
fn fit_row(spans: Vec<Span<'static>>, width: usize, ground: Option<Style>) -> Line<'static> {
    let mut fitted: Vec<Span<'static>> = Vec::with_capacity(spans.len() + 1);
    let mut used = 0usize;
    for span in spans {
        if used >= width {
            break;
        }
        let span_width = UnicodeWidthStr::width(span.content.as_ref());
        if used + span_width <= width {
            used += span_width;
            fitted.push(span);
            continue;
        }
        let mut content = String::new();
        for cluster in span.content.graphemes(true) {
            let cells = crate::grapheme::width(cluster);
            if used + cells > width {
                break;
            }
            used += cells;
            content.push_str(cluster);
        }
        if !content.is_empty() {
            fitted.push(Span::styled(content, span.style));
        }
        break;
    }
    if let Some(ground) = ground
        && used < width
    {
        fitted.push(Span::styled(" ".repeat(width - used), ground));
    }
    Line::from(fitted)
}

/// Fits a row while reserving its right edge for one short final column.
///
/// Session identity may be much wider than the list beside a preview. Clipping
/// the middle keeps the final activity value visible without changing the
/// semantic six-column order or making every picker adopt session-specific
/// width rules.
fn fit_row_with_trailing(
    spans: Vec<Span<'static>>,
    trailing: Option<Span<'static>>,
    width: usize,
    ground: Option<Style>,
) -> Line<'static> {
    fit_row_with_trailing_spans(spans, trailing.into_iter().collect(), width, ground)
}

/// [`fit_row_with_trailing`] for a trailing run drawn in more than one style.
fn fit_row_with_trailing_spans(
    spans: Vec<Span<'static>>,
    trailing: Vec<Span<'static>>,
    width: usize,
    ground: Option<Style>,
) -> Line<'static> {
    let trailing = trailing
        .into_iter()
        .filter(|span| !span.content.is_empty())
        .collect::<Vec<_>>();
    if trailing.is_empty() {
        return fit_row(spans, width, ground);
    }
    let trailing_width = trailing
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum::<usize>()
        .min(width);
    let main_width = width.saturating_sub(trailing_width);
    let mut fitted = fit_row(spans, main_width, None).spans;
    let used = fitted
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum::<usize>();
    fitted.extend(fit_row(trailing, width.saturating_sub(used), None).spans);
    let used = fitted
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum::<usize>();
    if let Some(ground) = ground
        && used < width
    {
        fitted.push(Span::styled(" ".repeat(width - used), ground));
    }
    Line::from(fitted)
}

/// The characters of a row label to draw, each with the position it came
/// from, or `None` for the ellipsis standing in for what was left out.
///
/// A label wider than `budget` cells is shortened in the middle of the run
/// starting at `elide_from`, keeping everything before that run and as much
/// of its end as fits: the end of a path is its file name, which is the part
/// a reader is looking for. A shortened label is padded back to exactly
/// `budget` cells, so every row's trailing column still starts in one place.
/// Without `elide_from`, or with too little room to say anything useful, the
/// label is returned whole for ordinary clipping.
fn elided_label(
    label: &str,
    elide_from: Option<usize>,
    budget: usize,
) -> Vec<(Option<usize>, char)> {
    let characters = label.chars().enumerate().map(|(index, c)| (Some(index), c));
    let whole = || characters.clone().collect::<Vec<_>>();
    // Each character's width sits on its first code point, and only a
    // character's first code point may start or end what is kept, so an
    // ellipsis never cuts an emoji sequence apart.
    let cells = crate::grapheme::starts(label.chars())
        .map(|(_, width)| width)
        .collect::<Vec<_>>();
    let cells_of = |item: &(Option<usize>, char)| match item.0 {
        Some(index) => cells[index].unwrap_or(0),
        None => item.1.width().unwrap_or(0),
    };
    let starts = |item: &(Option<usize>, char)| item.0.is_none_or(|index| cells[index].is_some());
    let width = |run: &[(Option<usize>, char)]| run.iter().map(cells_of).sum::<usize>();
    let all = whole();
    let Some(from) = elide_from.filter(|from| *from < all.len()) else {
        return all;
    };
    if width(&all) <= budget {
        return all;
    }
    let (head, name) = all.split_at(from);
    // Padding that aligns a short name with a long one is the first thing a
    // row too narrow for it gives up, before any character of the name.
    let name = &name[..name
        .iter()
        .rposition(|(_, character)| *character != ' ')
        .map_or(0, |last| last + 1)];
    let fill = |mut kept: Vec<(Option<usize>, char)>| {
        let used = width(&kept);
        kept.extend(std::iter::repeat_n(
            (None, ' '),
            budget.saturating_sub(used),
        ));
        kept
    };
    if width(head) + width(name) <= budget {
        let mut kept = head.to_vec();
        kept.extend_from_slice(name);
        return fill(kept);
    }
    let room = budget.saturating_sub(width(head));
    // One cell for the ellipsis and at least one for the end of the name.
    if room < 2 {
        return all;
    }
    let base_start = name
        .iter()
        .rposition(|(_, character)| *character == '/' || (cfg!(windows) && *character == '\\'))
        .map_or(0, |slash| slash + 1);
    let tail_room = width(&name[base_start..]).max((room - 1) / 2).min(room - 1);
    let mut tail_start = name.len();
    let mut tail_width = 0;
    while tail_start > 0 {
        let mut start = tail_start - 1;
        while start > 0 && !starts(&name[start]) {
            start -= 1;
        }
        let next = width(&name[start..tail_start]);
        if tail_width + next > tail_room {
            break;
        }
        tail_width += next;
        tail_start = start;
    }
    let head_room = room - 1 - tail_width;
    let mut front_end = 0;
    let mut front_width = 0;
    while front_end < tail_start {
        let mut end = front_end + 1;
        while end < tail_start && !starts(&name[end]) {
            end += 1;
        }
        let next = width(&name[front_end..end]);
        if front_width + next > head_room {
            break;
        }
        front_width += next;
        front_end = end;
    }
    let mut kept = head.to_vec();
    kept.extend_from_slice(&name[..front_end]);
    kept.push((None, '…'));
    kept.extend_from_slice(&name[tail_start..]);
    fill(kept)
}

/// Spans built one per code point, merged wherever a code point continues the
/// character the previous span ends with: a frontend measures and places each
/// span on its own, so half an emoji sequence per span would be drawn as two.
/// The merged span keeps the style of the character's first code point.
fn join_clusters(spans: impl IntoIterator<Item = Span<'static>>) -> Vec<Span<'static>> {
    let mut joined: Vec<Span<'static>> = Vec::new();
    for span in spans {
        if let Some(previous) = joined.last_mut()
            && let Some(first) = span.content.chars().next()
            && let Some(last) = previous.content.graphemes(true).next_back()
            && crate::grapheme::extends(&mut last.to_owned(), first)
        {
            previous.content.to_mut().push_str(&span.content);
            continue;
        }
        joined.push(span);
    }
    joined
}

/// The tint covering character `position` of a row's label, or of its
/// trailing detail when `trailing` is set.
fn tint_at(
    tints: &[crate::snapshot::TintedRun],
    trailing: bool,
    position: usize,
) -> Option<crate::snapshot::RowTint> {
    tints
        .iter()
        .find(|run| {
            run.trailing == trailing && (run.start..run.start + run.len).contains(&position)
        })
        .map(|run| run.tint)
}

fn tint_color(theme: &TuiTheme, tint: crate::snapshot::RowTint) -> ratatui::style::Color {
    use crate::snapshot::RowTint;
    match tint {
        RowTint::File => theme.destination_file,
        RowTint::Explorer => theme.destination_explorer,
        RowTint::Generated => theme.destination_generated,
        RowTint::Scratch => theme.destination_scratch,
        RowTint::Terminal => theme.destination_terminal,
        RowTint::Modified => theme.change_modified,
        RowTint::Stale | RowTint::Bell => theme.warning,
        RowTint::ReadOnly | RowTint::Exited => theme.muted,
        RowTint::Unread => theme.info,
    }
}

/// A trailing detail, after its two-cell separator, split into styled runs
/// by its tints.
fn tinted_trailing(
    text: &str,
    tints: &[crate::snapshot::TintedRun],
    style: Style,
    tinted: bool,
    theme: &TuiTheme,
) -> Vec<Span<'static>> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut spans = vec![Span::styled("  ", style)];
    spans.extend(text.chars().enumerate().map(|(position, character)| {
        let style = match tint_at(tints, true, position).filter(|_| tinted) {
            Some(tint) => style.fg(tint_color(theme, tint)),
            None => style,
        };
        Span::styled(character.to_string(), style)
    }));
    spans
}

/// Draws a list's non-selectable column labels in the same three regions as
/// its rows. Marker-using lists still pay for the empty selection gutter, and
/// the final heading follows the trailing column's clipping rule.
fn column_header_line(
    label: &str,
    detail: &str,
    trailing_detail: &str,
    width: usize,
    marker: bool,
    theme: &TuiTheme,
) -> Line<'static> {
    let style = Style::default().fg(theme.muted).bold();
    let mut spans = Vec::new();
    if marker {
        spans.push(Span::raw(SELECTION_GUTTER));
    }
    spans.push(Span::styled(label.to_owned(), style));
    if !detail.is_empty() {
        spans.push(Span::styled(format!("  {detail}"), style));
    }
    let trailing =
        (!trailing_detail.is_empty()).then(|| Span::styled(format!("  {trailing_detail}"), style));
    fit_row_with_trailing(spans, trailing, width, None)
}

/// Whether an overlay kind draws the selection marker gutter.
///
/// Choose-one row lists do. Caret-anchored context overlays do not: they are
/// narrow by design and sit against the source text they describe, where two
/// borrowed columns cost more than the marker adds, and the full-width
/// background already answers which row is selected on its own.
fn uses_selection_marker(kind: OverlayKind) -> bool {
    !matches!(
        kind,
        OverlayKind::Completion
            | OverlayKind::Signature
            | OverlayKind::Hover
            | OverlayKind::KeyHints
    )
}

/// Draws one immutable normal-editor snapshot and any current overlays after
/// adapting its exact colours to the outer terminal.
pub fn render(
    frame: &mut Frame<'_>,
    app: &App,
    snapshot: &EditorSnapshot,
    key_hints: &KeyHintState,
    color_depth: TerminalColorDepth,
) {
    render_editor_frame(frame, app, snapshot, key_hints, color_depth);
}

/// Preserves exact RGB for presentation-oriented test backends.
///
/// Production frontends must use [`render`] and supply the attached terminal's
/// detected colour depth.
#[doc(hidden)]
pub fn render_exact_colors_for_test(
    frame: &mut Frame<'_>,
    app: &App,
    snapshot: &EditorSnapshot,
    key_hints: &KeyHintState,
) {
    render_editor_frame(
        frame,
        app,
        snapshot,
        key_hints,
        TerminalColorDepth::TrueColor,
    );
}

fn render_editor_frame(
    frame: &mut Frame<'_>,
    app: &App,
    snapshot: &EditorSnapshot,
    key_hints: &KeyHintState,
    color_depth: TerminalColorDepth,
) {
    if draw_resize(
        frame,
        &TuiTheme::with_color_depth(&snapshot.theme, color_depth),
        snapshot,
    ) {
        return;
    }
    let overlays = app.overlay_snapshots();
    let confirmation_overlay = overlays
        .iter()
        .find(|overlay| overlay.kind == OverlayKind::Confirmation);
    // List managers keep their underlying result list open while a contextual
    // action menu is on top. The last BufferActions snapshot is therefore the
    // active menu regardless of whether it belongs to a buffer, workspace,
    // terminal, or ordinary selection.
    let action_overlay = overlays
        .iter()
        .rev()
        .find(|overlay| overlay.kind == OverlayKind::BufferActions);
    // A completing prompt's assistance is drawn from its snapshot, so the
    // list an attached client sees and the one a standalone editor draws are
    // the same list in the same corner rather than two readings of it.
    let path_completion_overlay = overlays
        .iter()
        .find(|overlay| overlay.kind == OverlayKind::PathCompletion);
    let path_overlay = if app.path_action_menu_open() {
        overlays
            .iter()
            .find(|overlay| overlay.kind == OverlayKind::PathActions)
    } else if app.path_popup_open() {
        overlays
            .iter()
            .find(|overlay| overlay.kind == OverlayKind::Path)
    } else {
        None
    };
    let mut app = TuiApp::with_color_depth(app, &snapshot.theme, color_depth);
    app.theme.terminal_theme_colors = snapshot.terminal_theme_colors;
    let editor_area = snapshot.geometry.editor;
    let mut pane_cursor = PaneCursor::new(Frontend::Terminal, snapshot, &overlays);
    let global_status_line_area = to_tui_rect(snapshot.geometry.status);
    let interaction_line_area = to_tui_rect(snapshot.geometry.message);

    draw_session_strip(frame, &app.theme, snapshot);
    if let Some(tree) = &snapshot.directory_tree {
        draw_directory_tree(frame, &app.theme, tree);
    }
    for pane in &snapshot.panes {
        pane_cursor.pane(frame, &app.theme, snapshot, pane);
    }
    draw_pane_drop(frame, &app.theme, snapshot.pane_drop);
    if let Some(tree) = &snapshot.directory_tree {
        place_directory_tree_cursor(frame, tree, &snapshot.panes);
    }

    draw_status(
        frame,
        &app.theme,
        &snapshot.status,
        if app.is_editor_mode() {
            SessionMode::Editor
        } else {
            SessionMode::Standalone
        },
        global_status_line_area,
        interaction_line_area,
    );
    if app.merge_review_reads_keys() {
        // Its snapshot is then the only overlay, and places its own cursor.
        for overlay in &overlays {
            draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
        }
    } else if app.native_prompt_input_rejected() {
        // Native legacy draw helpers do not carry overlay feedback. Use the
        // same complete snapshots as the attached frontend while it is shown.
        for overlay in &overlays {
            draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
        }
        place_prompt_cursor(frame, &snapshot.status, interaction_line_area);
    } else if app.plugins.input.is_some() {
        if let Some(overlay) = overlays.iter().find(|o| o.kind == OverlayKind::Prompt) {
            draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
        }
    } else if app.fs_confirmation.is_some() {
        draw_fs_confirmation(frame, &app, editor_area);
    } else if app.picker.is_some() {
        draw_picker(frame, &app, editor_area);
    } else if let Some(actions) = action_overlay {
        draw_snapshot_overlay(frame, &app.theme, actions, snapshot);
    } else if app.list.is_some() {
        if let Some(overlay) = overlays
            .iter()
            .find(|overlay| overlay.kind == OverlayKind::ResultList && overlay.message.is_some())
        {
            // Permission warnings and storage failures belong to the overlay
            // in standalone mode just as they do in an attached frontend.
            draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
        } else {
            draw_list(frame, &app, editor_area);
        }
        // The keys that continue a prefix pending at the list.
        if let Some(hints) = overlays
            .iter()
            .find(|overlay| overlay.kind == OverlayKind::KeyHints)
        {
            draw_snapshot_overlay(frame, &app.theme, hints, snapshot);
        }
    } else if let Some(choice) = overlays.iter().find(|overlay| {
        overlay.kind == OverlayKind::ResultList
            && overlay.purpose == crate::snapshot::OverlayPurpose::Choice
    }) {
        // Some native choices deliberately keep only fenced metadata in App;
        // their immutable snapshot is the complete rendering owner.
        draw_snapshot_overlay(frame, &app.theme, choice, snapshot);
    } else {
        if let Some(overlay) = path_completion_overlay {
            draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
        } else if app.mode == Mode::Command && app.prompt_kind == PromptKind::Command {
            if app.plugin_id_completion_open() {
                if let Some(overlay) = overlays
                    .iter()
                    .find(|overlay| overlay.kind == OverlayKind::CommandPalette)
                {
                    draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
                }
            } else {
                draw_command_palette(frame, &app, editor_area);
            }
        } else if app.mode == Mode::Command && app.prompt_kind == PromptKind::ExternalProgram {
            draw_program_hints(frame, &app, editor_area);
            if app.program_action_menu.is_some() {
                draw_program_actions(frame, &app, editor_area);
            }
        } else if app.mode == Mode::Command
            && matches!(app.prompt_kind, PromptKind::SettingValue(_))
        {
            draw_setting_prompt(frame, &app, editor_area);
        } else if let Some(overlay) = overlays
            .iter()
            .find(|overlay| overlay.kind == OverlayKind::Prompt)
        {
            // An indentation override explains its value or pattern here, and
            // why one was refused; the interaction line holds the text.
            draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
        } else if app.key_hint_mode().is_some() && key_hints.is_visible() {
            pane_cursor.cover(draw_key_hints(frame, &app, key_hints, editor_area));
        }
        // Language-server popups are anchored to the caret and drawn last, so
        // they sit above the text without displacing it.
        pane_cursor.cover(draw_hover(frame, &app, snapshot, editor_area));
        pane_cursor.cover(draw_signature(frame, &app, snapshot, editor_area));
        pane_cursor.cover(draw_completion(frame, &app, snapshot, editor_area));
        if !matches!(app.prompt_kind, PromptKind::SettingValue(_)) {
            place_prompt_cursor(frame, &snapshot.status, interaction_line_area);
        }
    }
    if let Some(confirmation) = confirmation_overlay {
        draw_snapshot_overlay(frame, &app.theme, confirmation, snapshot);
    }
    if let Some(overlay) = path_overlay {
        draw_snapshot_overlay(frame, &app.theme, overlay, snapshot);
    }
    pane_cursor.place(frame);
}

/// Who presents a frame, which decides what can draw a caret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Frontend {
    /// A terminal, with a cursor of its own.
    Terminal,
    /// The desktop window attached to a session, which paints every caret.
    Window,
    /// The standalone desktop window, which also supplies default colours.
    StandaloneWindow,
}

/// The terminal cursor standing in for the active pane's primary caret.
///
/// A terminal has one cursor. The pane gets it only while nothing else takes
/// the keyboard; a prompt, a list or the directory tree otherwise keeps its
/// own cursor, or none, and the pane's caret is painted as it is without
/// `editor.native_cursor`.
#[derive(Debug)]
struct PaneCursor {
    enabled: bool,
    position: Option<ScreenPosition>,
}

impl PaneCursor {
    fn new(frontend: Frontend, editor: &EditorSnapshot, overlays: &[OverlaySnapshot]) -> Self {
        Self {
            enabled: editor.native_cursor
                && frontend == Frontend::Terminal
                && editor.status.prompt_cursor_column.is_none()
                && editor
                    .directory_tree
                    .as_ref()
                    .is_none_or(|tree| !tree.focused)
                && overlays.iter().all(|overlay| {
                    matches!(
                        overlay.kind,
                        OverlayKind::Completion
                            | OverlayKind::Signature
                            | OverlayKind::Hover
                            | OverlayKind::KeyHints
                    )
                }),
            position: None,
        }
    }

    /// Draws one pane. A pane drawn later can lie over the active one.
    fn pane(
        &mut self,
        frame: &mut Frame<'_>,
        theme: &TuiTheme,
        editor: &EditorSnapshot,
        pane: &PaneSnapshot,
    ) {
        if pane.drawable {
            self.cover(Some(to_tui_rect(pane.area)));
        }
        if let Some(position) = draw_focused_pane(frame, theme, editor, pane, self.enabled) {
            self.position = Some(position);
        }
    }

    /// Notes a surface painted over the panes. A terminal shows its cursor
    /// through whatever is drawn on that cell, so a covered one is left out.
    fn cover(&mut self, area: Option<TuiRect>) {
        if let Some(position) = self.position
            && area.is_some_and(|area| area.contains(position))
        {
            self.position = None;
        }
    }

    fn place(&self, frame: &mut Frame<'_>) {
        if let Some(position) = self.position.filter(|at| frame.area().contains(*at)) {
            frame.set_cursor_position(position);
        }
    }
}

fn draw_session_strip(frame: &mut Frame<'_>, theme: &TuiTheme, snapshot: &EditorSnapshot) {
    let Some(strip) = &snapshot.session_strip else {
        return;
    };
    let editor = snapshot.geometry.editor;
    if editor.y == snapshot.geometry.screen.y || editor.width == 0 {
        return;
    }
    let area = TuiRect::new(editor.x, editor.y - 1, editor.width, 1);
    let layout = strip.layout(area.width);
    let mut spans = layout
        .entries
        .into_iter()
        .map(|label| {
            Span::styled(
                label.text,
                if strip.entries[label.index].current {
                    Style::default().fg(theme.accent).bg(theme.selection).bold()
                } else {
                    Style::default().fg(theme.muted)
                },
            )
        })
        .collect::<Vec<_>>();
    if let Some(trailing) = layout.trailing {
        spans.push(Span::styled(trailing, Style::default().fg(theme.muted)));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_setting_prompt(frame: &mut Frame<'_>, app: &TuiApp<'_>, editor_area: Rect) {
    let PromptKind::SettingValue(setting) = app.prompt_kind else {
        return;
    };
    let descriptor = setting.descriptor();
    let constraint = match descriptor.value_type {
        crate::settings::SettingType::Integer { minimum, maximum } => {
            format!("integer {minimum}–{maximum}")
        }
        crate::settings::SettingType::Text => "text".to_owned(),
        crate::settings::SettingType::KeyPreset
        | crate::settings::SettingType::Boolean
        | crate::settings::SettingType::Theme
        | crate::settings::SettingType::SessionStrip
        | crate::settings::SettingType::RunMode
        | crate::settings::SettingType::PaneStyle
        | crate::settings::SettingType::ExplorerSort => "choice".to_owned(),
        crate::settings::SettingType::Indent => "choice".to_owned(),
    };
    let show_error = app.status_error && !app.displayed_status_message().is_empty();
    let area = to_tui_rect(setting_popup_area(editor_area));
    if area.width < 3 || area.height < 3 {
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent))
        .title(format!(
            " {} · {constraint} · {} save · {} cancel ",
            descriptor.key,
            app.keymap().ui().label(
                crate::keymap::ui::Owner::TextPrompt,
                crate::keymap::ui::Action::Accept
            ),
            app.keymap().ui().label(
                crate::keymap::ui::Owner::TextPrompt,
                crate::keymap::ui::Action::Cancel
            )
        ))
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        );
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(app.command.clone()), inner);
    if show_error && inner.height > 1 {
        frame.render_widget(
            Paragraph::new(app.displayed_status_message().to_owned()).style(
                Style::default()
                    .fg(app.theme.error)
                    .bg(app.theme.overlay_background),
            ),
            TuiRect::new(
                inner.x,
                inner.y.saturating_add(1),
                inner.width,
                inner.height.saturating_sub(1),
            ),
        );
    }
    let cells = crate::grapheme::cells(app.command.chars().take(app.command_cursor))
        .map(|(_, cells)| cells)
        .sum::<usize>();
    let x = inner
        .x
        .saturating_add(cells.min(u16::MAX as usize) as u16)
        .min(inner.right().saturating_sub(1));
    frame.set_cursor_position(ScreenPosition::new(x, inner.y));
}

/// Draws a transport-owned frame using the attached client's terminal colour
/// range rather than changing the host's semantic theme. It does not reach
/// back into live application state.
pub fn render_host_frame(
    frame: &mut Frame<'_>,
    snapshot: &HostFrame,
    color_depth: TerminalColorDepth,
) {
    render_attached_frame(
        frame,
        snapshot,
        SessionMode::Persistent,
        color_depth,
        Frontend::Terminal,
    );
}

/// Draws a transport-owned frame in an attached desktop window. It differs
/// from [`render_host_frame`] in what only a terminal has: its own cursor.
pub fn render_window_host_frame(
    frame: &mut Frame<'_>,
    snapshot: &HostFrame,
    color_depth: TerminalColorDepth,
) {
    render_attached_frame(
        frame,
        snapshot,
        SessionMode::Persistent,
        color_depth,
        Frontend::Window,
    );
}

/// Draws the screen of a client that waits for a session host. No session is
/// attached, so there is neither a theme nor an editor to draw.
#[cfg(unix)]
pub(crate) fn render_session_host_wait(frame: &mut Frame<'_>, destination: &str) {
    let destination = destination.replace(char::is_control, "\u{fffd}");
    let lines = vec![
        Line::raw("Runyte"),
        Line::default(),
        Line::raw(format!("Waiting for the session host of {destination}…")),
        Line::default(),
        Line::raw("Press Esc or Ctrl-C to stop waiting."),
    ];
    frame.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }),
        frame.area(),
    );
}

/// Preserves a transport-owned frame's exact RGB for presentation-oriented
/// test backends.
#[doc(hidden)]
pub fn render_host_frame_exact_colors_for_test(frame: &mut Frame<'_>, snapshot: &HostFrame) {
    render_attached_frame(
        frame,
        snapshot,
        SessionMode::Persistent,
        TerminalColorDepth::TrueColor,
        Frontend::Terminal,
    );
}

/// The theme's default background and foreground as the native window paints
/// them: margins, `Reset` cell colours and media fills. A terminal leaves
/// these to the emulator's own defaults; a window has no such defaults, so a
/// `reset` theme colour becomes one that contrasts with the colour the theme
/// does define.
pub fn native_default_colors(
    theme: &crate::config::Theme,
) -> (ratatui::style::Color, ratatui::style::Color) {
    use ratatui::style::Color as TuiColor;
    // Black and white text contrast equally with a luminance of about 0.179.
    const CONTRAST_MIDPOINT: f64 = 0.179;
    let light = match (
        theme.background.relative_luminance(),
        theme.foreground.relative_luminance(),
    ) {
        (Some(background), _) => background >= CONTRAST_MIDPOINT,
        (None, Some(foreground)) => foreground < CONTRAST_MIDPOINT,
        (None, None) => false,
    };
    let background = match theme.background {
        RunyteColor::Reset if light => TuiColor::Rgb(0xf8, 0xf8, 0xf8),
        RunyteColor::Reset => TuiColor::Rgb(0x18, 0x18, 0x18),
        color => to_tui_color_for(color, TerminalColorDepth::TrueColor),
    };
    let foreground = match theme.foreground {
        RunyteColor::Reset if light => TuiColor::Rgb(0x20, 0x20, 0x20),
        RunyteColor::Reset => TuiColor::Rgb(0xdd, 0xdd, 0xdd),
        color => to_tui_color_for(color, TerminalColorDepth::TrueColor),
    };
    (background, foreground)
}

#[cfg(test)]
#[test]
fn native_default_colors_contrast_with_the_defined_theme_colour() {
    use ratatui::style::Color as TuiColor;
    let mut theme = Theme::try_from(&crate::config::ThemeDefinition::default()).unwrap();
    theme.background = RunyteColor::Rgb(0x0b, 0x1f, 0x2a);
    theme.foreground = RunyteColor::Rgb(0xe0, 0xe0, 0xe0);
    assert_eq!(
        native_default_colors(&theme),
        (
            TuiColor::Rgb(0x0b, 0x1f, 0x2a),
            TuiColor::Rgb(0xe0, 0xe0, 0xe0)
        )
    );
    // A terminal-default background under dark text becomes a light window.
    theme.background = RunyteColor::Reset;
    theme.foreground = RunyteColor::Rgb(0x10, 0x10, 0x10);
    assert_eq!(
        native_default_colors(&theme),
        (
            TuiColor::Rgb(0xf8, 0xf8, 0xf8),
            TuiColor::Rgb(0x10, 0x10, 0x10)
        )
    );
    theme.foreground = RunyteColor::Reset;
    assert_eq!(
        native_default_colors(&theme),
        (
            TuiColor::Rgb(0x18, 0x18, 0x18),
            TuiColor::Rgb(0xdd, 0xdd, 0xdd)
        )
    );
    // A mid-grey background still takes dark default text.
    theme.background = RunyteColor::Rgb(0xa0, 0xa0, 0xa0);
    assert_eq!(
        native_default_colors(&theme).1,
        TuiColor::Rgb(0x20, 0x20, 0x20)
    );
    // A reset background under mid-grey text becomes a dark window.
    theme.background = RunyteColor::Reset;
    theme.foreground = RunyteColor::Rgb(0x99, 0x99, 0x99);
    assert_eq!(
        native_default_colors(&theme).0,
        TuiColor::Rgb(0x18, 0x18, 0x18)
    );
}

/// Renders the standalone native window through the same snapshot geometry
/// used to composite its overlays above media.
pub fn render_native_frame(
    frame: &mut Frame<'_>,
    snapshot: &HostFrame,
    session: SessionMode,
    color_depth: TerminalColorDepth,
) {
    render_attached_frame(
        frame,
        snapshot,
        session,
        color_depth,
        Frontend::StandaloneWindow,
    );
}

fn render_attached_frame(
    frame: &mut Frame<'_>,
    snapshot: &HostFrame,
    session: SessionMode,
    color_depth: TerminalColorDepth,
    frontend: Frontend,
) {
    let mut theme = TuiTheme::with_color_depth(&snapshot.editor.theme, color_depth);
    theme.terminal_theme_colors = snapshot.editor.terminal_theme_colors;
    theme.native_defaults = frontend == Frontend::StandaloneWindow;
    if draw_resize(frame, &theme, &snapshot.editor) {
        return;
    }
    let mut pane_cursor = PaneCursor::new(frontend, &snapshot.editor, &snapshot.overlays);
    draw_session_strip(frame, &theme, &snapshot.editor);
    if let Some(tree) = &snapshot.editor.directory_tree {
        draw_directory_tree(frame, &theme, tree);
    }
    for pane in &snapshot.editor.panes {
        pane_cursor.pane(frame, &theme, &snapshot.editor, pane);
    }
    draw_pane_drop(frame, &theme, snapshot.editor.pane_drop);
    if let Some(tree) = &snapshot.editor.directory_tree {
        place_directory_tree_cursor(frame, tree, &snapshot.editor.panes);
    }
    draw_status(
        frame,
        &theme,
        &snapshot.editor.status,
        session,
        to_tui_rect(snapshot.editor.geometry.status),
        to_tui_rect(snapshot.editor.geometry.message),
    );
    let completion_visible = snapshot
        .overlays
        .iter()
        .any(|overlay| overlay.kind == OverlayKind::Completion);
    for overlay in snapshot.overlays.iter().filter(|overlay| {
        !matches!(
            overlay.kind,
            OverlayKind::Prompt
                | OverlayKind::Completion
                | OverlayKind::Signature
                | OverlayKind::Hover
                | OverlayKind::KeyHints
        )
    }) {
        draw_snapshot_overlay(frame, &theme, overlay, &snapshot.editor);
    }
    for kind in [
        OverlayKind::Hover,
        OverlayKind::Signature,
        OverlayKind::Completion,
        OverlayKind::Prompt,
        OverlayKind::KeyHints,
    ] {
        if kind == OverlayKind::Signature && completion_visible {
            continue;
        }
        for overlay in snapshot
            .overlays
            .iter()
            .filter(|overlay| overlay.kind == kind)
        {
            draw_snapshot_overlay(frame, &theme, overlay, &snapshot.editor);
            pane_cursor.cover(snapshot_overlay_area(&snapshot.editor, overlay));
        }
    }
    place_prompt_cursor(
        frame,
        &snapshot.editor.status,
        to_tui_rect(snapshot.editor.geometry.message),
    );
    pane_cursor.place(frame);
}

/// Cell rectangles painted by the snapshot renderer's visible overlays.
/// Native frontends can composite these cells above media without revealing
/// the editor cells beneath the rest of the image.
pub fn overlay_rectangles(editor: &EditorSnapshot, overlays: &[OverlaySnapshot]) -> Vec<Rect> {
    if editor.resize.is_some() {
        return vec![editor.geometry.screen];
    }
    let completion_visible = overlays
        .iter()
        .any(|overlay| overlay.kind == OverlayKind::Completion);
    let mut areas: Vec<_> = overlays
        .iter()
        .filter(|overlay| overlay.kind != OverlayKind::Signature || !completion_visible)
        .filter_map(|overlay| snapshot_overlay_area(editor, overlay).map(from_tui_rect))
        .collect();
    if let Some(area) = editor.pane_drop {
        let area = to_tui_rect(area).intersection(to_tui_rect(editor.geometry.screen));
        if area.width >= 2 && area.height >= 2 {
            // Native media hides grid cells beneath its body. Reveal just the
            // outline, preserving the image or document inside the drop area.
            areas.extend([
                from_tui_rect(TuiRect::new(area.x, area.y, area.width, 1)),
                from_tui_rect(TuiRect::new(area.x, area.bottom() - 1, area.width, 1)),
                from_tui_rect(TuiRect::new(area.x, area.y, 1, area.height)),
                from_tui_rect(TuiRect::new(area.right() - 1, area.y, 1, area.height)),
            ]);
        }
    }
    areas
}

fn snapshot_overlay_area(editor: &EditorSnapshot, overlay: &OverlaySnapshot) -> Option<TuiRect> {
    let editor_area = editor.geometry.editor;
    if editor_area.width < 3 || editor_area.height < 3 {
        return None;
    }
    if overlay.layout == OverlayLayout::GitMergeReview {
        return Some(to_tui_rect(
            crate::merge_review_layout::merge_review_layout(
                editor_area,
                overlay.message.as_deref().unwrap_or_default(),
                overlay.input == crate::snapshot::OverlayInput::Text,
            )
            .area,
        ));
    }
    if overlay.kind == OverlayKind::KeyHints {
        let height = if overlay.message.is_some() {
            3.min(editor_area.height)
        } else if overlay.rows.is_empty() {
            return None;
        } else {
            snapshot_key_hint_layout(overlay, editor_area).height
        };
        return Some(TuiRect::new(
            editor_area.x,
            editor_area.y + editor_area.height.saturating_sub(height),
            editor_area.width,
            height,
        ));
    }
    let query_height = usize::from(
        overlay.input != crate::snapshot::OverlayInput::None || !overlay.query.is_empty(),
    );
    let message_height = overlay
        .message
        .as_deref()
        .map_or(0, |message| message.lines().count());
    Some(if overlay.layout == OverlayLayout::Setting {
        to_tui_rect(setting_popup_area(editor_area))
    } else if overlay.layout == OverlayLayout::SettingChoice {
        to_tui_rect(setting_choice_popup_area(editor_area))
    } else if overlay.layout == OverlayLayout::Preview {
        to_tui_rect(centered(editor_area, 90, 85, 28, 8))
    } else {
        match overlay.kind {
            OverlayKind::Prompt if overlay.layout == OverlayLayout::Bottom => {
                to_tui_rect(path_completion_area(editor_area, overlay))
            }
            OverlayKind::Prompt => to_tui_rect(plugin_input_area(editor, overlay)),
            OverlayKind::Confirmation => {
                to_tui_rect(confirmation_overlay_area(editor_area, overlay))
            }
            OverlayKind::FilePicker => to_tui_rect(centered(editor_area, 90, 85, 28, 8)),
            OverlayKind::BufferActions => to_tui_rect(action_menu_area(editor_area, overlay)),
            // Assistance attached to the interaction line: bottom left,
            // sized to the rows it holds and to the width they need, so the
            // same hints occupy the same corner in both renderers.
            OverlayKind::PathCompletion => to_tui_rect(path_completion_area(editor_area, overlay)),
            OverlayKind::Completion | OverlayKind::Signature | OverlayKind::Hover => {
                let rows = overlay.rows.len().clamp(1, 12);
                // The shared snapshot renderer shows a completion's filter
                // above its candidates. Account for that row (and an inline
                // message when present) when sizing an anchored overlay;
                // otherwise the query displaces one candidate, and a single
                // remaining match has no drawable row at all.
                let height = rows
                    .saturating_add(query_height)
                    .saturating_add(message_height)
                    .saturating_add(2)
                    .min(usize::from(u16::MAX)) as u16;
                anchored_snapshot(editor, editor_area, editor_area.width.clamp(16, 80), height)
                    .unwrap_or_else(|| to_tui_rect(centered(editor_area, 80, 40, 16, 4)))
            }
            _ => to_tui_rect(centered(editor_area, 80, 75, 28, 7)),
        }
    })
}

fn draw_snapshot_overlay(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    overlay: &OverlaySnapshot,
    editor: &EditorSnapshot,
) {
    let editor_area = editor.geometry.editor;
    let Some(area) = snapshot_overlay_area(editor, overlay) else {
        return;
    };
    if overlay.layout == OverlayLayout::GitMergeReview {
        draw_merge_review(frame, theme, overlay, editor_area);
        return;
    }
    if overlay.kind == OverlayKind::KeyHints {
        draw_snapshot_key_hints(frame, theme, overlay, editor_area, area);
        return;
    }
    // A surface that owns its input keeps its query line whether or not
    // anything has been typed into it, so its rows never move under the
    // reader as the first character arrives. A surface that owns no input —
    // key hints showing a pending stroke, a completion showing its filter —
    // still shows the text it has, and shows nothing when it has none.
    let shows_query =
        overlay.input != crate::snapshot::OverlayInput::None || !overlay.query.is_empty();
    let query_height = usize::from(shows_query);
    let header_height = usize::from(overlay.column_header.is_some());
    let content_width = area.width.saturating_sub(2);
    let message_width = if overlay.layout == OverlayLayout::Preview
        && overlay.show_preview
        && content_width >= 72
    {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
            .split(TuiRect::new(0, 0, content_width, 1))[0]
            .width
    } else {
        content_width
    };
    let message_height = overlay
        .message
        .as_deref()
        .map_or(0, |message| wrapped_text_rows(message, message_width));
    let legend = legend_lines(&overlay.legend, usize::from(content_width));
    let legend_height = legend_height(
        legend.len(),
        area.height.saturating_sub(2 + query_height as u16),
        overlay.total_rows.max(overlay.rows.len()).max(1) + header_height + message_height,
    );
    let row_capacity = usize::from(area.height)
        .saturating_sub(2 + query_height + header_height + message_height)
        .saturating_sub(usize::from(legend_height))
        .max(1);
    let anchor = overlay
        .scroll_anchor
        .and_then(|anchor| anchor.checked_sub(overlay.row_offset))
        .filter(|anchor| *anchor < overlay.rows.len());
    let visible_offset = anchor
        .map(|anchor| anchor.saturating_sub(row_capacity / 2))
        .unwrap_or_default()
        .min(overlay.rows.len().saturating_sub(row_capacity));
    let visible_rows = overlay
        .rows
        .len()
        .saturating_sub(visible_offset)
        .min(row_capacity);
    let range = if overlay.total_rows > visible_rows {
        let first = overlay
            .row_offset
            .saturating_add(visible_offset)
            .saturating_add(1)
            .min(overlay.total_rows);
        let last = overlay
            .row_offset
            .saturating_add(visible_offset)
            .saturating_add(visible_rows)
            .min(overlay.total_rows);
        format!(" · {first}–{last}/{}", overlay.total_rows)
    } else {
        String::new()
    };
    let action_hints = overlay_action_hints(overlay);
    let action_hints = if action_hints.is_empty() {
        String::new()
    } else {
        format!(" · {action_hints}")
    };
    let compact_input =
        overlay.kind == OverlayKind::Prompt && overlay.layout == OverlayLayout::Standard;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(if compact_input {
            format!(" {}{range} ", overlay.title)
        } else {
            format!(" {}{range}{action_hints} ", overlay.title)
        })
        .style(
            Style::default()
                .fg(theme.foreground)
                .bg(theme.overlay_background),
        );
    let block = if compact_input {
        block.title_bottom(format!(" {} ", overlay_action_hints(overlay)))
    } else {
        block
    };
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let (query, cursor_cells) = if compact_input {
        prompt_query_window(
            &overlay.query,
            overlay.query_cursor.unwrap_or(0),
            inner.width.saturating_sub(2),
        )
    } else {
        (
            overlay.query.clone(),
            crate::grapheme::cells(
                overlay
                    .query
                    .chars()
                    .take(overlay.query_cursor.unwrap_or(0)),
            )
            .map(|(_, cells)| cells)
            .sum(),
        )
    };
    let mut query_height = 0;
    if shows_query {
        query_height = 1;
        frame.render_widget(
            Paragraph::new(query_line(&query, &overlay.query_placeholder, theme)),
            TuiRect::new(inner.x, inner.y, inner.width, 1),
        );
    }
    let content = TuiRect::new(
        inner.x,
        inner.y.saturating_add(query_height),
        inner.width,
        inner.height.saturating_sub(query_height),
    );
    let content = draw_legend(frame, &legend, legend_height, content, theme);
    let show_preview =
        overlay.layout == OverlayLayout::Preview && overlay.show_preview && content.width >= 72;
    let columns = if show_preview {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
            .split(content)
    } else {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(content)
    };
    // The marker gutter is charged to every row of a marker-using list, not
    // just the selected one, so a label never shifts sideways as the
    // selection moves.
    let marker = uses_selection_marker(overlay.kind);
    // The command palette emphasizes the command name itself, which the theme
    // colours apart from the accent its borders use. Every other overlay
    // emphasizes a mnemonic or a fuzzy match, which stay on the accent.
    let emphasis_color = if overlay.kind == OverlayKind::CommandPalette {
        theme.command
    } else {
        theme.accent
    };
    let row_width = usize::from(columns[0].width);
    let rows_area = if let Some(header) = &overlay.column_header {
        frame.render_widget(
            Paragraph::new(column_header_line(
                &header.label,
                &header.detail,
                &header.trailing_detail,
                row_width,
                marker,
                theme,
            )),
            TuiRect::new(columns[0].x, columns[0].y, columns[0].width, 1),
        );
        TuiRect::new(
            columns[0].x,
            columns[0].y.saturating_add(1),
            columns[0].width,
            columns[0].height.saturating_sub(1),
        )
    } else {
        columns[0]
    };
    let mut lines = Vec::new();
    for (index, row) in overlay
        .rows
        .iter()
        .enumerate()
        .skip(visible_offset)
        .take(row_capacity)
    {
        if row.heading {
            lines.push(Line::styled(
                row.label.clone(),
                Style::default().fg(theme.accent).bold(),
            ));
            continue;
        }
        let selected = overlay.selected == Some(index);
        // The selection contributes a background and nothing else, so the
        // accent on a mnemonic letter and the emphasis on a fuzzy match both
        // survive it. A row whose label is one mnemonic character used to be
        // the whole of the highlight; now the background runs the full width
        // and the letter keeps its own colour on top of it.
        let ground = if selected {
            selection_style(theme)
        } else {
            Style::default()
        };
        let mut style = ground.fg(theme.foreground);
        // Dormant first, unavailable second: a row can be both, and being
        // unable to act is the stronger thing to say about it. Dormancy alone
        // spares the selected row, so the reader can always read what they
        // are about to act on; unavailability does not, because a row that
        // cannot answer has to say so wherever the cursor is.
        if row.dimmed && !selected {
            style = style.fg(theme.jump_text_muted);
        }
        if !row.available {
            style = style.fg(theme.muted).add_modifier(Modifier::DIM);
        }
        let emphasized = row
            .emphasis
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        let muted = row
            .muted
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        let mut spans = Vec::new();
        if marker {
            spans.push(Span::styled(
                if selected {
                    SELECTION_MARKER
                } else {
                    SELECTION_GUTTER
                },
                ground.fg(theme.accent),
            ));
        }
        // A dormant row gives up its tints with the rest of its colours,
        // except where the reader is about to act on it.
        let tinted = row.available && (!row.dimmed || selected);
        let reserved = usize::from(marker) * SELECTION_GUTTER.width()
            + [&row.detail, &row.trailing_detail]
                .into_iter()
                .filter(|text| !text.is_empty())
                .map(|text| text.width() + 2)
                .sum::<usize>();
        spans.extend(join_clusters(
            elided_label(
                &row.label,
                row.elide_from,
                row_width.saturating_sub(reserved),
            )
            .into_iter()
            .map(|(source, character)| {
                let mut character_style = style;
                if let Some(position) = source {
                    if let Some(tint) = tint_at(&row.tints, false, position).filter(|_| tinted) {
                        character_style = character_style.fg(tint_color(theme, tint));
                    }
                    if muted.contains(&position) {
                        character_style = character_style.fg(theme.muted);
                    }
                    if emphasized.contains(&position) {
                        character_style = character_style.fg(emphasis_color).bold();
                    }
                }
                Span::styled(character.to_string(), character_style)
            }),
        ));
        let mut detail_style = ground.fg(if row.dimmed && !selected {
            theme.jump_text_muted
        } else {
            theme.muted
        });
        if !row.available {
            detail_style = detail_style.fg(theme.muted).add_modifier(Modifier::DIM);
        }
        if !row.detail.is_empty() {
            spans.push(Span::styled("  ", detail_style));
            let detail_emphasized = row
                .detail_emphasis
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>();
            spans.extend(join_clusters(row.detail.chars().enumerate().map(
                |(position, character)| {
                    let style = if detail_emphasized.contains(&position) {
                        detail_style.fg(emphasis_color).bold()
                    } else {
                        detail_style
                    };
                    Span::styled(character.to_string(), style)
                },
            )));
        }
        let trailing = tinted_trailing(
            &row.trailing_detail,
            &row.tints,
            detail_style,
            tinted,
            theme,
        );
        lines.push(fit_row_with_trailing_spans(
            spans,
            trailing,
            row_width,
            selected.then_some(ground),
        ));
    }
    if let Some(message) = &overlay.message {
        let style = Style::default().fg(match overlay.purpose {
            crate::snapshot::OverlayPurpose::Confirmation => theme.warning,
            crate::snapshot::OverlayPurpose::Info => theme.info,
            // Assistance that has nothing to offer is saying so, not
            // reporting a failure.
            crate::snapshot::OverlayPurpose::Context => theme.muted,
            _ => theme.error,
        });
        lines.extend(
            message
                .split('\n')
                .map(|line| Line::styled(line.to_owned(), style)),
        );
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), rows_area);
    if show_preview {
        let preview = match overlay.preview.as_ref() {
            Some(OverlayPreview::Terminal(view)) => {
                terminal_preview_lines(theme, view, columns[1].height.saturating_sub(1))
            }
            Some(OverlayPreview::Text(lines)) => {
                lines.iter().cloned().map(Line::from).collect::<Vec<_>>()
            }
            Some(OverlayPreview::MatchedText { lines, emphasis }) => {
                fuzzy_matched_text_lines(&overlay.query, lines, emphasis, theme)
            }
            Some(OverlayPreview::Snippet {
                lines,
                start_row,
                focus_row,
                emphasis,
            }) => fuzzy_preview_lines(
                &overlay.query,
                lines,
                *start_row,
                *focus_row,
                emphasis,
                theme,
                columns[1].height.saturating_sub(1) as usize,
            ),
            Some(OverlayPreview::Binary) => vec![Line::from("Binary file")],
            Some(OverlayPreview::Unavailable(error)) => vec![Line::from(error.clone())],
            Some(OverlayPreview::Empty) | None => vec![Line::from("No preview")],
        };
        if overlay.purpose == crate::snapshot::OverlayPurpose::Choice {
            draw_choice_explanation(
                frame,
                theme,
                columns[1],
                overlay.preview_title.as_deref().unwrap_or("Preview"),
                preview,
            );
        } else {
            frame.render_widget(
                Paragraph::new(preview)
                    .block(Block::default().borders(Borders::LEFT).title(format!(
                        " {} ",
                        overlay.preview_title.as_deref().unwrap_or("Preview")
                    )))
                    .style(
                        Style::default()
                            .fg(theme.muted)
                            .bg(theme.overlay_background),
                    ),
                columns[1],
            );
        }
    }
    if overlay.query_cursor.is_some() && query_height > 0 {
        let cells = cursor_cells;
        let x = inner
            .x
            .saturating_add(2)
            .saturating_add(cells.min(u16::MAX as usize) as u16)
            .min(inner.right().saturating_sub(1));
        frame.set_cursor_position(ScreenPosition::new(x, inner.y));
    }
}

/// A review's body scrolls independently of its summary, acknowledgment and
/// action row. In particular the default Cancel focus must never pull a long
/// file list down to its tail or push either action out of view.
fn draw_merge_review(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    overlay: &OverlaySnapshot,
    editor_area: Rect,
) {
    let view = crate::merge_review_layout::merge_review_layout(
        editor_area,
        overlay.message.as_deref().unwrap_or_default(),
        overlay.input == crate::snapshot::OverlayInput::Text,
    );
    let body_count = overlay.rows.len().saturating_sub(2);
    let capacity = usize::from(view.body.height);
    let offset = overlay
        .selected
        .filter(|&selected| selected < body_count)
        .map_or(0, |selected| {
            selected.saturating_sub(capacity.saturating_sub(1))
        })
        .min(body_count.saturating_sub(capacity));
    let visible = body_count.saturating_sub(offset).min(capacity);
    let total = overlay.total_rows.saturating_sub(2);
    let range = if total > visible && visible > 0 {
        format!(
            " · {}–{}/{total}",
            overlay.row_offset + offset + 1,
            (overlay.row_offset + offset + visible).min(total)
        )
    } else {
        String::new()
    };
    let clipped_lines = overlay
        .rows
        .iter()
        .take(body_count)
        .any(|row| row.label.width() + SELECTION_GUTTER.width() > usize::from(view.body.width));
    let clipping_hint = if clipped_lines {
        "… clips long lines · "
    } else {
        ""
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(format!(" {}{range} ", overlay.title))
        .title_bottom(format!(
            " {}{} ",
            clipping_hint,
            overlay_action_hints(overlay)
        ))
        .style(
            Style::default()
                .fg(theme.foreground)
                .bg(theme.overlay_background),
        );
    let area = to_tui_rect(view.area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    if view.message.height > 0 {
        frame.render_widget(
            Paragraph::new(overlay.message.as_deref().unwrap_or_default())
                .style(Style::default().fg(theme.foreground))
                .wrap(Wrap { trim: false }),
            to_tui_rect(view.message),
        );
    }
    if view.query.height > 0 {
        let (query, cursor) = prompt_query_window(
            &overlay.query,
            overlay
                .query_cursor
                .unwrap_or(overlay.query.chars().count()),
            view.query.width.saturating_sub(2),
        );
        frame.render_widget(
            Paragraph::new(query_line(&query, &overlay.query_placeholder, theme)),
            to_tui_rect(view.query),
        );
        if overlay.query_cursor.is_some() && view.query.width > 0 {
            let x = view
                .query
                .x
                .saturating_add(2)
                .saturating_add(cursor as u16)
                .min(view.query.x + view.query.width.saturating_sub(1));
            frame.set_cursor_position(ScreenPosition::new(x, view.query.y));
        }
    }
    let lines = overlay
        .rows
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible)
        .map(|(index, row)| {
            merge_review_row_line(
                row,
                overlay.selected == Some(index),
                usize::from(view.body.width),
                theme,
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(lines), to_tui_rect(view.body));
    let first_width = if view.stacked_footer {
        view.footer.width
    } else {
        view.footer.width / 2
    };
    for (action, x, y, width) in [
        (0, view.footer.x, view.footer.y, first_width),
        (
            1,
            view.footer.x + if view.stacked_footer { 0 } else { first_width },
            view.footer.y + u16::from(view.stacked_footer),
            if view.stacked_footer {
                view.footer.width
            } else {
                view.footer.width - first_width
            },
        ),
    ] {
        if let Some(row) = overlay.rows.get(body_count + action) {
            let line = merge_review_row_line(
                row,
                overlay.selected == Some(body_count + action),
                usize::from(width),
                theme,
            );
            frame.render_widget(
                Paragraph::new(line),
                TuiRect::new(x, y, width, u16::from(view.footer.height > 0)),
            );
        }
    }
}

fn merge_review_row_line(
    row: &crate::snapshot::OverlayRow,
    selected: bool,
    width: usize,
    theme: &TuiTheme,
) -> Line<'static> {
    let ground = if selected {
        selection_style(theme)
    } else {
        Style::default()
    };
    let style = if row.available {
        ground.fg(theme.foreground)
    } else {
        ground.fg(theme.muted).add_modifier(Modifier::DIM)
    };
    let gutter = if selected {
        SELECTION_MARKER
    } else {
        SELECTION_GUTTER
    };
    let mut spans = vec![Span::styled(gutter, ground.fg(theme.accent))];
    let room = width.saturating_sub(gutter.width());
    let label = elided_label(&row.label, row.elide_from, room)
        .into_iter()
        .map(|(_, character)| character)
        .collect::<String>();
    spans.push(Span::styled(merge_review_label(&label, room), style));
    fit_row_with_trailing_spans(spans, Vec::new(), width, selected.then_some(ground))
}

fn merge_review_label(label: &str, width: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let label = label.replace(['\n', '\r'], " ");
    if label.width() <= width {
        return label;
    }
    if width == 0 {
        return String::new();
    }
    let mut result = String::new();
    let mut cells = 0;
    for grapheme in label.graphemes(true) {
        let next = grapheme.width();
        if cells + next > width - 1 {
            break;
        }
        result.push_str(grapheme);
        cells += next;
    }
    result.push('…');
    result
}

/// Choice previews explain a decision in prose. Keep their heading and body
/// aligned, and wrap to a readable measure independently of the terminal width.
fn draw_choice_explanation(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    area: TuiRect,
    title: &str,
    lines: Vec<Line<'_>>,
) {
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(Style::default().fg(theme.muted));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let content = TuiRect::new(
        inner.x.saturating_add(1),
        inner.y,
        inner.width.saturating_sub(2).min(72),
        inner.height,
    );
    let mut text = vec![
        Line::styled(title, Style::default().bold()),
        Line::default(),
    ];
    text.extend(lines);
    frame.render_widget(
        Paragraph::new(text)
            .style(
                Style::default()
                    .fg(theme.foreground)
                    .bg(theme.overlay_background),
            )
            .wrap(Wrap { trim: false }),
        content,
    );
}

/// The responsive grid shared by overlay compositing and hint painting.
fn snapshot_key_hint_layout(
    overlay: &OverlaySnapshot,
    editor_area: Rect,
) -> crate::key_hints::KeyHintLayout {
    let widest_key = overlay
        .rows
        .iter()
        .map(|row| UnicodeWidthStr::width(row.label.as_str()))
        .max()
        .unwrap_or_default();
    let widest_description = overlay
        .rows
        .iter()
        .map(|row| UnicodeWidthStr::width(row.detail.as_str()))
        .max()
        .unwrap_or_default();
    key_hint_layout(
        editor_area.width,
        editor_area.height,
        overlay.total_rows,
        widest_key,
        widest_description,
        overlay.scroll_anchor.unwrap_or(overlay.row_offset),
    )
}

fn draw_snapshot_key_hints(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    overlay: &OverlaySnapshot,
    editor_area: Rect,
    area: TuiRect,
) {
    if let Some(message) = &overlay.message {
        let popup = Paragraph::new(message.clone())
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(theme.error))
                    .title(" Key hints "),
            )
            .style(
                Style::default()
                    .fg(theme.error)
                    .bg(theme.overlay_background),
            );
        frame.render_widget(Clear, area);
        frame.render_widget(popup, area);
        return;
    }
    if overlay.rows.is_empty() {
        return;
    }

    let layout = snapshot_key_hint_layout(overlay, editor_area);
    let range = if overlay.total_rows > layout.visible_rows {
        let controls = overlay
            .actions
            .first()
            .map(|action| format!(" {}", action.key_hint))
            .unwrap_or_default();
        format!(
            " {}-{}/{}{}",
            layout.offset + 1,
            layout.offset + layout.visible_rows,
            overlay.total_rows,
            controls
        )
    } else {
        String::new()
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.accent))
        .title(format!(" {}{range} ", overlay.title))
        .style(Style::default().bg(theme.overlay_background));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);

    let column_width = (usize::from(inner.width) / layout.columns).max(1) as u16;
    for (index, row) in overlay
        .rows
        .iter()
        .skip(layout.offset.saturating_sub(overlay.row_offset))
        .take(layout.visible_rows)
        .enumerate()
    {
        let column = index / layout.content_rows;
        let row_index = index % layout.content_rows;
        let x = inner.x + column as u16 * column_width;
        let width = if column + 1 == layout.columns {
            inner.right().saturating_sub(x)
        } else {
            column_width
        };
        let unavailable = !row.available;
        let description_style = Style::default()
            .fg(if unavailable {
                theme.muted
            } else {
                theme.foreground
            })
            .add_modifier(if unavailable {
                Modifier::DIM
            } else {
                Modifier::empty()
            });
        let key_style = if unavailable {
            description_style
        } else {
            Style::default().fg(theme.accent)
        };
        let line = Line::from(vec![
            Span::styled(
                format!("{:<width$} ", row.label, width = layout.key_width),
                key_style,
            ),
            Span::styled(row.detail.clone(), description_style),
        ]);
        frame.render_widget(
            Paragraph::new(line),
            TuiRect::new(x, inner.y + row_index as u16, width, 1),
        );
    }
}

/// The one query line every surface that owns its input draws.
///
/// An empty query keeps the line and reads its placeholder muted, so the rows
/// below it stand at the same screen row before and after the first
/// character. Both renderers build the line here, because they had drifted
/// into showing the same query two different ways.
fn query_line(query: &str, placeholder: &str, theme: &TuiTheme) -> Line<'static> {
    if query.is_empty() && !placeholder.is_empty() {
        return Line::from(Span::styled(
            format!("> {placeholder}"),
            Style::default().fg(theme.muted),
        ));
    }
    Line::from(vec![
        Span::styled("> ", Style::default().fg(theme.accent)),
        Span::styled(query.to_owned(), Style::default().fg(theme.foreground)),
    ])
}

/// Where a completing prompt's path assistance sits.
///
/// At the bottom left of the editor area, immediately above the lines that
/// carry the value being completed, and no larger than the rows it holds: the
/// interaction line is the query, so this is a hint list rather than a
/// surface to look into.
fn path_completion_area(editor_area: Rect, overlay: &OverlaySnapshot) -> Rect {
    /// Rows of assistance worth showing at once. More than this and the list
    /// stops being a glance and starts covering the text it completes over.
    const MAX_ROWS: usize = 12;
    // The border writes the title and the keys that operate the list between
    // its two corners, so the box is at least wide enough to say what it is
    // without clipping them.
    let hints = overlay_action_hints(overlay);
    // A list longer than the box writes its position between the title and
    // the keys, and that segment is charged for here too: a width measured
    // without it is exactly as wide as the title it does not carry, so the
    // border clips the tail of the keys instead. The count is budgeted at its
    // widest — every number in it is at most the total — so scrolling the
    // list moves no border.
    let counter = if overlay.total_rows > overlay.rows.len().min(MAX_ROWS) {
        UnicodeWidthStr::width(
            format!(" · {total}–{total}/{total}", total = overlay.total_rows).as_str(),
        )
    } else {
        0
    };
    let title_width = UnicodeWidthStr::width(overlay.title.as_str())
        + counter
        + if hints.is_empty() {
            0
        } else {
            3 + UnicodeWidthStr::width(hints.as_str())
        }
        + 4;
    let message_width = overlay
        .message
        .as_deref()
        .map_or(0, |message| UnicodeWidthStr::width(message) + 2);
    let row_width = overlay
        .rows
        .iter()
        .map(|row| {
            UnicodeWidthStr::width(SELECTION_GUTTER)
                + UnicodeWidthStr::width(row.label.as_str())
                + if row.detail.is_empty() {
                    0
                } else {
                    2 + UnicodeWidthStr::width(row.detail.as_str())
                }
        })
        .max()
        .unwrap_or_default()
        .saturating_add(2);
    let width = u16::try_from(title_width.max(row_width).max(message_width))
        .unwrap_or(u16::MAX)
        .clamp(1, editor_area.width);
    // No query row is charged for: this kind carries none, because the
    // interaction line under it is the query.
    let content_rows = overlay
        .rows
        .len()
        .min(MAX_ROWS)
        .saturating_add(overlay.message.as_deref().map_or(0, |message| {
            wrapped_text_rows(message, width.saturating_sub(2))
        }))
        .max(1);
    let height = u16::try_from(content_rows.saturating_add(2))
        .unwrap_or(u16::MAX)
        .clamp(1, editor_area.height);
    Rect {
        x: editor_area.x,
        y: editor_area.y + editor_area.height.saturating_sub(height),
        width,
        height,
    }
}

fn anchored_snapshot(
    snapshot: &EditorSnapshot,
    editor_area: Rect,
    width: u16,
    height: u16,
) -> Option<TuiRect> {
    let pane = snapshot.panes.iter().find(|pane| pane.active)?;
    if editor_area.width < 4 || editor_area.height < 4 {
        return None;
    }
    let width = width.min(editor_area.width).max(1);
    let height = height.min(editor_area.height).max(1);
    let caret_y = pane
        .body
        .y
        .saturating_add(pane.cursor_screen_row.unwrap_or(0).min(u16::MAX as usize) as u16);
    let below = caret_y.saturating_add(1);
    let bottom = editor_area.y.saturating_add(editor_area.height);
    let y = if below.saturating_add(height) <= bottom {
        below
    } else {
        caret_y.saturating_sub(height)
    }
    .clamp(editor_area.y, bottom.saturating_sub(height));
    let x = pane.body.x.clamp(
        editor_area.x,
        editor_area
            .x
            .saturating_add(editor_area.width)
            .saturating_sub(width),
    );
    Some(TuiRect::new(x, y, width, height))
}

fn draw_fs_confirmation(frame: &mut Frame<'_>, app: &TuiApp<'_>, editor_area: Rect) {
    let Some(confirmation) = &app.fs_confirmation else {
        return;
    };
    let actions = app.filesystem_confirmation_actions();
    if actions.is_empty() {
        return;
    }
    let area = to_tui_rect(centered(editor_area, 88, 80, 30, 8));
    if area.width < 3 || area.height < 3 {
        return;
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent))
        .title(format!(
            " Filesystem plan{} · {}/{} · {} ",
            if app.running_as_root() {
                " · as root"
            } else {
                ""
            },
            confirmation.selected.saturating_add(1),
            confirmation.plan.operations().len(),
            confirmation.plan.root().display()
        ))
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        );
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    if inner.height == 0 {
        return;
    }

    let footer_height = u16::from(inner.height > 1);
    let [operations, footer] = TuiLayout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(footer_height)])
        .areas(inner);
    let lines = confirmation.plan.lines();
    let visible = usize::from(operations.height).max(1);
    let offset = confirmation
        .selected
        .saturating_sub(visible / 2)
        .min(lines.len().saturating_sub(visible));
    let items = lines
        .into_iter()
        .skip(offset)
        .take(visible)
        .map(ListItem::new)
        .collect::<Vec<_>>();
    let mut state =
        ListState::default().with_selected(Some(confirmation.selected.saturating_sub(offset)));
    StatefulWidget::render(
        List::new(items)
            .style(
                Style::default()
                    .fg(app.theme.foreground)
                    .bg(app.theme.overlay_background),
            )
            .highlight_style(selection_style(&app.theme))
            .highlight_symbol(selection_marker(&app.theme))
            .highlight_spacing(HighlightSpacing::Always),
        operations,
        frame.buffer_mut(),
        &mut state,
    );
    if footer_height > 0 {
        frame.render_widget(
            Paragraph::new(
                [
                    "review operations",
                    "apply with trash",
                    "apply with permanent deletion",
                    "cancel",
                ]
                .iter()
                .filter_map(|label| actions.iter().find(|a| a.label == *label))
                .map(|a| {
                    format!(
                        "{} {}",
                        a.key_hint,
                        match a.label.as_str() {
                            "review operations" => "review",
                            "apply with trash" => "apply (trash deletes)",
                            "apply with permanent deletion" => "permanently delete",
                            _ => "cancel",
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(" · "),
            )
            .style(Style::default().fg(app.theme.muted)),
            footer,
        );
    }
}

/// One row of a sidebar tree. The unsaved marker follows the name, and the size
/// of a change is at the right edge. The size gives way to the name.
fn tree_row_line(
    theme: &TuiTheme,
    row: &DirectoryTreeRowSnapshot,
    label: String,
    style: Style,
    width: usize,
) -> Line<'static> {
    let marked = |color| {
        if row.selected { style } else { style.fg(color) }
    };
    let mut used = UnicodeWidthStr::width(label.as_str());
    let mut spans = vec![Span::styled(label, style)];
    if row.unsaved {
        // The marker matters more than the end of a long name.
        while used + 4 > width && used > 0 {
            let Some(last) = spans[0].content.to_mut().pop() else {
                break;
            };
            used -= UnicodeWidthChar::width(last).unwrap_or(0);
        }
        spans.push(Span::styled(" [+]", marked(theme.warning)));
        used += 4;
    }
    let size = match &row.size {
        RowSize::None => Vec::new(),
        RowSize::Label(label) => vec![(label.clone(), theme.muted)],
        RowSize::Lines { added, removed } => [
            (*added > 0).then(|| (format!("+{added}"), theme.change_added)),
            (*removed > 0).then(|| (format!("-{removed}"), theme.change_removed)),
        ]
        .into_iter()
        .flatten()
        .collect(),
    };
    let size_width = size.iter().map(|(text, _)| text.width() + 1).sum::<usize>();
    if size_width > 0 && used + size_width <= width {
        spans.push(Span::styled(" ".repeat(width - used - size_width), style));
        for (text, color) in size {
            spans.push(Span::styled(format!(" {text}"), marked(color)));
        }
    }
    Line::from(spans)
}

fn draw_directory_tree(frame: &mut Frame<'_>, theme: &TuiTheme, tree: &DirectoryTreeSnapshot) {
    let area = to_tui_rect(tree.area);
    if area.width < 2 || area.height < 2 {
        return;
    }
    let title = format!(" {} ", tree.title);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(Style::default().fg(if tree.focused {
            theme.accent
        } else {
            theme.muted
        }))
        .style(Style::default().fg(theme.foreground).bg(theme.background));
    frame.render_widget(block, area);
    let body = TuiRect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };
    let footer_height = if tree.legend.is_empty() {
        0
    } else {
        (tree.legend.len() + 1) as u16
    };
    let entries = TuiRect {
        height: body.height.saturating_sub(footer_height),
        ..body
    };
    if footer_height > 0 {
        let y = body.y.saturating_add(entries.height);
        let muted = Style::default()
            .fg(theme.muted)
            .bg(theme.background)
            .add_modifier(Modifier::DIM);
        frame.render_widget(
            Paragraph::new("─".repeat(usize::from(body.width))).style(muted),
            TuiRect {
                y,
                height: 1,
                ..body
            },
        );
        frame.render_widget(
            Paragraph::new(tree.legend.join("\n")).style(muted),
            TuiRect {
                y: y.saturating_add(1),
                height: footer_height.saturating_sub(1),
                ..body
            },
        );
    }
    let lines = tree
        .rows
        .iter()
        .map(|row| {
            let status = row.status.map(|status| format!("{status} "));
            let marker = match row.kind {
                _ if status.is_some() => status.as_deref().unwrap_or_default(),
                crate::fs_plan::EntryKind::Directory if row.loading => "… ",
                crate::fs_plan::EntryKind::Directory if row.expanded => "▾ ",
                crate::fs_plan::EntryKind::Directory => "▸ ",
                crate::fs_plan::EntryKind::File => "  ",
                crate::fs_plan::EntryKind::Symlink => "↗ ",
                crate::fs_plan::EntryKind::Other => "? ",
            };
            let label = format!(
                "{}{}{}{}",
                " ".repeat(row.depth.saturating_mul(2).min(64)),
                marker,
                row.label,
                if row.kind == crate::fs_plan::EntryKind::Directory {
                    "/"
                } else {
                    ""
                }
            );
            let style = if row.selected {
                Style::default().fg(theme.background).bg(theme.accent)
            } else if row.error.is_some() {
                Style::default().fg(theme.muted).bg(theme.background)
            } else if row.kind == crate::fs_plan::EntryKind::Directory {
                Style::default().fg(theme.directory).bg(theme.background)
            } else {
                Style::default().fg(theme.foreground).bg(theme.background)
            };
            let style = if tree.jump_active {
                style.fg(theme.jump_text_muted)
            } else {
                style
            };
            tree_row_line(theme, row, label, style, usize::from(entries.width))
        })
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.background)),
        entries,
    );
    for (index, row) in tree
        .rows
        .iter()
        .take(usize::from(entries.height))
        .enumerate()
    {
        for (cell, label) in row.jump_label.iter().enumerate() {
            let Some((key, part)) = label else { continue };
            let column = row.depth.saturating_mul(2).min(64) + cell;
            if column >= usize::from(entries.width) {
                continue;
            }
            let color = match part {
                crate::jump_labels::LabelPart::Immediate => theme.jump_label_immediate,
                crate::jump_labels::LabelPart::Prefix => theme.jump_label_primary,
                crate::jump_labels::LabelPart::Suffix => theme.jump_label_secondary,
            };
            let mut style = Style::default().fg(color).bg(theme.background);
            if *part != crate::jump_labels::LabelPart::Suffix {
                style = style.add_modifier(Modifier::BOLD);
            }
            frame.render_widget(
                Span::styled(key.to_string(), style),
                TuiRect {
                    x: entries.x + column as u16,
                    y: entries.y + index as u16,
                    width: 1,
                    height: 1,
                },
            );
        }
    }
}

fn place_directory_tree_cursor(
    frame: &mut Frame<'_>,
    tree: &DirectoryTreeSnapshot,
    panes: &[PaneSnapshot],
) {
    if !tree.focused || tree.area.width < 3 || tree.area.height < 3 {
        return;
    }
    if let Some(index) = tree.rows.iter().position(|row| row.selected) {
        let y = tree.area.y.saturating_add(1).saturating_add(index as u16);
        if y < tree
            .area
            .y
            .saturating_add(tree.area.height)
            .saturating_sub(1)
        {
            let x = tree.area.x.saturating_add(1);
            if !panes.iter().any(|pane| {
                x >= pane.area.x
                    && x < pane.area.x.saturating_add(pane.area.width)
                    && y >= pane.area.y
                    && y < pane.area.y.saturating_add(pane.area.height)
            }) {
                frame.set_cursor_position(ScreenPosition::new(x, y));
            }
        }
    }
}

/// The layout draft deliberately has no document, terminal or media content.
fn draw_resize(frame: &mut Frame<'_>, theme: &TuiTheme, editor: &EditorSnapshot) -> bool {
    let Some(resize) = &editor.resize else {
        return false;
    };
    let fading = if resize.fade < 255 {
        for pane in &editor.panes {
            draw_focused_pane(frame, theme, editor, pane, false);
        }
        if let Some(tree) = &editor.directory_tree {
            draw_directory_tree(frame, theme, tree);
        }
        Some(frame.buffer_mut().clone())
    } else {
        None
    };

    frame.render_widget(
        Block::default().style(Style::default().bg(theme.background)),
        frame.area(),
    );
    for pane in &resize.panes {
        let area = to_tui_rect(pane.area).intersection(frame.area());
        if area.width < 2 || area.height < 2 {
            continue;
        }
        let foreground = if pane.active {
            theme.accent
        } else {
            theme.muted
        };
        let background = if pane.active {
            theme.overlay_background
        } else {
            theme.background
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(foreground))
            .style(Style::default().bg(background));
        frame.render_widget(block, area);
        let body = area.inner(Margin {
            horizontal: 1,
            vertical: 1,
        });
        if let Some(original) = &fading {
            let color = match (theme.muted, background) {
                (ratatui::style::Color::Rgb(r, g, b), ratatui::style::Color::Rgb(br, bg, bb)) => {
                    let mix = |a: u8, b: u8| {
                        ((u16::from(a) * u16::from(255 - resize.fade)
                            + u16::from(b) * u16::from(resize.fade))
                            / 255) as u8
                    };
                    ratatui::style::Color::Rgb(mix(r, br), mix(g, bg), mix(b, bb))
                }
                _ => theme.muted,
            };
            for y in body.y..body.bottom() {
                for x in body.x..body.right() {
                    let cell = &original[(x, y)];
                    frame.buffer_mut()[(x, y)]
                        .set_symbol(cell.symbol())
                        .set_style(
                            Style::default()
                                .fg(color)
                                .bg(background)
                                .add_modifier(Modifier::DIM),
                        );
                }
            }
        }
        let center = body.y + body.height.saturating_sub(2) / 2;
        frame.render_widget(
            Paragraph::new(pane.title.clone())
                .alignment(Alignment::Center)
                .style(Style::default().fg(foreground).bg(background)),
            TuiRect::new(body.x, center, body.width, 1).intersection(body),
        );
        if pane.active && body.height > 1 {
            frame.render_widget(
                Paragraph::new(format!("{} × {}", pane.area.width, pane.area.height))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(theme.muted).bg(background)),
                TuiRect::new(body.x, center + 1, body.width, 1).intersection(body),
            );
        }
    }
    if let Some(edge) = resize.selected_edge {
        let area = to_tui_rect(edge).intersection(frame.area());
        let vertical = edge.width == 1;
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                frame.buffer_mut()[(x, y)]
                    .set_symbol(if vertical { "┃" } else { "━" })
                    .set_style(
                        Style::default()
                            .fg(theme.accent)
                            .bg(theme.overlay_background)
                            .add_modifier(Modifier::BOLD),
                    );
            }
        }
        if area.width > 0 && area.height > 0 {
            frame.buffer_mut()[(area.x + area.width / 2, area.y + area.height / 2)].set_symbol("◆");
        }
    }
    let status = to_tui_rect(editor.geometry.status).intersection(frame.area());
    let message = to_tui_rect(editor.geometry.message).intersection(frame.area());
    frame.render_widget(
        Paragraph::new(format!(" RESIZE  {}", resize.controls)).style(
            Style::default()
                .fg(theme.foreground)
                .bg(theme.overlay_background),
        ),
        status,
    );
    // Keep acceptance and cancellation at the start even on narrow screens.
    frame.render_widget(
        Paragraph::new(format!(" {} · {}", resize.decisions, resize.detail))
            .style(Style::default().fg(theme.accent).bg(theme.background)),
        message,
    );
    true
}

/// Outlines where an Alt-dragged pane would land, over whatever it would
/// displace. Only the border is drawn, so the text underneath stays legible,
/// and it is thick so it never reads as the active pane's own plain border.
fn draw_pane_drop(frame: &mut Frame<'_>, theme: &TuiTheme, area: Option<crate::layout::Rect>) {
    let Some(area) = area else {
        return;
    };
    let area = to_tui_rect(area).intersection(frame.area());
    if area.width < 2 || area.height < 2 {
        return;
    }
    let outline = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Thick)
        .border_style(
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        );
    frame.render_widget(outline, area);
}

/// Draws a pane with its colours and fading. With `native_cursor`, the active
/// pane's primary caret is left unpainted and its position returned, if it is
/// on screen.
fn draw_focused_pane(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    editor: &EditorSnapshot,
    pane: &PaneSnapshot,
    native_cursor: bool,
) -> Option<ScreenPosition> {
    if !pane.drawable {
        return None;
    }
    let alternate = (!pane.active && editor.focus.is_some())
        .then_some(editor.inactive_theme.as_ref())
        .flatten()
        .map(|palette| {
            let defaults = theme
                .native_defaults
                .then(|| native_default_colors(palette));
            let mut palette = TuiTheme::with_color_depth(palette, theme.color_depth);
            palette.terminal_theme_colors = theme.terminal_theme_colors;
            if let Some((background, foreground)) = defaults {
                if palette.background == ratatui::style::Color::Reset {
                    palette.background = background;
                }
                if palette.inactive_background == ratatui::style::Color::Reset {
                    palette.inactive_background = background;
                }
                if palette.foreground == ratatui::style::Color::Reset {
                    palette.foreground = foreground;
                }
            }
            (palette, defaults)
        });
    let theme = alternate
        .as_ref()
        .map(|(palette, _)| palette)
        .unwrap_or(theme);
    let cursor = draw_pane(
        frame,
        theme,
        editor.mode,
        pane,
        native_cursor && pane.active,
    );
    // Native windows have frame-wide defaults. Bake the alternate pane's
    // defaults into its cells before fading so Reset never inherits another
    // palette's contrast. External terminals keep their own Reset semantics.
    if let Some((_, Some((background, foreground)))) = alternate.as_ref() {
        let area = to_tui_rect(pane.area).intersection(frame.area());
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                let cell = &mut frame.buffer_mut()[(x, y)];
                if cell.fg == ratatui::style::Color::Reset {
                    cell.fg = *foreground;
                }
                if cell.bg == ratatui::style::Color::Reset {
                    cell.bg = *background;
                }
                if cell.underline_color == ratatui::style::Color::Reset {
                    cell.underline_color = *foreground;
                }
            }
        }
    }
    apply_focus(frame, theme, pane, editor.focus.as_ref());
    cursor
}

/// Fade the completed content before drawing overlays, preserving every colour role.
fn apply_focus(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    pane: &PaneSnapshot,
    focus: Option<&crate::config::FocusConfig>,
) {
    let Some(focus) = focus.filter(|_| pane.drawable) else {
        return;
    };
    // A terminal can host cursorless applications; its active pane stays
    // fully visible regardless of cursor position, visibility or review mode.
    if pane.active && pane.terminal.is_some() {
        return;
    }
    let body = to_tui_rect(pane.body).intersection(frame.area());
    let ground = theme.pane_background(pane.active);
    let Some(target) = terminal_color_rgb(ground) else {
        return;
    };
    let cursor = pane.cursor_screen_row;
    for y in body.y..body.bottom() {
        let opacity = focus_opacity(focus, pane.active, cursor, usize::from(y - pane.body.y));
        if opacity >= 1.0 {
            continue;
        }
        let blend = |color, fallback, dim| {
            let source = terminal_color_rgb(color)
                .or_else(|| terminal_color_rgb(fallback))
                .unwrap_or(target);
            let source = if dim {
                dim_terminal_rgb(source)
            } else {
                source
            };
            let mix = |i: usize| {
                (f64::from(target[i]) + (f64::from(source[i]) - f64::from(target[i])) * opacity)
                    .round() as u8
            };
            theme.color_depth.rgb(mix(0), mix(1), mix(2))
        };
        for x in body.x..body.right() {
            let cell = &mut frame.buffer_mut()[(x, y)];
            // Resolve faint intensity before the fade. Leaving DIM on the
            // result would darken the target ground again in the frontend.
            let dim = cell.modifier.contains(Modifier::DIM);
            let reversed = cell.modifier.contains(Modifier::REVERSED);
            // An underline without a colour of its own follows the text
            // colour, which fades below. Giving it one would write a colour
            // sequence wherever the faded text colour changes.
            if cell.underline_color != ratatui::style::Color::Reset {
                cell.underline_color = blend(cell.underline_color, cell.fg, false);
            }
            cell.fg = blend(cell.fg, theme.foreground, dim && !reversed);
            cell.bg = blend(cell.bg, ground, dim && reversed);
            cell.modifier.remove(Modifier::DIM);
        }
    }
}

/// Bake the native frontend's faint intensity (HSL lightness × 0.65) into
/// RGB. Terminal faint intensity is implementation-defined; using the same
/// explicit colour here keeps both editions fading toward the same ground.
fn dim_terminal_rgb(source: [u8; 3]) -> [u8; 3] {
    let channels = source.map(|channel| f64::from(channel) / 255.0);
    let low = channels.iter().copied().fold(1.0, f64::min);
    let high = channels.iter().copied().fold(0.0, f64::max);
    let lightness = (low + high) / 2.0;
    let dimmed = lightness * 0.65;
    let span = lightness.min(1.0 - lightness);
    let scale = if span > 0.0 {
        dimmed.min(1.0 - dimmed) / span
    } else {
        0.0
    };
    channels.map(|channel| ((dimmed + (channel - lightness) * scale) * 255.0).round() as u8)
}

fn focus_opacity(
    focus: &crate::config::FocusConfig,
    active: bool,
    cursor: Option<usize>,
    row: usize,
) -> f64 {
    if !active {
        return f64::from(focus.inactive_opacity.min(100)) / 100.0;
    }
    let minimum = f64::from(focus.minimum_opacity.min(100)) / 100.0;
    let Some(cursor) = cursor else {
        return minimum;
    };
    let distance = row
        .abs_diff(cursor)
        .saturating_sub(usize::from(focus.radius));
    let t = (distance as f64 / f64::from(focus.fade_distance.max(1))).min(1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    1.0 - (1.0 - minimum) * smooth
}

fn draw_pane(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    mode: Mode,
    pane: &PaneSnapshot,
    native_cursor: bool,
) -> Option<ScreenPosition> {
    if !pane.drawable {
        return None;
    }
    let area = to_tui_rect(pane.area);
    frame.render_widget(Clear, area);
    let body = to_tui_rect(pane.body);
    let background = theme.pane_background(pane.active);
    let title_area = TuiRect {
        x: area.x.saturating_add(u16::from(pane.left_separator)),
        y: area.y,
        width: area.width.saturating_sub(u16::from(pane.left_separator)),
        height: 1,
    };
    let title = pane_title_text(
        &pane.title.name,
        pane.title.dirty,
        pane.title.external_file_status.is_stale(),
        pane.title.read_only,
        pane.title.maximized,
        // The legacy title helper reserves two frame cells.
        if pane.compact {
            usize::from(title_area.width) + 2
        } else {
            usize::from(area.width)
        },
    );
    if pane.compact {
        frame.render_widget(
            Block::default().style(Style::default().bg(background)),
            area,
        );
        let mut title_style = Style::default()
            .fg(if pane.active {
                theme.accent
            } else {
                theme.foreground
            })
            .bg(theme.overlay_background);
        if pane.active {
            title_style = title_style.add_modifier(Modifier::BOLD);
        }
        frame.render_widget(Paragraph::new(title).style(title_style), title_area);
        if pane.left_separator {
            for y in area.y..area.y.saturating_add(area.height) {
                frame.render_widget(
                    Paragraph::new("│").style(Style::default().fg(theme.muted).bg(background)),
                    TuiRect {
                        x: area.x,
                        y,
                        width: 1,
                        height: 1,
                    },
                );
            }
        }
    } else {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .border_style(Style::default().fg(if pane.active {
                theme.accent
            } else {
                theme.muted
            }))
            .title(title)
            .style(Style::default().fg(theme.foreground).bg(background));
        frame.render_widget(block, area);
    }

    if let Some(terminal) = pane.terminal.as_ref() {
        return draw_terminal(
            frame,
            theme,
            mode,
            TerminalPane {
                active: pane.active,
                dimmed: pane.dimmed,
                native_cursor,
            },
            terminal,
            body,
        );
    }

    if pane.media.as_ref().is_some_and(|media| !media.page_buffer) {
        frame.render_widget(
            Paragraph::new(crate::cli::edition::MEDIA_WINDOW)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(theme.muted).bg(background)),
            body,
        );
        return None;
    }

    let lines = pane
        .rows
        .iter()
        .map(|row| snapshot_line(theme, mode, pane, row, native_cursor))
        .collect::<Vec<_>>();
    let cursor = native_cursor
        .then(|| native_caret_cell(&pane.rows, &lines))
        .flatten()
        .and_then(|(row, column)| body_position(body, row, column));
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(theme.foreground).bg(background)),
        body,
    );
    cursor
}

/// The row and column, inside the pane's body, of the primary caret's run.
/// The spans before a row's runs are its gutter and margin.
fn native_caret_cell(rows: &[SnapshotRow], lines: &[Line<'_>]) -> Option<(usize, usize)> {
    rows.iter()
        .zip(lines)
        .enumerate()
        .find_map(|(index, (row, line))| {
            let SnapshotRow::Text(row) = row else {
                return None;
            };
            let run = row.runs.iter().position(
                |run| matches!(run.kind, TextRunKind::Text { role, .. } if role.is_primary_caret()),
            )?;
            let before = line.spans.len() - row.runs.len() + run;
            let column = line.spans[..before]
                .iter()
                .map(|span| crate::grapheme::str_width(&span.content))
                .sum();
            Some((index, column))
        })
}

/// A cell of a pane's body on the screen, if the body has that cell.
fn body_position(body: TuiRect, row: usize, column: usize) -> Option<ScreenPosition> {
    let x = body.x.checked_add(u16::try_from(column).ok()?)?;
    let y = body.y.checked_add(u16::try_from(row).ok()?)?;
    let position = ScreenPosition::new(x, y);
    body.contains(position).then_some(position)
}

/// How a terminal's cells are drawn apart from what the child wrote.
#[derive(Clone, Copy, Debug, Default)]
struct TerminalPane {
    active: bool,
    dimmed: bool,
    /// Leave the caret to the terminal Runyte runs in.
    native_cursor: bool,
}

/// Draws a terminal pane's cells.
///
/// Every cell carries its own colour, so nothing here consults a scope or a
/// syntax highlight. The theme resolves what
/// [`TerminalColor::Default`](crate::terminal::Color::Default) means, and it
/// means the editor's own foreground and background — which is what keeps a
/// shell readable in a light theme instead of assuming a black screen. The
/// active caret is editor chrome rather than child content, so it follows the
/// current mode's cursor colour just as it does over a file, unless the outer
/// terminal's cursor stands in for it; its position is then returned.
fn draw_terminal(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    mode: Mode,
    pane: TerminalPane,
    terminal: &TerminalView,
    body: TuiRect,
) -> Option<ScreenPosition> {
    // A retained host frame can outlive the client's previous window size.
    // Use the same clipped geometry for Paragraph and direct spacer styling.
    let body = body.intersection(frame.area());
    let background = theme.pane_background(pane.active);
    let lines = terminal
        .rows
        .iter()
        .enumerate()
        .map(|(row, cells)| terminal_line(theme, mode, pane, terminal, row, cells))
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(theme.foreground).bg(background)),
        body,
    );
    // Paragraph resets a wide glyph's spacer. Terminal backends paint the
    // whole glyph with its lead style, but the native frontend paints cell
    // backgrounds individually. Preserve that same style on both columns.
    let buffer = frame.buffer_mut();
    for (row, cells) in terminal
        .rows
        .iter()
        .take(usize::from(body.height))
        .enumerate()
    {
        for (column, cell) in cells
            .iter()
            .take(usize::from(body.width.saturating_sub(1)))
            .enumerate()
        {
            if cell.width == 2 {
                let x = body.x + column as u16;
                let y = body.y + row as u16;
                let style = buffer[(x, y)].style();
                buffer[(x + 1, y)].set_style(style);
            }
        }
    }
    if !pane.native_cursor {
        return None;
    }
    let (row, column) = terminal.cursor?;
    // The child can leave its cursor on the second cell of a wide character.
    let spacer = terminal
        .rows
        .get(row)
        .and_then(|cells| cells.get(column))
        .is_some_and(|cell| cell.width == 0);
    body_position(body, row, column.saturating_sub(usize::from(spacer)))
}

fn terminal_line(
    theme: &TuiTheme,
    mode: Mode,
    pane: TerminalPane,
    terminal: &TerminalView,
    row: usize,
    cells: &[TerminalCell],
) -> Line<'static> {
    let TerminalPane {
        active,
        dimmed,
        native_cursor,
    } = pane;
    let background = theme.pane_background(active);
    let cursor = terminal
        .cursor
        .filter(|(cursor_row, _)| *cursor_row == row)
        .map(|(_, column)| column);
    let mut spans = Vec::new();
    for (column, cell) in cells.iter().enumerate() {
        // A double-width character already painted its second cell; drawing
        // the spacer would push the rest of the row one column right.
        if cell.width == 0 {
            continue;
        }
        let mut style = terminal_style(theme, active, cell);
        if dimmed {
            style = style.fg(theme.jump_text_muted);
        }
        if let Some(highlight) = terminal.highlights.iter().rev().find(|highlight| {
            highlight.row == row
                && column >= highlight.start_column
                && column < highlight.end_column
        }) {
            use crate::terminal::TerminalHighlightKind as Kind;
            style = match highlight.kind {
                Kind::Match => style.bg(theme.fuzzy_match_secondary),
                Kind::ActiveMatch => style.bg(theme.fuzzy_match_primary),
                Kind::Selection => style.bg(theme.selection_primary),
                Kind::JumpLabelImmediate => Style::default()
                    .fg(theme.jump_label_immediate)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
                Kind::JumpLabelPrefix => Style::default()
                    .fg(theme.jump_label_primary)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
                Kind::JumpLabelSuffix => Style::default()
                    .fg(theme.jump_label_secondary)
                    .bg(background),
            };
        }
        if !native_cursor
            && cursor
                .is_some_and(|cursor| cursor >= column && cursor < column + usize::from(cell.width))
        {
            style = if active {
                // Like an editor caret, the active terminal caret follows the
                // current NOR/INS/SEL colour. Rebuild the style so a child's
                // reverse or hidden attributes cannot mask that mode colour.
                Style::default().fg(theme.background).bg(theme.cursor(mode))
            } else {
                style.add_modifier(Modifier::UNDERLINED)
            };
        }
        spans.push(Span::styled(cell.display_text(), style));
    }
    Line::from(spans)
}

/// Clip the current screen without reflowing or resizing its PTY. Keep the
/// child's cursor row visible when the preview is shorter than that screen.
fn terminal_preview_lines(
    theme: &TuiTheme,
    terminal: &TerminalView,
    height: u16,
) -> Vec<Line<'static>> {
    let height = usize::from(height);
    let start = terminal
        .cursor
        .map_or(0, |(row, _)| row.saturating_add(1).saturating_sub(height));
    terminal
        .rows
        .iter()
        .enumerate()
        .skip(start)
        .take(height)
        .map(|(row, cells)| {
            terminal_line(
                theme,
                Mode::Normal,
                TerminalPane::default(),
                terminal,
                row,
                cells,
            )
        })
        .collect()
}

fn terminal_style(theme: &TuiTheme, active: bool, cell: &TerminalCell) -> Style {
    use crate::terminal::Attributes;

    let mut style = Style::default()
        .fg(terminal_color(theme, cell.foreground, theme.foreground))
        .bg(terminal_color(
            theme,
            cell.background,
            theme.pane_background(active),
        ));
    for (attribute, modifier) in [
        (Attributes::BOLD, Modifier::BOLD),
        (Attributes::DIM, Modifier::DIM),
        (Attributes::ITALIC, Modifier::ITALIC),
        (Attributes::UNDERLINE, Modifier::UNDERLINED),
        (Attributes::BLINK, Modifier::SLOW_BLINK),
        (Attributes::REVERSE, Modifier::REVERSED),
        (Attributes::HIDDEN, Modifier::HIDDEN),
        (Attributes::STRIKETHROUGH, Modifier::CROSSED_OUT),
    ] {
        if cell.attributes.contains(attribute) {
            style = style.add_modifier(modifier);
        }
    }
    style
}

fn terminal_color(
    theme: &TuiTheme,
    color: crate::terminal::Color,
    fallback: ratatui::style::Color,
) -> ratatui::style::Color {
    match color {
        crate::terminal::Color::Default => fallback,
        crate::terminal::Color::Indexed(index) if index < 16 && theme.terminal_theme_colors => {
            theme.terminal[usize::from(index)]
        }
        crate::terminal::Color::Indexed(index)
            if theme.color_depth != TerminalColorDepth::Basic =>
        {
            ratatui::style::Color::Indexed(index)
        }
        crate::terminal::Color::Indexed(index) => {
            let [red, green, blue] = xterm_color(index);
            theme.color_depth.rgb(red, green, blue)
        }
        crate::terminal::Color::Rgb(red, green, blue) => theme.color_depth.rgb(red, green, blue),
    }
}

fn xterm_color(index: u8) -> [u8; 3] {
    const ANSI: [[u8; 3]; 16] = [
        [0, 0, 0],
        [128, 0, 0],
        [0, 128, 0],
        [128, 128, 0],
        [0, 0, 128],
        [128, 0, 128],
        [0, 128, 128],
        [192, 192, 192],
        [128, 128, 128],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    match index {
        0..=15 => ANSI[usize::from(index)],
        16..=231 => {
            const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
            let cube = index - 16;
            [
                LEVELS[usize::from(cube / 36)],
                LEVELS[usize::from(cube % 36 / 6)],
                LEVELS[usize::from(cube % 6)],
            ]
        }
        232..=255 => [8 + (index - 232) * 10; 3],
    }
}

fn snapshot_line(
    theme: &TuiTheme,
    mode: Mode,
    pane: &PaneSnapshot,
    row: &SnapshotRow,
    native_cursor: bool,
) -> Line<'static> {
    let background = theme.pane_background(pane.active);
    let row = match row {
        SnapshotRow::Placeholder => {
            return Line::from(Span::styled("~", Style::default().fg(theme.muted)));
        }
        // Filler stands for lines this side does not have, so it is drawn as
        // an absence: a hatch across the text column with the gutter left
        // blank, which reads as "nothing here" rather than as an empty line
        // of the file.
        SnapshotRow::Filler => {
            return Line::from(vec![
                Span::raw(" ".repeat(pane.gutter_width)),
                Span::styled(
                    "╱".repeat(pane.text_width),
                    Style::default().fg(theme.muted),
                ),
            ]);
        }
        // Space held open around centred content. It stands for nothing, so
        // it is drawn as nothing rather than as a past-the-end marker.
        SnapshotRow::Padding => return Line::default(),
        SnapshotRow::Text(row) => row,
    };
    let mut spans = Vec::new();
    if pane.signs {
        spans.push(Span::styled(
            if row.continuation {
                " ".to_owned()
            } else {
                row.diagnostic_sign
                    .map_or_else(|| " ".to_owned(), |severity| severity.sign().to_string())
            },
            Style::default().fg(severity_color(theme, row.diagnostic_sign)),
        ));
    }
    if pane.line_numbers {
        let split_fold_change = pane.gutter_width > pane.line_digits + 3 + usize::from(pane.signs);
        let line_style = Style::default().fg(if row.cursor_row && pane.active {
            theme.accent
        } else {
            theme.muted
        });
        if row.continuation {
            spans.push(Span::styled(" ".repeat(pane.line_digits), line_style));
            spans.push(Span::styled("↪", Style::default().fg(theme.muted)));
            if split_fold_change {
                spans.push(Span::raw(" "));
            }
        } else {
            spans.push(Span::styled(
                format!(
                    "{:>digits$}",
                    pane.relative_line_origin
                        .filter(|origin| *origin != row.document_row)
                        .map_or(row.document_row + 1, |origin| origin
                            .abs_diff(row.document_row)),
                    digits = pane.line_digits
                ),
                line_style,
            ));
            let fold_style = || {
                let style = Style::default().fg(theme.accent);
                if row.cursor_row && pane.active {
                    style.add_modifier(Modifier::BOLD)
                } else {
                    style
                }
            };
            let changed = pane.changes.then(|| change_marker(theme, row)).flatten();
            if split_fold_change {
                spans.push(Span::styled(
                    if row.folded { "▸" } else { " " },
                    if row.folded {
                        fold_style()
                    } else {
                        Style::default().fg(theme.muted)
                    },
                ));
                let (marker, color) = changed.unwrap_or((" ", theme.muted));
                spans.push(Span::styled(marker, Style::default().fg(color)));
            } else {
                let (marker, marker_style) = if let Some((marker, color)) = changed {
                    (marker, Style::default().fg(color))
                } else if row.folded {
                    ("▸", fold_style())
                } else {
                    (" ", Style::default().fg(theme.muted))
                };
                spans.push(Span::styled(marker, marker_style));
            }
        }
        spans.push(Span::styled("│", Style::default().fg(theme.muted)));
        spans.push(Span::raw(" "));
    }
    if pane.changes && !pane.line_numbers {
        let (marker, color) = change_marker(theme, row).unwrap_or((" ", theme.muted));
        spans.push(Span::styled(marker, Style::default().fg(color)));
    }
    // The margin a centred page asks for. It sits after the gutter so line
    // numbers and marks stay against the edge of the pane, and it carries no
    // style of its own: it is space, not text.
    if pane.content_indent > 0 {
        spans.push(Span::raw(" ".repeat(pane.content_indent)));
    }
    let dim_muted = if pane.dimmed {
        theme.jump_text_muted
    } else {
        theme.muted
    };
    spans.extend(row.runs.iter().map(|run| {
        let style = match run.kind {
            TextRunKind::Text {
                role,
                scope,
                diagnostic,
                directory,
                whitespace,
                count,
            } => {
                // The terminal's cursor is drawn over this cell, so the cell
                // keeps the look of the text it belongs to.
                let role = if native_cursor && role.is_primary_caret() {
                    row.under_caret.unwrap_or(TextRole::Plain)
                } else {
                    role
                };
                let style = text_run_style(
                    theme,
                    mode,
                    role,
                    scope,
                    diagnostic,
                    directory,
                    whitespace,
                    count,
                    row.diff,
                    row.compared,
                );
                let style = if !pane.active && style.bg == Some(theme.background) {
                    style.bg(background)
                } else {
                    style
                };
                let style = if role == TextRole::Plain && !whitespace {
                    match row.notification_severity {
                        Some(NotificationSeverity::Error) => style.fg(theme.error),
                        Some(NotificationSeverity::Warning) => style.fg(theme.warning),
                        Some(NotificationSeverity::Info) => style.fg(theme.info),
                        None => style,
                    }
                } else {
                    style
                };
                // The caret is editor chrome rather than document text: while
                // a command prompt dims the panes it keeps the colour that
                // names the mode, so CMD stays identifiable in every pane.
                // `goto-word` still dims it with everything else, because
                // there the caret is one more thing the labels have to stand
                // out from. Selected text is exempt for the same reason the
                // caret is: under a search prompt it is the preview of what
                // Enter will select, and it has to read against the dimmed
                // text around it.
                let highlighted = matches!(
                    role,
                    TextRole::Caret
                        | TextRole::PrimaryCaret
                        | TextRole::ReplaceCaret
                        | TextRole::SecondaryCaret
                        | TextRole::Selected
                        | TextRole::PrimarySelected
                );
                if pane.dimmed && (pane.jump_active || !highlighted) {
                    style.fg(dim_muted)
                } else {
                    style
                }
            }
            TextRunKind::JumpLabel(part) => {
                use crate::jump_labels::LabelPart;
                let style = Style::default()
                    .fg(match part {
                        LabelPart::Immediate => theme.jump_label_immediate,
                        LabelPart::Prefix => theme.jump_label_primary,
                        LabelPart::Suffix => theme.jump_label_secondary,
                    })
                    .bg(background);
                match part {
                    LabelPart::Immediate | LabelPart::Prefix => style.add_modifier(Modifier::BOLD),
                    LabelPart::Suffix => style,
                }
            }
            TextRunKind::InlineDiagnostic(severity) => Style::default()
                .fg(if pane.dimmed {
                    dim_muted
                } else {
                    severity_color(theme, Some(severity))
                })
                .bg(background)
                .add_modifier(Modifier::ITALIC),
            TextRunKind::FoldMarker => Style::default()
                .fg(dim_muted)
                .bg(background)
                .add_modifier(Modifier::ITALIC),
            // Every read-only annotation is drawn the same way, whatever the
            // buffer: muted so it reads as commentary, italic like the other
            // text that is not in the document.
            TextRunKind::Hint => Style::default()
                .fg(dim_muted)
                .bg(background)
                .add_modifier(Modifier::ITALIC),
        };
        Span::styled(run.text.clone(), style)
    }));
    Line::from(spans)
}

/// The one-cell symbol and colour for a changed logical line.
///
/// A live side-by-side comparison owns the column while it is open; otherwise
/// the symbol describes the line against Git's staged text. Removed lines have
/// no row of their own, so both edge positions use `-` on the surviving row
/// that closes over the gap.
fn change_marker(
    theme: &TuiTheme,
    row: &crate::snapshot::VisibleRow,
) -> Option<(&'static str, ratatui::style::Color)> {
    match (row.compared, row.change) {
        (Some(Change::Added), _) => Some(("+", theme.change_added)),
        (Some(Change::Changed), _) => Some(("~", theme.change_modified)),
        (Some(Change::Removed), _) => Some(("-", theme.change_removed)),
        (None, Some(LineChange::Added)) => Some(("+", theme.change_added)),
        (None, Some(LineChange::Modified)) => Some(("~", theme.change_modified)),
        (None, Some(LineChange::RemovedAbove | LineChange::RemovedBelow)) => {
            Some(("-", theme.change_removed))
        }
        (None, None) => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn text_run_style(
    theme: &TuiTheme,
    mode: Mode,
    role: TextRole,
    scope: Option<crate::syntax::Scope>,
    diagnostic: Option<crate::lsp::Severity>,
    directory: bool,
    whitespace: bool,
    count: Option<CountKind>,
    diff: Option<DiffLine>,
    compared: Option<Change>,
) -> Style {
    // A diff line's colour comes from what the line is, not from a syntax
    // scope, and it reuses the gutter's palette so that added text is the same
    // green wherever the reader meets it. The changed-file list's two counts
    // are the same claim in a narrower place, so they are painted from the
    // same two theme colours rather than from any of their own.
    let foreground = if whitespace {
        theme.whitespace
    } else {
        match count {
            Some(CountKind::Added) => theme.change_added,
            Some(CountKind::Removed) => theme.change_removed,
            None => match diff {
                Some(DiffLine::Added) => theme.change_added,
                Some(DiffLine::Removed) => theme.change_removed,
                Some(DiffLine::Hunk) => theme.accent,
                Some(DiffLine::Meta) => theme.muted,
                None if directory => theme.directory,
                None => scope
                    .and_then(|scope| theme.syntax_color(scope))
                    .unwrap_or(theme.foreground),
            },
        }
    };
    // The fill says which side of a comparison a line belongs to, and it sits
    // underneath everything: a selection or a caret still paints over it, so
    // where the person is stays as visible in a diff as anywhere else. A theme
    // that names no fill keeps the ordinary background and lets the gutter bar
    // carry the difference on its own.
    let background = compared
        .and_then(|change| match change {
            Change::Added => theme.diff_added,
            Change::Removed => theme.diff_removed,
            Change::Changed => theme.diff_changed,
        })
        .unwrap_or(theme.background);
    let normal = Style::default().fg(foreground).bg(background);
    let base = match role {
        TextRole::Plain => normal,
        TextRole::GitHash => normal.fg(theme.muted),
        TextRole::GitHead => normal.fg(theme.accent).add_modifier(Modifier::BOLD),
        TextRole::GitLane0 => normal.fg(theme.accent),
        TextRole::GitLane1 => normal.fg(theme.change_added),
        TextRole::GitLane2 => normal.fg(theme.directory),
        TextRole::GitLane3 => normal.fg(theme.warning),
        TextRole::Selected => normal.bg(theme.selection),
        TextRole::PrimarySelected => normal.bg(theme.selection_primary),
        TextRole::PrimaryCaret => Style::default()
            .fg(theme.background)
            .bg(theme.cursor_select),
        TextRole::ReplaceCaret => Style::default()
            .fg(theme.background)
            .bg(theme.cursor_insert),
        TextRole::Caret => Style::default().fg(theme.background).bg(theme.cursor(mode)),
        TextRole::SecondaryCaret => Style::default()
            .fg(theme.background)
            .bg(theme.cursor_secondary),
    };
    // Emphasis belongs to the scope rather than to the theme: bold text is
    // bold in every palette, and a theme that gives `markup.bold` no colour of
    // its own still has to be able to say which words were emphasised. It is
    // read only where the scope is what chose the colour; a diff line, a
    // change count, a directory row, and a whitespace marker are all painted
    // by what the row is, and none of them is prose.
    let emphasis = if whitespace || directory || count.is_some() || diff.is_some() {
        Modifier::empty()
    } else {
        scope.map_or_else(Modifier::empty, scope_emphasis)
    };
    let base = base.add_modifier(emphasis);
    match diagnostic {
        Some(_)
            if !matches!(
                role,
                TextRole::PrimaryCaret
                    | TextRole::ReplaceCaret
                    | TextRole::Caret
                    | TextRole::SecondaryCaret
            ) =>
        {
            base.add_modifier(Modifier::UNDERLINED)
        }
        _ => base,
    }
}

/// The terminal attributes a highlight scope is drawn with, beside its colour.
///
/// Only the markup scopes carry any: they name what a passage *is* in prose —
/// emphasised, a heading, a destination, struck out — and a colour alone
/// cannot say that. Bold and underline are drawn by every terminal; italic is
/// not, which is why each of these scopes keeps a colour as well, and why a
/// terminal that ignores the attribute still shows the distinction.
fn scope_emphasis(scope: crate::syntax::Scope) -> Modifier {
    match scope.name() {
        "markup.bold" | "markup.heading" => Modifier::BOLD,
        "markup.italic" => Modifier::ITALIC,
        "markup.link.url" => Modifier::UNDERLINED,
        "markup.strikethrough" => Modifier::CROSSED_OUT,
        _ => Modifier::empty(),
    }
}

fn severity_color(
    theme: &TuiTheme,
    severity: Option<crate::lsp::Severity>,
) -> ratatui::style::Color {
    use crate::lsp::Severity;
    match severity {
        Some(Severity::Error) => theme.error,
        Some(Severity::Warning) => theme.accent,
        Some(Severity::Information | Severity::Hint) | None => theme.muted,
    }
}

/// Which workspace mode the person is using, as the status row reports it.
///
/// This is a property of the frontend rather than of the frame it draws. A
/// persistent host renders frames it never displays itself, so the same
/// snapshot is standalone or persistent according to who drew it, and each of
/// the two render paths already knows which it is: [`render`] holds live
/// application state, and [`render_host_frame`] holds a frame that arrived
/// over the transport. Carrying it in the snapshot instead would put a
/// question the host cannot answer about itself onto the wire.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionMode {
    /// The TUI and the workspace host are this one process.
    Standalone,
    /// This TUI is attached to a workspace host running elsewhere.
    Persistent,
    /// Editor mode: a standalone process with no workspace at all.
    Editor,
}

impl SessionMode {
    fn label(self) -> &'static str {
        match self {
            Self::Standalone => "ide",
            Self::Persistent => "mux",
            Self::Editor => "editor",
        }
    }

    /// What the directory after the mode is. Editor mode has no
    /// workspace, so the same path is only the directory it works in.
    fn directory_label(self) -> &'static str {
        match self {
            Self::Standalone | Self::Persistent => "Workspace",
            Self::Editor => "Directory",
        }
    }
}

fn draw_status(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    status: &StatusSnapshot,
    session: SessionMode,
    global_status_line_area: TuiRect,
    interaction_line_area: TuiRect,
) {
    if let Some(action) = status.long_running_action.as_ref() {
        draw_long_running_action(
            frame,
            theme,
            action,
            status.notification_counts,
            global_status_line_area,
        );
    } else {
        draw_normal_status(frame, theme, status, session, global_status_line_area);
    }
    // An active prompt owns the interaction line's raw text so its cursor
    // column, computed against the untruncated string, stays correct; only
    // an action echo is clipped to what this frame actually has room for.
    let interaction_line = if status.prompt_cursor_column.is_none() {
        clip_interaction_line(
            &status.interaction_line,
            usize::from(interaction_line_area.width),
        )
    } else {
        status.interaction_line.clone()
    };
    frame.render_widget(
        Paragraph::new(interaction_line).style(
            Style::default()
                .fg(if status.interaction_line_error {
                    theme.error
                } else {
                    theme.foreground
                })
                .bg(theme.background),
        ),
        interaction_line_area,
    );
}

/// Truncates the interaction line's action echo to the display cells this
/// frame's row actually has, cutting to the first line first if the text
/// has more than one. Appends a trailing `...` — three literal dots, not
/// the `…` glyph `clip_with_ellipsis` uses for compact status-row labels —
/// whenever either cut removed anything; `:not` is where the untruncated
/// text is read in full regardless.
///
/// An echo always has the `spelling (detail)` shape `report_completed_action`
/// composes, so a closing `)` on the (possibly multiline) original is kept
/// after the marker rather than silently dropped with whatever followed it.
fn clip_interaction_line(text: &str, width: usize) -> String {
    let mut lines = text.lines();
    let first_line = lines.next().unwrap_or("");
    let has_more_lines = lines.next().is_some();
    if !has_more_lines && UnicodeWidthStr::width(first_line) <= width {
        return first_line.to_owned();
    }
    let closing_paren = text.ends_with(')') && !first_line.ends_with(')');
    const MARKER: &str = "...";
    let marker_width = UnicodeWidthStr::width(MARKER) + usize::from(closing_paren);
    if width <= marker_width {
        // Not enough room to show the marker meaningfully: keep as much
        // raw text as fits rather than a truncated or misleading marker.
        let mut clipped = String::new();
        let mut used = 0;
        for grapheme in first_line.graphemes(true) {
            let cells = UnicodeWidthStr::width(grapheme);
            if used + cells > width {
                break;
            }
            clipped.push_str(grapheme);
            used += cells;
        }
        return clipped;
    }
    let budget = width - marker_width;
    let mut clipped = String::new();
    let mut used = 0;
    for grapheme in first_line.graphemes(true) {
        let cells = UnicodeWidthStr::width(grapheme);
        if used + cells > budget {
            break;
        }
        clipped.push_str(grapheme);
        used += cells;
    }
    clipped.push_str(MARKER);
    if closing_paren {
        clipped.push(')');
    }
    clipped
}

fn draw_normal_status(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    status: &StatusSnapshot,
    session: SessionMode,
    status_area: TuiRect,
) {
    let mode_label = format!(" {} ", status.mode_display_name);
    let left_prefix = format!("│ {} │ {}: ", session.label(), session.directory_label());
    let left_suffix = format!(
        "{}{}{} ",
        if status.dirty { " [+]" } else { "" },
        if status.external_file_status.is_stale() {
            " [STALE]"
        } else {
            ""
        },
        if status.read_only { " [RO]" } else { "" }
    );
    let count = status.selection_count;
    // The progress percentage joins the cursor with a middle dot rather than a
    // bar: it is another reading of the same position, not a separate field.
    let right = format!(
        " {}{}:{} · {}%{}{} ",
        if status.soft_wrap { "↪ " } else { "" },
        status.cursor.row + 1,
        status.cursor.col + 1,
        status.progress_percent(),
        if count > 1 {
            format!(" │ {count} sel")
        } else {
            String::new()
        },
        [status.git_summary.as_ref(), status.lsp_summary.as_ref()]
            .into_iter()
            .flatten()
            .map(|summary| format!(" │ {summary}"))
            .collect::<String>(),
    );
    let status_width = status_area.width as usize;
    let fixed_width = UnicodeWidthStr::width(mode_label.as_str())
        + UnicodeWidthStr::width(left_prefix.as_str())
        + UnicodeWidthStr::width(left_suffix.as_str())
        + UnicodeWidthStr::width(right.as_str());
    let base = theme.status_style();
    let neutral = base.fg.unwrap_or(theme.foreground);
    let full_indicator = notification_indicator(theme, status.notification_counts, false, neutral);
    let full_width = indicator_width(&full_indicator);
    let shortest_path_width = if status.workspace_directory.is_empty() {
        0
    } else {
        3
    };
    let indicator = if fixed_width
        .saturating_add(shortest_path_width)
        .saturating_add(full_width)
        <= status_width
    {
        full_indicator
    } else {
        notification_indicator(theme, status.notification_counts, true, neutral)
    };
    let indicator_width = indicator_width(&indicator);
    let content_width = status_width.saturating_sub(indicator_width);
    let path_width = content_width.saturating_sub(fixed_width);
    let location = match &status.working_directory {
        Some(working) => format!("{} (cd: {working})", status.workspace_directory),
        None => status.workspace_directory.clone(),
    };
    let directory = clip_path_start(&location, path_width);
    let left = format!("{left_prefix}{directory}{left_suffix}");
    let base_width = UnicodeWidthStr::width(mode_label.as_str())
        + UnicodeWidthStr::width(left.as_str())
        + UnicodeWidthStr::width(right.as_str());
    let gap = content_width.saturating_sub(base_width);
    frame.render_widget(Paragraph::new("").style(base), status_area);
    let spans = vec![
        Span::styled(mode_label, theme.mode_status_style(status.mode)),
        Span::styled(left, base),
        Span::styled(" ".repeat(gap), base),
        Span::styled(right, base),
    ];
    let content_area = TuiRect::new(
        status_area.x,
        status_area.y,
        u16::try_from(content_width).unwrap_or(status_area.width),
        status_area.height,
    );
    frame.render_widget(Paragraph::new(Line::from(spans)).style(base), content_area);
    draw_notification_indicator(frame, base, indicator, status_area);
}

/// Formats a pane's top-border title, trimming a long path from its start
/// rather than letting ratatui hard-clip the end of the whole title and
/// swallow the filename that identifies the buffer.
///
/// The buffer's own markers come first and the maximized view last: the first
/// two say what the buffer is, while the third says how this pane is being
/// presented, and only while it is.
fn pane_title_text(
    name: &str,
    dirty: bool,
    stale: bool,
    read_only: bool,
    maximized: Option<MaximizedView>,
    pane_width: usize,
) -> String {
    let dirty_marker = if dirty { " [+]" } else { "" };
    let stale_marker = if stale { " [STALE]" } else { "" };
    let read_only_marker = if read_only { " [RO]" } else { "" };
    let maximized_marker = match maximized {
        Some(MaximizedView::Zen) => " [zen]",
        Some(MaximizedView::ZenLeft) => " [zen-left]",
        Some(MaximizedView::ZenRight) => " [zen-right]",
        Some(MaximizedView::Fullscreen) => " [fullscreen]",
        None => "",
    };
    let fixed_width = 2 // border cells
        + 2 // leading/trailing padding spaces
        + UnicodeWidthStr::width(dirty_marker)
        + UnicodeWidthStr::width(stale_marker)
        + UnicodeWidthStr::width(read_only_marker)
        + UnicodeWidthStr::width(maximized_marker);
    let name_width = pane_width.saturating_sub(fixed_width);
    let name = ["[pdf] ", "[image] "]
        .into_iter()
        .find_map(|prefix| {
            name.strip_prefix(prefix).map(|path| {
                let prefix_width = UnicodeWidthStr::width(prefix);
                if name_width >= prefix_width {
                    format!(
                        "{prefix}{}",
                        clip_path_start(path, name_width - prefix_width)
                    )
                } else {
                    clip_path_start(name, name_width)
                }
            })
        })
        .unwrap_or_else(|| clip_path_start(name, name_width));
    format!(" {name}{dirty_marker}{stale_marker}{read_only_marker}{maximized_marker} ")
}

/// Keeps the identifying end of a workspace path when the status row is
/// crowded. Grapheme and display-cell accounting prevents a wide or combining
/// character from being split even though the snapshot itself is UTF-8.
fn clip_path_start(path: &str, width: usize) -> String {
    if UnicodeWidthStr::width(path) <= width {
        return path.to_owned();
    }
    const PREFIX: &str = "...";
    let prefix_width = UnicodeWidthStr::width(PREFIX);
    if width < prefix_width {
        return String::new();
    }
    if width == prefix_width {
        return PREFIX.to_owned();
    }

    let budget = width - prefix_width;
    let mut tail = Vec::new();
    let mut used = 0;
    for grapheme in path.graphemes(true).rev() {
        let cells = UnicodeWidthStr::width(grapheme);
        if used + cells > budget {
            break;
        }
        tail.push(grapheme);
        used += cells;
    }
    tail.reverse();
    format!("{PREFIX}{}", tail.concat())
}

fn notification_indicator(
    theme: &TuiTheme,
    counts: NotificationCounts,
    compact: bool,
    neutral: ratatui::style::Color,
) -> Vec<(String, ratatui::style::Color)> {
    if counts.total() == 0 {
        return Vec::new();
    }
    let color = |severity| match severity {
        NotificationSeverity::Error => theme.error,
        NotificationSeverity::Warning => theme.warning,
        NotificationSeverity::Info => theme.info,
    };
    let mut result = vec![(" │ ".to_owned(), neutral)];
    if compact {
        let severity = counts.highest().expect("non-empty counts have a severity");
        result.push((
            format!("{}{}", severity.indicator(), counts.total()),
            color(severity),
        ));
        result.push((" ".to_owned(), neutral));
        return result;
    }
    for (severity, count) in [
        (NotificationSeverity::Error, counts.errors),
        (NotificationSeverity::Warning, counts.warnings),
        (NotificationSeverity::Info, counts.infos),
    ] {
        if count > 0 {
            result.push((format!("{}{count}", severity.indicator()), color(severity)));
            result.push((" ".to_owned(), neutral));
        }
    }
    result
}

fn indicator_width(indicator: &[(String, ratatui::style::Color)]) -> usize {
    indicator
        .iter()
        .map(|(text, _)| UnicodeWidthStr::width(text.as_str()))
        .sum()
}

fn draw_notification_indicator(
    frame: &mut Frame<'_>,
    base: Style,
    indicator: Vec<(String, ratatui::style::Color)>,
    area: TuiRect,
) {
    let width = indicator_width(&indicator).min(usize::from(area.width));
    if width == 0 {
        return;
    }
    let indicator_area = TuiRect::new(
        area.right()
            .saturating_sub(u16::try_from(width).unwrap_or(area.width)),
        area.y,
        u16::try_from(width).unwrap_or(area.width),
        area.height,
    );
    let spans = indicator
        .into_iter()
        .map(|(text, color)| Span::styled(text, base.fg(color)))
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(base),
        indicator_area,
    );
}

fn draw_long_running_action(
    frame: &mut Frame<'_>,
    theme: &TuiTheme,
    action: &crate::snapshot::LongRunningActionSnapshot,
    notification_counts: NotificationCounts,
    area: TuiRect,
) {
    let base = theme.status_style();
    frame.render_widget(Paragraph::new("").style(base), area);
    let indicator = notification_indicator(
        theme,
        notification_counts,
        true,
        base.fg.unwrap_or(theme.foreground),
    );
    let indicator_width = indicator_width(&indicator).min(usize::from(area.width));
    let width = usize::from(area.width).saturating_sub(indicator_width);
    if width == 0 {
        draw_notification_indicator(frame, base, indicator, area);
        return;
    }
    let action_area = TuiRect::new(
        area.x,
        area.y,
        u16::try_from(width).unwrap_or(area.width),
        area.height,
    );
    let elapsed = action.elapsed_millis / 1_000;
    let cancel = action
        .cancel_hint
        .as_deref()
        .map_or_else(String::new, |hint| format!(" · {hint}"));
    let label = format!(
        " {} · {} · {elapsed}s{cancel} ",
        action.label, action.detail
    );
    let label = clip_with_ellipsis(&label, width.saturating_sub(2));
    let label_width = UnicodeWidthStr::width(label.as_str());
    let gap_width = width.saturating_sub(label_width).saturating_sub(1);
    let spans = vec![
        Span::styled(" ".repeat(gap_width), base),
        Span::styled(label, base),
        Span::styled(
            long_running_spinner_frame(action.elapsed_millis),
            base.fg(theme.accent).add_modifier(Modifier::BOLD),
        ),
    ];
    frame.render_widget(Paragraph::new(Line::from(spans)).style(base), action_area);
    draw_notification_indicator(frame, base, indicator, area);
}

fn long_running_spinner_frame(elapsed_millis: u64) -> &'static str {
    const FRAMES: [&str; 4] = ["-", "\\", "|", "/"];
    FRAMES[((elapsed_millis / 80) % FRAMES.len() as u64) as usize]
}

fn clip_with_ellipsis(text: &str, width: usize) -> String {
    if UnicodeWidthStr::width(text) <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let budget = width.saturating_sub(1);
    let mut clipped = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        let cells = UnicodeWidthStr::width(grapheme);
        if used + cells > budget {
            break;
        }
        clipped.push_str(grapheme);
        used += cells;
    }
    clipped.push('…');
    clipped
}

fn place_prompt_cursor(
    frame: &mut Frame<'_>,
    status: &StatusSnapshot,
    interaction_line_area: TuiRect,
) {
    let Some(column) = status.prompt_cursor_column else {
        return;
    };
    let x = interaction_line_area
        .x
        .saturating_add(column.min(u16::MAX as usize) as u16)
        .min(interaction_line_area.right().saturating_sub(1));
    frame.set_cursor_position(ScreenPosition::new(x, interaction_line_area.y));
}

fn draw_picker(frame: &mut Frame<'_>, app: &TuiApp<'_>, editor_area: Rect) {
    let Some(picker) = &app.picker else {
        return;
    };
    if let Some(finder) = &app.finder {
        draw_resource_finder(frame, app, editor_area, picker, finder);
        return;
    }
    let area = to_tui_rect(centered(editor_area, 90, 85, 12, 7));
    if area.width < 4 || area.height < 4 {
        return;
    }
    let skipped = if picker.skipped > 0 {
        format!(" · {} skipped", picker.skipped)
    } else {
        String::new()
    };
    let (found, candidates) = app.picker_progress_counts();
    let preview_key = app.keymap().ui().label_with_variables(
        app.picker_ui_owner(),
        crate::keymap::ui::Action::TogglePreview,
        picker.query.is_empty(),
    );
    let mode_key = app.keymap().ui().label_with_variables(
        app.picker_ui_owner(),
        crate::keymap::ui::Action::ToggleMode,
        picker.query.is_empty(),
    );
    let title = if app.finder.is_some() {
        format!(
            " Finder · Files · {} · {found}/{candidates} matched{}{} · {mode_key} buffers + terminals · {preview_key} preview ",
            picker.root.display(),
            skipped,
            if picker.limited {
                " · result limit reached"
            } else {
                ""
            }
        )
    } else {
        format!(
            " {} · {} · {found}/{candidates} matched{}{} · {preview_key} preview ",
            picker.kind.title(),
            picker.root.display(),
            skipped,
            if picker.limited {
                " · result limit reached"
            } else {
                ""
            }
        )
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent))
        .title(title)
        .style(Style::default().bg(app.theme.overlay_background));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let rows = TuiLayout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);
    frame.render_widget(
        Paragraph::new(query_line(
            &picker.query,
            picker.kind.query_placeholder(),
            &app.theme,
        )),
        rows[0],
    );
    let query_cells = crate::grapheme::cells(picker.query.chars().take(picker.query_cursor))
        .map(|(_, cells)| cells)
        .sum::<usize>();
    let query_x = rows[0]
        .x
        .saturating_add(2)
        .saturating_add(query_cells.min(u16::MAX as usize) as u16)
        .min(rows[0].right().saturating_sub(1));
    frame.set_cursor_position(ScreenPosition::new(query_x, rows[0].y));

    let show_preview = picker.show_preview && rows[1].width >= 72;
    let columns = if show_preview {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
            .split(rows[1])
    } else {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(rows[1])
    };
    let path_width = columns[0].width.saturating_sub(3) as usize;
    let items = if let Some(error) = &picker.error {
        vec![
            ListItem::new(format!("Scan failed: {error}"))
                .style(Style::default().fg(app.theme.error)),
        ]
    } else if picker.matches.is_empty() {
        let message = if picker.loading || picker.ranking {
            "Scanning…"
        } else if picker.entries.is_empty() {
            if picker.kind == crate::file_picker::FilePickerKind::Contents {
                "No searchable text below this root"
            } else {
                "No files below this root"
            }
        } else if picker.kind == crate::file_picker::FilePickerKind::Contents {
            "No matching content"
        } else {
            "No matching files"
        };
        vec![ListItem::new(message).style(Style::default().fg(app.theme.muted))]
    } else {
        let visible_rows = columns[0].height.max(1) as usize;
        let window_start = picker
            .selected
            .saturating_add(1)
            .saturating_sub(visible_rows);
        picker
            .matches
            .iter()
            .skip(window_start)
            .take(visible_rows)
            .filter_map(|found| picker.view(found.entry).map(|entry| (entry, found)))
            .map(|(entry, found)| {
                ListItem::new(matched_path_line(
                    &entry.label(),
                    &entry.match_positions_in_label(&found.positions),
                    path_width,
                    app.theme.foreground,
                    app.theme.accent,
                ))
            })
            .collect::<Vec<_>>()
    };
    let list = List::new(items)
        .highlight_style(selection_style(&app.theme))
        .highlight_symbol(selection_marker(&app.theme))
        .highlight_spacing(HighlightSpacing::Always);
    let visible_rows = columns[0].height.max(1) as usize;
    let window_start = picker
        .selected
        .saturating_add(1)
        .saturating_sub(visible_rows);
    let selected = (!picker.matches.is_empty()).then_some(picker.selected - window_start);
    let mut state = ListState::default().with_selected(selected);
    StatefulWidget::render(list, columns[0], frame.buffer_mut(), &mut state);

    if show_preview {
        let preview_block = Block::default()
            .borders(Borders::LEFT)
            .border_style(Style::default().fg(app.theme.muted))
            .title(" Preview ");
        let lines = match picker.preview.as_ref() {
            Some(crate::file_picker::FilePreview::Text(lines)) => lines
                .iter()
                .map(|line| Line::from(line.clone()))
                .collect::<Vec<_>>(),
            Some(crate::file_picker::FilePreview::Snippet(snippet)) => fuzzy_preview_lines(
                &picker.query,
                &snippet.lines,
                snippet.start_row,
                snippet.focus_row,
                &snippet.emphasis,
                &app.theme,
                columns[1].height.saturating_sub(1) as usize,
            ),
            Some(crate::file_picker::FilePreview::Binary) => {
                vec![Line::from("<Binary file>")]
            }
            Some(crate::file_picker::FilePreview::Directory(lines)) => lines
                .iter()
                .map(|line| Line::from(line.clone()))
                .collect::<Vec<_>>(),
            Some(crate::file_picker::FilePreview::Unreadable(error)) => {
                vec![Line::from(format!("<Preview unavailable: {error}>"))]
            }
            None => vec![Line::from("<No selected file>")],
        };
        frame.render_widget(
            Paragraph::new(lines)
                .block(preview_block)
                .style(Style::default().fg(app.theme.foreground)),
            columns[1],
        );
    }
}

fn draw_resource_finder(
    frame: &mut Frame<'_>,
    app: &TuiApp<'_>,
    editor_area: Rect,
    picker: &crate::file_picker::FilePicker,
    finder: &crate::finder::ResourceFinder,
) {
    let area = to_tui_rect(centered(editor_area, 90, 85, 12, 7));
    if area.width < 4 || area.height < 4 {
        return;
    }
    let skipped = if picker.skipped > 0 {
        format!(" · {} skipped", picker.skipped)
    } else {
        String::new()
    };
    let limited = if picker.limited || finder.limited {
        " · result limit reached"
    } else {
        ""
    };
    let failure = picker
        .error
        .as_ref()
        .map_or(String::new(), |error| format!(" · scan failed: {error}"));
    let (found, candidates) = app.picker_progress_counts();
    let preview_key = app.keymap().ui().label_with_variables(
        app.picker_ui_owner(),
        crate::keymap::ui::Action::TogglePreview,
        picker.query.is_empty(),
    );
    let mode_key = app.keymap().ui().label_with_variables(
        app.picker_ui_owner(),
        crate::keymap::ui::Action::ToggleMode,
        picker.query.is_empty(),
    );
    // Three keys open this overlay over three different scopes, so a finder
    // that is not the ordinary project one says which it is.
    let scope = picker
        .scope_label(&app.project_root)
        .map_or(String::new(), |scope| format!(" · {scope}"));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent))
        .title(format!(
            " Finder · {}{} · {found}/{candidates} matched{}{}{} · {mode_key} {} · {preview_key} preview ",
            finder.mode.title(),
            scope,
            skipped,
            limited,
            failure,
            if finder.mode == crate::finder::FinderMode::Names {
                "contents"
            } else {
                "names"
            }
        ))
        .style(Style::default().bg(app.theme.overlay_background));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let rows = TuiLayout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);
    frame.render_widget(
        Paragraph::new(query_line(
            &picker.query,
            finder.mode.query_placeholder(),
            &app.theme,
        )),
        rows[0],
    );
    let query_cells = crate::grapheme::cells(picker.query.chars().take(picker.query_cursor))
        .map(|(_, cells)| cells)
        .sum::<usize>();
    let query_x = rows[0]
        .x
        .saturating_add(2)
        .saturating_add(query_cells.min(u16::MAX as usize) as u16)
        .min(rows[0].right().saturating_sub(1));
    frame.set_cursor_position(ScreenPosition::new(query_x, rows[0].y));

    let show_preview = picker.show_preview && rows[1].width >= 72;
    let columns = if show_preview {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
            .split(rows[1])
    } else {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(rows[1])
    };
    let visible_rows = columns[0].height.max(1) as usize;
    let window_start = finder
        .selected
        .saturating_add(1)
        .saturating_sub(visible_rows);
    let items = if let Some(error) = &picker.error
        && finder.matches.is_empty()
    {
        vec![
            ListItem::new(format!("Scan failed: {error}"))
                .style(Style::default().fg(app.theme.error)),
        ]
    } else if finder.matches.is_empty() {
        vec![
            ListItem::new(if picker.loading || picker.ranking || finder.loading {
                "Scanning…"
            } else {
                "No matching files, buffers, or terminals"
            })
            .style(Style::default().fg(app.theme.muted)),
        ]
    } else {
        finder
            .matches
            .iter()
            .skip(window_start)
            .take(visible_rows)
            .filter_map(|found| match found.source {
                crate::finder::FinderMatchSource::File(entry) => {
                    let entry = finder.file_entry(picker, entry)?;
                    Some(ListItem::new(matched_path_line(
                        &entry.label(),
                        &entry.match_positions_in_label(&found.emphasis),
                        columns[0].width.saturating_sub(3) as usize,
                        app.theme.foreground,
                        app.theme.accent,
                    )))
                }
                crate::finder::FinderMatchSource::Resource(item) => {
                    let item = finder.items.get(item)?;
                    let mut line = matched_path_line(
                        &item.label,
                        &found.emphasis,
                        columns[0].width.saturating_sub(3) as usize,
                        app.theme.foreground,
                        app.theme.accent,
                    );
                    if !item.detail.is_empty() {
                        let detail_style = Style::default().fg(app.theme.muted);
                        let emphasized = found
                            .detail_emphasis
                            .iter()
                            .copied()
                            .collect::<std::collections::HashSet<_>>();
                        line.spans.push(Span::styled("  ", detail_style));
                        line.spans.extend(item.detail.chars().enumerate().map(
                            |(position, character)| {
                                let style = if emphasized.contains(&position) {
                                    Style::default().fg(app.theme.accent).bold()
                                } else {
                                    detail_style
                                };
                                Span::styled(character.to_string(), style)
                            },
                        ));
                    }
                    Some(ListItem::new(line))
                }
            })
            .collect()
    };
    let list = List::new(items)
        .highlight_style(selection_style(&app.theme))
        .highlight_symbol(selection_marker(&app.theme))
        .highlight_spacing(HighlightSpacing::Always);
    let selected = (!finder.matches.is_empty()).then_some(finder.selected - window_start);
    let mut state = ListState::default().with_selected(selected);
    StatefulWidget::render(list, columns[0], frame.buffer_mut(), &mut state);

    if show_preview {
        let (title, preview) = if let Some(item) = finder.selected_item() {
            let title = match item.kind {
                crate::finder::ResourceKind::Buffer => "Contents",
                crate::finder::ResourceKind::Terminal => "Output",
            };
            (
                title,
                app.finder_terminal_preview().map_or_else(
                    || {
                        file_preview_lines(
                            &picker.query,
                            finder.selected_preview(),
                            &app.theme,
                            columns[1].height.saturating_sub(1) as usize,
                        )
                    },
                    |view| {
                        terminal_preview_lines(
                            &app.theme,
                            &view,
                            columns[1].height.saturating_sub(1),
                        )
                    },
                ),
            )
        } else {
            (
                "Preview",
                file_preview_lines(
                    &picker.query,
                    picker.preview.as_ref(),
                    &app.theme,
                    columns[1].height.saturating_sub(1) as usize,
                ),
            )
        };
        frame.render_widget(
            Paragraph::new(preview)
                .block(
                    Block::default()
                        .borders(Borders::LEFT)
                        .border_style(Style::default().fg(app.theme.muted))
                        .title(format!(" {title} ")),
                )
                .style(Style::default().fg(app.theme.foreground)),
            columns[1],
        );
    }
}

/// A file preview as rendered lines.
///
/// The finder's live buffers and terminals produce the same preview value a
/// scanned file does, so a content match is drawn with its matched text
/// highlighted whether the row came from disk, an open buffer, or terminal
/// scrollback.
fn file_preview_lines(
    query: &str,
    preview: Option<&crate::file_picker::FilePreview>,
    theme: &TuiTheme,
    height: usize,
) -> Vec<Line<'static>> {
    use crate::file_picker::FilePreview;

    match preview {
        Some(FilePreview::Text(lines) | FilePreview::Directory(lines)) => {
            lines.iter().cloned().map(Line::from).collect()
        }
        Some(FilePreview::Snippet(snippet)) => fuzzy_preview_lines(
            query,
            &snippet.lines,
            snippet.start_row,
            snippet.focus_row,
            &snippet.emphasis,
            theme,
            height,
        ),
        Some(FilePreview::Binary) => vec![Line::from("<Binary file>")],
        Some(FilePreview::Unreadable(error)) => {
            vec![Line::from(format!("<Preview unavailable: {error}>"))]
        }
        None => vec![Line::from("No preview")],
    }
}

fn fuzzy_preview_lines(
    query: &str,
    lines: &[String],
    start_row: usize,
    focus_row: usize,
    emphasis: &[usize],
    theme: &TuiTheme,
    height: usize,
) -> Vec<Line<'static>> {
    // Center the match in the live preview body, shifting toward the source's
    // beginning or end to fill every available row when context permits.
    let offset = focus_row
        .saturating_sub(start_row)
        .saturating_sub(height / 2)
        .min(lines.len().saturating_sub(height));
    let lines = &lines[offset..lines.len().min(offset.saturating_add(height))];
    let start_row = start_row + offset;
    let line_digits = (start_row + lines.len()).max(1).to_string().len();
    let match_background = if crate::file_picker::is_direct_match(emphasis, query) {
        theme.fuzzy_match_primary
    } else {
        theme.fuzzy_match_secondary
    };
    lines
        .iter()
        .enumerate()
        .map(|(offset, line)| {
            let row = start_row + offset;
            let focused = row == focus_row;
            let prefix = format!(
                "{} {:>line_digits$} │ ",
                if focused { '›' } else { ' ' },
                row + 1
            );
            let mut spans = vec![Span::styled(
                prefix,
                Style::default().fg(if focused { theme.accent } else { theme.muted }),
            )];
            spans.extend(line.chars().enumerate().map(|(position, character)| {
                let style = if focused && emphasis.contains(&position) {
                    Style::default().fg(theme.foreground).bg(match_background)
                } else {
                    Style::default().fg(theme.foreground)
                };
                Span::styled(character.to_string(), style)
            }));
            Line::from(spans)
        })
        .collect()
}

fn fuzzy_matched_text_lines(
    query: &str,
    lines: &[String],
    emphasis: &[usize],
    theme: &TuiTheme,
) -> Vec<Line<'static>> {
    let emphasized = emphasis
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>();
    let match_background = if crate::file_picker::is_direct_match(emphasis, query) {
        theme.fuzzy_match_primary
    } else {
        theme.fuzzy_match_secondary
    };
    let mut offset = 0;
    lines
        .iter()
        .map(|line| {
            let spans = line
                .chars()
                .enumerate()
                .map(|(position, character)| {
                    let style = if emphasized.contains(&(offset + position)) {
                        Style::default().fg(theme.foreground).bg(match_background)
                    } else {
                        Style::default().fg(theme.foreground)
                    };
                    Span::styled(character.to_string(), style)
                })
                .collect::<Vec<_>>();
            offset += line.chars().count() + 1;
            Line::from(spans)
        })
        .collect()
}

fn matched_path_line(
    path: &str,
    positions: &[usize],
    width: usize,
    normal: ratatui::style::Color,
    accent: ratatui::style::Color,
) -> Line<'static> {
    if width == 0 {
        return Line::default();
    }
    // Whole characters, each with the index of its first code point, which is
    // how match positions count.
    let mut clusters = Vec::new();
    let mut index = 0;
    for cluster in path.graphemes(true) {
        clusters.push((index, cluster));
        index += cluster.chars().count();
    }
    let total_width = crate::grapheme::str_width(path);
    let truncated = total_width > width;
    let start = if truncated {
        let budget = width.saturating_sub(1);
        let mut used = 0;
        let mut start = clusters.len();
        for (position, (_, cluster)) in clusters.iter().enumerate().rev() {
            let cells = crate::grapheme::width(cluster);
            if used + cells > budget {
                break;
            }
            used += cells;
            start = position;
        }
        start
    } else {
        0
    };
    let mut spans = Vec::new();
    if truncated {
        spans.push(Span::styled("…", Style::default().fg(normal)));
    }
    for (index, cluster) in clusters.into_iter().skip(start) {
        let matched = (index..index + cluster.chars().count()).any(|at| positions.contains(&at));
        spans.push(Span::styled(
            cluster.to_owned(),
            Style::default().fg(if matched { accent } else { normal }),
        ));
    }
    Line::from(spans)
}

/// A key legend wrapped into lines no wider than `width`, its entries
/// separated the way the title separates its keys.
fn legend_lines(legend: &[OverlayAction], width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for action in legend {
        let entry = format!("{} {}", action.key_hint, action.label);
        if line.is_empty() {
            line = entry;
        } else if line.width() + " · ".width() + entry.width() <= width {
            line.push_str(" · ");
            line.push_str(&entry);
        } else {
            lines.push(std::mem::replace(&mut line, entry));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// How many rows at the bottom of a list the legend takes.
///
/// Rows come first: the blank line that sets the legend apart is given up
/// before the legend is, and the legend is given up before any row, so a
/// list never scrolls to make room for keys that describe it.
fn legend_height(lines: usize, available: u16, rows: usize) -> u16 {
    let available = usize::from(available);
    let height = if lines == 0 {
        0
    } else if rows + lines < available {
        lines + 1
    } else if rows + lines <= available {
        lines
    } else {
        0
    };
    u16::try_from(height).unwrap_or(0)
}

/// Draws the last `height` rows of `area` as the legend and returns what is
/// left above it.
fn draw_legend(
    frame: &mut Frame<'_>,
    lines: &[String],
    height: u16,
    area: TuiRect,
    theme: &TuiTheme,
) -> TuiRect {
    if height == 0 {
        return area;
    }
    let shown = usize::from(height).min(lines.len());
    frame.render_widget(
        Paragraph::new(
            lines[..shown]
                .iter()
                .map(|line| Line::styled(line.clone(), Style::default().fg(theme.muted)))
                .collect::<Vec<_>>(),
        ),
        TuiRect::new(
            area.x,
            area.y
                + area
                    .height
                    .saturating_sub(u16::try_from(shown).unwrap_or(0)),
            area.width,
            u16::try_from(shown).unwrap_or(0),
        ),
    );
    TuiRect::new(
        area.x,
        area.y,
        area.width,
        area.height.saturating_sub(height),
    )
}

/// Symbols, references, diagnostics, and code actions.
fn draw_list(frame: &mut Frame<'_>, app: &TuiApp<'_>, editor_area: Rect) {
    let Some(picker) = &app.list else {
        return;
    };
    let setting = app.setting_choices_open();
    let preview_layout = picker.has_preview();
    // The same rectangle the shared snapshot renderer gives an attached
    // client for this list. The two had drifted a few percent apart, so the
    // same rows sat on different screen rows depending on which renderer was
    // in front of them.
    let area = to_tui_rect(if setting {
        setting_choice_popup_area(editor_area)
    } else if preview_layout {
        centered(editor_area, 90, 85, 28, 8)
    } else {
        centered(editor_area, 80, 75, 28, 7)
    });
    if area.width < 3 || area.height < 3 {
        return;
    }
    // The filter reads on the query line under the title, where every other
    // surface that owns a typed query keeps it. The title stays the surface's
    // name, its counts, and the keys that act on it.
    use crate::command::EditorCommand;
    let keys = |action| app.list_action_keys(action);
    let hints = if let Some(actions) = app.session_navigation_actions() {
        actions
            .into_iter()
            .map(|action| format!("{} {}", action.key_hint, action.label))
            .collect::<Vec<_>>()
    } else {
        let mut hints = Vec::new();
        if picker.has_tags() {
            hints.push(format!(
                "{} {}",
                keys(EditorCommand::ListOpenActions),
                picker.tag_label()
            ));
        }
        if let Some(action) = &picker.primary_action {
            hints.push(format!("{} {action}", keys(EditorCommand::ListAccept)));
        }
        if let Some((key, action)) = &picker.secondary_action {
            let key = if key == "Tab" {
                keys(EditorCommand::ListOpenActions)
            } else {
                key.clone()
            };
            hints.push(format!("{key} {action}"));
        }
        if preview_layout && !picker.has_key_legend() {
            hints.push(format!(
                "{} preview",
                keys(EditorCommand::ListTogglePreview)
            ));
        }
        if picker.purpose == crate::picker::ListPurpose::Report {
            hints.push(format!("{} scroll", app.list_scroll_keys()));
        }
        if let Some(keys) = app.plugin_manager_return_keys() {
            hints.push(format!("{keys} back"));
        }
        if let Some(close) = app.list_close_keys() {
            hints.push(if picker.purpose == crate::picker::ListPurpose::Report {
                format!("{close} dismiss")
            } else if picker.has_key_legend() {
                format!("{close} close")
            } else {
                format!("{close} cancel")
            });
        }
        hints
    };
    let title = format!(" {} · {} ", picker.title, hints.join(" · "));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent))
        .title(title)
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        );
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    // The line is reserved whether or not anything has been typed, so the
    // rows keep their screen row as the filter gains its first character.
    let content = if picker.accepts_filter_input() {
        frame.render_widget(
            Paragraph::new(query_line(
                &picker.filter,
                picker.query_placeholder(),
                &app.theme,
            )),
            TuiRect::new(inner.x, inner.y, inner.width, 1),
        );
        TuiRect::new(
            inner.x,
            inner.y.saturating_add(1),
            inner.width,
            inner.height.saturating_sub(1),
        )
    } else {
        inner
    };
    let legend = legend_lines(&app.list_legend(), usize::from(content.width));
    let rows = picker.display_rows().len().max(1) + usize::from(picker.column_header.is_some());
    let content = draw_legend(
        frame,
        &legend,
        legend_height(legend.len(), content.height, rows),
        content,
        &app.theme,
    );
    let show_preview = preview_layout && picker.show_preview && content.width >= 72;
    let columns = if show_preview {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
            .split(content)
    } else {
        TuiLayout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(100)])
            .split(content)
    };
    let marker = true;
    let list_area = if let Some(header) = &picker.column_header {
        frame.render_widget(
            Paragraph::new(column_header_line(
                &header.label,
                &header.detail,
                &header.trailing_detail,
                usize::from(columns[0].width),
                marker,
                &app.theme,
            )),
            TuiRect::new(columns[0].x, columns[0].y, columns[0].width, 1),
        );
        TuiRect::new(
            columns[0].x,
            columns[0].y.saturating_add(1),
            columns[0].width,
            columns[0].height.saturating_sub(1),
        )
    } else {
        columns[0]
    };
    let visible = picker.visible_indices();
    let report = picker.purpose == crate::picker::ListPurpose::Report;
    let report_offset = if report {
        picker.report_offset.min(visible.len().saturating_sub(1))
    } else {
        0
    };
    let selected = (!report).then(|| picker.selected_display_index()).flatten();
    // Match a fresh ListState's viewport: the selection enters at the bottom
    // when it is beyond the first page. Only these rows need styled text.
    let row_offset = if report {
        report_offset
    } else {
        selected
            .unwrap_or_default()
            .saturating_sub(usize::from(list_area.height).saturating_sub(1))
    };
    let displayed = picker
        .display_rows()
        .into_iter()
        .skip(row_offset)
        .take(usize::from(list_area.height))
        .collect::<Vec<_>>();
    let selected = selected.map(|selected| selected - row_offset);
    let items = if visible.is_empty() {
        vec![
            ListItem::new(if report {
                "No report entries"
            } else {
                "No matching results"
            })
            .style(Style::default().fg(app.theme.muted)),
        ]
    } else {
        displayed
            .iter()
            .enumerate()
            .map(|(position, display)| {
                let crate::picker::ListDisplayRow::Item(item) = display else {
                    let crate::picker::ListDisplayRow::Section(label) = display else {
                        unreachable!()
                    };
                    return ListItem::new((*label).to_owned())
                        .style(Style::default().fg(app.theme.accent).bold());
                };
                // A dormant row keeps its shape and its place and gives up
                // only its colours, so the list still reads as one column of
                // names rather than two kinds of row. The selected row is
                // exempt, because the reader has to be able to read what they
                // are about to act on. That exemption is spelled out here:
                // `selection_style` contributes a background and no
                // foreground, so it no longer repaints a dormant row back to
                // legibility on its own. `label_color` names the identifier
                // column of the plain layout; `text_color` is everything
                // else, which is the detail there and the whole label in the
                // preview layout.
                let (label_color, text_color) = if item.is_dimmed() && selected != Some(position) {
                    (app.theme.jump_text_muted, app.theme.jump_text_muted)
                } else {
                    (app.theme.accent, app.theme.foreground)
                };
                let detail_color = if item.is_dimmed() && selected != Some(position) {
                    app.theme.jump_text_muted
                } else {
                    app.theme.muted
                };
                let row_width = usize::from(list_area.width.saturating_sub(2));
                if preview_layout {
                    let emphasized = picker
                        .item_label_emphasis(item)
                        .into_iter()
                        .collect::<std::collections::HashSet<_>>();
                    // A dormant row gives up its tints with the rest of its
                    // colours, except where the reader is about to act on it.
                    let tinted = !item.is_dimmed() || selected == Some(position);
                    let reserved = [&item.detail, &item.trailing_detail]
                        .into_iter()
                        .filter(|text| !text.is_empty())
                        .map(|text| text.width() + 2)
                        .sum::<usize>();
                    let mut spans = join_clusters(
                        elided_label(
                            &item.label,
                            item.elide_from,
                            row_width.saturating_sub(reserved),
                        )
                        .into_iter()
                        .map(|(source, character)| {
                            let style = match source {
                                Some(index) if emphasized.contains(&index) => {
                                    Style::default().fg(app.theme.accent).bold()
                                }
                                Some(index) => {
                                    match tint_at(&item.tints, false, index).filter(|_| tinted) {
                                        Some(tint) => {
                                            Style::default().fg(tint_color(&app.theme, tint))
                                        }
                                        None => Style::default().fg(text_color),
                                    }
                                }
                                None => Style::default().fg(text_color),
                            };
                            Span::styled(character.to_string(), style)
                        }),
                    );
                    // A row's detail is the muted half of what it says, in
                    // both layouts. The snapshot renderer an attached client
                    // uses has always drawn it here; dropping it in this one
                    // made the same list read differently depending on which
                    // renderer happened to be in front of it.
                    if !item.detail.is_empty() {
                        spans.push(Span::styled(
                            format!("  {}", item.detail),
                            Style::default().fg(detail_color),
                        ));
                    }
                    let trailing = tinted_trailing(
                        &item.trailing_detail,
                        &item.tints,
                        Style::default().fg(detail_color),
                        tinted,
                        &app.theme,
                    );
                    ListItem::new(fit_row_with_trailing_spans(
                        spans, trailing, row_width, None,
                    ))
                } else {
                    let spans = vec![
                        Span::styled(
                            format!("{:<40}", short_identifier(&item.label, 39)),
                            Style::default().fg(label_color),
                        ),
                        Span::styled(item.detail.clone(), Style::default().fg(text_color)),
                    ];
                    let trailing = (!item.trailing_detail.is_empty()).then(|| {
                        Span::styled(
                            format!("  {}", item.trailing_detail),
                            Style::default().fg(text_color),
                        )
                    });
                    ListItem::new(fit_row_with_trailing(spans, trailing, row_width, None))
                }
            })
            .collect()
    };
    let list = List::new(items)
        .highlight_style(selection_style(&app.theme))
        .highlight_symbol(selection_marker(&app.theme))
        .highlight_spacing(HighlightSpacing::Always);
    let mut state = ListState::default().with_selected(selected);
    StatefulWidget::render(list, list_area, frame.buffer_mut(), &mut state);
    if show_preview {
        let preview = app.list_terminal_preview().map_or_else(
            || {
                picker.selected_preview().map_or_else(
                    || vec![Line::from("No preview")],
                    |preview| {
                        let lines = preview.split('\n').map(str::to_owned).collect::<Vec<_>>();
                        fuzzy_matched_text_lines(
                            &picker.filter,
                            &lines,
                            &picker.selected_preview_emphasis(),
                            &app.theme,
                        )
                    },
                )
            },
            |view| terminal_preview_lines(&app.theme, &view, columns[1].height.saturating_sub(1)),
        );
        if picker.purpose == crate::picker::ListPurpose::Choice {
            draw_choice_explanation(
                frame,
                &app.theme,
                columns[1],
                picker.preview_title().unwrap_or("Preview"),
                preview,
            );
        } else {
            frame.render_widget(
                Paragraph::new(preview)
                    .block(
                        Block::default()
                            .borders(Borders::LEFT)
                            .title(format!(" {} ", picker.preview_title().unwrap_or("Preview"))),
                    )
                    .style(Style::default().fg(app.theme.foreground)),
                columns[1],
            );
        }
    }
    if app.buffer_action_menu.is_some() {
        draw_buffer_actions(frame, app, editor_area);
    }
}

fn draw_buffer_actions(frame: &mut Frame<'_>, app: &TuiApp<'_>, editor_area: Rect) {
    let Some(menu) = &app.buffer_action_menu else {
        return;
    };
    let area = to_tui_rect(centered(
        editor_area,
        42,
        25,
        24,
        (menu.actions.len() as u16).saturating_add(2),
    ));
    if area.width < 3 || area.height < 3 {
        return;
    }
    let title = app.buffers.get(menu.buffer).map_or_else(
        || " Buffer actions ".to_owned(),
        |buffer| format!(" {} ", short_identifier(&buffer.display_name(), 30)),
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent))
        .title(title)
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        );
    let items = menu
        .actions
        .iter()
        .map(|action| ListItem::new(action.label()))
        .collect::<Vec<_>>();
    let list = List::new(items)
        .block(block)
        .highlight_style(selection_style(&app.theme))
        .highlight_symbol(selection_marker(&app.theme))
        .highlight_spacing(HighlightSpacing::Always);
    let mut state = ListState::default().with_selected(Some(menu.selected));
    frame.render_widget(Clear, area);
    StatefulWidget::render(list, area, frame.buffer_mut(), &mut state);
}

/// The completion popup, anchored below the caret and flipped above it when
/// there is no room.
fn draw_completion(
    frame: &mut Frame<'_>,
    app: &TuiApp<'_>,
    snapshot: &EditorSnapshot,
    editor_area: Rect,
) -> Option<TuiRect> {
    let Some(state) = &app.completion else {
        return None;
    };
    let visible = state.visible_indices();
    if visible.is_empty() {
        return None;
    }
    let rows = visible.len().min(8);
    let width = editor_area.width.clamp(16, 64);
    let area = anchored(app, snapshot, editor_area, width, rows as u16 + 2)?;
    let selected = state.selected.min(visible.len() - 1);
    let visible_rows = usize::from(area.height.saturating_sub(2));
    let row_offset = selected.saturating_sub(visible_rows.saturating_sub(1));
    let items = visible
        .iter()
        .skip(row_offset)
        .take(visible_rows)
        .filter_map(|index| state.items.get(*index))
        .map(|item| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{:<24}", short_identifier(&item.label, 23)),
                    Style::default().fg(app.theme.foreground),
                ),
                Span::styled(
                    format!("{:<14}", item.kind),
                    Style::default().fg(app.theme.accent),
                ),
                Span::styled(
                    short_identifier(&item.detail, 24),
                    Style::default().fg(app.theme.muted),
                ),
            ]))
        })
        .collect::<Vec<_>>();
    // Every source can open on its own — Word for any three-character
    // prefix, Language after `.`/`:`, Path after `/` — so only Tab accepts;
    // Enter is reserved for its usual newline everywhere. Language is named
    // explicitly since "Complete" alone reads as this editor's own word
    // index rather than the attached server's answer.
    let title = match state.source {
        CompletionSource::Language => "LSP Complete",
        CompletionSource::Path | CompletionSource::Word => "Complete",
    };
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(app.theme.accent))
                .title(format!(
                    " {title} · {} / {} · {} accept ",
                    app.keymap().ui().label(
                        crate::keymap::ui::Owner::Completion,
                        crate::keymap::ui::Action::Previous
                    ),
                    app.keymap().ui().label(
                        crate::keymap::ui::Owner::Completion,
                        crate::keymap::ui::Action::Next
                    ),
                    app.keymap().ui().label(
                        crate::keymap::ui::Owner::Completion,
                        crate::keymap::ui::Action::Accept
                    )
                )),
        )
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        )
        .highlight_style(selection_style(&app.theme));
    let mut list_state = ListState::default().with_selected(Some(selected - row_offset));
    frame.render_widget(Clear, area);
    StatefulWidget::render(list, area, frame.buffer_mut(), &mut list_state);
    Some(area)
}

fn draw_signature(
    frame: &mut Frame<'_>,
    app: &TuiApp<'_>,
    snapshot: &EditorSnapshot,
    editor_area: Rect,
) -> Option<TuiRect> {
    let Some(state) = &app.signature else {
        return None;
    };
    if app
        .completion
        .as_ref()
        .is_some_and(|completion| !completion.visible_indices().is_empty())
    {
        // Both popups anchor to the caret; the one being driven wins.
        return None;
    }
    let lines = state
        .signatures
        .iter()
        .map(|signature| {
            // The active parameter is emphasised in place rather than listed
            // separately, which is the only presentation that survives a
            // one-line popup.
            match signature.active_parameter {
                Some((start, end))
                    if start <= end
                        && (end as usize) <= signature.label.len()
                        && signature.label.is_char_boundary(start as usize)
                        && signature.label.is_char_boundary(end as usize) =>
                {
                    Line::from(vec![
                        Span::styled(
                            signature.label[..start as usize].to_owned(),
                            Style::default().fg(app.theme.foreground),
                        ),
                        Span::styled(
                            signature.label[start as usize..end as usize].to_owned(),
                            Style::default().fg(app.theme.accent).bold(),
                        ),
                        Span::styled(
                            signature.label[end as usize..].to_owned(),
                            Style::default().fg(app.theme.foreground),
                        ),
                    ])
                }
                _ => Line::from(Span::styled(
                    signature.label.clone(),
                    Style::default().fg(app.theme.foreground),
                )),
            }
        })
        .collect::<Vec<_>>();
    let height = (lines.len() as u16 + 2).min(editor_area.height);
    let width = editor_area.width.clamp(16, 80);
    let area = anchored(app, snapshot, editor_area, width, height)?;
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(app.theme.muted))
                    .title(" Signature "),
            )
            .style(Style::default().bg(app.theme.overlay_background)),
        area,
    );
    Some(area)
}

fn draw_hover(
    frame: &mut Frame<'_>,
    app: &TuiApp<'_>,
    snapshot: &EditorSnapshot,
    editor_area: Rect,
) -> Option<TuiRect> {
    let Some(state) = &app.hover else {
        return None;
    };
    let width = editor_area.width.clamp(16, 80);
    let rows = state.lines.len().min(12) as u16;
    let area = anchored(app, snapshot, editor_area, width, rows + 2)?;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent));
    let visible_rows = usize::from(block.inner(area).height);
    let lines = state
        .lines
        .iter()
        .take(visible_rows)
        .map(|line| Line::from(line.clone()))
        .collect::<Vec<_>>();
    let omitted = state.lines.len().saturating_sub(visible_rows);
    let title = if omitted > 0 {
        let accept = app.hover_accept_label();
        format!(" Documentation · {omitted} more · {accept} full view · other key dismisses ")
    } else {
        " Documentation · any key dismisses and continues ".to_owned()
    };
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines).block(block.title(title)).style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        ),
        area,
    );
    Some(area)
}

/// A popup rectangle placed under the caret, flipped above it when the space
/// below is too small, and clamped inside the editor area.
fn anchored(
    app: &TuiApp<'_>,
    snapshot: &EditorSnapshot,
    editor_area: Rect,
    width: u16,
    height: u16,
) -> Option<TuiRect> {
    let pane = snapshot.pane(app.active_pane)?;
    if editor_area.width < 4 || editor_area.height < 4 {
        return None;
    }
    let bottom = editor_area.y.saturating_add(editor_area.height);
    // Every step saturates. A caret can be off-screen for a frame after a jump
    // or a resize, and a popup is never worth a panic.
    let screen_row = pane.cursor_screen_row.unwrap_or(0);
    let caret_y = pane
        .area
        .y
        .saturating_add(1)
        .saturating_add(screen_row.min(u16::MAX as usize) as u16)
        .min(bottom.saturating_sub(1));
    let height = height.min(editor_area.height);
    let width = width.min(editor_area.width);
    let below = caret_y.saturating_add(1);
    let y = if below.saturating_add(height) <= bottom {
        below
    } else {
        caret_y.saturating_sub(height)
    }
    .clamp(editor_area.y, bottom.saturating_sub(1));
    let x = pane.area.x.saturating_add(1).clamp(
        editor_area.x,
        editor_area
            .x
            .saturating_add(editor_area.width)
            .saturating_sub(width)
            .max(editor_area.x),
    );
    Some(TuiRect::new(x, y, width, height.min(bottom - y)))
}

fn short_identifier(identifier: &str, limit: usize) -> String {
    if identifier.chars().count() <= limit {
        return identifier.to_owned();
    }
    let keep = limit.saturating_sub(1);
    format!("{}…", identifier.chars().take(keep).collect::<String>())
}

fn draw_command_palette(frame: &mut Frame<'_>, app: &TuiApp<'_>, editor_area: Rect) {
    if editor_area.width < 3 || editor_area.height < 3 {
        return;
    }
    let matches = app.matching_commands();
    let content_height = matches.len().max(1) as u16;
    let height = content_height
        .saturating_add(2)
        .min(editor_area.height)
        .min(24);
    let width = editor_area.width.min(100);
    let area = TuiRect::new(
        editor_area.x,
        editor_area.y + editor_area.height.saturating_sub(height),
        width,
        height,
    );

    let items = if matches.is_empty() {
        vec![ListItem::new("No matching commands").style(Style::default().fg(app.theme.muted))]
    } else {
        matches
            .iter()
            .map(|matched| {
                let others = matched.other_names();
                let aliases = if others.is_empty() {
                    String::new()
                } else {
                    format!("  aliases: {}", others.join(", "))
                };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!("[{:<13}] ", matched.category.label()),
                        Style::default().fg(app.theme.muted),
                    ),
                    Span::styled(
                        format!(":{:<24}", matched.usage()),
                        Style::default().fg(app.theme.command),
                    ),
                    Span::styled(
                        matched.spec.description,
                        Style::default().fg(app.theme.foreground),
                    ),
                    Span::styled(aliases, Style::default().fg(app.theme.muted)),
                ]))
            })
            .collect()
    };
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(app.theme.accent))
                .title(format!(
                    " {} · {}/{} select · {} complete ",
                    if app.command.trim_start().starts_with(':') {
                        "Plugin commands"
                    } else {
                        "Commands by category"
                    },
                    app.keymap().ui().label(
                        crate::keymap::ui::Owner::CommandPrompt,
                        crate::keymap::ui::Action::Previous
                    ),
                    app.keymap().ui().label(
                        crate::keymap::ui::Owner::CommandPrompt,
                        crate::keymap::ui::Action::Next
                    ),
                    app.keymap().ui().label(
                        crate::keymap::ui::Owner::CommandPrompt,
                        crate::keymap::ui::Action::Complete
                    ),
                )),
        )
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        )
        .highlight_style(selection_style(&app.theme))
        .highlight_symbol(selection_marker(&app.theme))
        .highlight_spacing(HighlightSpacing::Always);
    let selected = app.selected_command_row(&matches);
    let mut state = ListState::default().with_selected(selected);
    frame.render_widget(Clear, area);
    StatefulWidget::render(list, area, frame.buffer_mut(), &mut state);
}

/// Recently chosen programs offered above the "open with" prompt.
///
/// Hints only: the prompt takes whatever is typed, and an empty cache simply
/// says so rather than standing in the way of a first choice.
fn draw_program_hints(frame: &mut Frame<'_>, app: &TuiApp<'_>, editor_area: Rect) {
    if editor_area.width < 3 || editor_area.height < 3 {
        return;
    }
    let choices = app.matching_program_choices();
    let height = (choices.len().max(1) as u16)
        .saturating_add(2)
        .min(editor_area.height)
        .min(12);
    let width = editor_area.width.min(60);
    let area = TuiRect::new(
        editor_area.x,
        editor_area.y + editor_area.height.saturating_sub(height),
        width,
        height,
    );

    let items = if choices.is_empty() {
        vec![
            ListItem::new(format!(
                "No matching programs · type one and press {}",
                app.keymap().ui().compact_label(
                    crate::keymap::ui::Owner::ProgramPrompt,
                    crate::keymap::ui::Action::Accept,
                    1
                )
            ))
            .style(Style::default().fg(app.theme.muted)),
        ]
    } else {
        choices
            .iter()
            .map(|choice| {
                let suffix = match (choice.is_default, choice.system) {
                    (true, true) => "  default · system opener",
                    (true, false) => "  default",
                    (false, true) => "  system opener",
                    (false, false) => "",
                };
                ListItem::new(Line::from(vec![
                    Span::styled(
                        choice.program.clone(),
                        Style::default().fg(app.theme.foreground),
                    ),
                    Span::styled(suffix, Style::default().fg(app.theme.muted)),
                ]))
            })
            .collect()
    };
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(app.theme.accent))
                .title(format!(
                    " Open with · {} open · {}/{} select · {} actions ",
                    app.keymap().ui().compact_label(
                        crate::keymap::ui::Owner::ProgramPrompt,
                        crate::keymap::ui::Action::Accept,
                        1
                    ),
                    app.keymap().ui().compact_label(
                        crate::keymap::ui::Owner::ProgramPrompt,
                        crate::keymap::ui::Action::Previous,
                        1
                    ),
                    app.keymap().ui().compact_label(
                        crate::keymap::ui::Owner::ProgramPrompt,
                        crate::keymap::ui::Action::Next,
                        1
                    ),
                    app.keymap().ui().compact_label(
                        crate::keymap::ui::Owner::ProgramPrompt,
                        crate::keymap::ui::Action::OpenActions,
                        1
                    ),
                )),
        )
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        )
        .highlight_style(selection_style(&app.theme))
        .highlight_symbol(selection_marker(&app.theme))
        .highlight_spacing(HighlightSpacing::Always);
    let selected =
        (!choices.is_empty()).then_some(app.command_selection.min(choices.len().saturating_sub(1)));
    let mut state = ListState::default().with_selected(selected);
    frame.render_widget(Clear, area);
    StatefulWidget::render(list, area, frame.buffer_mut(), &mut state);
}

fn draw_program_actions(frame: &mut Frame<'_>, app: &TuiApp<'_>, parent: Rect) {
    let Some(menu) = &app.program_action_menu else {
        return;
    };
    let width = parent.width.saturating_sub(4).clamp(3, 44);
    let height = (menu.actions.len() as u16)
        .saturating_add(2)
        .min(parent.height)
        .max(3);
    let area = TuiRect::new(
        parent.x + parent.width.saturating_sub(width) / 2,
        parent.y + parent.height.saturating_sub(height) / 2,
        width,
        height,
    );
    let items = menu
        .actions
        .iter()
        .map(|action| ListItem::new(action.label()))
        .collect::<Vec<_>>();
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(app.theme.accent))
                .title(format!(
                    " {} · {} select · {} back ",
                    menu.choice.program,
                    app.keymap().ui().compact_label(
                        crate::keymap::ui::Owner::ProgramActions,
                        crate::keymap::ui::Action::Accept,
                        1
                    ),
                    app.keymap().ui().compact_label(
                        crate::keymap::ui::Owner::ProgramActions,
                        crate::keymap::ui::Action::Cancel,
                        2
                    )
                )),
        )
        .style(
            Style::default()
                .fg(app.theme.foreground)
                .bg(app.theme.overlay_background),
        )
        .highlight_style(selection_style(&app.theme))
        .highlight_symbol(selection_marker(&app.theme))
        .highlight_spacing(HighlightSpacing::Always);
    let selected = Some(menu.selected.min(menu.actions.len().saturating_sub(1)));
    let mut state = ListState::default().with_selected(selected);
    frame.render_widget(Clear, area);
    StatefulWidget::render(list, area, frame.buffer_mut(), &mut state);
}

fn draw_key_hints(
    frame: &mut Frame<'_>,
    app: &TuiApp<'_>,
    key_hints: &KeyHintState,
    editor_area: Rect,
) -> Option<TuiRect> {
    if editor_area.width < 3 || editor_area.height < 3 {
        return None;
    }

    if let Some(message) = key_hints.message() {
        let area = TuiRect::new(
            editor_area.x,
            editor_area.y + editor_area.height.saturating_sub(3),
            editor_area.width,
            3.min(editor_area.height),
        );
        let popup = Paragraph::new(message)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(app.theme.error))
                    .title(" Key hints "),
            )
            .style(
                Style::default()
                    .fg(app.theme.error)
                    .bg(app.theme.overlay_background),
            );
        frame.render_widget(Clear, area);
        frame.render_widget(popup, area);
        return Some(area);
    }

    let mode = app.key_hint_mode().unwrap_or(app.mode);
    let scope = app.key_binding_scope();
    let capabilities = app.command_capabilities();
    let mut rows = key_hints.rows_named(app.keymap(), mode, scope, app.current_binding_mode());
    app.present_plugin_key_hints(&mut rows);
    for row in &mut rows {
        row.apply_capabilities(&capabilities);
    }
    if rows.is_empty() {
        return None;
    }

    let widest_key = rows
        .iter()
        .map(|row| UnicodeWidthStr::width(key_hint_keys(row).as_str()))
        .max()
        .unwrap_or_default();
    let widest_description = rows
        .iter()
        .map(|row| UnicodeWidthStr::width(key_hint_description(row).as_str()))
        .max()
        .unwrap_or_default();
    let layout = key_hint_layout(
        editor_area.width,
        editor_area.height,
        rows.len(),
        widest_key,
        widest_description,
        key_hints.scroll_offset(),
    );
    key_hints.note_scroll_limit(rows.len().saturating_sub(layout.capacity));
    let visible = &rows[layout.offset..layout.offset + layout.visible_rows];
    let area = TuiRect::new(
        editor_area.x,
        editor_area.y + editor_area.height.saturating_sub(layout.height),
        editor_area.width,
        layout.height,
    );
    let range = if rows.len() > visible.len() {
        let scroll_keys = key_hints.scroll_key_label(mode, scope, app.keymap());
        format!(
            " {}-{}/{} {scroll_keys}",
            layout.offset + 1,
            layout.offset + visible.len(),
            rows.len()
        )
    } else {
        String::new()
    };
    let sequence = if key_hints.is_pending() {
        format!("{} …", key_hints.display_pending())
    } else {
        rows[0].sequence.to_string()
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(app.theme.accent))
        .title(format!(" Keys: {sequence}{range} "))
        .style(Style::default().bg(app.theme.overlay_background));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);

    let column_width = (inner.width as usize / layout.columns).max(1) as u16;
    for (index, row) in visible.iter().enumerate() {
        let column = index / layout.content_rows;
        let row_index = index % layout.content_rows;
        let x = inner.x + column as u16 * column_width;
        let width = if column + 1 == layout.columns {
            inner.right().saturating_sub(x)
        } else {
            column_width
        };
        let cell = TuiRect::new(x, inner.y + row_index as u16, width, 1);
        frame.render_widget(
            Paragraph::new(key_hint_line(row, app, layout.key_width)),
            cell,
        );
    }
    Some(area)
}

fn key_hint_line(row: &KeyHintRow, app: &TuiApp<'_>, key_width: usize) -> Line<'static> {
    let unavailable = !row.availability.is_implemented() || row.unavailable_reason.is_some();
    let description_style = Style::default()
        .fg(if unavailable {
            app.theme.muted
        } else {
            app.theme.foreground
        })
        .add_modifier(if unavailable {
            Modifier::DIM
        } else {
            Modifier::empty()
        });
    let key_style = if unavailable {
        description_style
    } else {
        Style::default().fg(app.theme.accent)
    };
    Line::from(vec![
        Span::styled(format!("{:<key_width$} ", key_hint_keys(row)), key_style),
        Span::styled(key_hint_description(row), description_style),
    ])
}

fn centered(area: Rect, width_percent: u16, height_percent: u16, min_w: u16, min_h: u16) -> Rect {
    // Widened before scaling, as `layout::split_extent` does. A terminal wide
    // enough to overflow the product is unusual but reachable, and in a debug
    // build the overflow is a panic that takes unsaved buffers with it.
    let scale = |extent: u16, percent: u16| {
        (u32::from(extent) * u32::from(percent) / 100).min(u32::from(u16::MAX)) as u16
    };
    let width = scale(area.width, width_percent).max(min_w).min(area.width);
    let height = scale(area.height, height_percent)
        .max(min_h)
        .min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

/// The cells one snapshot overlay row occupies, counted the way
/// `draw_snapshot_overlay` assembles it: the selection gutter every row of a
/// marker-using list pays for, the label, and the two-column separator that
/// precedes a non-empty detail.
fn snapshot_row_width(kind: OverlayKind, row: &crate::snapshot::OverlayRow) -> u16 {
    let gutter = if uses_selection_marker(kind) {
        UnicodeWidthStr::width(SELECTION_GUTTER)
    } else {
        0
    };
    let detail = if row.detail.is_empty() {
        0
    } else {
        2 + UnicodeWidthStr::width(row.detail.as_str())
    };
    let trailing = if row.trailing_detail.is_empty() {
        0
    } else {
        2 + UnicodeWidthStr::width(row.trailing_detail.as_str())
    };
    let total = gutter + UnicodeWidthStr::width(row.label.as_str()) + detail + trailing;
    total.min(usize::from(u16::MAX)) as u16
}

/// The action menu's geometry, sized to the rows it actually holds.
///
/// Its rows are columns, and a truncated row has stopped being columns: the
/// sentence in the last one is what gets cut, and on the destructive actions
/// that sentence carries the confirmation clause. So the menu takes the width
/// its widest row needs — never narrower than the shared list geometry, so a
/// two-row menu of short labels still reads as a window rather than a sliver,
/// and never wider than the editor area it is centred in.
fn action_menu_area(editor_area: Rect, overlay: &OverlaySnapshot) -> Rect {
    let base = centered(editor_area, 80, 75, 28, 7);
    let content = overlay
        .rows
        .iter()
        .map(|row| snapshot_row_width(overlay.kind, row))
        .max()
        .unwrap_or_default();
    let width = base
        .width
        .max(content.saturating_add(2))
        .min(editor_area.width);
    Rect {
        x: editor_area.x + editor_area.width.saturating_sub(width) / 2,
        width,
        ..base
    }
}

fn overlay_action_hints(overlay: &OverlaySnapshot) -> String {
    overlay
        .actions
        .iter()
        .map(|action| format!("{} {}", action.key_hint, action.label))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Confirmation windows carry a few sentences rather than a navigable list,
/// so size them from that content instead of using the generic list popup's
/// percentage-based geometry.
fn confirmation_overlay_area(area: Rect, overlay: &OverlaySnapshot) -> Rect {
    const MIN_WIDTH: u16 = 28;
    const MAX_WIDTH: u16 = 88;

    let action_hints = overlay_action_hints(overlay);
    let title_width = overlay.title.width()
        + if action_hints.is_empty() {
            4
        } else {
            action_hints.width() + 7
        };
    let message_width = overlay
        .message
        .as_deref()
        .unwrap_or_default()
        .split('\n')
        .map(UnicodeWidthStr::width)
        .max()
        .unwrap_or_default()
        + 2;
    // A review lists its contents as rows, each behind the selection gutter.
    let row_width = overlay
        .rows
        .iter()
        .map(|row| {
            SELECTION_GUTTER.width()
                + row.label.width()
                + if row.detail.is_empty() {
                    0
                } else {
                    row.detail.width() + 2
                }
        })
        .max()
        .map_or(0, |width| width + 2);
    let message_width = message_width.max(row_width);
    let minimum = MIN_WIDTH.min(area.width);
    let maximum = MAX_WIDTH.min(area.width);
    let width = u16::try_from(title_width.max(message_width))
        .unwrap_or(u16::MAX)
        .clamp(minimum, maximum);
    let inner_width = width.saturating_sub(2).max(1);
    let message_rows = overlay
        .message
        .as_deref()
        .map_or(usize::from(overlay.rows.is_empty()), |message| {
            wrapped_text_rows(message, inner_width)
        });
    let input_rows = usize::from(
        overlay.kind == OverlayKind::Confirmation
            && overlay.input == crate::snapshot::OverlayInput::Text,
    );
    let height = u16::try_from(
        message_rows
            .saturating_add(overlay.rows.len())
            .saturating_add(input_rows)
            .saturating_add(2),
    )
    .unwrap_or(u16::MAX)
    .clamp(3.min(area.height), area.height);

    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn wrapped_text_rows(text: &str, width: u16) -> usize {
    let width = usize::from(width.max(1));
    text.split('\n')
        .map(|line| {
            let mut rows = 1usize;
            let mut used = 0usize;
            for word in line.split_whitespace() {
                let word_width = word.width();
                let separator = usize::from(used > 0);
                if separator + word_width <= width.saturating_sub(used) {
                    used += separator + word_width;
                    continue;
                }
                if used > 0 {
                    rows += 1;
                }
                rows += word_width.saturating_sub(1) / width;
                used = word_width.saturating_sub(1) % width + 1;
            }
            rows
        })
        .sum()
}

/// Keep the insertion point visible without splitting Unicode characters.
fn prompt_query_window(query: &str, cursor: usize, width: u16) -> (String, usize) {
    let mut cells: usize = crate::grapheme::cells(query.chars().take(cursor))
        .map(|(_, cells)| cells)
        .sum();
    let mut start = 0;
    let mut characters = 0;
    for (byte, cluster) in query.grapheme_indices(true) {
        if characters >= cursor || cells < usize::from(width.max(1)) {
            break;
        }
        cells = cells.saturating_sub(crate::grapheme::width(cluster));
        characters += cluster.chars().count();
        start = byte + cluster.len();
    }
    (query[start..].to_owned(), cells)
}

/// Application input stays near its task and takes only the rows it needs.
fn plugin_input_area(editor: &EditorSnapshot, overlay: &OverlaySnapshot) -> Rect {
    let area = editor
        .panes
        .iter()
        .find(|pane| pane.active && pane.area.width >= 40 && pane.area.height >= 5)
        .map_or(editor.geometry.editor, |pane| pane.area);
    let width = area.width.min(80);
    let query = usize::from(overlay.input != crate::snapshot::OverlayInput::None);
    let message = overlay.message.as_ref().map_or(0, |message| {
        wrapped_text_rows(message, width.saturating_sub(2))
    });
    let height = (2 + query + overlay.rows.len().min(12) + message)
        .max(3)
        .min(usize::from(area.height)) as u16;
    fixed_centered(area, width, height)
}

fn setting_popup_area(area: Rect) -> Rect {
    fixed_centered(area, 60, 9)
}

/// A setting's choice list, which unlike the typed prompt beside it shows
/// rows: tall enough to read most of the theme list without scrolling, and
/// wide enough that the title still names every key the list answers to.
fn setting_choice_popup_area(area: Rect) -> Rect {
    fixed_centered(area, 70, 14)
}

fn fixed_centered(area: Rect, width: u16, height: u16) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn to_tui_rect(rect: Rect) -> TuiRect {
    TuiRect::new(rect.x, rect.y, rect.width, rect.height)
}

fn from_tui_rect(rect: TuiRect) -> Rect {
    Rect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

#[cfg(test)]
#[path = "ui/merge_review_tests.rs"]
mod merge_review_tests;

#[cfg(test)]
mod tests {
    #[path = "content_preview.rs"]
    mod content_preview;
    mod focus;

    use ratatui::{Terminal, backend::TestBackend};

    use super::*;
    use crate::{
        buffer::Position, config::Config, jump_labels::LabelPart, key_hints::KeyHintState,
        selection::Selection, snapshot::LongRunningActionSnapshot, text::Transaction,
    };

    #[cfg(unix)]
    #[test]
    fn a_session_host_wait_names_its_destination_at_any_size() {
        for (width, height) in [(0, 0), (1, 1), (3, 2), (40, 12)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| render_session_host_wait(frame, "/work/\u{1b}[31mone"))
                .unwrap();
            if width < 40 {
                continue;
            }
            let screen: String = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(
                screen.contains("Waiting for the session host of"),
                "{screen}"
            );
            assert!(screen.contains("/work/\u{fffd}[31mone"), "{screen}");
            assert!(
                screen.contains("Press Esc or Ctrl-C to stop waiting."),
                "{screen}"
            );
        }
    }

    #[test]
    fn directory_tree_legend_is_dimmed_below_a_separator() {
        let source = Config::default().resolve_theme("mocha").unwrap();
        let theme = TuiTheme::new(&source);
        let tree = DirectoryTreeSnapshot {
            jump_active: false,
            area: Rect {
                x: 0,
                y: 0,
                width: 33,
                height: 12,
            },
            focused: true,
            title: "[dir tree]".into(),
            total_rows: 0,
            selected: None,
            rows: Vec::new(),
            legend: vec!["n: new, d: delete".into(), "Tab: legend".into()],
        };
        let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
        terminal
            .draw(|frame| draw_directory_tree(frame, &theme, &tree))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(1, 8)].symbol(), "─");
        assert_eq!(buffer[(1, 9)].symbol(), "n");
        assert_eq!(buffer[(1, 10)].symbol(), "T");
        assert!(buffer[(1, 9)].modifier.contains(Modifier::DIM));
        assert_eq!(buffer[(1, 9)].fg, theme.muted);
    }

    #[test]
    fn floating_pane_occludes_directory_tree_cursor() {
        let mut app = App::new(Config::default(), None).unwrap();
        let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, 20, 6)));
        let mut panes = app.snapshot(&prepared).panes;
        let tree = DirectoryTreeSnapshot {
            jump_active: false,
            area: Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 6,
            },
            focused: true,
            title: "tree".into(),
            total_rows: 1,
            selected: Some(0),
            legend: Vec::new(),
            rows: vec![crate::snapshot::DirectoryTreeRowSnapshot {
                jump_label: [None, None],
                path: Some("/project/file".into()),
                label: "file".into(),
                status: None,
                size: Default::default(),
                unsaved: false,
                depth: 0,
                kind: crate::fs_plan::EntryKind::File,
                expanded: false,
                loading: false,
                error: None,
                selected: true,
            }],
        };
        let mut terminal = Terminal::new(TestBackend::new(20, 6)).unwrap();
        terminal
            .draw(|frame| {
                frame.set_cursor_position((19, 5));
                place_directory_tree_cursor(frame, &tree, &panes);
            })
            .unwrap();
        assert_eq!(
            terminal.get_cursor_position().unwrap(),
            ScreenPosition::new(19, 5)
        );
        panes.clear();
        terminal
            .draw(|frame| place_directory_tree_cursor(frame, &tree, &panes))
            .unwrap();
        assert_eq!(
            terminal.get_cursor_position().unwrap(),
            ScreenPosition::new(1, 1)
        );
    }

    #[test]
    fn directory_tree_jump_labels_paint_markers_and_dim_names() {
        use crate::snapshot::DirectoryTreeRowSnapshot;
        let source = Config::default().resolve_theme("mocha").unwrap();
        let theme = TuiTheme::new(&source);
        let mut tree = DirectoryTreeSnapshot {
            jump_active: true,
            area: Rect {
                x: 0,
                y: 0,
                width: 20,
                height: 6,
            },
            focused: true,
            title: "[dir tree]".into(),
            total_rows: 1,
            selected: Some(0),
            legend: Vec::new(),
            rows: vec![DirectoryTreeRowSnapshot {
                jump_label: [
                    Some(('a', LabelPart::Prefix)),
                    Some(('s', LabelPart::Suffix)),
                ],
                path: Some(std::path::PathBuf::from("/project/目录")),
                label: "目录".into(),
                status: None,
                size: Default::default(),
                unsaved: false,
                depth: 1,
                kind: crate::fs_plan::EntryKind::Directory,
                expanded: false,
                loading: false,
                error: None,
                selected: true,
            }],
        };
        let mut terminal = Terminal::new(TestBackend::new(20, 6)).unwrap();
        terminal
            .draw(|frame| draw_directory_tree(frame, &theme, &tree))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(3, 1)].symbol(), "a");
        assert_eq!(buffer[(3, 1)].fg, theme.jump_label_primary);
        assert_eq!(buffer[(4, 1)].symbol(), "s");
        assert_eq!(buffer[(4, 1)].fg, theme.jump_label_secondary);
        assert_eq!(buffer[(5, 1)].symbol(), "目");
        assert_eq!(buffer[(5, 1)].fg, theme.jump_text_muted);
        tree.rows[0].jump_label = [Some(('s', LabelPart::Immediate)), None];
        terminal
            .draw(|frame| draw_directory_tree(frame, &theme, &tree))
            .unwrap();
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(3, 1)].symbol(), "s");
        assert_eq!(buffer[(3, 1)].fg, theme.jump_label_immediate);
        assert_eq!(buffer[(4, 1)].symbol(), " ");
    }

    #[test]
    fn resolved_theme_roles_reach_the_frontend_adapter() {
        let source = Config::default().resolve_theme("mocha").unwrap();
        let theme = TuiTheme::new(&source);

        macro_rules! assert_role {
            ($field:ident) => {
                assert_eq!(
                    theme.$field,
                    to_tui_color(source.$field),
                    stringify!($field)
                );
            };
        }
        assert_role!(background);
        assert_role!(foreground);
        assert_role!(muted);
        assert_role!(whitespace);
        assert_role!(jump_text_muted);
        assert_role!(accent);
        assert_role!(command);
        assert_role!(cursor_normal);
        assert_role!(cursor_insert);
        assert_role!(cursor_replace);
        assert_role!(cursor_select);
        assert_role!(cursor_command);
        assert_role!(cursor_secondary);
        assert_role!(directory);
        assert_role!(selection);
        assert_role!(selection_primary);
        assert_role!(fuzzy_match_secondary);
        assert_role!(fuzzy_match_primary);
        assert_role!(error);
        assert_role!(warning);
        assert_role!(info);
        assert_role!(jump_label_immediate);
        assert_role!(jump_label_primary);
        assert_role!(jump_label_secondary);
        assert_role!(change_added);
        assert_role!(change_modified);
        assert_role!(change_removed);
        assert_eq!(theme.diff_added, source.diff_added.map(to_tui_color));
        assert_eq!(theme.diff_removed, source.diff_removed.map(to_tui_color));
        assert_eq!(theme.diff_changed, source.diff_changed.map(to_tui_color));
        assert_eq!(
            theme.syntax,
            source
                .syntax
                .iter()
                .map(|color| color.map(to_tui_color))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            theme.inactive_background,
            to_tui_color(source.inactive_background())
        );
        assert_eq!(
            theme.overlay_background,
            to_tui_color(source.overlay_background())
        );
    }

    #[test]
    fn rotating_a_multiselection_moves_the_mode_colored_caret() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "x\ny"));
        let hints = KeyHintState::default();
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();

        for mode in [Mode::Normal, Mode::Insert, Mode::Select] {
            app.mode = mode;
            for primary in [0, 1] {
                app.panes.get_mut(&0).unwrap().selection = Selection::new(
                    vec![
                        crate::selection::Range::point(0),
                        crate::selection::Range::point(2),
                    ],
                    primary,
                );
                terminal
                    .draw(|frame| render_test_frame(frame, &mut app, &hints))
                    .unwrap();
                for (index, symbol) in ["x", "y"].into_iter().enumerate() {
                    let cell = terminal
                        .backend()
                        .buffer()
                        .content
                        .iter()
                        .find(|cell| cell.symbol() == symbol)
                        .unwrap();
                    let expected = if index != primary {
                        app.theme.cursor_secondary
                    } else {
                        match mode {
                            Mode::Normal => app.theme.cursor_normal,
                            Mode::Insert => app.theme.cursor_insert,
                            Mode::Select => app.theme.cursor_select,
                            _ => unreachable!(),
                        }
                    };
                    assert_eq!(
                        cell.style().bg,
                        Some(to_tui_color(expected)),
                        "{mode:?} {symbol}"
                    );
                }
            }
        }
    }

    #[test]
    fn bundled_palette_secondary_carets_survive_terminal_color_depths() {
        let config = Config::default();
        for name in config.theme_names() {
            let theme = config.resolve_theme(name).unwrap();
            for depth in [
                TerminalColorDepth::TrueColor,
                TerminalColorDepth::Indexed,
                TerminalColorDepth::Basic,
            ] {
                let tui = TuiTheme::with_color_depth(&theme, depth);
                for primary in [
                    tui.cursor_normal,
                    tui.cursor_insert,
                    tui.cursor_select,
                    tui.cursor_replace,
                ] {
                    assert!(
                        !same_terminal_color(tui.cursor_secondary, primary),
                        "{name} {depth:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn custom_theme_secondary_caret_avoids_equivalent_ansi_and_rgb_colors() {
        for normal in ["'#000000'", "black"] {
            let yaml = format!(
                "themes:\n  custom:\n    background: '#ffffff'\n    foreground: '#000000'\n    cursor_normal: {normal}\n    cursor_secondary: '#000000'\n"
            );
            let config: Config = serde_yaml::from_str(&yaml).unwrap();
            let theme = config.resolve_theme("custom").unwrap();
            for depth in [
                TerminalColorDepth::TrueColor,
                TerminalColorDepth::Indexed,
                TerminalColorDepth::Basic,
            ] {
                let tui = TuiTheme::with_color_depth(&theme, depth);
                assert!(
                    !same_terminal_color(tui.cursor_secondary, tui.cursor_normal),
                    "{normal} {depth:?}"
                );
                assert!(
                    !same_terminal_color(tui.cursor_secondary, tui.background),
                    "{normal} {depth:?}"
                );
            }
        }
    }

    #[test]
    fn long_running_action_right_aligns_its_name_beside_the_rotating_bar() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        // Command mode's caret is asserted through the style rather than a
        // frame: an open palette floats over the row the caret is on.
        assert_eq!(
            text_run_style(
                &theme,
                Mode::Command,
                TextRole::Caret,
                None,
                None,
                false,
                false,
                None,
                None,
                None,
            )
            .bg,
            Some(to_tui_color(app.theme.cursor_command))
        );
        let render_at = |elapsed_millis| {
            let mut terminal = Terminal::new(TestBackend::new(120, 1)).unwrap();
            terminal
                .draw(|frame| {
                    draw_long_running_action(
                        frame,
                        &theme,
                        &LongRunningActionSnapshot {
                            label: "Indexing workspace".to_owned(),
                            detail: "/project".to_owned(),
                            elapsed_millis,
                            cancel_hint: Some(":stop-index".to_owned()),
                        },
                        NotificationCounts::default(),
                        frame.area(),
                    );
                })
                .unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        let frames = [0, 80, 160, 240, 320].map(render_at);
        let start = &frames[0];
        assert!(start.contains("Indexing workspace · /project · 0s · :stop-index"));
        for (line, spinner) in frames.iter().zip(['-', '\\', '|', '/', '-']) {
            assert_eq!(line.chars().last(), Some(spinner), "{line:?}");
            assert!(
                line.ends_with(&format!(":stop-index {spinner}")),
                "the action text sits beside its spinner: {line:?}"
            );
            assert!(!line.contains('─'), "{line:?}");
            assert!(!line.contains('━'), "{line:?}");
        }

        assert_eq!(clip_with_ellipsis("e\u{301}xy", 2), "e\u{301}…");
        assert_eq!(clip_with_ellipsis("👩‍💻xy", 3), "👩‍💻…");

        let mut narrow = Terminal::new(TestBackend::new(20, 1)).unwrap();
        narrow
            .draw(|frame| {
                draw_long_running_action(
                    frame,
                    &theme,
                    &LongRunningActionSnapshot {
                        label: "Indéxing 👩‍💻".to_owned(),
                        detail: "/界".to_owned(),
                        elapsed_millis: 320,
                        cancel_hint: None,
                    },
                    NotificationCounts::default(),
                    frame.area(),
                );
            })
            .unwrap();
        assert!(
            narrow
                .backend()
                .buffer()
                .content
                .iter()
                .last()
                .is_some_and(|cell| cell.symbol() == "-")
        );
    }

    fn status_with_notifications(counts: NotificationCounts) -> StatusSnapshot {
        StatusSnapshot {
            mode_display_name: "NOR".into(),
            workspace_number: None,
            mode: Mode::Normal,
            workspace_directory: "/a/very/long/workspace/directory".to_owned(),
            working_directory: None,
            dirty: true,
            external_file_status: crate::buffer::ExternalFileStatus::Synchronized,
            read_only: false,
            cursor: Position::new(41, 7),
            soft_wrap: false,
            line_count: 100,
            selection_count: 1,
            lsp_summary: Some("rust-analyzer 0E 1W".to_owned()),
            git_summary: Some("main ~3".to_owned()),
            long_running_action: None,
            notification_counts: counts,
            interaction_line: String::new(),
            interaction_line_error: false,
            prompt_cursor_column: None,
        }
    }

    fn rendered_status_line(status: &StatusSnapshot, width: u16) -> String {
        rendered_status_line_for(status, SessionMode::Standalone, width)
    }

    fn rendered_status_line_for(
        status: &StatusSnapshot,
        session: SessionMode,
        width: u16,
    ) -> String {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
        terminal
            .draw(|frame| draw_normal_status(frame, &theme, status, session, frame.area()))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    /// Renders `draw_status`'s interaction line row (not the status row above
    /// it) at `width` columns, trimmed of the blank cells Ratatui pads a
    /// short line with.
    fn rendered_interaction_line(status: &StatusSnapshot, width: u16) -> String {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let mut terminal = Terminal::new(TestBackend::new(width, 2)).unwrap();
        terminal
            .draw(|frame| {
                let status_area = TuiRect::new(0, 0, width, 1);
                let interaction_area = TuiRect::new(0, 1, width, 1);
                draw_status(
                    frame,
                    &theme,
                    status,
                    SessionMode::Standalone,
                    status_area,
                    interaction_area,
                );
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..width)
            .map(|x| buffer[(x, 1)].symbol())
            .collect::<String>()
            .trim_end()
            .to_owned()
    }

    #[test]
    fn normal_status_names_the_workspace_and_keeps_the_other_status_fields() {
        let mut status = status_with_notifications(NotificationCounts {
            errors: 1,
            warnings: 2,
            infos: 0,
        });
        status.workspace_directory = "/project/runyte".to_owned();
        status.selection_count = 3;

        let line = rendered_status_line(&status, 120);

        assert!(
            line.starts_with(" NOR │ ide │ Workspace: /project/runyte [+]"),
            "{line:?}"
        );
        assert!(line.contains("42:8 · 41% │ 3 sel"), "{line:?}");
        assert!(line.contains("│ main ~3"), "{line:?}");
        assert!(line.contains("│ rust-analyzer 0E 1W"), "{line:?}");
        assert!(line.ends_with("│ E1 W2 "), "{line:?}");
    }

    #[test]
    fn status_shows_a_working_directory_beside_the_workspace_it_differs_from() {
        let mut status = status_with_notifications(NotificationCounts::default());
        status.workspace_directory = "/project/runyte".to_owned();
        status.working_directory = Some("packages/api".to_owned());

        let line = rendered_status_line(&status, 120);

        assert!(
            line.contains("Workspace: /project/runyte (cd: packages/api) [+]"),
            "{line:?}"
        );
    }

    #[test]
    fn only_the_status_mode_label_follows_the_caret_color() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        for mode in [
            Mode::Normal,
            Mode::Insert,
            Mode::Replace,
            Mode::Select,
            Mode::Command,
        ] {
            let mut status = status_with_notifications(NotificationCounts::default());
            status.mode = mode;
            status.mode_display_name = mode.label().into();
            let mut terminal = Terminal::new(TestBackend::new(120, 1)).unwrap();
            terminal
                .draw(|frame| {
                    draw_normal_status(
                        frame,
                        &theme,
                        &status,
                        SessionMode::Standalone,
                        frame.area(),
                    )
                })
                .unwrap();

            let expected = theme.cursor(mode);
            let cells = &terminal.backend().buffer().content;
            assert!(cells[..5].iter().all(|cell| cell.bg == expected));
            assert!(
                cells[5..].iter().all(|cell| cell.bg == theme.background),
                "{} changed the background beyond its mode label",
                mode.label()
            );
        }
    }

    #[test]
    fn the_status_row_leaves_session_shortcuts_to_the_manager() {
        let mut status = status_with_notifications(NotificationCounts::default());
        status.workspace_directory = "/project/runyte".to_owned();
        status.dirty = false;

        status.workspace_number = Some(1);
        let numbered = rendered_status_line_for(&status, SessionMode::Persistent, 120);
        assert!(
            numbered.starts_with(" NOR │ mux │ Workspace: /project/runyte "),
            "{numbered:?}"
        );
        assert!(!numbered.contains("[S1]"), "{numbered:?}");
    }

    /// The two render paths draw the same snapshot, so the mode has to come
    /// from the frontend rather than from the frame: a host's own frame is
    /// standalone in its process and persistent in the one displaying it.
    #[test]
    fn the_status_row_names_the_workspace_mode_before_the_workspace() {
        let mut status = status_with_notifications(NotificationCounts::default());
        status.workspace_directory = "/project/runyte".to_owned();
        status.dirty = false;

        let standalone = rendered_status_line_for(&status, SessionMode::Standalone, 120);
        let persistent = rendered_status_line_for(&status, SessionMode::Persistent, 120);
        let plain = rendered_status_line_for(&status, SessionMode::Editor, 120);

        assert!(
            standalone.starts_with(" NOR │ ide │ Workspace: /project/runyte "),
            "{standalone:?}"
        );
        assert!(
            persistent.starts_with(" NOR │ mux │ Workspace: /project/runyte "),
            "{persistent:?}"
        );
        // Without a workspace the path is only where the session works.
        assert!(
            plain.starts_with(" NOR │ editor │ Directory: /project/runyte "),
            "{plain:?}"
        );
    }

    #[test]
    fn interaction_line_echo_is_clipped_to_the_frames_width() {
        // The fixed shape ("p (Paste after the selection · failed: ") is 39
        // cells; at width 60 the trailing "x" message is cut to 18 of them
        // plus a marker, an exact, easy-to-check boundary.
        let mut status = status_with_notifications(NotificationCounts::default());
        status.interaction_line = format!(
            "p (Paste after the selection · failed: {})",
            "x".repeat(100)
        );

        let narrow = rendered_interaction_line(&status, 60);
        assert_eq!(
            narrow,
            format!(
                "p (Paste after the selection · failed: {}...",
                "x".repeat(18)
            )
        );

        let wide = rendered_interaction_line(&status, 200);
        assert_eq!(wide, status.interaction_line, "{wide:?}");
        assert!(!wide.ends_with("..."), "{wide:?}");
    }

    #[test]
    fn interaction_line_echo_keeps_only_its_first_line_when_clipped() {
        let mut status = status_with_notifications(NotificationCounts::default());
        status.interaction_line =
            "p (Paste after the selection · failed: first line\nsecond line)".to_owned();

        let line = rendered_interaction_line(&status, 120);
        assert_eq!(
            line, "p (Paste after the selection · failed: first line...)",
            "{line:?}"
        );
    }

    #[test]
    fn an_active_prompt_is_never_clipped_with_a_marker() {
        // The prompt's cursor column is computed against the untruncated
        // string, so the rendered text must stay untruncated too, even past
        // the frame's width, rather than gain a `...` the cursor math does
        // not account for.
        let mut status = status_with_notifications(NotificationCounts::default());
        status.interaction_line = format!("search: {}", "x".repeat(80));
        status.prompt_cursor_column = Some(8);

        let line = rendered_interaction_line(&status, 40);
        assert!(!line.ends_with("..."), "{line:?}");
        assert!(line.starts_with("search: xxxx"), "{line:?}");
    }

    #[test]
    fn narrow_status_trims_the_start_of_a_long_unicode_workspace_path() {
        let mut status = status_with_notifications(NotificationCounts::default());
        status.workspace_directory = "/discarded/prefix/母/e\u{301}/workspace".to_owned();
        status.dirty = false;
        status.git_summary = None;
        status.lsp_summary = None;

        // Wide enough to leave the path the same budget it had before the
        // session role joined the prefix, so this still clips where a wide
        // character would be split rather than somewhere easier.
        let line = rendered_status_line(&status, 55);

        assert!(
            line.starts_with(" NOR │ ide │ Workspace: .../母 "),
            "{line:?}"
        );
        assert!(line.ends_with(" 42:8 · 41% "), "{line:?}");
        assert!(!line.contains("discarded"), "{line:?}");
        assert_eq!(
            clip_path_start("/discarded/母/e\u{301}/workspace", 18),
            ".../母/e\u{301}/workspace"
        );
        assert_eq!(clip_path_start("/workspace", 3), "...");
        assert_eq!(clip_path_start("/workspace", 2), "");
    }

    #[test]
    fn pane_title_leaves_a_short_path_untouched() {
        let title = pane_title_text("[file] /tmp/x.rs", false, false, false, None, 40);
        assert_eq!(title, " [file] /tmp/x.rs ");
    }

    #[test]
    fn pane_title_orders_independent_buffer_markers() {
        let title = pane_title_text(
            "[file] /tmp/x.rs",
            true,
            true,
            true,
            Some(MaximizedView::Zen),
            80,
        );
        assert_eq!(title, " [file] /tmp/x.rs [+] [STALE] [RO] [zen] ");
    }

    #[test]
    fn pane_title_trims_a_long_path_from_the_start_keeping_markers() {
        let name = "[file] /home/user/code/runyte/src/very/deeply/nested/module.rs";
        let title = pane_title_text(name, true, false, true, None, 40);

        assert!(title.starts_with(" ..."), "{title:?}");
        assert!(title.ends_with("module.rs [+] [RO] "), "{title:?}");
        // The title text occupies the pane's top border line inside its two
        // corner cells, so it fills the pane width minus those two borders.
        assert_eq!(UnicodeWidthStr::width(title.as_str()), 40 - 2);
    }

    #[test]
    fn pane_title_degrades_gracefully_when_too_narrow_for_an_ellipsis() {
        let title = pane_title_text("[file] /a/b/c.rs", false, false, false, None, 2);
        assert_eq!(title, "  ");
    }

    #[test]
    fn pane_title_names_the_maximized_view_only_while_one_is_active() {
        assert_eq!(
            pane_title_text(
                "[file] /tmp/x.rs",
                false,
                false,
                false,
                Some(MaximizedView::Zen),
                40
            ),
            " [file] /tmp/x.rs [zen] "
        );
        assert_eq!(
            pane_title_text(
                "[file] /tmp/x.rs",
                false,
                false,
                false,
                Some(MaximizedView::Fullscreen),
                40
            ),
            " [file] /tmp/x.rs [fullscreen] "
        );
        for (view, title) in [
            (MaximizedView::ZenLeft, " [file] /tmp/x.rs [zen-left] "),
            (MaximizedView::ZenRight, " [file] /tmp/x.rs [zen-right] "),
        ] {
            assert_eq!(
                pane_title_text("[file] /tmp/x.rs", false, false, false, Some(view), 40),
                title
            );
        }
        assert_eq!(
            pane_title_text("[file] /tmp/x.rs", false, false, false, None, 40),
            " [file] /tmp/x.rs "
        );
    }

    #[test]
    fn pane_title_keeps_the_maximized_tag_when_the_path_is_trimmed() {
        let name = "[file] /home/user/code/runyte/src/very/deeply/nested/module.rs";
        let title = pane_title_text(name, true, false, true, Some(MaximizedView::Zen), 40);

        assert!(title.starts_with(" ..."), "{title:?}");
        assert!(title.ends_with("module.rs [+] [RO] [zen] "), "{title:?}");
        assert_eq!(UnicodeWidthStr::width(title.as_str()), 40 - 2);
    }

    #[test]
    fn rendered_status_tracks_the_directory_selected_by_cd() {
        // The fixture owns the workspace as well as the directories, so the
        // label does not depend on where the checkout is.
        let fixture = crate::test_support::OwnedTempDir::new().unwrap();
        let workspace = fixture.path().join("workspace");
        let before = fixture.path().join("before");
        let after = fixture.path().join("café");
        for directory in [&workspace, &before, &after] {
            std::fs::create_dir(directory).unwrap();
        }
        let mut app = App::new_in_project(Config::default(), None, &workspace).unwrap();
        app.working_directory = before;

        app.handle_key(crate::input::KeyStroke::char(':')).unwrap();
        for character in "cd ../café".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }
        app.handle_key(crate::input::KeyStroke::plain(crate::input::KeyCode::Enter))
            .unwrap();

        let geometry = frame_geometry(TuiRect::new(0, 0, 160, 8));
        let prepared = app.prepare_view(geometry);
        let snapshot = app.snapshot(&prepared);
        let after = crate::project_root::ordinary_spelling(&after);
        let after = after.to_string_lossy();
        assert_eq!(snapshot.status.working_directory.as_deref(), Some(&*after));
        assert_eq!(
            snapshot.status.workspace_directory,
            crate::project_root::ordinary_spelling(&app.project_root).to_string_lossy()
        );
        // Both paths are below the system temporary directory, which can be
        // long. A row too narrow for the label abbreviates it, so leave room
        // for all of it and the rest of the row.
        let label = format!(
            "Workspace: {} (cd: {after})",
            snapshot.status.workspace_directory
        );
        let width = u16::try_from(UnicodeWidthStr::width(label.as_str()) + 80).unwrap();
        let screen = rendered(&mut app, width, 8);
        assert!(screen.contains(&label), "{screen:?}");
    }

    #[test]
    fn editor_mode_names_itself_in_the_rendered_status_row() {
        let mut app = App::new(Config::default(), None).unwrap();
        let workspace = rendered(&mut app, 160, 8);
        assert!(workspace.contains("│ ide │ Workspace: "), "{workspace:?}");

        app.enter_editor_mode();
        let plain = rendered(&mut app, 160, 8);
        assert!(plain.contains("│ editor │ Directory: "), "{plain:?}");
        assert!(!plain.contains(" ide "), "{plain:?}");
    }

    #[test]
    fn compact_notification_indicator_is_right_anchored_at_narrow_widths() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let status = status_with_notifications(NotificationCounts {
            errors: 1,
            warnings: 2,
            infos: 1,
        });
        let mut terminal = Terminal::new(TestBackend::new(20, 1)).unwrap();
        terminal
            .draw(|frame| {
                draw_normal_status(
                    frame,
                    &theme,
                    &status,
                    SessionMode::Standalone,
                    frame.area(),
                )
            })
            .unwrap();

        let cells = &terminal.backend().buffer().content;
        let line = cells.iter().map(|cell| cell.symbol()).collect::<String>();
        assert!(line.ends_with(" │ E4 "), "{line:?}");
        let error_cell = cells
            .iter()
            .find(|cell| cell.symbol() == "E")
            .expect("compact error indicator");
        assert_eq!(error_cell.fg, theme.error);
    }

    #[test]
    fn long_running_action_keeps_unread_notifications_visible() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let mut terminal = Terminal::new(TestBackend::new(48, 1)).unwrap();
        terminal
            .draw(|frame| {
                draw_long_running_action(
                    frame,
                    &theme,
                    &LongRunningActionSnapshot {
                        label: "Pushing".to_owned(),
                        detail: "main".to_owned(),
                        elapsed_millis: 2_000,
                        cancel_hint: Some(":git-cancel".to_owned()),
                    },
                    NotificationCounts {
                        errors: 0,
                        warnings: 2,
                        infos: 0,
                    },
                    frame.area(),
                );
            })
            .unwrap();

        let cells = &terminal.backend().buffer().content;
        let line = cells.iter().map(|cell| cell.symbol()).collect::<String>();
        assert!(line.ends_with("\\ │ W2 "), "{line:?}");
        assert!(line.ends_with(" │ W2 "), "{line:?}");
        let warning_cell = cells
            .iter()
            .find(|cell| cell.symbol() == "W")
            .expect("warning indicator");
        assert_eq!(warning_cell.fg, theme.warning);
    }

    fn render_test_frame(frame: &mut Frame<'_>, app: &mut App, hints: &KeyHintState) {
        let prepared = app.prepare_view(frame_geometry(frame.area()));
        let snapshot = app.snapshot(&prepared);
        render_exact_colors_for_test(frame, app, &snapshot, hints);
    }

    /// Every percentage the popups actually use, across widths that straddle
    /// the point where the old `u16` product overflowed (713 cells at 92%,
    /// 729 at 90%).
    #[test]
    fn centered_popups_scale_on_terminals_too_wide_for_a_u16_product() {
        for extent in [1, 80, 712, 713, 728, 729, 2000, u16::MAX] {
            for percent in [80, 85, 86, 88, 90, 92] {
                let area = Rect {
                    x: 0,
                    y: 0,
                    width: extent,
                    height: extent,
                };
                let rect = centered(area, percent, percent, 1, 1);

                assert!(rect.width <= extent, "{extent}x{percent} widened the area");
                assert!(rect.height <= extent, "{extent}x{percent} grew the area");
                let expected =
                    (u32::from(extent) * u32::from(percent) / 100).clamp(1, u32::from(extent));
                assert_eq!(u32::from(rect.width), expected, "{extent} at {percent}%");
                assert!(rect.x + rect.width <= extent);
                assert!(rect.y + rect.height <= extent);
            }
        }
    }

    #[test]
    fn setting_popups_keep_a_typed_value_compact_and_give_a_choice_list_room() {
        let editor = Rect {
            x: 4,
            y: 2,
            width: 120,
            height: 40,
        };
        assert_eq!(
            setting_popup_area(editor),
            Rect {
                x: 34,
                y: 17,
                width: 60,
                height: 9,
            }
        );
        assert_eq!(
            setting_choice_popup_area(editor),
            Rect {
                x: 29,
                y: 15,
                width: 70,
                height: 14,
            }
        );
    }

    /// The theme list's title carries the most hints of any setting popup.
    /// It has to fit inside the border, or Ratatui truncates the one naming
    /// the key that gets back out of the list.
    #[test]
    fn the_choice_popup_is_wide_enough_for_its_longest_title() {
        let editor = Rect {
            x: 0,
            y: 0,
            width: 200,
            height: 60,
        };
        let title = " theme · Tab light · Enter to save · Esc cancel ";
        assert!(
            title.width() <= usize::from(setting_choice_popup_area(editor).width - 2),
            "the setting choice popup cannot show its own key hints"
        );
    }

    #[test]
    fn an_unlabelled_choice_row_uses_no_detail_separator_cells() {
        let row = crate::snapshot::OverlayRow {
            heading: false,
            identity: crate::snapshot::OverlayIdentity::Index(0),
            label: "name, A to Z".to_owned(),
            detail: String::new(),
            trailing_detail: String::new(),
            available: true,
            dimmed: false,
            muted: Vec::new(),
            emphasis: Vec::new(),
            detail_emphasis: Vec::new(),
            tints: Vec::new(),
            elide_from: None,
        };
        let plain_width = snapshot_row_width(OverlayKind::ResultList, &row);
        assert_eq!(
            usize::from(plain_width),
            SELECTION_GUTTER.width() + row.label.width()
        );

        let labelled = crate::snapshot::OverlayRow {
            detail: "selected".to_owned(),
            ..row
        };
        assert_eq!(
            usize::from(snapshot_row_width(OverlayKind::ResultList, &labelled)),
            usize::from(plain_width) + 2 + "selected".width()
        );
    }

    /// A terminal smaller than the popup gets the terminal, not an overflow.
    #[test]
    fn setting_popups_never_exceed_the_area_they_are_centered_in() {
        let editor = Rect {
            x: 0,
            y: 0,
            width: 40,
            height: 6,
        };
        assert_eq!(setting_popup_area(editor), editor);
        assert_eq!(setting_choice_popup_area(editor), editor);
    }

    #[test]
    fn runyte_colors_convert_exhaustively_at_the_tui_boundary() {
        use ratatui::style::Color as TuiColor;

        let cases = [
            (RunyteColor::Reset, TuiColor::Reset),
            (RunyteColor::Black, TuiColor::Black),
            (RunyteColor::Red, TuiColor::Red),
            (RunyteColor::Green, TuiColor::Green),
            (RunyteColor::Yellow, TuiColor::Yellow),
            (RunyteColor::Blue, TuiColor::Blue),
            (RunyteColor::Magenta, TuiColor::Magenta),
            (RunyteColor::Cyan, TuiColor::Cyan),
            (RunyteColor::White, TuiColor::White),
            (RunyteColor::Gray, TuiColor::Gray),
            (RunyteColor::DarkGray, TuiColor::DarkGray),
            (RunyteColor::Rgb(1, 2, 3), TuiColor::Rgb(1, 2, 3)),
        ];

        for (runyte, tui) in cases {
            assert_eq!(to_tui_color(runyte), tui);
        }
    }

    #[test]
    fn terminal_color_depth_follows_the_advertised_color_count() {
        assert_eq!(
            TerminalColorDepth::from_color_count(8),
            TerminalColorDepth::Basic
        );
        assert_eq!(
            TerminalColorDepth::from_color_count(16),
            TerminalColorDepth::Basic
        );
        assert_eq!(
            TerminalColorDepth::from_color_count(256),
            TerminalColorDepth::Indexed
        );
        assert_eq!(
            TerminalColorDepth::from_color_count(u16::MAX),
            TerminalColorDepth::TrueColor
        );
    }

    #[test]
    fn exact_rgb_is_preserved_only_for_truecolor_terminals() {
        use ratatui::style::Color as TuiColor;

        let color = RunyteColor::Rgb(95, 135, 175);
        assert_eq!(
            to_tui_color_for(color, TerminalColorDepth::TrueColor),
            TuiColor::Rgb(95, 135, 175)
        );
        assert_eq!(
            to_tui_color_for(color, TerminalColorDepth::Indexed),
            TuiColor::Indexed(67)
        );
        assert_eq!(
            to_tui_color_for(color, TerminalColorDepth::Basic),
            TuiColor::Cyan
        );
    }

    fn frontend_buffer(
        attached: bool,
        color_depth: TerminalColorDepth,
        foreground: RunyteColor,
    ) -> ratatui::buffer::Buffer {
        let mut app = App::new(Config::default(), None).unwrap();
        app.theme.background = RunyteColor::White;
        app.theme.foreground = foreground;
        let hints = KeyHintState::default();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        if attached {
            let mut host = crate::workspace::WorkspaceHost::new(app);
            let host_frame = host.prepare_frame(frame_geometry(TuiRect::new(0, 0, 80, 24)));
            assert_eq!(host_frame.editor.theme.background, RunyteColor::White);
            assert_eq!(host_frame.editor.theme.foreground, foreground);
            terminal
                .draw(|frame| render_host_frame(frame, &host_frame, color_depth))
                .unwrap();
        } else {
            terminal
                .draw(|frame| {
                    let prepared = app.prepare_view(frame_geometry(frame.area()));
                    let snapshot = app.snapshot(&prepared);
                    assert_eq!(snapshot.theme.background, RunyteColor::White);
                    assert_eq!(snapshot.theme.foreground, foreground);
                    render(frame, &app, &snapshot, &hints, color_depth);
                })
                .unwrap();
        }
        terminal.backend().buffer().clone()
    }

    #[test]
    fn public_frontend_boundaries_adapt_exact_and_ansi_colours() {
        use ratatui::style::Color as TuiColor;

        let cases = [
            (
                TerminalColorDepth::TrueColor,
                TuiColor::White,
                TuiColor::Rgb(95, 135, 175),
                TuiColor::DarkGray,
            ),
            (
                TerminalColorDepth::Indexed,
                TuiColor::White,
                TuiColor::Indexed(67),
                TuiColor::DarkGray,
            ),
            (
                TerminalColorDepth::Basic,
                TuiColor::Gray,
                TuiColor::Cyan,
                TuiColor::Black,
            ),
        ];

        for attached in [false, true] {
            for (depth, background, rgb, dark_gray) in cases {
                let rgb_frame = frontend_buffer(attached, depth, RunyteColor::Rgb(95, 135, 175));
                assert!(
                    rgb_frame.content.iter().any(|cell| cell.bg == background),
                    "{depth:?} boundary did not adapt ANSI white"
                );
                assert!(
                    rgb_frame.content.iter().any(|cell| cell.fg == rgb),
                    "{depth:?} boundary did not adapt RGB foreground"
                );

                let ansi_frame = frontend_buffer(attached, depth, RunyteColor::DarkGray);
                assert!(
                    ansi_frame.content.iter().any(|cell| cell.fg == dark_gray),
                    "{depth:?} boundary did not adapt ANSI dark gray"
                );
            }
        }
    }

    #[test]
    fn indexed_theme_conversion_keeps_bundled_surfaces_distinct() {
        use ratatui::style::Color as TuiColor;

        let config = Config::default();
        for name in config.theme_names() {
            let source = config.resolve_theme(name).unwrap();
            let theme = TuiTheme::with_color_depth(&source, TerminalColorDepth::Indexed);
            assert_ne!(theme.background, theme.inactive_background, "{name}");
            assert_ne!(theme.background, theme.overlay_background, "{name}");
            assert_ne!(
                theme.inactive_background, theme.overlay_background,
                "{name}"
            );
        }

        let source = config.resolve_theme("ember-dark").unwrap();
        let theme = TuiTheme::with_color_depth(&source, TerminalColorDepth::Indexed);
        assert_eq!(theme.background, TuiColor::Indexed(236));
        assert_eq!(theme.inactive_background, TuiColor::Indexed(237));
        assert_eq!(theme.overlay_background, TuiColor::Indexed(238));
        assert_eq!(theme.foreground, TuiColor::Indexed(250));
    }

    #[test]
    fn indexed_frontend_frames_emit_no_rgb_cells() {
        use ratatui::style::Color as TuiColor;

        let mut app = App::new(Config::default(), None).unwrap();
        let hints = KeyHintState::default();
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                let prepared = app.prepare_view(frame_geometry(frame.area()));
                let snapshot = app.snapshot(&prepared);
                render(frame, &app, &snapshot, &hints, TerminalColorDepth::Indexed);
            })
            .unwrap();

        for (index, cell) in terminal.backend().buffer().content.iter().enumerate() {
            for color in [cell.fg, cell.bg] {
                assert!(
                    !matches!(color, TuiColor::Rgb(..)),
                    "indexed frame emitted RGB at cell {index}"
                );
            }
        }
    }

    #[test]
    fn integrated_terminal_colors_follow_the_outer_terminal_depth() {
        use ratatui::style::Color as TuiColor;

        let source = Config::default().resolve_theme("ember-dark").unwrap();
        let cell = TerminalCell {
            foreground: crate::terminal::Color::Rgb(95, 135, 175),
            background: crate::terminal::Color::Indexed(67),
            ..TerminalCell::default()
        };
        let indexed = TuiTheme::with_color_depth(&source, TerminalColorDepth::Indexed);
        let indexed_style = terminal_style(&indexed, true, &cell);
        assert_eq!(indexed_style.fg, Some(TuiColor::Indexed(67)));
        assert_eq!(indexed_style.bg, Some(TuiColor::Indexed(67)));

        let basic = TuiTheme::with_color_depth(&source, TerminalColorDepth::Basic);
        let basic_style = terminal_style(&basic, true, &cell);
        assert_eq!(basic_style.fg, Some(TuiColor::Cyan));
        assert_eq!(basic_style.bg, Some(TuiColor::Cyan));
    }

    #[test]
    fn cross_mode_key_hint_aliases_name_their_mode() {
        let mut hints = KeyHintState::default();
        hints.observe(
            crate::input::KeyStroke::char(' '),
            Mode::Normal,
            crate::keymap::default_keymap(),
        );
        hints.observe(
            crate::input::KeyStroke::char('l'),
            Mode::Normal,
            crate::keymap::default_keymap(),
        );
        let completion = hints
            .rows(crate::keymap::default_keymap(), Mode::Normal)
            .into_iter()
            .find(|row| {
                row.target
                    == Some(crate::keymap::BindingTarget::Editor(
                        crate::command::EditorCommand::TriggerCompletion,
                    ))
            })
            .expect("the language namespace lists completion");

        assert_eq!(key_hint_keys(&completion), "Space l c, INS/REP Ctrl-x");
    }

    #[test]
    fn folded_row_uses_an_accent_colored_gutter_chevron_without_growing_it() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let pane = PaneSnapshot {
            compact: false,
            left_separator: false,
            preview: None,
            media: None,
            pane_id: 0,
            area: Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 6,
            },
            body: Rect {
                x: 1,
                y: 1,
                width: 38,
                height: 4,
            },
            active: true,
            jump_active: false,
            dimmed: false,
            drawable: true,
            title: crate::snapshot::PaneTitle {
                name: "fold.rs".to_owned(),
                dirty: false,
                external_file_status: crate::buffer::ExternalFileStatus::Synchronized,
                read_only: false,
                maximized: None,
            },
            line_numbers: true,
            relative_line_origin: None,
            line_digits: 3,
            signs: false,
            changes: false,
            text_width: 33,
            gutter_width: 0,
            content_indent: 0,
            scroll_row: 0,
            scroll_wrap: 0,
            wrap_width: 33,
            cursor_screen_row: Some(0),
            rows: Vec::new(),
            terminal: None,
        };
        let row = SnapshotRow::Text(crate::snapshot::VisibleRow {
            document_row: 135,
            continuation: false,
            folded: true,
            cursor_row: true,
            diagnostic_sign: None,
            change: None,
            diff: None,
            compared: None,
            notification_severity: None,
            under_caret: None,
            runs: Vec::new(),
        });

        let line = snapshot_line(&theme, Mode::Normal, &pane, &row, false);
        assert_eq!(line.spans[0].content, "136");
        assert_eq!(line.spans[1].content, "▸");
        assert_eq!(line.spans[1].style.fg, Some(theme.accent));
        assert!(line.spans[1].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(line.spans[2].content, "│");
        assert_eq!(line.spans[3].content, " ");
        assert_eq!(line.spans.iter().map(|span| span.width()).sum::<usize>(), 6);
    }

    /// Each kind of change has its own one-cell symbol and theme colour.
    #[test]
    fn git_change_symbols_are_one_cell_and_use_the_change_palette() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let pane = PaneSnapshot {
            compact: false,
            left_separator: false,
            preview: None,
            media: None,
            pane_id: 0,
            area: Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 6,
            },
            body: Rect {
                x: 1,
                y: 1,
                width: 38,
                height: 4,
            },
            active: true,
            jump_active: false,
            dimmed: false,
            drawable: true,
            title: crate::snapshot::PaneTitle {
                name: "changed.rs".to_owned(),
                dirty: true,
                external_file_status: crate::buffer::ExternalFileStatus::Synchronized,
                read_only: false,
                maximized: None,
            },
            line_numbers: false,
            relative_line_origin: None,
            line_digits: 0,
            signs: false,
            changes: true,
            text_width: 38,
            gutter_width: 0,
            content_indent: 0,
            scroll_row: 0,
            scroll_wrap: 0,
            wrap_width: 38,
            cursor_screen_row: Some(0),
            rows: Vec::new(),
            terminal: None,
        };
        let mark = |change| {
            let row = SnapshotRow::Text(crate::snapshot::VisibleRow {
                document_row: 0,
                continuation: false,
                folded: false,
                cursor_row: false,
                diagnostic_sign: None,
                change,
                diff: None,
                compared: None,
                notification_severity: None,
                under_caret: None,
                runs: Vec::new(),
            });
            let line = snapshot_line(&theme, Mode::Normal, &pane, &row, false);
            assert_eq!(line.spans.len(), 1);
            assert_eq!(line.spans[0].width(), 1, "the column is exactly one cell");
            (
                line.spans[0].content.to_string(),
                line.spans[0].style.fg.unwrap(),
            )
        };

        assert_eq!(
            mark(Some(LineChange::Added)),
            ("+".to_owned(), theme.change_added)
        );
        assert_eq!(
            mark(Some(LineChange::Modified)),
            ("~".to_owned(), theme.change_modified)
        );
        assert_eq!(
            mark(Some(LineChange::RemovedAbove)),
            ("-".to_owned(), theme.change_removed)
        );
        assert_eq!(
            mark(Some(LineChange::RemovedBelow)),
            ("-".to_owned(), theme.change_removed)
        );
        assert_eq!(mark(None).0, " ", "an unchanged row still holds the column");
    }

    #[test]
    fn git_change_symbols_share_the_pre_separator_wrap_column() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let pane = PaneSnapshot {
            compact: false,
            left_separator: false,
            preview: None,
            media: None,
            pane_id: 0,
            area: Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 6,
            },
            body: Rect {
                x: 1,
                y: 1,
                width: 38,
                height: 4,
            },
            active: true,
            jump_active: false,
            dimmed: false,
            drawable: true,
            title: crate::snapshot::PaneTitle {
                name: "changed.rs".to_owned(),
                dirty: true,
                external_file_status: crate::buffer::ExternalFileStatus::Synchronized,
                read_only: false,
                maximized: None,
            },
            line_numbers: true,
            relative_line_origin: None,
            line_digits: 2,
            signs: false,
            changes: true,
            text_width: 33,
            gutter_width: 5,
            content_indent: 0,
            scroll_row: 0,
            scroll_wrap: 0,
            wrap_width: 33,
            cursor_screen_row: Some(0),
            rows: Vec::new(),
            terminal: None,
        };
        let render = |continuation| {
            snapshot_line(
                &theme,
                Mode::Normal,
                &pane,
                &SnapshotRow::Text(crate::snapshot::VisibleRow {
                    document_row: 6,
                    continuation,
                    folded: false,
                    cursor_row: false,
                    diagnostic_sign: None,
                    change: Some(LineChange::Added),
                    diff: None,
                    compared: None,
                    notification_severity: None,
                    under_caret: None,
                    runs: Vec::new(),
                }),
                false,
            )
        };

        let line = render(false);
        assert_eq!(
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<Vec<_>>(),
            [" 7", "+", "│", " "]
        );
        assert_eq!(line.spans[1].style.fg, Some(theme.change_added));
        assert_eq!(line.width(), pane.gutter_width);

        let continuation = render(true);
        assert_eq!(
            continuation
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<Vec<_>>(),
            ["  ", "↪", "│", " "]
        );
        assert_eq!(continuation.width(), pane.gutter_width);
    }

    #[test]
    fn a_changed_fold_anchor_gets_separate_fold_and_change_columns() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let pane = PaneSnapshot {
            compact: false,
            left_separator: false,
            preview: None,
            media: None,
            pane_id: 0,
            area: Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 6,
            },
            body: Rect {
                x: 1,
                y: 1,
                width: 38,
                height: 4,
            },
            active: true,
            jump_active: false,
            dimmed: false,
            drawable: true,
            title: crate::snapshot::PaneTitle {
                name: "changed.rs".to_owned(),
                dirty: true,
                external_file_status: crate::buffer::ExternalFileStatus::Synchronized,
                read_only: false,
                maximized: None,
            },
            line_numbers: true,
            relative_line_origin: None,
            line_digits: 2,
            signs: false,
            changes: true,
            text_width: 32,
            gutter_width: 6,
            content_indent: 0,
            scroll_row: 0,
            scroll_wrap: 0,
            wrap_width: 32,
            cursor_screen_row: Some(0),
            rows: Vec::new(),
            terminal: None,
        };
        let row = SnapshotRow::Text(crate::snapshot::VisibleRow {
            document_row: 6,
            continuation: false,
            folded: true,
            cursor_row: false,
            diagnostic_sign: None,
            change: Some(LineChange::Modified),
            diff: None,
            compared: None,
            notification_severity: None,
            under_caret: None,
            runs: Vec::new(),
        });

        let line = snapshot_line(&theme, Mode::Normal, &pane, &row, false);
        assert_eq!(
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<Vec<_>>(),
            [" 7", "▸", "~", "│", " "]
        );
        assert_eq!(line.spans[1].style.fg, Some(theme.accent));
        assert_eq!(line.spans[2].style.fg, Some(theme.change_modified));
        assert_eq!(line.width(), pane.gutter_width);
    }

    /// A patch is read by its leading characters, and the colours are the
    /// gutter's, so added text is the same green wherever it is met.
    #[test]
    fn diff_rows_are_coloured_by_what_the_line_is() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let pane = PaneSnapshot {
            compact: false,
            left_separator: false,
            preview: None,
            media: None,
            pane_id: 0,
            area: Rect {
                x: 0,
                y: 0,
                width: 40,
                height: 6,
            },
            body: Rect {
                x: 1,
                y: 1,
                width: 38,
                height: 4,
            },
            active: true,
            jump_active: false,
            dimmed: false,
            drawable: true,
            title: crate::snapshot::PaneTitle {
                name: "[git diff a.rs]".to_owned(),
                dirty: false,
                external_file_status: crate::buffer::ExternalFileStatus::Synchronized,
                read_only: false,
                maximized: None,
            },
            line_numbers: false,
            relative_line_origin: None,
            line_digits: 0,
            signs: false,
            changes: false,
            text_width: 38,
            gutter_width: 0,
            content_indent: 0,
            scroll_row: 0,
            scroll_wrap: 0,
            wrap_width: 38,
            cursor_screen_row: None,
            rows: Vec::new(),
            terminal: None,
        };
        let colour = |diff, text: &str| {
            let row = SnapshotRow::Text(crate::snapshot::VisibleRow {
                document_row: 0,
                continuation: false,
                folded: false,
                cursor_row: false,
                diagnostic_sign: None,
                change: None,
                diff,
                compared: None,
                notification_severity: None,
                under_caret: None,
                runs: vec![crate::snapshot::TextRun {
                    text: text.to_owned(),
                    kind: TextRunKind::Text {
                        role: TextRole::Plain,
                        scope: None,
                        diagnostic: None,
                        directory: false,
                        whitespace: false,
                        count: None,
                    },
                }],
            });
            snapshot_line(&theme, Mode::Normal, &pane, &row, false).spans[0]
                .style
                .fg
                .unwrap()
        };

        assert_eq!(colour(Some(DiffLine::Added), "+new"), theme.change_added);
        assert_eq!(
            colour(Some(DiffLine::Removed), "-old"),
            theme.change_removed
        );
        assert_eq!(colour(Some(DiffLine::Hunk), "@@ -1 +1 @@"), theme.accent);
        assert_eq!(colour(Some(DiffLine::Meta), "index a..b"), theme.muted);
        assert_eq!(colour(None, " context"), theme.foreground);
    }

    /// The changed-file list's two counts are painted from the theme, in the
    /// colours it already gives an added and a removed line, so a theme that
    /// is not red and green anywhere else is not red and green here either.
    #[test]
    fn count_runs_use_the_theme_change_colours() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let colour = |count| {
            text_run_style(
                &theme,
                Mode::Normal,
                TextRole::Plain,
                None,
                None,
                false,
                false,
                count,
                None,
                None,
            )
            .fg
        };

        assert_eq!(colour(Some(CountKind::Added)), Some(theme.change_added));
        assert_eq!(colour(Some(CountKind::Removed)), Some(theme.change_removed));
        assert_eq!(
            colour(None),
            Some(theme.foreground),
            "the rest of the row is ordinary text"
        );
    }

    #[test]
    fn directory_runs_use_the_theme_directory_color() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        assert_eq!(
            text_run_style(
                &theme,
                Mode::Normal,
                TextRole::Plain,
                None,
                None,
                true,
                false,
                None,
                None,
                None,
            )
            .fg,
            Some(theme.directory)
        );
        assert_eq!(
            text_run_style(
                &theme,
                Mode::Normal,
                TextRole::Plain,
                None,
                None,
                false,
                false,
                None,
                None,
                None,
            )
            .fg,
            Some(theme.foreground)
        );
        assert_eq!(
            text_run_style(
                &theme,
                Mode::Normal,
                TextRole::Plain,
                None,
                None,
                false,
                true,
                None,
                None,
                None,
            )
            .fg,
            Some(theme.whitespace)
        );
    }

    /// Editor/application state that frame preparation and drawing must not
    /// change. Pane rectangles and scroll/wrap fields belong to the separate
    /// `ViewFingerprint` because preparation owns those mutations.
    #[derive(Debug, Eq, PartialEq)]
    struct SemanticFingerprint {
        config: String,
        theme: String,
        theme_name: String,
        buffers: String,
        syntax_languages: Vec<Option<String>>,
        registry_errors: Vec<String>,
        panes: Vec<(usize, usize, Selection, String, Option<usize>)>,
        layout: String,
        active_pane: usize,
        mode: Mode,
        command: String,
        command_cursor: usize,
        command_selection: usize,
        prompt_kind: PromptKind,
        external_target: Option<std::path::PathBuf>,
        host_preferences: String,
        overlays: String,
        diagnostics: String,
        status: String,
        status_error: bool,
        should_quit: bool,
        roots: Vec<std::path::PathBuf>,
        jump: String,
    }

    impl SemanticFingerprint {
        fn capture(app: &App) -> Self {
            let mut panes = app
                .panes
                .iter()
                .map(|(id, pane)| {
                    (
                        *id,
                        pane.buffer,
                        pane.selection.clone(),
                        format!("{:?}", pane.jumps),
                        pane.directory_buffer,
                    )
                })
                .collect::<Vec<_>>();
            panes.sort_by_key(|(id, ..)| *id);

            Self {
                config: format!("{:?}", app.config),
                theme: format!("{:?}", app.theme),
                theme_name: app.theme_name.clone(),
                // Cloning retains text and undo state but drops derived wrap
                // geometry, which prepare_view is allowed to populate.
                buffers: format!("{:?}", app.buffers.clone()),
                syntax_languages: app
                    .syntax
                    .iter()
                    .map(|syntax| {
                        syntax
                            .as_ref()
                            .map(|syntax| app.registry.language_name(syntax.language()).to_owned())
                    })
                    .collect(),
                registry_errors: app
                    .registry
                    .errors()
                    .into_iter()
                    .map(|error| error.to_string())
                    .collect(),
                panes,
                layout: format!("{:?}", app.layout),
                active_pane: app.active_pane,
                mode: app.mode,
                command: app.command.clone(),
                command_cursor: app.command_cursor,
                command_selection: app.command_selection,
                prompt_kind: app.prompt_kind,
                external_target: app.external_target.clone(),
                host_preferences: format!("{:?}", app.programs),
                overlays: format!(
                    "{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
                    app.picker,
                    app.fs_confirmation,
                    app.list,
                    app.buffer_action_menu,
                    app.completion,
                    app.signature,
                    app.hover,
                ),
                diagnostics: format!("{:?}", app.diagnostics),
                status: app.status.clone(),
                status_error: app.status_error,
                should_quit: app.should_quit,
                roots: vec![
                    app.working_directory.clone(),
                    app.project_root.clone(),
                    app.state_root.clone(),
                ],
                jump: format!("{:?}", app.jump),
            }
        }
    }

    /// Layout and pane viewport state owned by `App::prepare_view`.
    #[derive(Debug, Eq, PartialEq)]
    struct ViewFingerprint {
        areas: Vec<(usize, Rect)>,
        panes: Vec<(usize, usize, usize, usize, usize, bool)>,
    }

    impl ViewFingerprint {
        fn capture(app: &App) -> Self {
            let mut areas = app
                .areas
                .iter()
                .map(|(id, area)| (*id, *area))
                .collect::<Vec<_>>();
            areas.sort_by_key(|(id, _)| *id);
            let mut panes = app
                .panes
                .iter()
                .map(|(id, pane)| {
                    (
                        *id,
                        pane.scroll_row,
                        pane.scroll_wrap,
                        pane.scroll_col,
                        pane.wrap_width,
                        pane.preserve_scroll,
                    )
                })
                .collect::<Vec<_>>();
            panes.sort_by_key(|(id, ..)| *id);
            Self { areas, panes }
        }
    }

    fn assert_preparation_is_idempotent_and_render_is_immutable(
        app: &mut App,
        width: u16,
        height: u16,
    ) {
        let semantic_before = SemanticFingerprint::capture(app);
        let view_before = ViewFingerprint::capture(app);
        let geometry = frame_geometry(TuiRect::new(0, 0, width, height));

        let prepared = app.prepare_view(geometry);
        let snapshot = app.snapshot(&prepared);

        assert_eq!(
            SemanticFingerprint::capture(app),
            semantic_before,
            "view preparation changed editor/application state"
        );
        let prepared_view = ViewFingerprint::capture(app);
        assert_ne!(
            prepared_view, view_before,
            "fixture did not exercise view preparation"
        );

        let repeated = app.prepare_view(geometry);
        let repeated_snapshot = app.snapshot(&repeated);

        assert_eq!(repeated, prepared, "preparation was not idempotent");
        assert_eq!(
            repeated_snapshot, snapshot,
            "snapshot construction was not repeatable"
        );
        assert_eq!(
            SemanticFingerprint::capture(app),
            semantic_before,
            "repeated preparation changed editor/application state"
        );
        assert_eq!(
            ViewFingerprint::capture(app),
            prepared_view,
            "repeated preparation changed view state"
        );

        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let hints = KeyHintState::default();
        for pass in 1..=2 {
            terminal
                .draw(|frame| render_exact_colors_for_test(frame, app, &snapshot, &hints))
                .unwrap();
            assert_eq!(
                SemanticFingerprint::capture(app),
                semantic_before,
                "render pass {pass} changed editor/application state"
            );
            assert_eq!(
                ViewFingerprint::capture(app),
                prepared_view,
                "render pass {pass} changed prepared view state"
            );
        }
    }

    #[test]
    fn renders_editor_and_status_into_test_backend() {
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default(), None).unwrap();

        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();

        let screen = terminal.backend().buffer();
        let rendered: String = screen
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect();
        assert!(rendered.contains("[scratch]"));
        assert!(rendered.contains("NOR"));
    }

    #[test]
    fn attached_key_hints_dim_rows_the_host_marks_unavailable() {
        let mut host =
            crate::workspace::WorkspaceHost::new(App::new(Config::default(), None).unwrap());
        let mut hints = KeyHintState::default();
        hints.observe_named(
            crate::input::KeyStroke::char(' '),
            Mode::Normal,
            host.app().key_binding_scope(),
            host.app().current_binding_mode(),
            host.app().keymap(),
        );
        let frame = host.prepare_frame_with_hints(
            crate::app::FrameGeometry {
                screen: Rect {
                    x: 0,
                    y: 0,
                    width: 160,
                    height: 30,
                },
                editor: Rect {
                    x: 0,
                    y: 0,
                    width: 160,
                    height: 28,
                },
                status: Rect {
                    x: 0,
                    y: 28,
                    width: 160,
                    height: 1,
                },
                message: Rect {
                    x: 0,
                    y: 29,
                    width: 160,
                    height: 1,
                },
            },
            Some(&hints),
        );
        let mut terminal = Terminal::new(TestBackend::new(160, 30)).unwrap();
        terminal
            .draw(|terminal_frame| render_host_frame_exact_colors_for_test(terminal_frame, &frame))
            .unwrap();

        let screen = terminal.backend().buffer();
        let label = "Language (LSP)";
        let cell = (0..screen.area.height)
            .find_map(|row| {
                let text = (0..screen.area.width)
                    .map(|column| screen[(column, row)].symbol())
                    .collect::<String>();
                text.find(label).map(|column| (column as u16, row))
            })
            .expect("the attached Space menu renders the LSP namespace");
        assert!(screen[cell].modifier.contains(Modifier::DIM));
    }

    #[test]
    fn attached_completion_keeps_a_row_below_its_query() {
        let root = std::env::temp_dir().join(format!(
            "runyte-attached-completion-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let config = root.join("config");
        std::fs::create_dir_all(config.join("alacritty")).unwrap();
        let note = root.join("note.txt");
        std::fs::write(&note, "").unwrap();

        let mut app = App::new_in_project(Config::default(), Some(note), &root).unwrap();
        app.handle_key(crate::input::KeyStroke::char('i')).unwrap();
        for character in "config/al".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }
        let mut host = crate::workspace::WorkspaceHost::new(app);
        let frame = host.prepare_frame(frame_geometry(TuiRect::new(0, 0, 100, 24)));
        let completion = frame
            .overlays
            .iter()
            .find(|overlay| overlay.kind == OverlayKind::Completion)
            .expect("path completion reaches the attached frame");
        assert_eq!(completion.query, "al");
        assert_eq!(completion.rows.len(), 1);
        assert_eq!(completion.rows[0].label, "alacritty/");

        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        terminal
            .draw(|terminal_frame| render_host_frame_exact_colors_for_test(terminal_frame, &frame))
            .unwrap();
        let screen = terminal.backend().buffer();
        assert!(find_text(screen, "> al").is_some(), "the typed filter");
        assert!(
            find_text(screen, "alacritty/").is_some(),
            "the only matching candidate"
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn standalone_path_completion_names_the_candidate_and_acceptance_key() {
        let root = std::env::temp_dir().join(format!(
            "runyte-standalone-completion-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let config = root.join("config");
        std::fs::create_dir_all(config.join("alacritty")).unwrap();
        let note = root.join("note.txt");
        std::fs::write(&note, "").unwrap();
        let mut app = App::new_in_project(Config::default(), Some(note), &root).unwrap();
        app.handle_key(crate::input::KeyStroke::char('i')).unwrap();
        for character in "config/al".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }

        let screen = rendered(&mut app, 100, 24);

        assert!(screen.contains("Complete"), "{screen}");
        assert!(screen.contains("Tab accept"), "{screen}");
        assert!(screen.contains("alacritty/"), "{screen}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn command_path_hints_distinguish_files_from_directories() {
        let root = std::env::temp_dir().join(format!(
            "runyte-command-path-hints-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("folder")).unwrap();
        std::fs::write(root.join("file.txt"), "text\n").unwrap();
        let mut app = App::new(Config::default(), None).unwrap();
        app.handle_key(crate::input::KeyStroke::char(':')).unwrap();
        let command = format!("open {}/f", root.display());
        for character in command.chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }

        let screen = rendered(&mut app, 120, 24);

        // One title for every path-argument command, naming the one being
        // completed rather than saying "Paths" and leaving the reader to
        // guess what the rows would answer.
        assert!(screen.contains("Choose path for :open"), "{screen}");
        // The row shows the entry's own name and what the name does not say.
        // The base it sits under is on the interaction line one row below,
        // so no row repeats it.
        assert!(
            screen.contains("\u{25b8} folder/  directory"),
            "the directory hint should be rendered: {screen}"
        );
        assert!(
            screen.contains("file.txt  file"),
            "the file hint should be rendered: {screen}"
        );
        assert!(
            !screen.contains(&format!("{}/folder", root.display())),
            "the typed base is not repeated on the row: {screen}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_status_line_carries_progress_beside_the_cursor_and_no_theme_name() {
        let config = Config {
            theme: Some("gruvbox".into()),
            ..Config::default()
        };
        let mut app = App::new(config, None).unwrap();
        let content = (0..101)
            .map(|row| format!("row-{row:03}"))
            .collect::<Vec<_>>()
            .join("\n");
        app.buffers[0].apply(&Transaction::insert(0, &content));
        let offset = app.buffers[0].line_to_offset(25);
        app.panes.get_mut(&0).unwrap().selection = crate::selection::Selection::point(offset);

        let screen = rendered(&mut app, 80, 24);

        assert!(screen.contains("26:1 · 25%"), "{screen:?}");
        assert!(
            !screen.contains("gruvbox"),
            "the theme name belongs to Space o t, not the status line: {screen:?}"
        );
    }

    #[test]
    fn soft_wrap_toggle_marks_the_status_position() {
        let mut app = App::new(Config::default(), None).unwrap();
        let initial = rendered(&mut app, 80, 8);
        assert!(initial.contains("↪ 1:1 · 100%"), "{initial:?}");

        for key in [' ', 'p', 's'] {
            app.handle_key(crate::input::KeyStroke::char(key)).unwrap();
        }
        let disabled = rendered(&mut app, 80, 8);
        assert!(disabled.contains(" 1:1 · 100%"), "{disabled:?}");
        assert!(!disabled.contains("↪ 1:1"), "{disabled:?}");

        for key in [' ', 'p', 's'] {
            app.handle_key(crate::input::KeyStroke::char(key)).unwrap();
        }
        let enabled = rendered(&mut app, 80, 8);
        assert!(enabled.contains("↪ 1:1 · 100%"), "{enabled:?}");
    }

    #[test]
    fn first_frame_keeps_a_text_margin_after_the_line_number_separator() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "hello"));

        let screen = rendered(&mut app, 20, 6);

        assert!(screen.contains("1 │ hello"), "{screen:?}");
    }

    #[test]
    fn editor_caret_uses_the_theme_color_for_each_mode() {
        let mut config = Config::default();
        config.editor.line_numbers = false;
        config.theme = Some("light".into());
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "x"));
        let mut terminal = Terminal::new(TestBackend::new(20, 6)).unwrap();
        let hints = KeyHintState::default();

        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let normal_cell = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .find(|cell| cell.symbol() == "x")
            .unwrap();
        assert_eq!(
            normal_cell.style().bg,
            Some(to_tui_color(app.theme.cursor_normal))
        );

        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Char('i'),
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let insert_cell = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .find(|cell| cell.symbol() == "x")
            .unwrap();
        assert_eq!(
            insert_cell.style().bg,
            Some(to_tui_color(app.theme.cursor_insert))
        );

        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Escape,
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Char('v'),
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let select_cell = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .find(|cell| cell.symbol() == "x")
            .unwrap();
        assert_eq!(
            select_cell.style().bg,
            Some(to_tui_color(app.theme.cursor_select))
        );

        let theme = TuiTheme::new(&app.theme);
        assert_eq!(
            text_run_style(
                &theme,
                Mode::Select,
                TextRole::PrimarySelected,
                None,
                None,
                false,
                false,
                None,
                None,
                None,
            )
            .bg,
            Some(to_tui_color(app.theme.selection_primary))
        );
        assert_eq!(
            text_run_style(
                &theme,
                Mode::Select,
                TextRole::PrimaryCaret,
                None,
                None,
                false,
                false,
                None,
                None,
                None,
            )
            .bg,
            Some(to_tui_color(app.theme.cursor_select))
        );
        assert_eq!(
            text_run_style(
                &theme,
                Mode::Select,
                TextRole::ReplaceCaret,
                None,
                None,
                false,
                false,
                None,
                None,
                None,
            )
            .bg,
            Some(to_tui_color(app.theme.cursor_insert))
        );

        let mut insert_multi = App::new(Config::default(), None).unwrap();
        insert_multi.buffers[0].apply(&Transaction::insert(0, "x\nx"));
        insert_multi
            .handle_key(crate::input::KeyStroke::char('C'))
            .unwrap();
        insert_multi
            .handle_key(crate::input::KeyStroke::char('i'))
            .unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut insert_multi, &hints))
            .unwrap();
        let insert_carets = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .filter(|cell| cell.symbol() == "x")
            .collect::<Vec<_>>();
        assert_eq!(insert_carets.len(), 2);
        assert_eq!(
            insert_carets
                .iter()
                .filter(
                    |cell| cell.style().bg == Some(to_tui_color(insert_multi.theme.cursor_insert))
                )
                .count(),
            1
        );
        assert_eq!(
            insert_carets
                .iter()
                .filter(|cell| cell.style().bg
                    == Some(to_tui_color(insert_multi.theme.cursor_secondary)))
                .count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn explorer_symlinks_render_a_muted_hint_beside_their_names() {
        let directory = std::env::temp_dir().join(format!(
            "runyte-ui-symlink-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("true_file.txt"), "text").unwrap();
        std::os::unix::fs::symlink("true_file.txt", directory.join("file.txt")).unwrap();
        let mut app = App::new(Config::default(), Some(directory.clone())).unwrap();
        let muted = to_tui_color(app.theme.muted);
        let backend = TestBackend::new(60, 12);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();

        let screen = terminal.backend().buffer();
        let rendered: String = screen
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect();
        assert!(rendered.contains("file.txt  → true_file.txt"), "{rendered}");
        let arrow = screen
            .content
            .iter()
            .find(|cell| cell.symbol() == "→")
            .unwrap();
        assert_eq!(arrow.style().fg, Some(muted));

        app.handle_key(crate::input::KeyStroke::char('?')).unwrap();
        let backend = TestBackend::new(120, 12);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect();
        let permissions = rendered
            .find("lrwx")
            .expect("symlink permissions are shown");
        let filename = rendered
            .find("file.txt")
            .expect("the editable name is shown");
        assert!(permissions < filename, "{rendered}");
        assert!(rendered.contains("file.txt  → true_file.txt"), "{rendered}");

        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn command_mode_renders_the_filterable_command_palette() {
        let backend = TestBackend::new(100, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default(), None).unwrap();
        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Char(':'),
            crate::input::Modifiers::NONE,
        ))
        .unwrap();

        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();

        let screen = terminal.backend().buffer();
        let rendered: String = screen
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect();
        assert!(rendered.contains("Commands"));
        assert!(rendered.contains("Open file explorer in the working directory"));

        for character in "theme".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect::<String>();
        assert!(rendered.contains("Choose and save the editor theme"));
    }

    /// Renders one overlay snapshot on its own, the way an attached client
    /// draws it, and returns the finished screen.
    fn draw_overlay_alone(
        app: &mut App,
        theme: &TuiTheme,
        overlay: &OverlaySnapshot,
    ) -> ratatui::buffer::Buffer {
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| {
                let prepared = app.prepare_view(frame_geometry(frame.area()));
                let snapshot = app.snapshot(&prepared);
                for pane in &snapshot.panes {
                    draw_pane(frame, theme, snapshot.mode, pane, false);
                }
                draw_snapshot_overlay(frame, theme, overlay, &snapshot);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    /// A snapshot shaped like a contextual action menu: one mnemonic letter
    /// per label, with the description carried in the detail column.
    fn action_menu_overlay(
        app: &mut App,
        rows: Vec<(&str, &str)>,
        selected: usize,
    ) -> OverlaySnapshot {
        app.handle_key(crate::input::KeyStroke::char(':')).unwrap();
        let mut overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.kind == OverlayKind::CommandPalette)
            .expect("a palette snapshot to reshape");
        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Escape,
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        overlay.total_rows = rows.len();
        overlay.rows = rows
            .into_iter()
            .map(|(label, detail)| crate::snapshot::OverlayRow {
                heading: false,
                identity: label.into(),
                label: label.to_owned(),
                detail: detail.to_owned(),
                trailing_detail: String::new(),
                available: true,
                dimmed: false,
                muted: Vec::new(),
                emphasis: Vec::new(),
                detail_emphasis: Vec::new(),
                tints: Vec::new(),
                elide_from: None,
            })
            .collect();
        overlay.kind = OverlayKind::BufferActions;
        overlay.title = "Actions".to_owned();
        overlay.query = String::new();
        overlay.query_cursor = None;
        overlay.selected = Some(selected);
        overlay.scroll_anchor = Some(selected);
        overlay.row_offset = 0;
        overlay.omitted_rows = 0;
        overlay.message = None;
        overlay.show_preview = false;
        overlay.preview = None;
        overlay.preview_title = None;
        overlay
    }

    #[test]
    fn overlay_rectangles_cover_exactly_the_cells_painted_above_media() {
        let mut app = App::new(Config::default(), None).unwrap();
        let base = action_menu_overlay(&mut app, vec![("a", "First"), ("b", "Second")], 0);
        let theme = TuiTheme::new(&app.theme);
        let sentinel = ratatui::style::Color::Magenta;
        for (width, height) in [(100, 40), (30, 12)] {
            let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, width, height)));
            let editor = app.snapshot(&prepared);
            for (kind, layout, message) in [
                (OverlayKind::BufferActions, OverlayLayout::Standard, None),
                (OverlayKind::Prompt, OverlayLayout::Standard, None),
                (OverlayKind::Prompt, OverlayLayout::Bottom, None),
                (OverlayKind::Prompt, OverlayLayout::Setting, None),
                (OverlayKind::Prompt, OverlayLayout::SettingChoice, None),
                (OverlayKind::Confirmation, OverlayLayout::Standard, None),
                (OverlayKind::FilePicker, OverlayLayout::Standard, None),
                (OverlayKind::ResultList, OverlayLayout::Preview, None),
                (OverlayKind::CommandPalette, OverlayLayout::Standard, None),
                (OverlayKind::Completion, OverlayLayout::Standard, None),
                (OverlayKind::PathCompletion, OverlayLayout::Standard, None),
                (OverlayKind::KeyHints, OverlayLayout::Standard, None),
                (
                    OverlayKind::KeyHints,
                    OverlayLayout::Standard,
                    Some("Unknown key"),
                ),
                (
                    OverlayKind::GitMergeReview,
                    OverlayLayout::GitMergeReview,
                    Some("Review changes"),
                ),
            ] {
                let mut overlay = base.clone();
                overlay.kind = kind;
                overlay.layout = layout;
                overlay.message = message.map(str::to_owned);
                let areas = overlay_rectangles(&editor, std::slice::from_ref(&overlay));
                assert_eq!(areas.len(), 1, "{kind:?} {layout:?}");
                let area = areas[0];
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal
                    .draw(|frame| {
                        frame.render_widget(
                            Block::default().style(Style::default().bg(sentinel)),
                            frame.area(),
                        );
                        draw_snapshot_overlay(frame, &theme, &overlay, &editor);
                    })
                    .unwrap();
                let buffer = terminal.backend().buffer();
                for y in 0..height {
                    for x in 0..width {
                        let covered = x >= area.x
                            && x < area.x + area.width
                            && y >= area.y
                            && y < area.y + area.height;
                        assert_eq!(
                            buffer[(x, y)].bg != sentinel,
                            covered,
                            "{kind:?} {layout:?}, {width}x{height}, cell {x},{y}, {area:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn pane_drop_overlay_rectangles_cover_only_the_painted_border() {
        let mut app = App::new(Config::default(), None).unwrap();
        let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, 20, 12)));
        let mut editor = app.snapshot(&prepared);
        let theme = TuiTheme::new(&app.theme);
        for area in [
            TuiRect::new(3, 2, 10, 7),
            TuiRect::new(17, 9, 10, 7),
            TuiRect::new(3, 2, 1, 7),
            TuiRect::new(3, 2, 10, 1),
        ] {
            editor.pane_drop = Some(from_tui_rect(area));
            let areas = overlay_rectangles(&editor, &[]);
            let mut terminal = Terminal::new(TestBackend::new(20, 12)).unwrap();
            terminal
                .draw(|frame| draw_pane_drop(frame, &theme, editor.pane_drop))
                .unwrap();
            for y in 0..12 {
                for x in 0..20 {
                    let covered = areas.iter().any(|area| {
                        x >= area.x
                            && x < area.x + area.width
                            && y >= area.y
                            && y < area.y + area.height
                    });
                    assert_eq!(
                        covered,
                        terminal.backend().buffer()[(x, y)].symbol() != " ",
                        "drop {area:?}, cell {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn overlay_rectangles_exclude_hidden_assistance_and_empty_hints() {
        let mut app = App::new(Config::default(), None).unwrap();
        let mut completion = action_menu_overlay(&mut app, vec![("a", "First")], 0);
        completion.kind = OverlayKind::Completion;
        let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, 100, 40)));
        let mut editor = app.snapshot(&prepared);
        let mut signature = completion.clone();
        signature.kind = OverlayKind::Signature;
        assert_eq!(
            overlay_rectangles(&editor, &[signature.clone(), completion.clone()]),
            overlay_rectangles(&editor, std::slice::from_ref(&completion)),
        );
        assert_eq!(overlay_rectangles(&editor, &[signature]).len(), 1);
        let mut hints = completion.clone();
        hints.kind = OverlayKind::KeyHints;
        hints.rows.clear();
        assert!(overlay_rectangles(&editor, &[hints]).is_empty());
        editor.geometry.editor.width = 2;
        assert!(overlay_rectangles(&editor, &[completion]).is_empty());
    }

    #[test]
    fn native_snapshot_renderer_keeps_the_frontends_session_label() {
        let app = App::new(Config::default(), None).unwrap();
        let mut host = crate::workspace::WorkspaceHost::new(app);
        let snapshot = host.prepare_frame(frame_geometry(TuiRect::new(0, 0, 100, 24)));
        for (session, label) in [
            (SessionMode::Editor, "editor"),
            (SessionMode::Standalone, "ide"),
            (SessionMode::Persistent, "│ mux │"),
        ] {
            let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
            terminal
                .draw(|frame| {
                    render_native_frame(frame, &snapshot, session, TerminalColorDepth::TrueColor);
                })
                .unwrap();
            let buffer = terminal.backend().buffer();
            let y = snapshot.editor.geometry.status.y;
            let status = (0..100)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>();
            assert!(status.contains(label), "{session:?}: {status:?}");
            if session != SessionMode::Persistent {
                assert!(!status.contains("│ mux │"), "{status:?}");
            }
        }
    }

    /// The content columns of the titled overlay, read off the corners of its
    /// own border rather than off the panes drawn behind it.
    fn overlay_extent(buffer: &ratatui::buffer::Buffer, title: &str) -> (u16, u16) {
        let (_, y) = find_text(buffer, title).expect("the overlay title");
        let left = (0..buffer.area.width)
            .find(|x| buffer[(*x, y)].symbol() == "┌")
            .expect("the overlay's top-left corner");
        let right = (0..buffer.area.width)
            .rev()
            .find(|x| buffer[(*x, y)].symbol() == "┐")
            .expect("the overlay's top-right corner");
        assert!(left + 1 < right, "the overlay should enclose some content");
        (left + 1, right)
    }

    /// The reported behavior: an action row's label is a single mnemonic
    /// letter, so a selection drawn only under the label was one highlighted
    /// cell and the reader could not tell which row they were on. The
    /// background now runs from the gutter to the far edge of the overlay.
    #[test]
    fn a_selected_action_row_is_highlighted_across_the_whole_row() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let overlay = action_menu_overlay(
            &mut app,
            vec![
                ("s", "row · Stage every file the selection covers"),
                ("u", "row · Unstage every file the selection covers"),
            ],
            1,
        );
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);

        let (_, selected_row) = find_text(&buffer, "Unstage every file").expect("the second row");
        let (first, last) = overlay_extent(&buffer, &overlay.title);
        for x in first..last {
            assert_eq!(
                buffer[(x, selected_row)].bg,
                theme.selection,
                "column {x} of the selected row should carry the selection"
            );
        }

        let (_, other_row) = find_text(&buffer, "Stage every file").expect("the first row");
        assert_ne!(other_row, selected_row);
        for x in first..last {
            assert_eq!(
                buffer[(x, other_row)].bg,
                theme.overlay_background,
                "column {x} of an unselected row should keep the overlay ground"
            );
        }
    }

    /// The reported behavior: the action menu took a fixed 80% of the editor
    /// area, which four columns no longer fit. At an ordinary hundred-column
    /// terminal the longest Git-status row was cut mid-word, and it is the
    /// destructive action whose "after a confirmation" clause got eaten. The
    /// menu now takes the width its widest row needs.
    #[test]
    fn the_action_menu_widens_to_the_row_that_needs_it() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let widest = "discard  row     Discard every selected file's changes, after a confirmation";
        let overlay = action_menu_overlay(
            &mut app,
            vec![
                (
                    "s",
                    "stage    row     Stage every file the selection covers",
                ),
                ("D", widest),
            ],
            0,
        );
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);

        find_text(&buffer, widest).expect("the widest row should be drawn whole");
    }

    /// Widening stops at the editor area. A row longer than the terminal is
    /// still truncated, but the window around it stays on screen and stays
    /// centred rather than growing off the right edge.
    #[test]
    fn the_action_menu_never_outgrows_the_editor_area() {
        let mut app = App::new(Config::default(), None).unwrap();
        let overlay =
            action_menu_overlay(&mut app, vec![("s", &"very long detail ".repeat(20))], 0);
        let editor_area = Rect {
            x: 3,
            y: 1,
            width: 40,
            height: 20,
        };
        let area = action_menu_area(editor_area, &overlay);

        assert_eq!(area.width, editor_area.width);
        assert_eq!(area.x, editor_area.x);
    }

    /// The marker is charged to every row of the list, not only the selected
    /// one, so a label never shifts sideways as the selection moves.
    #[test]
    fn the_selection_marker_reserves_its_gutter_on_every_row() {
        assert_eq!(
            UnicodeWidthStr::width(SELECTION_MARKER),
            UnicodeWidthStr::width(SELECTION_GUTTER),
            "the marker and the blank gutter must occupy the same columns"
        );

        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let overlay = action_menu_overlay(
            &mut app,
            vec![("s", "row · stage"), ("u", "row · unstage")],
            1,
        );
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);

        let (stage_label, stage_row) = find_text(&buffer, "row · stage").expect("the first row");
        let (unstage_label, unstage_row) =
            find_text(&buffer, "row · unstage").expect("the second row");
        assert_eq!(
            stage_label, unstage_label,
            "the detail column should not move between a selected and an unselected row"
        );

        let (first, _) = overlay_extent(&buffer, &overlay.title);
        assert_eq!(buffer[(first, unstage_row)].symbol(), "▸");
        assert_eq!(buffer[(first, unstage_row)].fg, theme.accent);
        assert_eq!(
            buffer[(first, stage_row)].symbol(),
            " ",
            "an unselected row pays for the gutter but draws nothing in it"
        );
    }

    /// The selection says which row; emphasis says what about it. Painting a
    /// foreground over the selected row used to erase the second, so a
    /// selected candidate no longer showed why it matched.
    #[test]
    fn a_selected_row_keeps_the_emphasis_that_says_why_it_matched() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let mut overlay = action_menu_overlay(&mut app, vec![("stage", "row · stage")], 0);
        overlay.rows[0].emphasis = vec![0, 1];
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);

        let (label, row) = find_text(&buffer, "stage").expect("the row");
        assert_eq!(buffer[(label, row)].bg, theme.selection);
        assert_eq!(
            buffer[(label, row)].fg,
            theme.accent,
            "the emphasized character keeps its own colour on the selection"
        );
        assert_eq!(
            buffer[(label + 2, row)].fg,
            theme.foreground,
            "an unemphasized character does not"
        );
    }

    /// Emphasis reaches the terminal as an attribute rather than only as a
    /// colour. A rendered Markdown page is where the distinction is load
    /// bearing: its bold and italic runs may share the document's foreground,
    /// and a theme is entitled to give them no colour of their own.
    #[test]
    fn rendered_markdown_emphasis_is_drawn_with_terminal_attributes() {
        let directory = std::env::temp_dir().join(format!(
            "runyte-ui-markdown-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("notes.md");
        std::fs::write(&path, "# Heading\n\nA **strong** and *soft* claim.\n").unwrap();
        let mut app = App::new(Config::default(), Some(path)).unwrap();
        app.handle_key(crate::input::KeyStroke::char('?')).unwrap();

        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();

        for (needle, modifier) in [
            ("Heading", Modifier::BOLD),
            ("strong", Modifier::BOLD),
            ("soft", Modifier::ITALIC),
        ] {
            let (column, row) = find_text(&buffer, needle).unwrap_or_else(|| {
                panic!("{needle:?} is on the rendered page");
            });
            assert!(
                buffer[(column, row)].modifier.contains(modifier),
                "{needle:?} is drawn without {modifier:?}"
            );
        }
        let (plain, row) = find_text(&buffer, "claim").expect("the unemphasized words");
        assert!(buffer[(plain, row)].modifier.is_empty());

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn a_selected_row_keeps_match_emphasis_in_its_detail_column() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let mut overlay = action_menu_overlay(&mut app, vec![("notes:2", "prefix needle")], 0);
        overlay.rows[0].detail_emphasis = (7..13).collect();
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);

        let (detail, row) = find_text(&buffer, "prefix needle").expect("the detail column");
        for column in detail + 7..detail + 13 {
            assert_eq!(buffer[(column, row)].fg, theme.accent);
            assert!(buffer[(column, row)].modifier.contains(Modifier::BOLD));
        }
        assert_eq!(buffer[(detail, row)].fg, theme.muted);
    }

    /// The same rule through the Ratatui list renderer, which is where it
    /// used to break the other way: `highlight_style` is applied over the
    /// finished row with a patch, so a foreground in it repainted the accent
    /// on the command name and the muted category label alike, and the
    /// selected row was the one row that stopped saying what its parts were.
    #[test]
    fn a_selected_list_row_keeps_the_colours_of_its_columns() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        app.handle_key(crate::input::KeyStroke::char(':')).unwrap();
        for character in "about".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }

        let mut terminal = Terminal::new(TestBackend::new(100, 14)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();

        // The palette is drawn in the editor area, above the interaction line
        // that echoes the same text, so the first hit is the palette's row.
        let (name, row) = find_text(&buffer, ":about").expect("the palette lists the command");
        assert_eq!(
            buffer[(name, row)].bg,
            theme.selection,
            "the only match is the selected row"
        );
        assert_eq!(
            buffer[(name, row)].fg,
            theme.command,
            "the command name keeps the palette's own command colour"
        );

        let (category, _) =
            find_text_in_row(&buffer, "[", row).expect("the palette labels the row's category");
        assert_eq!(
            buffer[(category, row)].fg,
            theme.muted,
            "the category label stays muted on the selected row"
        );
        assert_eq!(buffer[(category, row)].bg, theme.selection);
    }

    #[test]
    fn large_list_viewport_preserves_the_selected_row_and_its_following_section() {
        use crate::picker::{ListPicker, PickerItem};
        let mut app = App::new(Config::default(), None).unwrap();
        let mut picker = ListPicker::new(
            "Large list",
            (0..1_500)
                .map(|index| {
                    PickerItem::new(format!("item-{index:04}"), "detail", index)
                        .with_section(if index < 750 { "First" } else { "Second" })
                })
                .collect(),
        );
        picker.selected = 750;
        app.list = Some(picker);
        let mut terminal = Terminal::new(TestBackend::new(100, 16)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let (column, row) = find_text(buffer, "item-0750").unwrap();
        assert_eq!(buffer[(column, row)].bg, to_tui_color(app.theme.selection));
        assert!(find_text(buffer, "Second").is_some());
        assert!(find_text(buffer, "item-0000").is_none());
        assert!(
            find_text(buffer, "item-0751").is_none(),
            "fresh viewport ends at selection"
        );
    }

    /// The persistent frontend receives the category and command name as one
    /// label, so the snapshot has to identify both semantic runs rather than
    /// asking the renderer to recover them from punctuation.
    #[test]
    fn a_host_frame_command_row_keeps_its_category_and_command_emphasis() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        app.handle_key(crate::input::KeyStroke::char(':')).unwrap();
        for character in "about".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }

        let overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.kind == OverlayKind::CommandPalette)
            .expect("the command palette snapshot");
        let row = overlay.rows.first().expect("the matching command");
        let command_start = row
            .label
            .chars()
            .position(|character| character == ':')
            .expect("the command prefix");
        assert_eq!(row.muted, (0..command_start).collect::<Vec<_>>());
        assert_eq!(
            row.emphasis,
            (command_start..row.label.chars().count()).collect::<Vec<_>>()
        );

        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);
        let (command, rendered_row) = find_text(&buffer, ":about").expect("the command name");
        let (category, _) =
            find_text_in_row(&buffer, "[", rendered_row).expect("the category prefix");
        assert_eq!(buffer[(command, rendered_row)].fg, theme.command);
        assert_eq!(buffer[(category, rendered_row)].fg, theme.muted);
        assert_eq!(buffer[(command, rendered_row)].bg, theme.selection);
        assert_eq!(buffer[(category, rendered_row)].bg, theme.selection);
    }

    /// Reports have a scroll anchor but no actionable selection. They still
    /// use the shared list vocabulary, so their blank marker gutter must not
    /// disappear just because Ratatui receives `selected: None`.
    #[test]
    fn a_standalone_report_reserves_the_selection_gutter_without_a_selection() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.list = Some(
            crate::picker::ListPicker::new(
                "Report",
                vec![crate::picker::PickerItem::new("report-entry", "detail", 0)],
            )
            .as_report(),
        );

        let mut terminal = Terminal::new(TestBackend::new(100, 14)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let (label, row) = find_text(buffer, "report-entry").expect("the report row");
        let (first, _) = overlay_extent(buffer, "Report");
        assert_eq!(label, first + 2, "the report pays for the marker gutter");
        assert_eq!(buffer[(first, row)].symbol(), " ");
        assert_eq!(buffer[(first + 1, row)].symbol(), " ");
    }

    /// Caret-anchored assistance is narrow by design and sits against the
    /// source it describes, so it spends no columns on a gutter. The
    /// background alone still says which candidate is selected.
    #[test]
    fn a_caret_anchored_overlay_marks_its_selection_without_a_gutter() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let mut overlay = action_menu_overlay(&mut app, vec![("alpha", ""), ("beta", "")], 1);
        overlay.kind = OverlayKind::Completion;
        overlay.title = "Complete".to_owned();
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);

        let rendered = buffer
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect::<String>();
        assert!(
            !rendered.contains('▸'),
            "a caret-anchored overlay draws no marker gutter"
        );

        let (label, row) = find_text(&buffer, "beta").expect("the selected candidate");
        let (first, _) = overlay_extent(&buffer, &overlay.title);
        assert_eq!(
            label, first,
            "its label starts at the overlay's first column"
        );
        assert_eq!(buffer[(label, row)].bg, theme.selection);
    }

    /// The screen position of `needle`'s first cell, searched row by row.
    fn find_text(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<(u16, u16)> {
        (0..buffer.area.height).find_map(|y| find_text_in_row(buffer, needle, y))
    }

    /// The same search confined to one row, for text a surface above the row
    /// is entitled to repeat.
    fn find_text_in_row(
        buffer: &ratatui::buffer::Buffer,
        needle: &str,
        y: u16,
    ) -> Option<(u16, u16)> {
        let needle = needle.chars().collect::<Vec<_>>();
        let row = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol().chars().next().unwrap_or(' '))
            .collect::<Vec<_>>();
        row.windows(needle.len())
            .position(|window| window == needle)
            .map(|x| (x as u16, y))
    }

    /// An overlay floats on a ground one step off the pane's, through the
    /// standalone widgets and through the snapshot path an attached client
    /// draws alike, so neither session type shows a popup cut out of its text.
    #[test]
    fn overlays_paint_on_a_ground_of_their_own() {
        let mut app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        assert_ne!(theme.overlay_background, theme.background);
        app.handle_key(crate::input::KeyStroke::char(':')).unwrap();

        // Tall enough that the bottom-anchored palette leaves pane rows above
        // it to compare against.
        let hints = KeyHintState::default();
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let (x, y) = find_text(buffer, "Commands by category").expect("the palette title");
        // The row under the title is the selected one, which carries the
        // selection colour; the one below it shows the popup's own ground.
        assert_eq!(
            buffer[(x, y + 2)].bg,
            theme.overlay_background,
            "an unselected palette row"
        );
        assert_eq!(buffer[(x, 0)].bg, theme.background, "the pane behind it");

        let overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.kind == OverlayKind::CommandPalette)
            .expect("the palette also has a snapshot");
        let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
        terminal
            .draw(|frame| {
                let prepared = app.prepare_view(frame_geometry(frame.area()));
                let snapshot = app.snapshot(&prepared);
                for pane in &snapshot.panes {
                    draw_pane(frame, &theme, snapshot.mode, pane, false);
                }
                draw_snapshot_overlay(frame, &theme, &overlay, &snapshot);
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let (x, y) = find_text(buffer, &overlay.title).expect("the snapshot overlay title");
        assert_eq!(
            buffer[(x, y + 2)].bg,
            theme.overlay_background,
            "an unselected snapshot overlay row"
        );
        assert_eq!(buffer[(x, 0)].bg, theme.background, "the pane behind it");
    }

    #[test]
    fn inactive_panes_use_the_ground_between_the_active_pane_and_overlays() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "active pane\n"));
        app.handle_key(crate::input::KeyStroke::ctrl('w')).unwrap();
        app.handle_key(crate::input::KeyStroke::char('v')).unwrap();

        let theme = TuiTheme::new(&app.theme);
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, 100, 24)));
        let snapshot = app.snapshot(&prepared);
        assert_eq!(snapshot.panes.len(), 2);

        for pane in &snapshot.panes {
            let x = pane.body.x + pane.body.width.saturating_sub(1);
            let y = pane.body.y + pane.body.height.saturating_sub(1);
            let expected = theme.pane_background(pane.active);
            assert_eq!(
                terminal.backend().buffer()[(x, y)].bg,
                expected,
                "pane {} active={}",
                pane.pane_id,
                pane.active
            );
        }
        assert_ne!(theme.background, theme.inactive_background);
        assert_ne!(theme.inactive_background, theme.overlay_background);
    }

    #[test]
    fn terminal_default_cells_follow_their_panes_ground() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let cell = TerminalCell::default();

        assert_eq!(
            terminal_style(&theme, true, &cell).bg,
            Some(theme.background)
        );
        assert_eq!(
            terminal_style(&theme, false, &cell).bg,
            Some(theme.inactive_background)
        );
    }

    #[test]
    fn terminal_cursor_on_either_half_of_an_emoji_highlights_the_whole_glyph() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        for emoji in ["😃", "😶‍🌫️", "❤️"] {
            let mut emulator = crate::terminal::emulator::Emulator::new(4, 1);
            emulator.feed(format!("{emoji}x").as_bytes());
            let mut view = TerminalView {
                revision: 0,
                columns: 4,
                rows: vec![emulator.grid().line(0).unwrap().clone()],
                line_ids: vec![None],
                cursor: None,
                scrollback: 0,
                live: true,
                review: false,
                newer_output: false,
                highlights: Vec::new(),
            };
            for column in [0, 1, 2] {
                view.cursor = Some((0, column));
                for active in [false, true] {
                    let mut terminal = Terminal::new(TestBackend::new(4, 1)).unwrap();
                    // Inspect the composed frame, including spacer styles;
                    // the native frontend reads these without TUI diffing.
                    let frame = terminal
                        .draw(|frame| {
                            draw_terminal(
                                frame,
                                &theme,
                                Mode::Insert,
                                TerminalPane {
                                    active,
                                    ..TerminalPane::default()
                                },
                                &view,
                                frame.area(),
                            );
                        })
                        .unwrap();
                    let buffer = frame.buffer;
                    assert_eq!(buffer[(0, 0)].symbol(), emoji);
                    assert_eq!(buffer[(2, 0)].symbol(), "x");
                    assert_eq!(buffer[(0, 0)].style(), buffer[(1, 0)].style());
                    let lead = if column < 2 { 0 } else { 2 };
                    let other = if column < 2 { 2 } else { 0 };
                    if active {
                        assert_eq!(buffer[(lead, 0)].bg, theme.cursor(Mode::Insert));
                        assert_ne!(buffer[(other, 0)].bg, theme.cursor(Mode::Insert));
                    } else {
                        assert!(buffer[(lead, 0)].modifier.contains(Modifier::UNDERLINED));
                        assert!(!buffer[(other, 0)].modifier.contains(Modifier::UNDERLINED));
                    }
                }
            }
        }
    }

    #[test]
    fn terminal_wide_cell_styles_clip_to_a_smaller_frame_during_resize() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let mut emulator = crate::terminal::emulator::Emulator::new(8, 3);
        emulator.feed("😃xx😶‍🌫️\r\n😃xx😶‍🌫️\r\n😃xx😶‍🌫️".as_bytes());
        let view = TerminalView {
            revision: 0,
            columns: 8,
            rows: (0..3)
                .map(|row| emulator.grid().line(row).unwrap().clone())
                .collect(),
            line_ids: vec![None; 3],
            cursor: Some((0, 1)),
            scrollback: 0,
            live: true,
            review: false,
            newer_output: false,
            highlights: Vec::new(),
        };
        let mut terminal = Terminal::new(TestBackend::new(6, 3)).unwrap();
        let frame = terminal
            .draw(|frame| {
                frame.render_widget(Paragraph::new("######\n#     \n#     "), frame.area());
                draw_terminal(
                    frame,
                    &theme,
                    Mode::Insert,
                    TerminalPane {
                        active: true,
                        ..TerminalPane::default()
                    },
                    &view,
                    TuiRect::new(1, 1, 8, 3),
                );
            })
            .unwrap();
        for x in 0..6 {
            assert_eq!(frame.buffer[(x, 0)].symbol(), "#");
        }
        for y in 1..3 {
            assert_eq!(frame.buffer[(0, y)].symbol(), "#");
            assert_eq!(frame.buffer[(1, y)].symbol(), "😃");
            assert_eq!(frame.buffer[(1, y)].style(), frame.buffer[(2, y)].style());
            assert_eq!(frame.buffer[(5, y)].symbol(), " ", "clipped wide glyph");
        }
        assert_eq!(frame.buffer[(1, 1)].bg, theme.cursor(Mode::Insert));
    }

    #[test]
    fn active_terminal_cursor_uses_the_theme_color_for_each_mode() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let cell = TerminalCell {
            character: 'x',
            foreground: crate::terminal::Color::Rgb(1, 2, 3),
            background: crate::terminal::Color::Rgb(4, 5, 6),
            attributes: crate::terminal::Attributes::REVERSE,
            ..TerminalCell::default()
        };
        let view = TerminalView {
            revision: 0,
            columns: 1,
            rows: vec![vec![cell]],
            line_ids: vec![None],
            cursor: Some((0, 0)),
            scrollback: 0,
            live: true,
            review: false,
            newer_output: false,
            highlights: Vec::new(),
        };

        for mode in [
            Mode::Normal,
            Mode::Insert,
            Mode::Replace,
            Mode::Select,
            Mode::Command,
        ] {
            let line = terminal_line(
                &theme,
                mode,
                TerminalPane {
                    active: true,
                    dimmed: false,
                    native_cursor: false,
                },
                &view,
                0,
                &view.rows[0],
            );
            let style = line.spans[0].style;
            assert_eq!(
                style.fg,
                Some(theme.background),
                "{} foreground",
                mode.label()
            );
            assert_eq!(
                style.bg,
                Some(theme.cursor(mode)),
                "{} background",
                mode.label()
            );
            assert!(
                !style.add_modifier.contains(Modifier::REVERSED),
                "the child's reverse attribute masked the {} cursor",
                mode.label()
            );
        }
    }

    #[test]
    fn a_dimmed_terminal_grays_the_childs_colours_but_not_its_caret() {
        let app = App::new(Config::default(), None).unwrap();
        let theme = TuiTheme::new(&app.theme);
        let cell = |character: char| TerminalCell {
            character,
            foreground: crate::terminal::Color::Rgb(1, 2, 3),
            background: crate::terminal::Color::Rgb(4, 5, 6),
            ..TerminalCell::default()
        };
        let view = TerminalView {
            revision: 0,
            columns: 2,
            rows: vec![vec![cell('x'), cell('y')]],
            line_ids: vec![None],
            cursor: Some((0, 0)),
            scrollback: 0,
            live: true,
            review: false,
            newer_output: false,
            highlights: Vec::new(),
        };

        let line = terminal_line(
            &theme,
            Mode::Command,
            TerminalPane {
                active: true,
                dimmed: true,
                native_cursor: false,
            },
            &view,
            0,
            &view.rows[0],
        );
        // A terminal is pane content like any other, so a prompt grays the
        // child's own colours too.
        assert_eq!(line.spans[1].style.fg, Some(theme.jump_text_muted));
        // The caret is rebuilt after the dim and still names the mode.
        assert_eq!(line.spans[0].style.bg, Some(theme.cursor_command));

        let bright = terminal_line(
            &theme,
            Mode::Command,
            TerminalPane {
                active: true,
                dimmed: false,
                native_cursor: false,
            },
            &view,
            0,
            &view.rows[0],
        );
        assert_eq!(
            bright.spans[1].style.fg,
            Some(ratatui::style::Color::Rgb(1, 2, 3))
        );
    }

    #[cfg(unix)]
    #[test]
    fn list_manager_action_overlay_is_drawn_above_its_list() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-workspace-actions-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let mut app = App::new(Config::default(), Some(root.clone())).unwrap();
        app.enable_persistent_session();
        app.execute(crate::command::parse_named_command("sl", None).unwrap())
            .unwrap();
        app.apply_workspace_event(crate::workspace::WorkspaceEvent::Refreshed {
            generation: 1,
            result: Ok(vec![crate::workspace::WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                number: None,
                last_active_unix_seconds: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("project".to_owned()),
                project_root: root.clone(),
                running: false,
                incompatible_protocol: None,
                unsaved_buffers: None,
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: None,
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            }]),
        });
        app.handle_key(crate::input::KeyStroke::plain(crate::input::KeyCode::Tab))
            .unwrap();

        let screen = rendered(&mut app, 90, 24);
        assert!(
            screen.contains("Attach to this persistent session"),
            "{screen}"
        );
        assert!(
            screen.contains("Change this persistent session"),
            "{screen}"
        );
        // A stopped row offers Forget, and neither way of stopping. The bare
        // `Close` label is too generic to test for, so each absent action is
        // named by its own description.
        assert!(
            screen.contains("Remove this stopped session's visited-history record"),
            "{screen}"
        );
        assert!(!screen.contains("Stop this persistent session"), "{screen}");
        assert!(!screen.contains("Force close"), "{screen}");
        assert!(
            !screen.contains("End protected buffers, waiters, and live terminals"),
            "{screen}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn session_manager_draws_column_headers_in_standalone_and_attached_frames() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-session-columns-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let current = root.join("current");
        std::fs::create_dir_all(&current).unwrap();
        let current = current.canonicalize().unwrap();
        let mut app = App::new(Config::default(), Some(current.clone())).unwrap();
        app.enable_persistent_session();
        app.execute(crate::command::parse_named_command("sl", None).unwrap())
            .unwrap();
        app.apply_workspace_event(crate::workspace::WorkspaceEvent::Refreshed {
            generation: 1,
            result: Ok(vec![crate::workspace::WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                number: Some(1),
                last_active_unix_seconds: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("current".to_owned()),
                project_root: current,
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: None,
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: None,
                open_buffers: None,
                git: Some(crate::git::WorkspaceGitFacts {
                    branch: Some("main".to_owned()),
                    worktree: None,
                    remote: None,
                }),
                attachment: None,
                missing_directory: false,
            }]),
        });

        let assert_headings = |screen: &str| {
            for heading in ["No. Name", "Branch  Path", "Last active", "Status"] {
                assert!(
                    screen.contains(heading),
                    "{heading:?} missing from {screen}"
                );
            }
        };
        app.list.as_mut().unwrap().show_preview = false;
        assert_headings(&rendered(&mut app, 160, 24));

        let mut overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.title.starts_with("Sessions"))
            .unwrap();
        // Give the attached renderer's list the full overlay width so this
        // assertion checks all headings, not the deliberate preview clipping.
        overlay.show_preview = false;
        let theme = TuiTheme::new(&app.theme);
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);
        let attached = buffer
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect::<String>();
        assert_headings(&attached);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_list_legend_gives_way_before_any_row() {
        // Room for everything, including the blank line above the legend.
        assert_eq!(legend_height(2, 10, 5), 3);
        // Room for the rows and the legend only: the blank line goes first.
        assert_eq!(legend_height(2, 7, 5), 2);
        // Showing the legend would hide a row, so it is not shown.
        assert_eq!(legend_height(2, 6, 5), 0);
        assert_eq!(legend_height(0, 10, 5), 0);

        let legend = [
            OverlayAction::new("Ctrl-n/Ctrl-p", "move"),
            OverlayAction::new("Ctrl-t", "preview"),
        ];
        assert_eq!(
            legend_lines(&legend, 80),
            ["Ctrl-n/Ctrl-p move · Ctrl-t preview"]
        );
        assert_eq!(
            legend_lines(&legend, 20),
            ["Ctrl-n/Ctrl-p move", "Ctrl-t preview"]
        );
    }

    #[test]
    fn an_overlong_destination_name_keeps_its_file_name() {
        // An ellipsis never cuts an emoji sequence apart.
        let family = "👨\u{200D}👩\u{200D}👧\u{200D}👦";
        let label = format!("* [file]  {}", family.repeat(20));
        let kept = elided_label(&label, Some(10), 30)
            .into_iter()
            .map(|(_, character)| character)
            .collect::<String>();
        assert!(kept.contains('…'));
        for piece in kept[10..].split('…') {
            let piece = piece.trim_end();
            assert_eq!(
                piece.chars().count() % 7,
                0,
                "{piece:?} holds part of an emoji"
            );
        }
        assert_eq!(crate::grapheme::str_width(&kept), 30);
        let spans = join_clusters(
            family
                .chars()
                .map(|character| Span::raw(character.to_string())),
        );
        assert_eq!(spans.len(), 1);

        let drawn = |label: &str, from, budget| {
            elided_label(label, from, budget)
                .into_iter()
                .map(|(_, character)| character)
                .collect::<String>()
        };
        // Shortened labels fill their budget exactly, so rows stay aligned.
        assert_eq!(
            drawn("* [file]  a/b/notes.txt", Some(10), 20)
                .chars()
                .count(),
            20
        );
        let drawn = |label: &str, from, budget| drawn(label, from, budget).trim_end().to_owned();
        let label = "* [file]  /tmp/claude-1000/claude-prompt-8e15.md";
        // It fits: nothing changes.
        assert_eq!(drawn(label, Some(10), 80), label);
        // It does not: the middle of the name goes, TYPE and the file name stay.
        assert_eq!(
            drawn(label, Some(10), 36),
            "* [file]  /tmp…claude-prompt-8e15.md"
        );
        // A file name wider than the room keeps its end.
        assert_eq!(drawn(label, Some(10), 20), "* [file]  …t-8e15.md");
        // Without a place to shorten, clipping is the renderer's.
        assert_eq!(drawn(label, None, 20), label);
        // Alignment padding goes before any of the name does.
        assert_eq!(
            drawn("* [file]  a/notes.txt      ", Some(10), 22),
            "* [file]  a/notes.txt"
        );
        assert_eq!(
            drawn("* [file]  abc/notes.txt    ", Some(10), 20),
            "* [file]  …notes.txt"
        );
        // Positions survive so emphasis and tints still land where they were.
        let kept = elided_label(label, Some(10), 36);
        assert_eq!(kept[10], (Some(10), '/'));
        assert_eq!(kept[14], (None, '…'));
        assert_eq!(kept.last(), Some(&(Some(label.chars().count() - 1), 'd')));
    }

    #[cfg(windows)]
    #[test]
    fn an_overlong_windows_destination_keeps_its_prefix_and_file_name() {
        let label = r"* [file]  C:\long-directory\nested\notes.txt";
        let drawn = elided_label(label, Some(10), 30)
            .into_iter()
            .map(|(_, character)| character)
            .collect::<String>();
        assert!(drawn.starts_with(r"* [file]  C:\"), "{drawn}");
        assert!(drawn.contains('…'), "{drawn}");
        assert!(drawn.ends_with("notes.txt"), "{drawn}");
        assert_eq!(drawn.width(), 30);
    }

    #[test]
    fn a_rendered_page_with_a_long_title_leaves_names_visible_in_destination_lists() {
        let directory = std::env::temp_dir().join(format!(
            "runyte-ui-rendered-destination-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("claude-prompt-2d112e7d-f797-456b-8312-38d01f3e658b.md");
        std::fs::write(&path, "# Prompt\n").unwrap();
        let mut app = App::new(Config::default(), Some(path)).unwrap();
        app.handle_key(crate::input::KeyStroke::char('?')).unwrap();
        app.handle_key(crate::input::KeyStroke::char('?')).unwrap();
        let theme = TuiTheme::new(&app.theme);

        for buffer_only in [false, true] {
            if buffer_only {
                app.open_buffer_picker();
            } else {
                app.handle_key(crate::input::KeyStroke::char(' ')).unwrap();
                app.handle_key(crate::input::KeyStroke::char('n')).unwrap();
            }
            let check = |buffer: &ratatui::buffer::Buffer, width: u16| {
                let rows = buffer
                    .content
                    .chunks(usize::from(width))
                    .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
                    .collect::<Vec<_>>();
                let heading = rows.iter().find(|row| row.contains("TYPE")).unwrap();
                assert!(heading.contains("NAME"), "{heading}");
                for kind in ["[file]", "[rendered]"] {
                    let row = rows.iter().find(|row| row.contains(kind)).unwrap();
                    assert!(row.contains(".md"), "{row}");
                }
            };

            let mut terminal = Terminal::new(TestBackend::new(200, 24)).unwrap();
            let hints = KeyHintState::default();
            terminal
                .draw(|frame| render_test_frame(frame, &mut app, &hints))
                .unwrap();
            check(terminal.backend().buffer(), 200);

            let overlay = app
                .overlay_snapshots()
                .into_iter()
                .find(|overlay| overlay.column_header.is_some())
                .unwrap();
            check(&draw_overlay_alone(&mut app, &theme, &overlay), 100);
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn destination_rows_colour_their_type_and_state_in_both_renderers() {
        let directory = std::env::temp_dir().join(format!(
            "runyte-ui-destination-tints-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let nested = directory.join("a-rather-long-directory-name/that-keeps-going");
        std::fs::create_dir_all(&nested).unwrap();
        let path = nested.join("notes.txt");
        std::fs::write(&path, "notes").unwrap();
        let mut app = App::new(Config::default(), Some(path)).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "edited "));
        app.open_buffer_picker();
        let theme = TuiTheme::new(&app.theme);

        let check = |buffer: &ratatui::buffer::Buffer, width: u16| {
            let screen = buffer
                .content
                .iter()
                .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
                .collect::<String>();
            let row = screen
                .find("[file]")
                .map(|index| screen[..index].chars().count() / usize::from(width))
                .unwrap_or_else(|| panic!("no [file] row in {screen}"));
            let line = (0..width)
                .map(|x| buffer[(x, row as u16)].clone())
                .collect::<Vec<_>>();
            let text = line
                .iter()
                .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
                .collect::<String>();
            let at = |needle: &str| text.find(needle).map(|index| text[..index].chars().count());
            let kind = at("[file]").unwrap();
            assert_eq!(line[kind].fg, theme.destination_file, "{text}");
            let flag = at("[+]").unwrap_or_else(|| panic!("{text}"));
            assert_eq!(line[flag].fg, theme.change_modified, "{text}");
            assert!(text.contains("notes.txt"), "the file name survives: {text}");
            assert!(
                text.contains('…'),
                "the middle of the path gave way: {text}"
            );
        };

        // The local renderer, narrow enough that the path cannot fit.
        let mut terminal = Terminal::new(TestBackend::new(72, 20)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        check(terminal.backend().buffer(), 72);

        // The attached renderer, from the snapshot.
        let overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.title.starts_with("Buffers — "))
            .unwrap();
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);
        check(&buffer, 100);

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn session_manager_pins_its_key_legend_below_the_rows_in_both_renderers() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-session-legend-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let current = root.join("current");
        std::fs::create_dir_all(&current).unwrap();
        let current = current.canonicalize().unwrap();
        let mut app = App::new(Config::default(), Some(current.clone())).unwrap();
        app.enable_persistent_session();
        app.execute(crate::command::parse_named_command("sl", None).unwrap())
            .unwrap();
        app.apply_workspace_event(crate::workspace::WorkspaceEvent::Refreshed {
            generation: 1,
            result: Ok(vec![crate::workspace::WorkspaceRow {
                publication_key: None,
                unread_terminals: None,
                terminal_bell: None,
                number: Some(1),
                last_active_unix_seconds: None,
                id: "aaaaaaaaaaaaaaaa".to_owned(),
                name: Some("current".to_owned()),
                project_root: current,
                running: true,
                incompatible_protocol: None,
                unsaved_buffers: None,
                pending_wait_requests: None,
                plugin_jobs: None,
                activity_leases: None,
                activities: Vec::new(),
                live_terminals: None,
                terminal_sessions: None,
                terminal_line_activity_unix_seconds: None,
                interactive_attached: None,
                open_buffers: None,
                git: None,
                attachment: None,
                missing_directory: false,
            }]),
        });
        app.list.as_mut().unwrap().show_preview = false;

        let row_of = |screen: &str, width: usize, needle: &str| {
            screen
                .find(needle)
                .map(|index| screen[..index].chars().count() / width)
                .unwrap_or_else(|| panic!("{needle:?} missing from {screen}"))
        };
        let screen = rendered(&mut app, 160, 24);
        assert!(screen.contains("Sessions · Enter open · Tab actions · Esc close"));
        assert!(!screen.contains("Ctrl-t toggle preview"));
        let legend = row_of(&screen, 160, "1-9 attach · Ctrl-o open directory…");
        assert!(legend > row_of(&screen, 160, "current"));
        // Pinned to the bottom: only the border lies below the legend.
        let border = row_of(&screen, 160, "└");
        assert!(legend + 3 >= border, "legend {legend}, border {border}");

        let overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.title.starts_with("Sessions"))
            .unwrap();
        let theme = TuiTheme::new(&app.theme);
        let buffer = draw_overlay_alone(&mut app, &theme, &overlay);
        let attached = buffer
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect::<String>();
        let legend = row_of(&attached, 100, "Ctrl-n/Ctrl-p move");
        assert!(legend > row_of(&attached, 100, "current"));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn session_activity_survives_preview_width_clipping() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-session-activity-width-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let current = root.join("current");
        std::fs::create_dir_all(&current).unwrap();
        let current = current.canonicalize().unwrap();
        let other = root.join("a-very-long-workspace-directory-that-would-clip-the-final-column");
        std::fs::create_dir_all(&other).unwrap();
        let other = other.canonicalize().unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut app = App::new(Config::default(), Some(current.clone())).unwrap();
        app.enable_persistent_session();
        app.execute(crate::command::parse_named_command("sl", None).unwrap())
            .unwrap();
        app.apply_workspace_event(crate::workspace::WorkspaceEvent::Refreshed {
            generation: 1,
            result: Ok(vec![
                crate::workspace::WorkspaceRow {
                    publication_key: None,
                    unread_terminals: None,
                    terminal_bell: None,
                    number: None,
                    last_active_unix_seconds: None,
                    id: "aaaaaaaaaaaaaaaa".to_owned(),
                    name: Some("current-workspace-with-a-long-name".to_owned()),
                    project_root: current,
                    running: true,
                    incompatible_protocol: None,
                    unsaved_buffers: None,
                    pending_wait_requests: None,
                    plugin_jobs: None,
                    activity_leases: None,
                    activities: Vec::new(),
                    live_terminals: Some(1),
                    terminal_sessions: Some(1),
                    terminal_line_activity_unix_seconds: Some(
                        now - crate::workspace::TERMINAL_OUTPUT_QUIET_INTERVAL.as_secs(),
                    ),
                    interactive_attached: None,
                    open_buffers: None,
                    git: Some(crate::git::WorkspaceGitFacts {
                        branch: Some("feature/current-branch-is-long".to_owned()),
                        worktree: None,
                        remote: None,
                    }),
                    attachment: None,
                    missing_directory: false,
                },
                crate::workspace::WorkspaceRow {
                    publication_key: None,
                    unread_terminals: None,
                    terminal_bell: None,
                    number: None,
                    last_active_unix_seconds: Some(now - 5 * 24 * 60 * 60 + 30),
                    id: "bbbbbbbbbbbbbbbb".to_owned(),
                    name: Some("archived-workspace-with-a-long-name".to_owned()),
                    project_root: other,
                    running: false,
                    incompatible_protocol: None,
                    unsaved_buffers: None,
                    pending_wait_requests: None,
                    plugin_jobs: None,
                    activity_leases: None,
                    activities: Vec::new(),
                    live_terminals: None,
                    terminal_sessions: None,
                    terminal_line_activity_unix_seconds: None,
                    interactive_attached: None,
                    open_buffers: None,
                    git: Some(crate::git::WorkspaceGitFacts {
                        branch: Some("feature/archived-branch-is-long".to_owned()),
                        worktree: None,
                        remote: None,
                    }),
                    attachment: None,
                    missing_directory: false,
                },
            ]),
        });

        let screen = rendered(&mut app, 120, 24);
        assert!(screen.contains("5days ago"), "{screen}");
        assert!(screen.contains("QUIET"), "{screen}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_session_list_grays_out_stopped_rows_and_leaves_running_ones_bright() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-stopped-sessions-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        // The light theme is the one whose dimming role is a distinct colour
        // rather than a second name for `muted`.
        let config = Config {
            theme: Some("light".into()),
            ..Config::default()
        };
        let theme = config.resolve_theme("light").unwrap();
        let mut app = App::new(config, Some(root.clone())).unwrap();
        app.enable_persistent_session();
        app.execute(crate::command::parse_named_command("sl", None).unwrap())
            .unwrap();
        // The running row sorts first and keeps the selection, so the stopped
        // one below it is compared without the highlight in the way.
        app.apply_workspace_event(crate::workspace::WorkspaceEvent::Refreshed {
            generation: 1,
            result: Ok(vec![
                crate::workspace::WorkspaceRow {
                    publication_key: None,
                    unread_terminals: None,
                    terminal_bell: None,
                    number: None,
                    last_active_unix_seconds: None,
                    id: "aaaaaaaaaaaaaaaa".to_owned(),
                    name: Some("zzzz".to_owned()),
                    project_root: root.clone(),
                    running: true,
                    incompatible_protocol: None,
                    unsaved_buffers: None,
                    pending_wait_requests: None,
                    plugin_jobs: None,
                    activity_leases: None,
                    activities: Vec::new(),
                    live_terminals: None,
                    terminal_sessions: None,
                    terminal_line_activity_unix_seconds: None,
                    interactive_attached: None,
                    open_buffers: None,
                    git: None,
                    attachment: None,
                    missing_directory: false,
                },
                crate::workspace::WorkspaceRow {
                    publication_key: None,
                    unread_terminals: None,
                    terminal_bell: None,
                    number: None,
                    last_active_unix_seconds: None,
                    id: "bbbbbbbbbbbbbbbb".to_owned(),
                    name: Some("qqqq".to_owned()),
                    project_root: root.join("archive"),
                    running: false,
                    incompatible_protocol: None,
                    unsaved_buffers: None,
                    pending_wait_requests: None,
                    plugin_jobs: None,
                    activity_leases: None,
                    activities: Vec::new(),
                    live_terminals: None,
                    terminal_sessions: None,
                    terminal_line_activity_unix_seconds: None,
                    interactive_attached: None,
                    open_buffers: None,
                    git: None,
                    attachment: None,
                    missing_directory: false,
                },
            ]),
        });

        let hints = KeyHintState::default();
        const WIDTH: usize = 90;
        let mut terminal = Terminal::new(TestBackend::new(WIDTH as u16, 14)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        // Locate the name inside the bordered manager. The same session name
        // also appears in the global strip, whose subdued styling is a
        // different semantic surface from the running manager row.
        let cells = terminal.backend().buffer().content.clone();
        let row_colors = |name: &str| {
            let row = cells
                .chunks(WIDTH)
                .find(|row| {
                    row.iter()
                        .map(|cell| cell.symbol())
                        .collect::<String>()
                        .contains(name)
                        && row.iter().any(|cell| cell.symbol() == "│")
                })
                .unwrap_or_else(|| panic!("{name} should be listed"));
            let symbols = row
                .iter()
                .map(|cell| cell.symbol().to_owned())
                .collect::<Vec<_>>();
            let start = (0..symbols.len())
                .find(|index| {
                    symbols[*index..]
                        .iter()
                        .take(name.chars().count())
                        .cloned()
                        .collect::<String>()
                        == name
                })
                .unwrap();
            let label = row[start..start + name.chars().count()]
                .iter()
                .map(|cell| cell.style().fg)
                .collect::<Vec<_>>();
            // The preview column shares the terminal row, so the detail is read
            // only up to the rule that separates the two columns.
            let detail_start = start + name.chars().count();
            let separator = symbols[detail_start..]
                .iter()
                .position(|symbol| symbol == "│")
                .map_or(symbols.len(), |offset| detail_start + offset);
            let detail = row[detail_start..separator]
                .iter()
                .filter(|cell| !cell.symbol().trim().is_empty())
                .map(|cell| cell.style().fg)
                .collect::<Vec<_>>();
            (label, detail)
        };

        let (running, running_detail) = row_colors("zzzz");
        assert!(
            running
                .iter()
                .all(|color| *color == Some(to_tui_color(theme.foreground))),
            "the selected running session keeps the highlight's full weight: {running:?}"
        );
        // The Git columns are the muted half of a row in either renderer, and
        // a running row's are muted rather than dimmed.
        assert!(
            !running_detail.is_empty()
                && running_detail
                    .iter()
                    .all(|color| *color == Some(to_tui_color(theme.muted))),
            "a running row's Git columns use the muted role: {running_detail:?}"
        );
        let (stopped, stopped_detail) = row_colors("qqqq");
        // A dormant row recedes whole: its name and its Git columns both take
        // the dimming role, rather than the columns staying at full weight
        // beside a receded name.
        assert!(
            stopped
                .iter()
                .chain(&stopped_detail)
                .all(|color| *color == Some(to_tui_color(theme.jump_text_muted))),
            "a stopped session uses the dimming role: {stopped:?} {stopped_detail:?}"
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn command_palette_labels_categories_and_leaves_out_unavailable_rows() {
        let render = |app: &mut App| {
            let backend = TestBackend::new(100, 12);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| render_test_frame(frame, app, &KeyHintState::default()))
                .unwrap();
            terminal.backend().buffer().clone()
        };
        let text = |buffer: &ratatui::buffer::Buffer| -> String {
            buffer
                .content
                .iter()
                .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
                .collect()
        };
        let mut app = App::new(Config::default(), None).unwrap();
        for character in ":outline".chars() {
            app.handle_key(crate::input::KeyStroke::new(
                crate::input::KeyCode::Char(character),
                crate::input::Modifiers::NONE,
            ))
            .unwrap();
        }

        // A scratch buffer has no syntax tree, so the outline is not offered
        // at all rather than offered dimmed with a reason.
        let buffer = render(&mut app);
        let rendered = text(&buffer);
        assert!(rendered.contains("No matching commands"), "{rendered}");
        assert!(!rendered.contains("[Syntax"), "{rendered}");
        assert!(!rendered.contains("unavailable"));

        app.command = "zen".to_owned();
        app.command_cursor = 3;
        let buffer = render(&mut app);
        let rendered = text(&buffer);
        assert!(rendered.contains("[View"), "{rendered}");
        assert!(
            !rendered.contains("aliases"),
            "no other spellings, no aliases clause"
        );
        let (name, row) = find_text(&buffer, ":zen").expect("the palette lists the command");
        let theme = TuiTheme::new(&app.theme);
        assert_eq!(buffer[(name, row)].fg, theme.command);
    }

    #[test]
    fn filesystem_plan_confirmation_lists_actions_and_safe_choices() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-fs-plan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let snapshot = crate::fs_plan::DirectorySnapshot::read(&root).unwrap();
        let plan = crate::fs_plan::FsPlan::build(
            root.clone(),
            snapshot,
            vec![crate::fs_plan::DesiredEntry::create(
                "new-file",
                crate::fs_plan::EntryKind::File,
            )],
        )
        .unwrap();
        let mut app = App::new(Config::default(), None).unwrap();
        app.fs_confirmation = Some(crate::app::FsConfirmation {
            origin: crate::app::FsConfirmationOrigin::Explorer { buffer: 0 },
            plan,
            selected: 0,
        });

        let screen = rendered(&mut app, 100, 24);

        assert!(screen.contains("Filesystem plan"));
        assert!(screen.contains("create new-file"));
        assert!(screen.contains("trash deletes"));
        assert!(screen.contains("permanently delete"));
        assert!(!root.join("new-file").exists());
        std::fs::remove_dir(root).unwrap();
    }

    /// A grant review as the host opens it, with its longest notes.
    fn grant_review(app: &mut App) {
        use crate::app::context_access::{Detail, Grant, Surface, label};
        let details = vec![
            Detail::value("Identity", label("agent")),
            Detail::value("Workspace", label("/home/user/code/runyte")),
            Detail::value(
                "Status",
                "Not granted; apply the selected permissions below".into(),
            ),
            Detail::value("Connected", "0 reader(s) for this identity".into()),
            Detail::note(
                "Use the same --identity in runyte mcp. Agent start order is flexible. Changes apply at once to running agents.",
            ),
            Detail::note(
                "Read covers every buffer and terminal here, unsaved text and terminal history included, and the agent channel.",
            ),
            Detail::note(
                "Write lets agents edit buffers and type into any terminal here, shells and other agents' prompts included, and press Enter there. Agents cannot type where you typed in the last 10 seconds, and an Enter is dropped if you type first. Grant it for a job, then turn it off.",
            ),
            Detail::excerpt("Last call", &"agent: terminal.read t:1 ".repeat(8)),
        ];
        app.context_ui.surface = Some(Surface::new(
            Grant {
                identity: "agent".into(),
                permissions: [crate::workspace::context::wire::Permission::Read].into(),
                remember: false,
            },
            "MCP permissions".into(),
            details,
            app.plugins.attachment_generation,
        ));
    }

    #[test]
    fn the_grant_review_shows_both_permissions_and_its_choices_in_the_smallest_editor() {
        let mut app = App::new(Config::default(), None).unwrap();
        grant_review(&mut app);
        app.note_context_frame(80, 22, 1);
        app.note_context_presented(1);
        let overlay = app.context_overlay().unwrap();
        let labels = overlay
            .rows
            .iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>();
        assert!(labels[0].starts_with("1 [x] Read"), "{labels:?}");
        assert!(labels[1].starts_with("2 [ ] Write"), "{labels:?}");
        assert!(labels.contains(&"Apply permissions"));
        let screen = rendered(&mut app, 80, 24);
        for label in ["1 [x] Read", "2 [ ] Write", "Reject", "Apply permissions"] {
            assert!(screen.contains(label), "{label} in {screen:?}");
        }
    }

    #[test]
    fn a_scrolling_grant_review_with_its_refusal_fits_beside_the_session_strip() {
        let mut app = App::new(Config::default(), None).unwrap();
        grant_review(&mut app);
        // 80 x 22 editor area, one row of it taken by the session strip.
        app.note_context_frame_in(80, 22, 21, 1);
        app.note_context_presented(1);
        app.context_ui.surface.as_mut().unwrap().accept_selected = true;
        let overlay = app.context_overlay().unwrap();
        let area = confirmation_overlay_area(
            Rect {
                x: 0,
                y: 0,
                width: 80,
                height: 21,
            },
            &overlay,
        );
        assert!(
            usize::from(area.height) >= overlay.rows.len() + 2,
            "every row and the border: {area:?}"
        );
        let screen = rendered(&mut app, 80, 23);
        for row in &overlay.rows {
            assert!(
                screen.contains(row.label.as_str()),
                "{:?} in {screen:?}",
                row.label
            );
        }
    }

    #[test]
    fn standalone_render_draws_the_shared_confirmation_overlay() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-confirmation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("kept.txt"), "kept\n").unwrap();
        let mut app = App::new(Config::default(), Some(root.clone())).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "invented.txt\n"));
        let invocation = crate::command::parse_colon_command("reload").unwrap();

        assert!(matches!(
            app.execute(invocation).unwrap(),
            crate::app::CommandOutcome::Confirmation(_)
        ));
        let overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.kind == OverlayKind::Confirmation)
            .unwrap();
        let area = confirmation_overlay_area(
            Rect {
                x: 0,
                y: 0,
                width: 120,
                height: 22,
            },
            &overlay,
        );

        assert_eq!(area.height, 5, "three sentences plus the border");
        assert!(
            area.width < 80,
            "short confirmations stay compact: {area:?}"
        );
        let screen = rendered(&mut app, 120, 24);

        assert!(screen.contains("Discard directory edits"), "{screen:?}");
        assert!(screen.contains("Enter discard and refresh"), "{screen:?}");
        assert!(
            screen.contains("Discard unsaved directory edits"),
            "{screen:?}"
        );
        assert!(screen.contains("Esc cancel"), "{screen:?}");
        assert!(root.join("kept.txt").exists());
        assert!(!root.join("invented.txt").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn long_filesystem_plan_keeps_a_review_cursor_and_explicit_bounds() {
        let root = std::env::temp_dir().join(format!(
            "runyte-ui-long-fs-plan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let snapshot = crate::fs_plan::DirectorySnapshot::read(&root).unwrap();
        let desired = (0..40)
            .map(|row| {
                crate::fs_plan::DesiredEntry::create(
                    format!("entry-{row:02}"),
                    crate::fs_plan::EntryKind::File,
                )
            })
            .collect();
        let plan = crate::fs_plan::FsPlan::build(root.clone(), snapshot, desired).unwrap();
        let mut app = App::new(Config::default(), None).unwrap();
        app.fs_confirmation = Some(crate::app::FsConfirmation {
            origin: crate::app::FsConfirmationOrigin::Explorer { buffer: 0 },
            plan,
            selected: 0,
        });

        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::End,
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        let overlay = app
            .overlay_snapshots()
            .into_iter()
            .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::FilesystemConfirmation)
            .unwrap();
        assert_eq!(overlay.total_rows, 40);
        assert_eq!(overlay.scroll_anchor, Some(39));
        assert_eq!(app.fs_confirmation.as_ref().unwrap().selected, 39);
        let screen = rendered(&mut app, 70, 12);
        assert!(screen.contains("40/40"));
        assert!(screen.contains("entry-39"));

        let mut terminal = Terminal::new(TestBackend::new(70, 12)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let (entry, row) = find_text(buffer, "entry-39").expect("the selected operation");
        let marker = (0..entry)
            .rev()
            .find(|column| buffer[(*column, row)].symbol() == "▸")
            .expect("the filesystem selection marker");
        assert_eq!(buffer[(marker, row)].fg, TuiTheme::new(&app.theme).accent);
        std::fs::remove_dir(root).unwrap();
    }

    #[test]
    fn search_prompt_uses_search_prefix_without_command_palette() {
        let backend = TestBackend::new(100, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default(), None).unwrap();
        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Char('/'),
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Char('α'),
            crate::input::Modifiers::NONE,
        ))
        .unwrap();

        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();

        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect();
        assert!(rendered.contains("search (regex): α"));
        assert!(!rendered.contains("Commands"));
    }

    #[test]
    fn normal_snapshot_surface_renders_at_narrow_normal_and_wide_sizes() {
        for (width, height) in [(12, 8), (80, 24), (160, 40)] {
            let mut app = App::new(Config::default(), None).unwrap();
            app.buffers[0].apply(&Transaction::insert(0, "alpha\nbeta"));

            let screen = rendered(&mut app, width, height);

            assert!(screen.contains("alpha"), "{width}x{height}: {screen:?}");
            assert!(screen.contains("beta"), "{width}x{height}: {screen:?}");
        }
    }

    /// Renders once and returns the screen as text, so a test can assert what
    /// a person would see.
    fn rendered(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, app, &hints))
            .unwrap();
        terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect()
    }

    #[test]
    fn normal_view_preparation_is_idempotent_and_render_is_immutable() {
        let mut config = Config::default();
        config.editor.scroll_offset = 2;
        let mut app = App::new(config, None).unwrap();
        let content = (0..80)
            .map(|row| format!("line {row}"))
            .collect::<Vec<_>>()
            .join("\n");
        app.buffers[0].apply(&Transaction::insert(0, &content));
        let offset = app.buffers[0].offset_of(Position::new(60, 0));
        let pane = app.panes.get_mut(&0).unwrap();
        pane.selection = Selection::point(offset);
        pane.scroll_col = 20;

        assert_preparation_is_idempotent_and_render_is_immutable(&mut app, 80, 24);

        assert_eq!(app.areas.len(), 1);
        assert!(app.active().scroll_row > 0);
        assert_eq!(app.active().scroll_col, 0);
        assert!(app.active().wrap_width > 1);
    }

    #[test]
    fn wrapped_split_view_preparation_is_idempotent_and_render_is_immutable() {
        let mut config = Config::default();
        config.editor.soft_wrap = true;
        config.editor.line_numbers = false;
        config.editor.scroll_offset = 1;
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(
            0,
            "alpha bravo charlie delta echo foxtrot\nsecond long wrapped line\nlast",
        ));
        for character in [' ', 'w', 'v'] {
            app.handle_key(crate::input::KeyStroke::new(
                crate::input::KeyCode::Char(character),
                crate::input::Modifiers::NONE,
            ))
            .unwrap();
        }
        let offset = app.buffers[0].offset_of(Position::new(1, 12));
        for pane in app.panes.values_mut() {
            pane.selection = Selection::point(offset);
            pane.scroll_row = usize::MAX;
            pane.scroll_wrap = usize::MAX;
            pane.scroll_col = 7;
        }

        assert_preparation_is_idempotent_and_render_is_immutable(&mut app, 40, 12);

        assert_eq!(app.areas.len(), 2);
        assert!(app.panes.values().all(|pane| pane.scroll_col == 0));
        assert!(app.panes.values().all(|pane| pane.wrap_width > 1));
    }

    #[test]
    fn tiny_pane_preparation_preserves_existing_viewport_values() {
        let mut app = App::new(Config::default(), None).unwrap();
        let pane = app.panes.get_mut(&0).unwrap();
        pane.scroll_row = 7;
        pane.scroll_wrap = 3;
        pane.scroll_col = 11;
        pane.wrap_width = 19;
        let before = ViewFingerprint::capture(&app);
        let geometry = FrameGeometry {
            screen: Rect {
                x: 0,
                y: 0,
                width: 2,
                height: 4,
            },
            editor: Rect {
                x: 0,
                y: 0,
                width: 2,
                height: 2,
            },
            status: Rect {
                x: 0,
                y: 2,
                width: 2,
                height: 1,
            },
            message: Rect {
                x: 0,
                y: 3,
                width: 2,
                height: 1,
            },
        };

        let prepared = app.prepare_view(geometry);
        let pane = prepared.pane(0).unwrap();

        assert!(!pane.drawable);
        assert_eq!(pane.area, geometry.editor);
        assert_eq!((pane.scroll_row, pane.scroll_wrap), (7, 3));
        assert_eq!((pane.scroll_col, pane.wrap_width), (11, 19));
        assert_eq!(app.active().scroll_row, 7);
        assert_eq!(app.active().scroll_wrap, 3);
        assert_eq!(app.active().scroll_col, 11);
        assert_eq!(app.active().wrap_width, 19);
        assert_ne!(ViewFingerprint::capture(&app), before);
    }

    fn rust_buffer(app: &mut App, text: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("runyte-ui-{}.rs", std::process::id()));
        app.buffers[0].path = Some(path.clone());
        app.buffers[0].kind = crate::buffer::BufferKind::File;
        app.buffers[0].apply(&Transaction::insert(0, text));
        path
    }

    fn publish_diagnostic(
        app: &mut App,
        path: std::path::PathBuf,
        diagnostic: crate::lsp::LspDiagnostic,
    ) {
        let server = crate::lsp::ServerId::new("rust", app.project_root.clone());
        app.diagnostics
            .set(&server, path, vec![crate::lsp::Diagnostic::new(diagnostic)]);
    }

    #[test]
    fn diagnostics_render_a_sign_column_and_an_inline_message() {
        let mut app = App::new(Config::default(), None).unwrap();
        let path = rust_buffer(&mut app, "let x = 1;\nlet y = 2;\n");
        publish_diagnostic(
            &mut app,
            path,
            crate::lsp::LspDiagnostic {
                range: crate::lsp::LspRange::new(
                    crate::lsp::LspPosition::new(0, 4),
                    crate::lsp::LspPosition::new(0, 5),
                ),
                severity: Some(crate::lsp::DiagnosticSeverity::ERROR),
                message: "unused variable".to_owned(),
                ..Default::default()
            },
        );

        let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, 100, 24)));
        let pane = prepared.pane(0).unwrap();
        assert!(pane.signs);
        assert_eq!(pane.line_digits, 1);
        assert_eq!(pane.gutter_width, 5);
        assert_eq!(pane.text_width, pane.body_width - pane.gutter_width);
        let snapshot = app.snapshot(&prepared);
        let SnapshotRow::Text(row) = &snapshot.pane(0).unwrap().rows[0] else {
            panic!("diagnostic row is visible");
        };
        assert_eq!(row.diagnostic_sign, Some(crate::lsp::Severity::Error));
        assert!(row.runs.iter().any(|run| {
            matches!(
                run.kind,
                TextRunKind::Text {
                    diagnostic: Some(crate::lsp::Severity::Error),
                    ..
                }
            )
        }));
        assert!(row.runs.iter().any(|run| {
            matches!(
                run.kind,
                TextRunKind::InlineDiagnostic(crate::lsp::Severity::Error)
            )
        }));

        let screen = rendered(&mut app, 100, 24);
        assert!(screen.contains("unused variable"), "no inline message");
        // The sign column shifts the text right by exactly one cell.
        assert!(screen.contains("E1 │ let x"), "no sign column");
        assert!(
            screen.contains(" 2 │ let y"),
            "clean rows keep a blank sign"
        );
    }

    #[test]
    fn long_inline_diagnostics_are_bounded_to_remaining_viewport_cells() {
        let mut app = App::new(Config::default(), None).unwrap();
        let path = rust_buffer(&mut app, "x\n");
        publish_diagnostic(
            &mut app,
            path,
            crate::lsp::LspDiagnostic {
                range: crate::lsp::LspRange::new(
                    crate::lsp::LspPosition::new(0, 0),
                    crate::lsp::LspPosition::new(0, 1),
                ),
                severity: Some(crate::lsp::DiagnosticSeverity::ERROR),
                message: "界".repeat(10_000),
                ..Default::default()
            },
        );
        let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, 20, 8)));
        let text_width = prepared.pane(0).unwrap().text_width;
        let snapshot = app.snapshot(&prepared);
        let SnapshotRow::Text(row) = &snapshot.pane(0).unwrap().rows[0] else {
            panic!("diagnostic row is visible");
        };
        let cells = row
            .runs
            .iter()
            .flat_map(|run| run.text.chars())
            .map(|character| {
                unicode_width::UnicodeWidthChar::width(character)
                    .unwrap_or(0)
                    .max(1)
            })
            .sum::<usize>();
        let inline = row
            .runs
            .iter()
            .find(|run| matches!(run.kind, TextRunKind::InlineDiagnostic(_)))
            .unwrap();

        assert!(cells <= text_width);
        assert!(inline.text.len() < 100);
    }

    #[test]
    fn wrapped_eol_diagnostic_belongs_only_to_the_final_segment() {
        let mut config = Config::default();
        config.editor.soft_wrap = true;
        config.editor.line_numbers = false;
        let mut app = App::new(config, None).unwrap();
        let path = rust_buffer(&mut app, "abcdefgh");
        app.panes.get_mut(&0).unwrap().selection = Selection::point(8);
        publish_diagnostic(
            &mut app,
            path,
            crate::lsp::LspDiagnostic {
                range: crate::lsp::LspRange::new(
                    crate::lsp::LspPosition::new(0, 0),
                    crate::lsp::LspPosition::new(0, 1),
                ),
                severity: Some(crate::lsp::DiagnosticSeverity::ERROR),
                message: "at eof".to_owned(),
                ..Default::default()
            },
        );
        let prepared = app.prepare_view(frame_geometry(TuiRect::new(0, 0, 8, 8)));
        assert_eq!(prepared.pane(0).unwrap().text_width, 5);
        let snapshot = app.snapshot(&prepared);
        let pane = snapshot.pane(0).unwrap();
        let has_inline = |row: &SnapshotRow| match row {
            SnapshotRow::Text(row) => row
                .runs
                .iter()
                .any(|run| matches!(run.kind, TextRunKind::InlineDiagnostic(_))),
            SnapshotRow::Placeholder | SnapshotRow::Padding | SnapshotRow::Filler => false,
        };

        assert!(!has_inline(&pane.rows[0]));
        assert!(has_inline(&pane.rows[1]));
    }

    #[test]
    fn language_server_popups_render_without_disturbing_the_text() {
        let mut app = App::new(Config::default(), None).unwrap();
        rust_buffer(&mut app, "fn main() {\n    todo!()\n}\n");

        app.hover = Some(crate::app::HoverState {
            lines: vec!["fn main()".to_owned(), "the entry point".to_owned()],
        });
        let screen = rendered(&mut app, 100, 24);
        assert!(screen.contains("the entry point"));
        assert!(screen.contains("fn main() {"), "the buffer is still drawn");

        app.hover = None;
        app.signature = Some(crate::app::SignatureState {
            signatures: vec![crate::lsp::SignatureLine {
                label: "fn write(bytes: &[u8]) -> Result<()>".to_owned(),
                documentation: String::new(),
                active_parameter: Some((9, 21)),
            }],
        });
        assert!(rendered(&mut app, 100, 24).contains("bytes: &[u8]"));
    }

    #[test]
    fn malformed_signature_parameter_ranges_render_without_emphasis() {
        let mut app = App::new(Config::default(), None).unwrap();
        rust_buffer(&mut app, "fn main() {}\n");

        for active_parameter in [Some((5, 3)), Some((3, 4)), Some((3, 99))] {
            app.signature = Some(crate::app::SignatureState {
                signatures: vec![crate::lsp::SignatureLine {
                    label: "fn(é)".to_owned(),
                    documentation: String::new(),
                    active_parameter,
                }],
            });
            assert!(rendered(&mut app, 100, 24).contains("fn(é)"));
        }
    }

    #[test]
    fn a_result_picker_renders_its_rows_and_filter() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.list = Some(crate::picker::ListPicker::new(
            "Document symbols",
            vec![
                crate::picker::PickerItem::new("alpha", "function", 0),
                crate::picker::PickerItem::new("beta", "struct", 1),
            ],
        ));
        let screen = rendered(&mut app, 100, 24);
        assert!(screen.contains("Document symbols"));
        assert!(screen.contains("alpha"));
        assert!(screen.contains("beta"));
    }

    #[test]
    fn standalone_reports_advertise_and_immediately_apply_scrolling() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.list = Some(
            crate::picker::ListPicker::new(
                "Service report",
                (0..20)
                    .map(|index| {
                        crate::picker::PickerItem::new(format!("report-row-{index:02}"), "", index)
                    })
                    .collect(),
            )
            .as_report(),
        );

        let initial = rendered(&mut app, 100, 12);
        assert!(initial.contains("↑/↓ scroll"), "{initial}");
        assert!(initial.contains("report-row-00"), "{initial}");

        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Down,
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        let scrolled = rendered(&mut app, 100, 12);
        assert!(!scrolled.contains("report-row-00"), "{scrolled}");
        assert!(scrolled.contains("report-row-01"), "{scrolled}");
    }

    #[test]
    fn hover_omissions_follow_the_popup_inner_height() {
        let mut app = App::new(Config::default(), None).unwrap();
        rust_buffer(&mut app, "fn main() {}\n");
        app.hover = Some(crate::app::HoverState {
            lines: (0..7).map(|line| format!("hover-line-{line}")).collect(),
        });

        let screen = rendered(&mut app, 100, 10);

        assert!(screen.contains("hover-line-5"), "{screen}");
        assert!(!screen.contains("hover-line-6"), "{screen}");
        assert!(screen.contains("1 more"), "{screen}");
        assert!(screen.contains("Enter full view"), "{screen}");
    }

    #[test]
    fn numeric_setting_input_renders_as_a_bounded_popup() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.mode = Mode::Command;
        app.prompt_kind = PromptKind::SettingValue(crate::settings::SettingId::EditorHardWrapWidth);
        app.command = "80".to_owned();
        app.command_cursor = 2;

        let screen = rendered(&mut app, 100, 24);

        assert!(screen.contains("editor.hard_wrap_width"), "{screen}");
        assert!(screen.contains("integer 1–1000"), "{screen}");
        assert!(screen.contains("Enter save"), "{screen}");
    }

    #[test]
    fn fuzzy_file_picker_renders_ranked_paths_preview_and_narrow_fallback() {
        let mut app = App::new(Config::default(), None).unwrap();
        let root = std::path::PathBuf::from("/project");
        let mut picker = crate::file_picker::FilePicker::new(
            1,
            root.clone(),
            crate::file_picker::ScanScope::ignoring(&root),
        );
        picker.add_paths(vec![
            crate::file_picker::ScanEntry::file(root.join("src/ui/file_picker.rs")),
            crate::file_picker::ScanEntry::file(root.join("src/picker.rs")),
        ]);
        picker.finish(0, false);
        picker.insert_query_text("picker");
        picker.preview = Some(crate::file_picker::FilePreview::from_text(
            "preview heading\npreview body",
        ));
        app.picker = Some(picker);

        let wide = rendered(&mut app, 120, 30);
        assert!(wide.contains("src/picker.rs"));
        assert!(wide.contains("preview heading"));
        assert!(
            wide.contains("2/2 matched"),
            "the header says what its counts are counting"
        );
        assert!(
            !wide.contains("scanning") && !wide.contains(" ready "),
            "the header does not report whether a scan is running: {wide}"
        );

        let narrow = rendered(&mut app, 60, 20);
        assert!(narrow.contains("src/picker.rs"));
        assert!(!narrow.contains("preview heading"));

        let truncated = matched_path_line(
            "路径/界面.rs",
            &[],
            8,
            ratatui::style::Color::White,
            ratatui::style::Color::Red,
        );
        assert!(
            truncated
                .spans
                .iter()
                .map(|span| span.width())
                .sum::<usize>()
                <= 8,
            "path truncation must use terminal cells"
        );
        assert!(
            truncated
                .spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
                .ends_with("界面.rs"),
            "left truncation should retain a wide-character basename"
        );
    }

    #[test]
    fn standalone_picker_titles_follow_configured_owner_actions() {
        // The Finder and the file picker share the table `picker`.
        let config: Config = serde_yaml::from_str(
            "key-tables: {picker: {bind: {Tab: null, F9: toggle-mode, Any-Ctrl-t: null, F10: toggle-preview}}}",
        )
        .unwrap();
        let mut app = App::new(config, None).unwrap();
        app.picker = Some(crate::file_picker::FilePicker::new(
            1,
            std::path::PathBuf::from("/project"),
            crate::file_picker::ScanScope::ignoring("/project"),
        ));
        app.finder = Some(crate::finder::ResourceFinder::new(
            crate::finder::FinderMode::Names,
        ));
        let screen = rendered(&mut app, 160, 28);
        assert!(screen.contains("F9 contents"), "{screen}");
        assert!(screen.contains("F10 preview"), "{screen}");
        assert!(!screen.contains("Ctrl-t preview"));
        app.finder = None;
        let screen = rendered(&mut app, 160, 28);
        assert!(screen.contains("F10 preview"), "{screen}");
    }

    #[test]
    fn resource_finder_renders_buffer_preview_and_narrow_fallback() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.picker = Some(crate::file_picker::FilePicker::new(
            1,
            std::path::PathBuf::from("/project"),
            crate::file_picker::ScanScope::ignoring("/project"),
        ));
        let mut finder = crate::finder::ResourceFinder::new(crate::finder::FinderMode::Names);
        finder.replace_items(
            vec![crate::finder::ResourceItem::new(
                "notes.txt",
                "src/notes.txt",
                crate::finder::ResourceTarget::Buffer(0),
                crate::finder::ResourceKind::Buffer,
                ["buffer".to_owned(), "notes.txt".to_owned()],
            )],
            app.picker.as_ref().unwrap(),
            "",
        );
        finder.set_selected_preview(Some(crate::file_picker::FilePreview::from_text(
            "authoritative buffer preview",
        )));
        app.finder = Some(finder);

        let wide = rendered(&mut app, 120, 30);
        assert!(wide.contains("Ctrl-t preview"), "{wide}");
        assert!(wide.contains("authoritative buffer preview"), "{wide}");

        let narrow = rendered(&mut app, 60, 20);
        assert!(narrow.contains("notes.txt"), "{narrow}");
        assert!(!narrow.contains("authoritative buffer preview"), "{narrow}");

        app.picker
            .as_mut()
            .unwrap()
            .fail("discovery refused".to_owned());
        let failed = rendered(&mut app, 120, 30);
        assert!(
            failed.contains("scan failed: discovery refused"),
            "{failed}"
        );
        assert!(failed.contains("notes.txt"), "{failed}");
    }

    #[test]
    fn resource_finder_highlights_matching_buffer_content() {
        let mut app = App::new(Config::default(), None).unwrap();
        let mut picker = crate::file_picker::FilePicker::new(
            1,
            std::path::PathBuf::from("/project"),
            crate::file_picker::ScanScope::ignoring("/project"),
        );
        picker.insert_query_text("needle");
        picker.finish(0, false);
        let mut finder = crate::finder::ResourceFinder::new(crate::finder::FinderMode::Contents);
        finder.replace_items(
            vec![crate::finder::ResourceItem::content(
                "notes:2",
                "prefix needle suffix",
                crate::finder::ResourceTarget::BufferLocation {
                    buffer: 0,
                    row: 1,
                    column: 7,
                },
                crate::finder::ResourceKind::Buffer,
            )],
            &picker,
            "needle",
        );
        app.picker = Some(picker);
        app.finder = Some(finder);

        let theme = TuiTheme::new(&app.theme);
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &KeyHintState::default()))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let (detail, row) = find_text(buffer, "prefix needle suffix").expect("the content result");
        for column in detail + 7..detail + 13 {
            assert_eq!(buffer[(column, row)].fg, theme.accent);
            assert!(buffer[(column, row)].modifier.contains(Modifier::BOLD));
        }
        assert_eq!(buffer[(detail, row)].fg, theme.muted);
    }

    #[test]
    fn fuzzy_grep_picker_keeps_paths_in_the_list_and_content_in_the_preview() {
        let mut app = App::new(Config::default(), None).unwrap();
        let root = std::path::PathBuf::from("/project");
        let mut picker = crate::file_picker::FilePicker::grep(
            2,
            root.clone(),
            crate::file_picker::ScanScope::ignoring(&root),
        );
        picker.add_content(vec![crate::file_picker::FileHits {
            path: root.join("src/main.rs"),
            lines: vec![crate::file_picker::LineHit {
                row: 8,
                column: 4,
                text: "launch workspace scanner".to_owned(),
            }],
        }]);
        picker.finish(0, false);
        picker.insert_query_text("wscan");
        let preview_text = (0..14)
            .map(|row| {
                if row == 0 {
                    "file head sentinel".to_owned()
                } else if row == 8 {
                    "launch workspace scanner".to_owned()
                } else {
                    format!("context line {}", row + 1)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        picker.preview = Some(crate::file_picker::FilePreview::snippet_from_text(
            &preview_text,
            8,
            vec![7, 11, 18, 19, 20],
        ));
        app.picker = Some(picker);

        let screen = rendered(&mut app, 100, 24);
        assert!(screen.contains("Fuzzy grep"), "{screen}");
        assert!(screen.contains("src/main.rs:9"), "{screen}");
        assert!(
            screen.contains("›  9 │ launch workspace scanner"),
            "{screen}"
        );
        assert!(screen.contains("launch workspace scanner"), "{screen}");
        assert!(screen.contains("file head sentinel"), "{screen}");
        assert_eq!(
            app.picker
                .as_ref()
                .unwrap()
                .selected_entry()
                .unwrap()
                .label(),
            "src/main.rs:9"
        );

        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        assert!(
            terminal.backend().buffer().content.iter().any(|cell| {
                cell.symbol() == "w"
                    && cell.style().fg == Some(to_tui_color(app.theme.foreground))
                    && cell.style().bg == Some(to_tui_color(app.theme.fuzzy_match_secondary))
            }),
            "non-contiguous preview matches should use the secondary match background"
        );

        app.picker.as_mut().unwrap().preview =
            Some(crate::file_picker::FilePreview::snippet_from_text(
                &preview_text,
                8,
                vec![7, 8, 9, 10, 11],
            ));
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        assert!(
            terminal.backend().buffer().content.iter().any(|cell| {
                cell.symbol() == "w"
                    && cell.style().fg == Some(to_tui_color(app.theme.foreground))
                    && cell.style().bg == Some(to_tui_color(app.theme.fuzzy_match_primary))
            }),
            "a contiguous preview match should use the primary match background"
        );

        // A query of several words lands one run a term, so its emphasis is
        // never contiguous. Each term did match whole, so it is a direct match
        // and has to keep the primary colour rather than read as gapped.
        {
            let picker = app.picker.as_mut().unwrap();
            picker.query.clear();
            picker.query_cursor = 0;
            picker.insert_query_text("launch scanner");
            picker.preview = Some(crate::file_picker::FilePreview::snippet_from_text(
                &preview_text,
                8,
                vec![0, 1, 2, 3, 4, 5, 17, 18, 19, 20, 21, 22, 23],
            ));
        }
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        assert!(
            terminal.backend().buffer().content.iter().any(|cell| {
                cell.symbol() == "s"
                    && cell.style().fg == Some(to_tui_color(app.theme.foreground))
                    && cell.style().bg == Some(to_tui_color(app.theme.fuzzy_match_primary))
            }),
            "each term of a several-word query matched whole, so the match is direct"
        );
    }

    #[test]
    fn commit_picker_renders_list_and_message_with_exact_and_fuzzy_selections() {
        let mut app = App::new(Config::default(), None).unwrap();
        let item = crate::picker::PickerItem::searchable(
            "abcdef123456 Refresh workspace Git state with a deliberately long title",
            "",
            "Refresh workspace Git state Ada 2026-08-16 abcdef123456",
            0,
        )
        .with_preview(
            "Ada Lovelace · 2026-08-16\n\nRefresh workspace Git state\nEntire body sentinel",
        );
        app.list = Some(
            crate::picker::ListPicker::fuzzy("Git commits", vec![item]).with_preview("Commit"),
        );
        for character in "workspace Git".chars() {
            app.list.as_mut().unwrap().push_filter(character);
        }

        let screen = rendered(&mut app, 100, 24);
        assert!(screen.contains("abcdef123456 Refresh"), "{screen}");
        assert!(screen.contains("Ada Lovelace · 2026-08-16"), "{screen}");
        assert!(screen.contains("Entire body sentinel"), "{screen}");

        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        assert!(terminal.backend().buffer().content.iter().any(|cell| {
            cell.symbol() == "w"
                && cell.style().bg == Some(to_tui_color(app.theme.fuzzy_match_primary))
        }));

        app.list.as_mut().unwrap().clear_filter();
        for character in "wgs".chars() {
            app.list.as_mut().unwrap().push_filter(character);
        }
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        assert!(terminal.backend().buffer().content.iter().any(|cell| {
            cell.symbol() == "w"
                && cell.style().bg == Some(to_tui_color(app.theme.fuzzy_match_secondary))
        }));
    }

    #[test]
    fn buffer_picker_renders_its_contextual_action_menu() {
        let mut app = App::new(Config::default(), None).unwrap();
        app.list = Some(
            crate::picker::ListPicker::new(
                "Buffers",
                vec![crate::picker::PickerItem::new("notes.txt", "modified", 0)],
            )
            .as_manager("open", "Tab", "actions"),
        );
        app.buffer_action_menu = Some(crate::app::BufferActionMenu {
            buffer: 0,
            actions: vec![
                crate::app::BufferAction::Save,
                crate::app::BufferAction::Discard,
            ],
            selected: 0,
        });

        let screen = rendered(&mut app, 100, 24);
        assert!(screen.contains("Save"));
        assert!(screen.contains("Discard changes"));
    }

    #[test]
    fn popups_survive_a_terminal_too_small_to_hold_them() {
        let mut app = App::new(Config::default(), None).unwrap();
        rust_buffer(&mut app, "fn main() {}\n");
        app.hover = Some(crate::app::HoverState {
            lines: (0..40).map(|line| format!("line {line}")).collect(),
        });
        // Must not panic at any size, including ones with no room at all.
        for (width, height) in [(100, 24), (20, 6), (8, 4), (3, 3), (1, 1)] {
            let _ = rendered(&mut app, width, height);
        }
    }

    #[test]
    fn explicit_view_alignment_survives_render_scroll_adjustment() {
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut app = App::new(Config::default(), None).unwrap();
        let content = (0..100)
            .map(|row| format!("line {row}"))
            .collect::<Vec<_>>()
            .join("\n");
        app.buffers[0].apply(&Transaction::insert(0, &content));
        let offset = app.buffers[0].offset_of(Position::new(50, 0));
        app.panes.get_mut(&0).unwrap().selection = Selection::point(offset);
        app.panes.get_mut(&0).unwrap().scroll_row = 50;
        app.panes.get_mut(&0).unwrap().preserve_scroll = true;

        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();

        assert_eq!(app.active().scroll_row, 50);
    }

    #[test]
    fn soft_wrap_renders_continuation_rows_without_horizontal_scrolling() {
        let mut config = Config::default();
        config.editor.soft_wrap = true;
        config.editor.line_numbers = false;
        config.editor.scroll_offset = 0;
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "abcdefghijklmnop\nlast"));

        let screen = rendered(&mut app, 12, 8);
        assert!(screen.contains("abcdefghij"), "{screen:?}");
        assert!(screen.contains("klmnop"), "{screen:?}");
        assert_eq!(app.active().scroll_col, 0);
        assert_eq!(app.active().wrap_width, 10);
    }

    #[test]
    fn relative_line_numbers_follow_cursor_and_preserve_wrap_markers() {
        let mut config = Config::default();
        assert!(!config.editor.relative_line_numbers);
        config.editor.relative_line_numbers = true;
        config.editor.soft_wrap = true;
        config.editor.scroll_offset = 0;
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(
            0,
            "first\nsecond\nabcdefghijklmnop\nlast",
        ));
        app.panes.get_mut(&0).unwrap().selection = Selection::point(13);
        let screen = rendered(&mut app, 16, 10);
        for expected in [
            "2 │ first",
            "1 │ second",
            "3 │ abcdefghij",
            " ↪│ klmnop",
            "1 │ last",
        ] {
            assert!(screen.contains(expected), "{expected}: {screen:?}");
        }
        app.config.editor.relative_line_numbers = false;
        let screen = rendered(&mut app, 16, 10);
        assert!(screen.contains("1 │ first"), "{screen:?}");
        assert!(screen.contains("4 │ last"), "{screen:?}");
    }

    #[test]
    fn soft_wrap_marks_continuation_rows_in_the_line_number_gutter() {
        let mut config = Config::default();
        config.editor.soft_wrap = true;
        config.editor.line_numbers = true;
        config.editor.scroll_offset = 0;
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "abcdefghijklmnop\nlast"));

        let screen = rendered(&mut app, 16, 8);
        assert!(screen.contains("1 │ abcdefghij"), "{screen:?}");
        assert!(screen.contains(" ↪│ klmnop"), "{screen:?}");
        assert!(!screen.contains("↪abcdefghijk"), "{screen:?}");
    }

    #[test]
    fn a_command_prompt_dims_the_text_in_every_pane() {
        let mut config = Config::default();
        config.editor.line_numbers = false;
        config.theme = Some("light".into());
        let theme = config.resolve_theme("light").unwrap();
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "zzzz"));
        // A vertical split shows the same buffer twice, side by side, so the
        // same glyph has to be found dimmed in the focused and the unfocused
        // pane both.
        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Char('w'),
            crate::input::Modifiers::CONTROL,
        ))
        .unwrap();
        app.handle_key(crate::input::KeyStroke::char('v')).unwrap();

        let hints = KeyHintState::default();
        // Every `z` except the one under the caret, which paints its glyph in
        // the background and is asserted separately below.
        let text = |app: &mut App| {
            let mut terminal = Terminal::new(TestBackend::new(40, 14)).unwrap();
            terminal
                .draw(|frame| render_test_frame(frame, app, &hints))
                .unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .filter(|cell| {
                    cell.symbol() == "z" && cell.style().fg != Some(to_tui_color(theme.background))
                })
                .map(|cell| cell.style().fg)
                .collect::<Vec<_>>()
        };

        let before = text(&mut app);
        assert!(
            before.len() >= 2,
            "both panes should show the buffer: {before:?}"
        );
        assert!(
            before
                .iter()
                .all(|color| *color == Some(to_tui_color(theme.foreground))),
            "{before:?}"
        );

        // Typed far enough to narrow the palette: an unfiltered one is as tall
        // as the panes it floats over and would hide the text under test.
        for character in ":quit".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }
        let dimmed = text(&mut app);
        assert_eq!(dimmed.len(), before.len());
        assert!(
            dimmed
                .iter()
                .all(|color| *color == Some(to_tui_color(theme.jump_text_muted))),
            "every pane's text should use the dimming role: {dimmed:?}"
        );

        app.handle_key(crate::input::KeyStroke::new(
            crate::input::KeyCode::Escape,
            crate::input::Modifiers::NONE,
        ))
        .unwrap();
        assert_eq!(text(&mut app), before);
    }

    #[test]
    fn a_search_preview_keeps_its_matches_legible_in_the_dimmed_pane() {
        let mut config = Config::default();
        config.editor.line_numbers = false;
        config.theme = Some("light".into());
        let theme = config.resolve_theme("light").unwrap();
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "zz qq zz"));
        for character in "szz".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }

        let hints = KeyHintState::default();
        let mut terminal = Terminal::new(TestBackend::new(40, 14)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();
        let colour = |symbol: &str, background| {
            buffer
                .content
                .iter()
                .find(|cell| {
                    cell.symbol() == symbol && cell.style().bg == Some(to_tui_color(background))
                })
                .map(|cell| cell.style().fg)
        };

        // The text around the matches is dimmed as under any prompt, while
        // the matches keep the foreground they will have once selected.
        assert_eq!(
            buffer
                .content
                .iter()
                .find(|cell| cell.symbol() == "q")
                .map(|cell| cell.style().fg),
            Some(Some(to_tui_color(theme.jump_text_muted)))
        );
        assert_eq!(
            colour("z", theme.selection_primary),
            Some(Some(to_tui_color(theme.foreground)))
        );
        assert_eq!(
            colour("z", theme.selection),
            Some(Some(to_tui_color(theme.foreground)))
        );
    }

    #[test]
    fn the_command_prompt_and_its_caret_are_not_dimmed() {
        let mut config = Config::default();
        config.editor.line_numbers = false;
        config.theme = Some("light".into());
        let theme = config.resolve_theme("light").unwrap();
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "zzzz"));
        for character in ":quit".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }

        let hints = KeyHintState::default();
        let mut terminal = Terminal::new(TestBackend::new(40, 14)).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let buffer = terminal.backend().buffer().clone();

        // The caret is chrome rather than document text, so it keeps the
        // colour that names the mode instead of joining the dimmed run.
        assert!(
            buffer.content.iter().any(|cell| cell.symbol() == "z"
                && cell.style().bg == Some(to_tui_color(theme.cursor_command))),
            "the caret should keep the Command colour"
        );
        // The typed command is drawn below the panes and is never dimmed.
        // Searched on the interaction line itself rather than screen-wide:
        // the command palette above it lists `:quit` as a candidate too, and
        // a palette row is entitled to its own accent now that the selection
        // contributes a background and no longer repaints one.
        let prompt_row = buffer.area.height.saturating_sub(1);
        let (column, row) =
            find_text_in_row(&buffer, ":quit", prompt_row).expect("the prompt is drawn");
        assert_eq!(
            buffer[(column, row)].style().fg,
            Some(to_tui_color(theme.foreground))
        );
    }

    #[test]
    fn jump_labels_paint_over_the_words_they_name() {
        let mut config = Config::default();
        config.editor.line_numbers = false;
        // Named rather than left to the default, so the colours asserted below
        // are the ones the app actually starts in.
        config.theme = Some("light".into());
        let theme = config.resolve_theme("light").unwrap();
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(0, "alpha beta"));

        // The first frame records the text width used by `goto-word`.
        let _ = rendered(&mut app, 20, 6);

        for character in "gw".chars() {
            app.handle_key(crate::input::KeyStroke::new(
                crate::input::KeyCode::Char(character),
                crate::input::Modifiers::NONE,
            ))
            .unwrap();
        }

        let mut terminal = Terminal::new(TestBackend::new(20, 6)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let cells = terminal.backend().buffer().content.clone();

        // Nearby labels occupy one cell, so the rest of the line stays exactly
        // where it was.
        let screen: String = cells
            .iter()
            .map(|cell| cell.symbol().chars().next().unwrap_or(' '))
            .collect();
        assert!(screen.contains("alpha seta"), "{screen:?}");

        let colored = |symbol: &str, color| {
            cells
                .iter()
                .any(|cell| cell.symbol() == symbol && cell.style().fg == Some(to_tui_color(color)))
        };
        assert!(
            colored("a", theme.jump_label_immediate),
            "first immediate label"
        );
        assert!(
            colored("s", theme.jump_label_immediate),
            "second immediate label"
        );
        assert!(
            colored("l", theme.jump_text_muted),
            "ordinary text uses the dedicated jump-dimming role"
        );
        assert_ne!(theme.jump_text_muted, theme.muted);
    }

    #[test]
    fn distant_jump_labels_use_two_neon_cyans_then_narrow_to_one_red_key() {
        let mut config = Config::default();
        config.editor.line_numbers = false;
        config.theme = Some("base16".into());
        let theme = config.resolve_theme("base16").unwrap();
        let mut app = App::new(config, None).unwrap();
        let line = std::iter::repeat_n("aa", 27).collect::<Vec<_>>().join(" ");
        app.buffers[0].apply(&Transaction::insert(0, &line));

        let _ = rendered(&mut app, 120, 6);
        for character in "gw".chars() {
            app.handle_key(crate::input::KeyStroke::char(character))
                .unwrap();
        }

        let mut terminal = Terminal::new(TestBackend::new(120, 6)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let cells = terminal.backend().buffer().content.clone();
        let colored = |symbol: &str, color| {
            cells
                .iter()
                .any(|cell| cell.symbol() == symbol && cell.style().fg == Some(to_tui_color(color)))
        };
        assert!(colored("m", theme.jump_label_primary), "two-key prefix");
        assert!(colored("a", theme.jump_label_secondary), "two-key suffix");

        app.handle_key(crate::input::KeyStroke::char('m')).unwrap();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        let cells = terminal.backend().buffer().content.clone();
        assert!(cells.iter().any(|cell| {
            cell.symbol() == "a"
                && cell.style().fg == Some(to_tui_color(theme.jump_label_immediate))
        }));
        assert!(cells.iter().any(|cell| {
            cell.symbol() == "s"
                && cell.style().fg == Some(to_tui_color(theme.jump_label_immediate))
        }));
        assert!(!cells.iter().any(|cell| {
            matches!(
                cell.style().fg,
                Some(color)
                    if color == to_tui_color(theme.jump_label_primary)
                        || color == to_tui_color(theme.jump_label_secondary)
            )
        }));
    }

    #[test]
    fn jump_labels_stop_at_the_bottom_of_a_soft_wrapped_pane() {
        let mut config = Config::default();
        config.editor.soft_wrap = true;
        config.editor.line_numbers = false;
        config.editor.scroll_offset = 0;
        let mut app = App::new(config, None).unwrap();
        // One logical line in a pane three rows tall. Word-aware wrapping puts
        // one of its first three words at the start of each visible segment.
        app.buffers[0].apply(&Transaction::insert(
            0,
            "alpha bravo charlie delta echo foxtrot",
        ));

        // Render first: the pane learns the width it wraps at from the frame,
        // and that width is what decides which words are on screen.
        let mut terminal = Terminal::new(TestBackend::new(12, 7)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        assert_eq!(app.active().wrap_width, 10);

        for character in "gw".chars() {
            app.handle_key(crate::input::KeyStroke::new(
                crate::input::KeyCode::Char(character),
                crate::input::Modifiers::NONE,
            ))
            .unwrap();
        }

        // Only the first three words are visible; later words must not hold a
        // label a person cannot see or reach.
        let labels = app.jump.as_ref().unwrap();
        assert_eq!(labels.len(), 3);
        assert_eq!(labels.label_at(31), None);
    }

    #[test]
    fn jump_labels_wrap_at_the_width_the_gutter_leaves() {
        let mut config = Config::default();
        config.editor.soft_wrap = true;
        config.editor.line_numbers = true;
        config.editor.scroll_offset = 0;
        let mut app = App::new(config, None).unwrap();
        app.buffers[0].apply(&Transaction::insert(
            0,
            "alpha bravo charlie delta echo foxtrot",
        ));

        let mut terminal = Terminal::new(TestBackend::new(12, 7)).unwrap();
        let hints = KeyHintState::default();
        terminal
            .draw(|frame| render_test_frame(frame, &mut app, &hints))
            .unwrap();
        // The line-number column and its text margin cost four of the ten
        // cells inside the pane.
        assert_eq!(app.active().wrap_width, 6);

        for character in "gw".chars() {
            app.handle_key(crate::input::KeyStroke::new(
                crate::input::KeyCode::Char(character),
                crate::input::Modifiers::NONE,
            ))
            .unwrap();
        }

        // Word-aware wrapping every six columns puts alpha, bravo, and
        // charlie at the starts of the three visible segments. Measuring the
        // pane without its gutter would wrap at ten and expose different
        // words below the fold.
        let labels = app.jump.as_ref().unwrap();
        assert_eq!(labels.len(), 3);
        assert_eq!(labels.label_at(0), Some(('a', LabelPart::Immediate)));
        assert_eq!(labels.label_at(6), Some(('s', LabelPart::Immediate)));
        assert_eq!(labels.label_at(12), Some(('d', LabelPart::Immediate)));
        assert_eq!(labels.label_at(13), None);
    }
    #[test]
    fn session_strip_overflow_keeps_current_and_counts_unnumbered_sessions() {
        use crate::snapshot::{SessionStripEntry, SessionStripSnapshot};
        let mut app = App::new(crate::config::Config::default(), None).unwrap();
        let geometry = frame_geometry(TuiRect::new(0, 0, 22, 5));
        let prepared = app.prepare_view(geometry);
        let mut snapshot = app.snapshot(&prepared);
        snapshot.geometry.editor.y = 1;
        snapshot.geometry.editor.height -= 1;
        snapshot.session_strip = Some(SessionStripSnapshot {
            entries: (0..5)
                .map(|index| SessionStripEntry {
                    name: if index == 4 {
                        "current".to_owned()
                    } else {
                        format!("session-{index}")
                    },
                    number: None,
                    current: index == 4,
                    health_unknown: false,
                    unread: false,
                    bell: false,
                })
                .collect(),
        });
        let theme = TuiTheme::with_color_depth(&snapshot.theme, TerminalColorDepth::TrueColor);
        let mut terminal = Terminal::new(TestBackend::new(22, 5)).unwrap();
        terminal
            .draw(|frame| draw_session_strip(frame, &theme, &snapshot))
            .unwrap();
        let row = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .take(22)
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(row.contains("current"), "{row}");
        // The omitted count elides; a `+` here would be an entry's unread
        // marker, and 4 would read as the name it belongs to.
        assert!(row.contains("…4") && !row.contains("+4"), "{row}");
        for width in [1, 2, 3, 5] {
            snapshot.geometry.editor.width = width;
            let mut terminal = Terminal::new(TestBackend::new(width, 5)).unwrap();
            terminal
                .draw(|frame| draw_session_strip(frame, &theme, &snapshot))
                .unwrap();
            assert_eq!(terminal.backend().buffer().content[0].symbol(), "c");
        }
        snapshot.geometry.editor.width = 63;
        let mut terminal = Terminal::new(TestBackend::new(63, 5)).unwrap();
        terminal
            .draw(|frame| draw_session_strip(frame, &theme, &snapshot))
            .unwrap();
        let row = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .take(63)
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(
            row.contains("session-0") && row.contains("current") && !row.contains('…'),
            "{row}"
        );
    }

    #[test]
    fn session_strip_marks_every_state_in_one_column_of_equal_width() {
        use crate::snapshot::{SessionStripEntry, SessionStripSnapshot};
        let mut app = App::new(crate::config::Config::default(), None).unwrap();
        let geometry = frame_geometry(TuiRect::new(0, 0, 48, 5));
        let prepared = app.prepare_view(geometry);
        let mut snapshot = app.snapshot(&prepared);
        snapshot.geometry.editor.y = 1;
        snapshot.geometry.editor.height -= 1;
        // Each row also carries the states the marker it wins over would
        // have claimed, so the order is read off the strip rather than
        // assumed from the fields.
        let states = [
            (false, false, false),
            (true, true, true),
            (false, true, true),
            (false, true, false),
        ];
        snapshot.session_strip = Some(SessionStripSnapshot {
            entries: states
                .iter()
                .enumerate()
                .map(
                    |(index, &(health_unknown, unread, bell))| SessionStripEntry {
                        name: format!("s{index}"),
                        number: None,
                        current: index == 0,
                        health_unknown,
                        unread,
                        bell,
                    },
                )
                .collect(),
        });
        let theme = TuiTheme::with_color_depth(&snapshot.theme, TerminalColorDepth::TrueColor);
        let mut terminal = Terminal::new(TestBackend::new(48, 5)).unwrap();
        terminal
            .draw(|frame| draw_session_strip(frame, &theme, &snapshot))
            .unwrap();
        let row = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .take(48)
            .map(|cell| cell.symbol())
            .collect::<String>();
        // A quiet session is marked like every other one, so the four entries
        // occupy the same cells whatever they are doing.
        assert!(row.starts_with(" s0 · "), "{row}");
        assert!(row.contains(" s1 ? "), "{row}");
        assert!(row.contains(" s2 ! "), "{row}");
        assert!(row.contains(" s3 + "), "{row}");
    }
}

#[cfg(test)]
mod plugin_prompt_tests {
    use super::prompt_query_window;

    #[test]
    fn long_unicode_prompt_keeps_the_caret_and_trailing_text_visible() {
        assert_eq!(prompt_query_window("é猫abc", 5, 5), ("abc".into(), 3));
        assert_eq!(prompt_query_window("é猫abc", 1, 5), ("é猫abc".into(), 1));
        assert_eq!(prompt_query_window("猫", 1, 1), (String::new(), 0));
        assert_eq!(prompt_query_window("", 0, 0), (String::new(), 0));
    }
}

#[cfg(test)]
#[path = "ui/tests/terminal_palette.rs"]
mod terminal_palette_tests;

#[cfg(test)]
mod resize_tests {
    use super::*;
    use crate::input::{KeyCode, KeyStroke};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn resize_preview_replaces_text_covers_media_and_draws_edge_and_pinned_decisions() {
        for (width, height) in [(100, 32), (40, 12), (8, 4)] {
            let mut app = App::new(crate::config::Config::default(), None).unwrap();
            app.execute(crate::command::parse_colon_command("vsplit").unwrap())
                .unwrap();
            let geometry = frame_geometry(TuiRect::new(0, 0, width, height));
            app.prepare_view(geometry);
            app.execute(crate::command::parse_colon_command("resize").unwrap())
                .unwrap();
            app.handle_key(KeyStroke::plain(KeyCode::Left)).unwrap();
            let prepared = app.prepare_view(geometry);
            let snapshot = app.snapshot(&prepared);
            assert!(snapshot.resize.is_some());
            assert_eq!(overlay_rectangles(&snapshot, &[]), vec![geometry.screen]);
            let theme = TuiTheme::with_color_depth(&snapshot.theme, TerminalColorDepth::TrueColor);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| {
                    assert!(draw_resize(frame, &theme, &snapshot));
                })
                .unwrap();
            let text = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(text.contains("RESIZE"));
            if width >= 40 {
                assert!(text.contains("Enter apply"));
                assert!(text.contains("Esc cancel"));
                assert!(text.contains('◆'));
            }
            let edge = snapshot.resize.unwrap().selected_edge.unwrap();
            let cell = &terminal.backend().buffer()[(edge.x, edge.y)];
            assert_eq!(cell.fg, theme.accent);
        }
    }
}
