//! Decides when to draw: only when something changed, one frame at a time, and never while the screen is off.

/// Tracks whether a new frame is wanted and whether one is on its way to the panel.
#[derive(Debug, Default)]
pub struct Frames {
    wanted: bool,
    in_flight: bool,
    off: bool,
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
        if self.off || self.in_flight || !self.wanted {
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

    /// Records whether the screen is on. Turning it on asks for a new frame, because
    /// the panel shows nothing until it gets one.
    ///
    /// # Arguments
    ///
    /// * `on` - The new state.
    pub fn set_screen(&mut self, on: bool) {
        self.off = !on;

        if on {
            self.wanted = true;
        } else {
            // The panel drops a frame that is on its way and never reports it.
            self.in_flight = false;
        }
    }

    /// Checks whether the screen is on.
    ///
    /// # Returns
    ///
    /// True unless it was turned off.
    pub fn screen_is_on(&self) -> bool {
        !self.off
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
    /// A screen that is off costs no drawing, and turning it on shows the picture
    /// again even if nothing changed and the last frame was dropped.
    #[test]
    fn fr21_the_picture_returns_when_the_screen_is_turned_on() {
        let mut frames = Frames::default();
        frames.request();
        assert!(frames.start());

        frames.set_screen(false);
        assert!(!frames.screen_is_on());
        frames.request();
        assert!(!frames.start());

        frames.set_screen(true);
        assert!(frames.screen_is_on());
        assert!(frames.start());
    }
}
