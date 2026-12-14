// SPDX-License-Identifier: MPL-2.0

//! `editor.native_cursor`: where the terminal's own cursor stands in for the
//! painted caret, and where the caret stays painted. Every screen is drawn
//! both standalone and through the protocol of an attached client.

use super::*;
use crate::{
    key_hints::KeyHintState,
    snapshot::{OverlayKind, SnapshotRow, TextRole, TextRunKind},
    ui::TerminalColorDepth,
    workspace::{HostFrame, WorkspaceHost},
};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer as Cells, layout::Rect as Area};

const WIDTH: u16 = 100;
const HEIGHT: u16 = 40;

/// One drawn screen: its cells and the terminal's cursor, if it is shown.
struct Screen {
    cells: Cells,
    cursor: Option<(u16, u16)>,
}

impl Screen {
    fn draw(draw: impl FnOnce(&mut ratatui::Frame<'_>)) -> Self {
        let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).unwrap();
        terminal.draw(draw).unwrap();
        let backend = terminal.backend();
        Self {
            cells: backend.buffer().clone(),
            cursor: backend.cursor_visible().then(|| {
                let position = backend.cursor_position();
                (position.x, position.y)
            }),
        }
    }

    fn symbol(&self, at: (u16, u16)) -> &str {
        self.cells[at].symbol()
    }

    fn ground(&self, at: (u16, u16)) -> ratatui::style::Color {
        self.cells[at].bg
    }
}

struct Editor {
    host: WorkspaceHost,
    hints: KeyHintState,
}

impl Editor {
    fn new(text: &str) -> Self {
        Self::configured(text, |_| {})
    }

    fn configured(text: &str, change: impl FnOnce(&mut Config)) -> Self {
        let mut config = Config::default();
        config.editor.native_cursor = true;
        config.editor.scratch_markdown = false;
        change(&mut config);
        let mut app = App::new(config, None).unwrap();
        app.insert_text(text);
        app.active_mut().replace_selection(Selection::point(0));
        app.enter_normal_mode();
        Self {
            host: WorkspaceHost::new(app),
            hints: KeyHintState::default(),
        }
    }

    fn app(&mut self) -> &mut App {
        self.host.app_mut()
    }

    fn press(&mut self, keys: &str) -> &mut Self {
        for key in crate::keymap::KeySequence::parse(keys).unwrap().as_slice() {
            // Vertical motions follow the rows of the last prepared view.
            self.frame();
            self.app().handle_input(InputEvent::Key(*key)).unwrap();
        }
        self
    }

    fn frame(&mut self) -> HostFrame {
        self.host.prepare_frame_with_hints(
            crate::ui::frame_geometry(Area::new(0, 0, WIDTH, HEIGHT)),
            Some(&self.hints),
        )
    }

    /// Draws the screen in both ways and requires the same cursor from them.
    fn screen(&mut self) -> Screen {
        let frame = self.frame();
        let standalone = Screen::draw(|screen| {
            crate::ui::render_exact_colors_for_test(
                screen,
                self.host.app(),
                &frame.editor,
                &self.hints,
            );
        });
        let attached = attached(&frame);
        assert_eq!(standalone.cursor, attached.cursor);
        if let Some(at) = standalone.cursor {
            assert_eq!(standalone.cells[at], attached.cells[at]);
        }
        standalone
    }
}

fn vim(text: &str) -> Editor {
    Editor::configured(text, |config| {
        *config = serde_yaml::from_str(
            "keys: {preset: vim}\neditor: {native_cursor: true, scratch_markdown: false}\n",
        )
        .unwrap();
    })
}

