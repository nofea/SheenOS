//! Decides when to draw: only when something changed, and one frame at a time.

/// Tracks whether a new frame is wanted and whether one is on its way to the panel.
#[derive(Debug, Default)]
pub struct Frames {
    wanted: bool,
    in_flight: bool,
}

impl Frames {
    /// Asks for a new frame because something on the screen changed.
    pub fn request(&mut self) {
        self.wanted = true;
    }

    /// Claims the next frame, if one is wanted and the panel is ready for it.
    ///
    /// # Returns
    ///
    /// True if the caller must draw now and call [`Frames::finished`] later.
    pub fn start(&mut self) -> bool {
        if self.in_flight || !self.wanted {
            return false;
        }

        self.wanted = false;
        self.in_flight = true;
        true
    }

    /// Records that the frame reached the panel, so the next one may start.
    pub fn finished(&mut self) {
        self.in_flight = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An unchanged screen costs no drawing.
    #[test]
    fn fr20_nothing_is_drawn_without_a_request() {
        assert!(!Frames::default().start());
    }

    /// Changes made while a frame is on its way are drawn together, once, after it.
    #[test]
    fn fr20_requests_during_a_frame_become_one_next_frame() {
        let mut frames = Frames::default();
        frames.request();
        assert!(frames.start());

        frames.request();
        frames.request();
        assert!(!frames.start());

        frames.finished();
        assert!(frames.start());

        frames.finished();
        assert!(!frames.start());
    }
}
