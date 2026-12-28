// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::terminal::emulator::Emulator;
use std::{cell::RefCell, rc::Rc};

const BEGIN: &str = "\x1b[?2026h";
const END: &str = "\x1b[?2026l";
const HIDE: &str = "\x1b[?25l";
const SHOW: &str = "\x1b[?25h";

/// Every write that reached the terminal, one entry each.
#[derive(Clone, Default)]
struct Screen {
    writes: Rc<RefCell<Vec<Vec<u8>>>>,
    broken: Rc<RefCell<bool>>,
}

impl Screen {
    fn take(&self) -> Vec<String> {
        self.writes
            .borrow_mut()
            .drain(..)
            .map(|bytes| String::from_utf8(bytes).unwrap())
            .collect()
    }

    fn take_one(&self) -> String {
        let mut writes = self.take();
        assert_eq!(writes.len(), 1, "{writes:?}");
        writes.remove(0)
    }
}

impl Write for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if *self.broken.borrow() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.writes.borrow_mut().push(bytes.to_vec());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn cells(text: &[(u16, u16, &str)]) -> Vec<(u16, u16, Cell)> {
    text.iter()
        .map(|(x, y, symbol)| {
            let mut cell = Cell::default();
            cell.set_symbol(symbol);
            (*x, *y, cell)
        })
        .collect()
}

/// Does what `Terminal::draw` does once it has compared two frames.
fn frame(
    backend: &mut FrameBackend<Screen>,
    text: &[(u16, u16, &str)],
    cursor: Option<(u16, u16)>,
) -> io::Result<()> {
    let cells = cells(text);
    backend.draw(cells.iter().map(|(x, y, cell)| (*x, *y, cell)))?;
    match cursor {
        Some(position) => {
            backend.show_cursor()?;
            backend.set_cursor_position(position)?;
        }
        None => backend.hide_cursor()?,
    }
    backend.flush()
}

fn crossterm_cells(text: &[(u16, u16, &str)]) -> String {
    let mut bytes = Vec::new();
    let cells = cells(text);
    CrosstermBackend::new(&mut bytes)
        .draw(cells.iter().map(|(x, y, cell)| (*x, *y, cell)))
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn a_changed_frame_hides_the_cursor_until_it_stands_in_its_place() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    frame(&mut backend, &[(0, 0, "a")], Some((1, 0))).unwrap();
    screen.take();

    frame(&mut backend, &[(1, 0, "b"), (0, 9, "status")], Some((2, 0))).unwrap();
    let cells = crossterm_cells(&[(1, 0, "b"), (0, 9, "status")]);
    assert_eq!(
        screen.take_one(),
        format!("{BEGIN}{HIDE}{cells}\x1b[1;3H{SHOW}{END}")
    );
}

#[test]
fn a_cursor_can_appear_and_disappear_with_a_frame() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    frame(&mut backend, &[(0, 0, "a")], None).unwrap();
    screen.take();

    let cells = crossterm_cells(&[(0, 1, ":")]);
    frame(&mut backend, &[(0, 1, ":")], Some((1, 1))).unwrap();
    assert_eq!(
        screen.take_one(),
        format!("{BEGIN}{cells}\x1b[2;2H{SHOW}{END}")
    );
    frame(&mut backend, &[(0, 1, ":")], None).unwrap();
    assert_eq!(screen.take_one(), format!("{BEGIN}{HIDE}{cells}{END}"));
}

#[test]
fn a_frame_without_changes_writes_no_more_than_the_cursor_needs() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    frame(&mut backend, &[(0, 0, "a")], Some((1, 0))).unwrap();
    screen.take();

    frame(&mut backend, &[], Some((1, 0))).unwrap();
    assert_eq!(screen.take().concat(), "");
    frame(&mut backend, &[], Some((4, 2))).unwrap();
    assert_eq!(screen.take().concat(), "\x1b[3;5H");
    frame(&mut backend, &[], None).unwrap();
    assert_eq!(screen.take().concat(), HIDE);
    frame(&mut backend, &[], Some((4, 2))).unwrap();
    assert_eq!(screen.take().concat(), format!("\x1b[3;5H{SHOW}"));
}