fn wire(frame: &HostFrame) -> crate::protocol::HostFrame {
    let bytes = serde_json::to_vec(&crate::protocol::HostFrame::from(frame.clone())).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn attached(frame: &HostFrame) -> Screen {
    let frame: HostFrame = wire(frame).try_into().unwrap();
    Screen::draw(|screen| crate::ui::render_host_frame_exact_colors_for_test(screen, &frame))
}

/// The screen cell of the active pane's primary caret, read from the snapshot.
fn caret(frame: &HostFrame) -> (u16, u16) {
    let pane = frame.editor.panes.iter().find(|pane| pane.active).unwrap();
    pane.rows
        .iter()
        .enumerate()
        .find_map(|(y, row)| {
            let SnapshotRow::Text(row) = row else {
                return None;
            };
            let mut x = pane.gutter_width + pane.content_indent;
            for run in &row.runs {
                if matches!(
                    run.kind,
                    TextRunKind::Text {
                        role: TextRole::Caret | TextRole::PrimaryCaret | TextRole::ReplaceCaret,
                        ..
                    }
                ) {
                    return Some((pane.body.x + x as u16, pane.body.y + y as u16));
                }
                x += crate::grapheme::str_width(&run.text);
            }
            None
        })
        .expect("the caret is on screen")
}

#[test]
fn the_caret_is_painted_and_the_cursor_hidden_by_default() {
    assert!(!Config::default().editor.native_cursor);
    let mut editor = Editor::configured("one two\n", |config| {
        config.editor.native_cursor = false;
    });
    let at = caret(&editor.frame());
    let screen = editor.screen();
    assert_eq!(screen.cursor, None);
    assert_ne!(screen.ground(at), screen.ground((at.0 + 1, at.1)));
    for row in &editor.frame().editor.panes[0].rows {
        if let SnapshotRow::Text(row) = row {
            assert_eq!(row.under_caret, None);
        }
    }
}

#[test]
fn every_mode_leaves_its_caret_to_the_terminal() {
    for keys in ["", "i", "R", "r", "g"] {
        let mut editor = Editor::new("one two\n");
        editor.press("l");
        if !keys.is_empty() {
            editor.press(keys);
        }
        let at = caret(&editor.frame());
        let screen = editor.screen();
        assert_eq!(screen.cursor, Some(at), "{keys}");
        assert_eq!(screen.symbol(at), "n");
        // The cell looks like the text beside it.
        assert_eq!(screen.cells[at].bg, screen.cells[(at.0 + 1, at.1)].bg);
        assert_eq!(screen.cells[at].fg, screen.cells[(at.0 + 1, at.1)].fg);
    }
}

#[test]
fn a_selection_stays_visible_under_the_cursor() {
    let mut editor = Editor::new("one two\n");
    editor.press("v l l");
    let at = caret(&editor.frame());
    let forward = editor.screen();
    assert_eq!(forward.cursor, Some(at));
    assert_eq!(forward.ground(at), forward.ground((at.0 - 1, at.1)));
    assert_ne!(forward.ground(at), forward.ground((at.0 + 1, at.1)));

    let mut editor = Editor::new("one two\n");
    editor.press("l l l v h h");
    let at = caret(&editor.frame());
    let backward = editor.screen();
    assert_eq!(backward.cursor, Some(at));
    assert_eq!(backward.ground(at), backward.ground((at.0 + 1, at.1)));
    assert_ne!(backward.ground(at), backward.ground((at.0 - 1, at.1)));
}

#[test]
fn a_linewise_selection_stays_visible_under_the_cursor() {
    let mut editor = vim("one\ntwo\nthree\n");
    editor.press("l V j");
    let at = caret(&editor.frame());
    let screen = editor.screen();
    assert_eq!(screen.cursor, Some(at));
    assert_eq!(screen.ground(at), screen.ground((at.0 - 1, at.1)));
    assert_eq!(screen.ground(at), screen.ground((at.0 - 1, at.1 - 1)));
    assert_ne!(screen.ground(at), screen.ground((at.0 - 1, at.1 + 1)));
}

#[test]
fn the_cursor_stands_on_the_first_cell_of_what_the_caret_covers() {
    let lines = "界x\n👩‍👩‍👧x\n\tx\n\nab\n";
    let mut editor = Editor::new(lines);
    let start = caret(&editor.frame());
    for (row, symbol) in ["界", "👩‍👩‍👧", " ", " "].into_iter().enumerate() {
        let at = caret(&editor.frame());
        assert_eq!(at, (start.0, start.1 + row as u16));
        let screen = editor.screen();
        assert_eq!(screen.cursor, Some(at), "row {row}");
        assert_eq!(screen.symbol(at), symbol, "row {row}");
        editor.press("j");
    }
    // The line end has a cell of its own.
    editor.press("A");
    let screen = editor.screen();
    assert_eq!(screen.cursor, Some((start.0 + 2, start.1 + 4)));
    assert_eq!(screen.symbol((start.0 + 2, start.1 + 4)), " ");
    // One step after a wide character.
    let mut editor = Editor::new(lines);
    editor.press("l");
    assert_eq!(editor.screen().cursor, Some((start.0 + 2, start.1)));
}

/// Presses `keys` and requires the cursor on the caret after each of them.
fn follow(editor: &mut Editor, keys: &str) -> (u16, u16) {
    let mut last = caret(&editor.frame());
    for key in keys.split(' ') {
        editor.press(key);
        last = caret(&editor.frame());
        assert_eq!(editor.screen().cursor, Some(last), "{keys}: {key}");
    }
    last
}

#[test]
fn the_cursor_follows_the_caret_through_every_row_layout() {
    let long = "word ".repeat(60);
    let first = caret(&Editor::new(&long).frame());
    // A wrapped line continues on rows of its own.
    let end = follow(&mut Editor::new(&long), "j j k g l");
    assert!(end.1 > first.1);
    // Without wrapping the view scrolls sideways instead.
    let mut scrolled = Editor::configured(&long, |config| config.editor.soft_wrap = false);
    let end = follow(&mut scrolled, "g l h h");
    assert_eq!(end.1, first.1);
    assert!(scrolled.host.app().active().scroll_col > 0);
    // Centred pages keep a margin before their text.
    let mut centred = Editor::new("");
    centred.app().execute_command("about").unwrap();
    assert!(centred.frame().editor.panes[0].content_indent > 0);
    follow(&mut centred, "j j l l");
    // Markdown tables lay their cells out on their own.
    let mut table = Editor::configured(
        "| Name | Text |\n| --- | --- |\n| A | alpha 界 beta |\n| B | delta |\n",
        |config| config.editor.scratch_markdown = true,
    );
    table.press("?");
    follow(&mut table, "j j l l l l l l l l l l l l l l j");
}

#[test]
fn vims_selections_stay_visible_under_the_cursor() {
    for keys in ["v l l", "Ctrl-v j l"] {
        let mut editor = vim("one two\nthree four\n");
        let at = follow(&mut editor, keys);
        let screen = editor.screen();
        assert_eq!(screen.ground(at), screen.ground((at.0 - 1, at.1)), "{keys}");
        assert_ne!(screen.ground(at), screen.ground((at.0 + 1, at.1)), "{keys}");
    }
}

#[test]
fn other_carets_stay_painted() {
    let mut editor = Editor::new("one\ntwo\nthree\n");
    editor
        .app()
        .active_mut()
        .replace_selection(Selection::new(vec![Range::point(0), Range::point(4)], 1));
    let at = caret(&editor.frame());
    let screen = editor.screen();
    assert_eq!(screen.cursor, Some(at));
    assert_eq!(screen.symbol(at), "t");
    let other = (at.0, at.1 - 1);
    assert_ne!(screen.ground(other), screen.ground((other.0 + 1, other.1)));
    assert_eq!(screen.ground(at), screen.ground((at.0 + 1, at.1)));
}

#[test]
fn a_caret_outside_the_view_shows_no_cursor() {
    let mut editor = Editor::new(&"line\n".repeat(80));
    assert!(editor.screen().cursor.is_some());
    let app = editor.app();
    app.active_mut().scroll_row = 40;
    app.active_mut().preserve_scroll = true;
    assert_eq!(editor.screen().cursor, None);
}

#[test]
fn a_prompt_takes_the_cursor_and_the_pane_paints_its_caret() {
    let mut editor = Editor::new("one two\n");
    let at = caret(&editor.frame());
    for keys in [":", "/"] {
        editor.press(keys);
        let frame = editor.frame();
        let screen = editor.screen();
        let cursor = screen.cursor.expect("the prompt shows the cursor");
        assert_eq!(cursor.1, frame.editor.geometry.message.y, "{keys}");
        let popups = crate::ui::overlay_rectangles(&frame.editor, &frame.overlays);
        assert!(!covers(&popups, at));
        assert_ne!(screen.ground(at), screen.ground((at.0 + 1, at.1)), "{keys}");
        editor.press("Esc");
        assert_eq!(editor.screen().cursor, Some(at));
    }
}

#[test]
fn a_list_leaves_the_caret_painted() {
    let mut editor = Editor::new("one two\n");
    let at = caret(&editor.frame());
    editor.app().terminals.insert_test_session(40, 10);
    editor.app().open_terminal_list();
    let frame = editor.frame();
    let list = crate::ui::overlay_rectangles(&frame.editor, &frame.overlays);
    assert!(!list.is_empty());
    let screen = editor.screen();
    // A list with a filter shows the cursor there.
    assert!(screen.cursor.is_none_or(|at| covers(&list, at)));
    assert!(!covers(&list, at));
    assert_ne!(screen.ground(at), screen.ground((at.0 + 1, at.1)));
}

fn covers(areas: &[crate::layout::Rect], (x, y): (u16, u16)) -> bool {
    areas.iter().any(|area| {
        (area.x..area.x + area.width).contains(&x) && (area.y..area.y + area.height).contains(&y)
    })
}

#[test]
fn key_hints_leave_the_cursor_and_hide_it_where_they_cover_it() {
    for (row, covered) in [(0, false), (usize::from(HEIGHT) - 5, true)] {
        let mut editor = Editor::new(&"line\n".repeat(usize::from(HEIGHT) - 4));
        for _ in 0..row {
            editor.press("j");
        }
        let at = caret(&editor.frame());
        assert_eq!(editor.screen().cursor, Some(at));
        editor.hints.push(KeyStroke::parse("z").unwrap());
        editor.press("z");
        let frame = editor.frame();
        assert!(
            frame
                .overlays
                .iter()
                .any(|overlay| overlay.kind == OverlayKind::KeyHints)
        );
        let hints = crate::ui::overlay_rectangles(&frame.editor, &frame.overlays);
        assert_eq!(covers(&hints, at), covered, "{at:?} {hints:?}");
        assert_eq!(editor.screen().cursor, (!covered).then_some(at));
    }
}

#[test]
fn the_focused_directory_tree_keeps_the_cursor() {
    let mut editor = Editor::new("one two\n");
    let at = caret(&editor.frame());
    let mut frame = editor.frame();
    let mut tree = crate::snapshot::DirectoryTreeSnapshot {
        jump_active: false,
        area: crate::layout::Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 5,
        },
        focused: false,
        title: String::new(),
        total_rows: 0,
        selected: None,
        rows: Vec::new(),
        legend: Vec::new(),
    };
    frame.editor.directory_tree = Some(tree.clone());
    assert_eq!(attached(&frame).cursor, Some(at));
    tree.focused = true;
    frame.editor.directory_tree = Some(tree);
    let screen = attached(&frame);
    assert_eq!(screen.cursor, None);
    assert_ne!(screen.ground(at), screen.ground((at.0 + 1, at.1)));
}

