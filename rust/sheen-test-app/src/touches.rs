//! Keeps track of the fingers on the screen.

/// Fingers shown at the same time. The shader's array has the same size.
pub const MAX_SHOWN: usize = 10;

/// Every finger that is on the window, as `(id, x, y)` in layout units.
#[derive(Debug, Default)]
pub struct Touches(Vec<(i32, f64, f64)>);

impl Touches {
    /// Adds a finger, or moves it if it's already there.
    ///
    /// # Arguments
    ///
    /// * `id` - The compositor's number for the finger.
    /// * `x`, `y` - Where it is, from the window's top left corner.
    pub fn place(&mut self, id: i32, x: f64, y: f64) {
        self.lift(id);
        self.0.push((id, x, y));
    }

    /// Removes a finger that left the screen.
    ///
    /// # Arguments
    ///
    /// * `id` - The compositor's number for the finger.
    pub fn lift(&mut self, id: i32) {
        self.0.retain(|(other, ..)| *other != id);
    }

    /// Forgets all fingers, because the compositor took the touch away.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Lists the fingers in the renderer's coordinates: pixels from the bottom left corner.
    ///
    /// # Arguments
    ///
    /// * `scale` - Pixels per layout unit.
    /// * `height` - The window's height in pixels.
    ///
    /// # Returns
    ///
    /// The x and y of each finger, one after the other, for at most [`MAX_SHOWN`] fingers.
    pub fn for_shader(&self, scale: i32, height: i32) -> Vec<f32> {
        let scale = f64::from(scale);

        self.0
            .iter()
            .take(MAX_SHOWN)
            .flat_map(|(_, x, y)| [(x * scale) as f32, (f64::from(height) - y * scale) as f32])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The marker appears under the finger: OpenGL counts rows from the bottom.
    #[test]
    fn fr21_fingers_are_shown_where_they_touch() {
        let mut touches = Touches::default();
        touches.place(0, 10.0, 20.0);
        assert_eq!(touches.for_shader(3, 2220), [30.0, 2160.0]);
    }

    /// A moving finger stays one finger, and only the lifted one disappears.
    #[test]
    fn fr21_fingers_are_told_apart() {
        let mut touches = Touches::default();
        touches.place(0, 1.0, 1.0);
        touches.place(1, 5.0, 5.0);
        touches.place(0, 2.0, 2.0);
        touches.lift(1);
        assert_eq!(touches.for_shader(1, 10), [2.0, 8.0]);

        touches.clear();
        assert!(touches.for_shader(1, 10).is_empty());
    }

    /// More fingers than the shader has room for are left out.
    #[test]
    fn fr21_too_many_fingers_are_safe() {
        let mut touches = Touches::default();

        for id in 0..20 {
            touches.place(id, 1.0, 1.0);
        }

        assert_eq!(touches.for_shader(1, 10).len(), 2 * MAX_SHOWN);
    }
}
