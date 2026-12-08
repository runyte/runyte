// SPDX-License-Identifier: MPL-2.0

//! Which frames one interactive attachment was sent, and whether its window
//! has drawn one of them. The host loop owns the attachment itself.

use crate::protocol::{AttachmentHealth, FrameId};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct AttachmentFrames {
    /// The first and the latest frame sent to this attachment.
    published: Option<(FrameId, FrameId)>,
    drawn: bool,
}

impl AttachmentFrames {
    pub(super) fn publish(&mut self, frame: FrameId) {
        self.published = Some((self.published.map_or(frame, |(first, _)| first), frame));
    }

    /// Accepts the frontend's word for a frame this attachment was sent.
    ///
    /// A frame outside that range belongs to an earlier attachment or to
    /// another host, and says nothing about this one.
    pub(super) fn draw(&mut self, frame: FrameId) {
        self.drawn |= self
            .published
            .is_some_and(|(first, last)| first <= frame && frame <= last);
    }

    pub(super) fn health(&self, id: u64, window: bool) -> AttachmentHealth {
        AttachmentHealth {
            id,
            window,
            drawn: window.then_some(self.drawn),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_frame_sent_to_this_attachment_counts_as_drawn() {
        let frame = FrameId::from_raw;
        let drawn = |frames: &AttachmentFrames| frames.health(7, true).drawn;
        let mut frames = AttachmentFrames::default();
        frames.draw(frame(4));
        assert_eq!(drawn(&frames), Some(false), "nothing was sent yet");
        frames.publish(frame(4));
        frames.publish(frame(6));
        for outside in [3, 7] {
            frames.draw(frame(outside));
            assert_eq!(drawn(&frames), Some(false), "frame {outside}");
        }
        // A window may draw the first frame after the host sent another.
        frames.draw(frame(4));
        assert_eq!(drawn(&frames), Some(true));
        frames.publish(frame(8));
        assert_eq!(drawn(&frames), Some(true), "one drawn frame is enough");
        assert_eq!(frames.health(7, false).drawn, None, "a terminal");
    }
}