#[test]
fn a_pane_drawn_over_the_caret_hides_the_cursor() {
    let mut editor = Editor::new("one two\n");
    let at = caret(&editor.frame());
    let mut frame = editor.frame();
    assert_eq!(attached(&frame).cursor, Some(at));
    let mut above = frame.editor.panes[0].clone();
    above.active = false;
    above.pane_id += 100;
    frame.editor.panes.push(above.clone());
    assert_eq!(attached(&frame).cursor, None);
    // The same pane beside the caret, or not drawn at all, changes nothing.
    frame.editor.panes.last_mut().unwrap().drawable = false;
    assert_eq!(attached(&frame).cursor, Some(at));
    above.area.y = at.1 + 1;
    above.area.height -= 3;
    above.body.y = at.1 + 2;
    above.body.height -= 3;
    *frame.editor.panes.last_mut().unwrap() = above;
    assert_eq!(attached(&frame).cursor, Some(at));
}

#[test]
fn the_desktop_window_paints_every_caret() {
    let mut editor = Editor::new("one two\n");
    let frame = editor.frame();
    let at = caret(&frame);
    let attached = Screen::draw(|screen| {
        crate::ui::render_window_host_frame(screen, &frame, TerminalColorDepth::TrueColor);
    });
    let standalone = Screen::draw(|screen| {
        crate::ui::render_native_frame(
            screen,
            &frame,
            crate::ui::SessionMode::Standalone,
            TerminalColorDepth::TrueColor,
        );
    });
    for screen in [attached, standalone] {
        assert_eq!(screen.cursor, None);
        assert_ne!(screen.ground(at), screen.ground((at.0 + 1, at.1)));
    }
}

