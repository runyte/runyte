// SPDX-License-Identifier: MPL-2.0

//! Writes one drawn frame to the terminal without showing the cursor on its
//! way.
//!
//! Ratatui changes cells while the cursor of the previous frame is still
//! visible, shows it before moving it to its new place, and writes these steps
//! separately. A terminal that animates its cursor shows every stop. This
//! backend collects a frame and writes it once, with the cursor hidden until it
//! stands in its final place. Terminals with synchronized updates (private mode
//! 2026) present the whole frame at once; others ignore that mode and still see
//! the cursor hidden and shown around the change.
//!
//! A frame without a cursor, before and after, needs none of this and keeps
//! the bytes Crossterm writes for it.

#[cfg(test)]
#[path = "tests/frame_backend.rs"]
mod tests;

use std::io::{self, Stdout, Write};

use crossterm::{
    cursor::{Hide, MoveTo, Show},
    queue,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use ratatui::{
    backend::{Backend, ClearType, CrosstermBackend, WindowSize},
    buffer::Cell,
    layout::{Position, Size},
};

/// The backend every terminal client draws with.
pub(crate) type TerminalBackend = FrameBackend<Stdout>;

/// What the terminal's cursor looks like, as far as this backend knows. The
/// startup screen, the shell and a resize change it from outside, so both
/// values can be unknown.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Cursor {
    visible: Option<bool>,
    position: Option<Position>,
}

pub(crate) struct FrameBackend<W: Write> {
    output: W,
    /// The cursor the terminal has now.
    shown: Cursor,
    /// Set between [`Backend::draw`] and [`Backend::flush`].
    frame: Option<PendingFrame>,
    /// The changed cells of the current frame, kept for its allocation.
    cells: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
struct PendingFrame {
    changed: bool,
    cursor: Cursor,
}

impl<W: Write> FrameBackend<W> {
    pub(crate) const fn new(output: W) -> Self {
        Self {
            output,
            shown: Cursor {
                visible: None,
                position: None,
            },
            frame: None,
            cells: Vec::new(),
        }
    }

    /// Crossterm's own output, for everything that is not part of a frame.
    fn direct(&mut self) -> CrosstermBackend<&mut W> {
        CrosstermBackend::new(&mut self.output)
    }

    fn present(&mut self, frame: PendingFrame) -> io::Result<()> {
        // An unknown cursor may be visible, so it is treated as one.
        let was_visible = self.shown.visible != Some(false);
        let visible = frame.cursor.visible.unwrap_or(was_visible);
        let mut bytes = Vec::new();
        if !was_visible && !visible {
            bytes.append(&mut self.cells);
            queue!(bytes, Hide)?;
        } else if frame.changed {
            queue!(bytes, BeginSynchronizedUpdate)?;
            if was_visible {
                queue!(bytes, Hide)?;
            }
            bytes.append(&mut self.cells);
            if visible {
                if let Some(position) = frame.cursor.position {
                    queue!(bytes, MoveTo(position.x, position.y))?;
                }
                queue!(bytes, Show)?;
            }
            queue!(bytes, EndSynchronizedUpdate)?;
        } else if visible {
            // Nothing to redraw. Writing a cursor that is already there would
            // restart its blinking or its animation.
            if frame.cursor.position != self.shown.position
                && let Some(position) = frame.cursor.position
            {
                queue!(bytes, MoveTo(position.x, position.y))?;
            }
            if self.shown.visible != Some(true) {
                queue!(bytes, Show)?;
            }
        } else {
            queue!(bytes, Hide)?;
        }
        // A failed write can stop anywhere, so nothing is known until it ends.
        self.shown = Cursor::default();
        self.output.write_all(&bytes)?;
        self.output.flush()?;
        self.shown = Cursor {
            visible: Some(visible),
            position: visible.then_some(frame.cursor.position).flatten(),
        };
        Ok(())
    }
}

impl<W: Write> Backend for FrameBackend<W> {
    type Error = io::Error;

    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let mut content = content.peekable();
        let changed = content.peek().is_some();
        let frame = self.frame.get_or_insert_with(|| {
            self.cells.clear();
            PendingFrame {
                changed: false,
                cursor: Cursor::default(),
            }
        });
        frame.changed |= changed;
        CrosstermBackend::new(&mut self.cells).draw(content)
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        if let Some(frame) = &mut self.frame {
            frame.cursor.visible = Some(false);
            return Ok(());
        }
        self.shown.visible = Some(false);
        self.direct().hide_cursor()
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        if let Some(frame) = &mut self.frame {
            frame.cursor.visible = Some(true);
            return Ok(());
        }
        self.shown.visible = Some(true);
        self.direct().show_cursor()
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        self.direct().get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        let position = position.into();
        if let Some(frame) = &mut self.frame {
            frame.cursor.position = Some(position);
            return Ok(());
        }
        self.shown.position = Some(position);
        self.direct().set_cursor_position(position)
    }

    fn clear(&mut self) -> io::Result<()> {
        self.clear_region(ClearType::All)
    }

    /// Ratatui clears after a resize and before it draws, and a terminal may
    /// move its cursor when it changes size.
    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        self.shown.position = None;
        self.direct().clear_region(clear_type)
    }

    fn append_lines(&mut self, lines: u16) -> io::Result<()> {
        self.shown.position = None;
        self.direct().append_lines(lines)
    }

    fn size(&self) -> io::Result<Size> {
        let (width, height) = crossterm::terminal::size()?;
        Ok(Size { width, height })
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        self.direct().window_size()
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.frame.take() {
            Some(frame) => self.present(frame),
            None => self.output.flush(),
        }
    }
}