#[test]
fn a_frame_without_a_cursor_keeps_the_bytes_crossterm_writes() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    frame(&mut backend, &[(0, 0, "a")], None).unwrap();
    screen.take();

    for text in [&[(3, 4, "x"), (4, 4, "y")][..], &[]] {
        frame(&mut backend, text, None).unwrap();
        assert_eq!(
            screen.take_one(),
            format!("{}{HIDE}", crossterm_cells(text))
        );
    }
}

#[test]
fn underline_colors_are_written_with_colons() {
    use ratatui::style::{Color, Modifier};

    // Crossterm writes no colours under NO_COLOR and decides that once per
    // process, so the test then runs in a child without the variable.
    if std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()) {
        let root = crate::test_support::TestRuntimeRoot::new("underline-color").unwrap();
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        crate::test_support::isolate_user_paths(&mut command, root.path());
        let output = command
            .env_remove("NO_COLOR")
            .args([
                "--exact",
                "tui::frame_backend::tests::underline_colors_are_written_with_colons",
                "--nocapture",
            ])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        // A name that matches no test would pass without running anything.
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let colors = [Color::Rgb(62, 84, 14), Color::Indexed(100), Color::Reset];
    let cells: Vec<Cell> = colors
        .iter()
        .map(|color| {
            let mut cell = Cell::default();
            cell.set_symbol("u");
            cell.modifier = Modifier::UNDERLINED;
            cell.underline_color = *color;
            cell
        })
        .collect();
    let content = || (0u16..).zip(&cells).map(|(x, cell)| (x, 0, cell));
    let mut crossterm = Vec::new();
    CrosstermBackend::new(&mut crossterm)
        .draw(content())
        .unwrap();
    let crossterm = String::from_utf8(crossterm).unwrap();
    for semicolons in ["\x1b[58;2;62;84;14m", "\x1b[58;5;100m"] {
        assert!(crossterm.contains(semicolons), "{crossterm:?}");
    }

    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    frame(&mut backend, &[(0, 0, "a")], None).unwrap();
    screen.take();
    backend.draw(content()).unwrap();
    backend.hide_cursor().unwrap();
    backend.flush().unwrap();
    let expected = crossterm
        .replace("\x1b[58;2;62;84;14m", "\x1b[58:2::62:84:14m")
        .replace("\x1b[58;5;100m", "\x1b[58:5:100m");
    assert!(!expected.contains("\x1b[58;"), "{expected:?}");
    assert_eq!(screen.take_one(), format!("{expected}{HIDE}"));

    // The emulator of a terminal pane reads both forms alike.
    for written in [&crossterm, &expected] {
        let mut emulator = Emulator::new(8, 2);
        emulator.feed(written.as_bytes());
        let line = emulator.grid().line(0).unwrap();
        for cell in &line[..3] {
            assert_eq!(cell.character, 'u');
            assert_eq!(
                cell.attributes,
                crate::terminal::grid::Attributes::UNDERLINE
            );
        }
    }
}