#[test]
fn a_terminal_pane_uses_the_cursor_where_the_child_left_it() {
    let mut editor = Editor::new("");
    let app = editor.app();
    let terminal = app.terminals.insert_test_session(40, 10);
    app.active_mut().terminal = Some(terminal);
    let feed = |editor: &mut Editor, bytes: &str| {
        editor.app().apply_terminal_output_observed(
            crate::terminal::TerminalOutput::Bytes {
                id: terminal,
                bytes: bytes.as_bytes().to_vec(),
            },
            true,
        );
    };
    feed(&mut editor, "$ ls");
    let frame = editor.frame();
    let body = frame.editor.panes[0].body;
    let screen = editor.screen();
    assert_eq!(screen.cursor, Some((body.x + 4, body.y)));
    assert_eq!(
        screen.ground((body.x + 4, body.y)),
        screen.ground((body.x + 3, body.y))
    );
    // Either half of a wide character is the character's first cell.
    feed(&mut editor, "界\x1b[1;6H");
    assert_eq!(editor.screen().cursor, Some((body.x + 4, body.y)));
    feed(&mut editor, "\x1b[?25l");
    assert_eq!(editor.screen().cursor, None);
    feed(&mut editor, "\x1b[?25h\x1b[2;1H");
    assert_eq!(editor.screen().cursor, Some((body.x, body.y + 1)));
    // An attached desktop window has no cursor to use.
    let frame = editor.frame();
    let window = Screen::draw(|screen| {
        crate::ui::render_window_host_frame(screen, &frame, TerminalColorDepth::TrueColor);
    });
    assert_eq!(window.cursor, None);
    assert_ne!(
        window.ground((body.x, body.y + 1)),
        window.ground((body.x + 1, body.y + 1))
    );
}

#[test]
fn a_selection_change_under_a_still_caret_reaches_an_attached_client() {
    use crate::protocol::EditorDamageFrame;
    let mut editor = Editor::new("one two\nsecond\nthird\nfourth\nfifth\nsixth\n");
    let at = caret(&editor.frame());
    let base = wire(&editor.frame());
    editor
        .app()
        .active_mut()
        .replace_selection(Selection::single(Range::new(2, 0)));
    let next = editor.frame();
    assert_eq!(caret(&next), at);
    let next = wire(&next);
    assert_ne!(base.editor.panes, next.editor.panes);
    let damage = EditorDamageFrame::between(&base, &next).expect("a partial update");
    let mut applied = base.clone();
    assert!(damage.apply(&mut applied));
    assert_eq!(applied, next);
    let mut toggled = next.clone();
    toggled.editor.native_cursor = false;
    assert!(EditorDamageFrame::between(&next, &toggled).is_none());
}
