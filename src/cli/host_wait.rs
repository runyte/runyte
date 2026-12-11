// SPDX-License-Identifier: MPL-2.0

//! Waiting for a session host where a person can see it and interrupt it.
//!
//! Starting a host and attaching to it normally take a moment, and nothing is
//! shown for that. A stalled disk or a busy host can make them take long, so
//! after [`NOTICE_DELAY`] the person is told what Runyte is doing.
//!
//! Interrupting drops the future being waited for, which is what stops a host
//! that has not published its endpoint.

use std::{
    future::Future,
    io::{self, Write as _},
    time::Duration,
};

use anyhow::Result;
use tokio::time::Instant;

use super::{AttachedSurface, AttachedTerminalEvents, TerminationSignals, window::WindowFrontend};
use crate::{app::FrameGeometry, ui};

const NOTICE_DELAY: Duration = Duration::from_secs(2);
const COMMAND_LINE_NOTICE: &str =
    "runyte: waiting for the session host; press Ctrl-C to stop waiting";

/// Waits in a terminal the editor has not taken over, where Ctrl-C is a signal.
pub(super) async fn on_command_line<T>(
    start: impl Future<Output = Result<T>>,
    termination: &mut TerminationSignals,
) -> Result<T> {
    let interrupted = async { super::terminated(termination.recv().await) };
    on_command_line_until(start, interrupted).await
}

/// The same for a command that more than a signal can end.
pub(super) async fn on_command_line_until<T>(
    start: impl Future<Output = Result<T>>,
    interrupted: impl Future<Output = anyhow::Error>,
) -> Result<T> {
    until_interrupted(start, interrupted, NOTICE_DELAY, || {
        // Standard output belongs to the caller's script. `eprintln!` would
        // panic if the terminal has gone.
        let _ = writeln!(io::stderr(), "{COMMAND_LINE_NOTICE}");
    })
    .await
}

async fn until_interrupted<T>(
    start: impl Future<Output = Result<T>>,
    interrupted: impl Future<Output = anyhow::Error>,
    notice_delay: Duration,
    notice: impl FnOnce(),
) -> Result<T> {
    tokio::pin!(start, interrupted);
    let notice_due = tokio::time::sleep(notice_delay);
    tokio::pin!(notice_due);
    let mut notice = Some(notice);
    loop {
        tokio::select! {
            biased;
            error = &mut interrupted => return Err(error),
            outcome = &mut start => return outcome,
            () = &mut notice_due, if notice.is_some() => {
                if let Some(notice) = notice.take() {
                    notice();
                }
            }
        }
    }
}

/// The interactive client that waits between two attachments.
pub(super) struct Client<'a, S> {
    pub(super) window: Option<&'static dyn WindowFrontend>,
    pub(super) terminal: &'a mut S,
    pub(super) events: &'a mut AttachedTerminalEvents,
    pub(super) geometry: &'a mut FrameGeometry,
}

/// What an input event means to a client that only waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Input {
    Stop,
    Resize(u16, u16),
    Other,
}

pub(super) enum Waited<T> {
    Finished(T),
    /// The person stopped the wait, and stays in the client.
    Interrupted,
    /// The window was closed, or the terminal is gone.
    Closed,
}

/// Waits in a client that owns its terminal or window, where Ctrl-C is a key.
///
/// Until the wait is shown, keys stay queued for the session that follows, as
/// they do when a start is quick. From then on they answer what is on screen:
/// Esc and Ctrl-C stop the wait, and anything else, including what was typed
/// before, is discarded.
///
/// The person asked for the session at `asked`, and `terminated` ends the client.
pub(super) async fn in_client<T>(
    start: impl Future<Output = T>,
    asked: Instant,
    destination: &str,
    client: Client<'_, impl AttachedSurface>,
    terminated: impl Future<Output = anyhow::Error>,
) -> Result<Waited<T>> {
    let Client {
        window,
        terminal,
        events,
        geometry,
    } = client;
    tokio::pin!(start, terminated);
    let notice_due = tokio::time::sleep_until(asked + NOTICE_DELAY);
    tokio::pin!(notice_due);
    let mut showing = false;
    loop {
        let event = tokio::select! {
            biased;
            error = &mut terminated => return Err(error),
            outcome = &mut start => return Ok(Waited::Finished(outcome)),
            () = &mut notice_due, if !showing => {
                showing = true;
                if let Some(window) = window {
                    window.begin_attachment();
                }
                // Clears the previous session's screen, as attaching does.
                terminal.resize_surface(ratatui::layout::Rect::new(
                    0,
                    0,
                    geometry.screen.width,
                    geometry.screen.height,
                ))?;
                events
                    .discard_queued()
                    .map_or(Input::Other, |(width, height)| Input::Resize(width, height))
            }
            event = events.next_while_waiting(), if showing => match event {
                Some(event) => event?,
                None => return Ok(Waited::Closed),
            }
        };
        if window.is_some_and(WindowFrontend::take_close_request) {
            return Ok(Waited::Closed);
        }
        match event {
            Input::Stop => return Ok(Waited::Interrupted),
            Input::Resize(width, height) => {
                *geometry = ui::frame_geometry(ratatui::layout::Rect::new(0, 0, width, height));
            }
            Input::Other => {}
        }
        // A window also takes this as the answer to the key it just sent.
        terminal.draw_host_wait(destination)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOON: Duration = Duration::from_millis(20);
    const NEVER: Duration = Duration::from_secs(3600);

    #[tokio::test]
    async fn a_quick_start_says_nothing() {
        let mut said = false;
        let outcome = until_interrupted(
            async { Ok(7) },
            std::future::pending(),
            Duration::ZERO,
            || said = true,
        )
        .await;
        assert_eq!(outcome.unwrap(), 7);
        assert!(!said);
    }

    #[tokio::test]
    async fn a_slow_start_is_reported_once_and_still_finishes() {
        let (reported, report) = tokio::sync::oneshot::channel();
        let outcome = until_interrupted(
            async {
                report.await.unwrap();
                tokio::time::sleep(SOON).await;
                Ok(7)
            },
            std::future::pending(),
            SOON,
            || reported.send(()).unwrap(),
        )
        .await;
        assert_eq!(outcome.unwrap(), 7);
    }

    #[tokio::test]
    async fn an_interrupt_drops_the_start_with_or_without_a_notice() {
        for delay in [Duration::ZERO, NEVER] {
            let (start, mut dropped) = tokio::sync::oneshot::channel::<()>();
            let outcome = until_interrupted(
                async move {
                    let _start = start;
                    std::future::pending::<Result<()>>().await
                },
                async {
                    tokio::time::sleep(SOON).await;
                    anyhow::anyhow!("interrupted")
                },
                delay,
                || (),
            )
            .await;
            assert_eq!(outcome.unwrap_err().to_string(), "interrupted");
            assert!(matches!(
                dropped.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Closed)
            ));
        }
    }
}