#[test]
fn only_a_whole_underline_color_is_rewritten() {
    for (written, expected) in [
        // Text that only looks like the parameters.
        ("58;2;1;2;3m", "58;2;1;2;3m"),
        // Other attributes, also in the sequence of an underline colour.
        ("\x1b[38;2;58;2;3m", "\x1b[38;2;58;2;3m"),
        ("\x1b[58;2;1;2;3;4m", "\x1b[58;2;1;2;3;4m"),
        ("\x1b[58;2;1;2m", "\x1b[58;2;1;2m"),
        ("\x1b[58;5;1;2m", "\x1b[58;5;1;2m"),
        ("\x1b[58;6;1m", "\x1b[58;6;1m"),
        ("\x1b[58;2;;2;3m", "\x1b[58;2;;2;3m"),
        ("\x1b[58;2;1;2;3H", "\x1b[58;2;1;2;3H"),
        // A sequence that does not end.
        ("\x1b[58;2;1;2;3", "\x1b[58;2;1;2;3"),
        ("\x1b[58;", "\x1b[58;"),
        ("\x1b", "\x1b"),
        // Several in one frame, next to each other and to text.
        (
            "a\x1b[58;2;1;2;3m\x1b[58;5;7mb\x1b[59m\x1b[58;2;255;0;255mc",
            "a\x1b[58:2::1:2:3m\x1b[58:5:7mb\x1b[59m\x1b[58:2::255:0:255mc",
        ),
    ] {
        let mut bytes = written.as_bytes().to_vec();
        separate_underline_colors_with_colons(&mut bytes, 0);
        assert_eq!(String::from_utf8(bytes).unwrap(), expected);
    }

    // Bytes of an earlier call are left as they are.
    let mut bytes = b"\x1b[58;5;1m\x1b[58;5;2m".to_vec();
    separate_underline_colors_with_colons(&mut bytes, 9);
    assert_eq!(bytes, b"\x1b[58;5;1m\x1b[58:5:2m");
}

#[test]
fn calls_outside_a_frame_reach_the_terminal_at_once() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    backend.show_cursor().unwrap();
    assert_eq!(screen.take().concat(), SHOW);
    backend.set_cursor_position((2, 1)).unwrap();
    assert_eq!(screen.take().concat(), "\x1b[2;3H");
    backend.hide_cursor().unwrap();
    assert_eq!(screen.take().concat(), HIDE);
    backend.clear().unwrap();
    assert_eq!(screen.take().concat(), "\x1b[2J");
    backend.append_lines(2).unwrap();
    assert_eq!(screen.take().concat(), "\n\n");

    *screen.broken.borrow_mut() = true;
    assert!(backend.show_cursor().is_err());
}

#[test]
fn a_resize_places_the_cursor_again() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    frame(&mut backend, &[(0, 0, "a")], Some((1, 0))).unwrap();
    backend.clear_region(ClearType::All).unwrap();
    screen.take();

    frame(&mut backend, &[], Some((1, 0))).unwrap();
    assert_eq!(screen.take().concat(), "\x1b[1;2H");
}

#[test]
fn a_failed_write_leaves_nothing_assumed_about_the_cursor() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    frame(&mut backend, &[(0, 0, "a")], Some((1, 0))).unwrap();
    *screen.broken.borrow_mut() = true;
    assert!(frame(&mut backend, &[(0, 0, "b")], Some((1, 0))).is_err());
    *screen.broken.borrow_mut() = false;
    screen.take();

    frame(&mut backend, &[], Some((1, 0))).unwrap();
    assert_eq!(screen.take().concat(), format!("\x1b[1;2H{SHOW}"));
}

#[test]
fn a_terminal_ends_a_frame_with_the_cursor_in_its_place() {
    let screen = Screen::default();
    let mut backend = FrameBackend::new(screen.clone());
    let mut emulator = Emulator::new(20, 5);
    let mut feed = || emulator_state(&mut emulator, &screen);

    frame(&mut backend, &[(0, 0, "a"), (0, 4, "z")], Some((3, 2))).unwrap();
    assert_eq!(feed(), (true, (2, 3)));
    frame(&mut backend, &[(5, 4, "z")], Some((4, 1))).unwrap();
    assert_eq!(feed(), (true, (1, 4)));
    frame(&mut backend, &[(6, 4, "z")], None).unwrap();
    assert!(!feed().0);
}

fn emulator_state(emulator: &mut Emulator, screen: &Screen) -> (bool, (usize, usize)) {
    for write in screen.take() {
        emulator.feed(write.as_bytes());
    }
    let cursor = emulator.grid().cursor;
    (emulator.modes.cursor_visible, (cursor.row, cursor.column))
}
