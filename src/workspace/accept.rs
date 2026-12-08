// SPDX-License-Identifier: MPL-2.0

//! Accepting local connections for as long as their listener exists.
//!
//! `accept` fails when the process or the system runs out of descriptors or
//! memory, which passes. A listener given up on then cannot be reached again,
//! and neither can what it serves.

use std::{io, time::Duration};

use tokio::{
    net::{UnixListener, UnixStream},
    time::Instant,
};

/// How long to wait after a failure. A connection stays queued while there is
/// no descriptor for it, so the next attempt would fail at once.
const PAUSE: Duration = Duration::from_millis(100);
/// How often to log that accepting fails.
const REPORT_INTERVAL: Duration = Duration::from_secs(60);

pub(super) trait Accept {
    fn accept_stream(&self) -> impl Future<Output = io::Result<UnixStream>> + Send;
}

impl Accept for UnixListener {
    async fn accept_stream(&self) -> io::Result<UnixStream> {
        self.accept().await.map(|(stream, _)| stream)
    }
}

/// The failures of one listener.
pub(super) struct Acceptor {
    /// What the connections are for, for the log.
    purpose: &'static str,
    retry_at: Option<Instant>,
    reported_at: Option<Instant>,
}

impl Acceptor {
    pub(super) fn new(purpose: &'static str) -> Self {
        Self {
            purpose,
            retry_at: None,
            reported_at: None,
        }
    }

    /// The next connection. Cancellation-safe: a pause that is cut short goes
    /// on in the next call.
    pub(super) async fn accept(&mut self, listener: &impl Accept) -> UnixStream {
        loop {
            if let Some(retry_at) = self.retry_at {
                tokio::time::sleep_until(retry_at).await;
                self.retry_at = None;
            }
            match listener.accept_stream().await {
                Ok(stream) => return stream,
                Err(error) => {
                    if self.failed(Instant::now()) {
                        crate::log_warn!(
                            "transport",
                            "cannot accept a connection, trying again: {error}";
                            "purpose" => self.purpose
                        );
                    }
                }
            }
        }
    }

    /// Notes a failure, and says whether to log it.
    fn failed(&mut self, now: Instant) -> bool {
        self.retry_at = Some(now + PAUSE);
        let report = self
            .reported_at
            .is_none_or(|reported_at| now.duration_since(reported_at) >= REPORT_INTERVAL);
        if report {
            self.reported_at = Some(now);
        }
        report
    }
}

/// A listener that fails to accept a connection as often as its test says.
#[cfg(test)]
pub(super) struct Starved {
    listener: UnixListener,
    /// The connection it fails to accept, which stays queued as in the kernel.
    queued: tokio::sync::Mutex<Option<UnixStream>>,
    failures: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

#[cfg(test)]
impl Starved {
    /// Such a listener, and how many more of its attempts fail.
    pub(super) fn new(
        listener: UnixListener,
    ) -> (Self, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let starved = Self {
            listener,
            queued: Default::default(),
            failures: Default::default(),
        };
        let failures = starved.failures.clone();
        (starved, failures)
    }
}

#[cfg(test)]
impl Accept for Starved {
    async fn accept_stream(&self) -> io::Result<UnixStream> {
        use std::sync::atomic::Ordering::SeqCst;

        let mut queued = self.queued.lock().await;
        if queued.is_none() {
            *queued = Some(self.listener.accept_stream().await?);
        }
        if self
            .failures
            .fetch_update(SeqCst, SeqCst, |left| left.checked_sub(1))
            .is_ok()
        {
            return Err(io::Error::from_raw_os_error(libc::EMFILE));
        }
        Ok(queued.take().unwrap())
    }
}

#[cfg(test)]
impl std::os::fd::AsRawFd for Starved {
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.listener.as_raw_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lasting_failure_is_logged_once_a_minute() {
        let mut acceptor = Acceptor::new("test");
        let start = Instant::now();
        let logged = (0..1_800)
            .filter(|attempt| acceptor.failed(start + PAUSE * *attempt))
            .count();
        assert_eq!(logged, 3);
    }

    #[tokio::test]
    async fn a_pause_that_is_cut_short_goes_on() {
        let mut acceptor = Acceptor::new("test");
        let retry_at = Instant::now() + Duration::from_millis(300);
        acceptor.retry_at = Some(retry_at);
        let root = crate::test_support::TestRuntimeRoot::new("accept-pause").unwrap();
        let socket = root.path().join("socket");
        let listener = UnixListener::bind(&socket).unwrap();
        let _client = UnixStream::connect(&socket).await.unwrap();
        while tokio::time::timeout(Duration::from_millis(10), acceptor.accept(&listener))
            .await
            .is_err()
        {}
        assert!(Instant::now() >= retry_at);
    }
}
