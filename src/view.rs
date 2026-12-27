//! Zoom, position and turning. Photos and videos share this. All sizes are in screen pixels.

use eframe::egui::{Vec2, vec2};

const MOST: f32 = 32.0;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct View {
    /// Screen pixels per picture pixel. None follows the window.
    zoom: Option<f32>,
    /// From the middle of the window to the middle of the picture.
    pub offset: Vec2,
    /// Quarter turns clockwise.
    pub turns: u8,
}

/// The zoom that shows the whole picture. Small photos stay at their own size, videos fill the window.
pub fn whole(picture: Vec2, window: Vec2, enlarge: bool) -> f32 {
    let fit = (window / picture).min_elem();
    if enlarge { fit } else { fit.min(1.0) }
}

impl View {
    pub fn zoom(&self, whole: f32) -> f32 {
        self.zoom.unwrap_or(whole)
    }

    pub fn is_whole(&self) -> bool {
        self.zoom.is_none()
    }

    /// Zooms so that the point under `at`, measured from the middle of the window, stays there.
    pub fn zoom_to(&mut self, zoom: f32, at: Vec2, whole: f32) {
        let before = self.zoom(whole);
        let after = zoom.clamp(whole.min(1.0), MOST.max(whole));
        self.offset = at - (at - self.offset) * (after / before);
        self.zoom = ((after / whole - 1.0).abs() > 0.001).then_some(after);
    }

    pub fn show_whole(&mut self) {
        self.zoom = None;
    }

    pub fn turn(&mut self) {
        self.turns = (self.turns + 1) % 4;
        self.offset = vec2(-self.offset.y, self.offset.x);
    }

    /// Keeps the picture from being dragged out of the window.
    pub fn settle(&mut self, picture: Vec2, window: Vec2, whole: f32) {
        let room = ((picture * self.zoom(whole) - window) / 2.0).max(Vec2::ZERO);
        self.offset = self.offset.clamp(-room, room);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Vec2 = vec2(4000.0, 3000.0);
    const WINDOW: Vec2 = vec2(1000.0, 1000.0);

    #[test]
    fn fits() {
        assert_eq!(whole(PICTURE, WINDOW, false), 0.25);
        assert_eq!(whole(vec2(100.0, 50.0), WINDOW, false), 1.0);
        assert_eq!(whole(vec2(100.0, 50.0), WINDOW, true), 10.0);
    }

    #[test]
    fn the_point_under_the_pointer_stays() {
        let mut view = View::default();
        let at = vec2(200.0, -100.0);
        let under = |view: &View| (at - view.offset) / view.zoom(0.25);
        let before = under(&view);
        for zoom in [0.5, 2.0, 7.0, 1.0] {
            view.zoom_to(zoom, at, 0.25);
            assert!((under(&view) - before).length() < 0.01, "{view:?}");
        }
    }

    #[test]
    fn zooming_out_ends_at_the_whole_picture() {
        let mut view = View::default();
        view.zoom_to(3.0, vec2(400.0, 400.0), 0.25);
        view.zoom_to(0.01, vec2(-300.0, 0.0), 0.25);
        view.settle(PICTURE, WINDOW, 0.25);
        assert_eq!(view, View::default());
    }

    #[test]
    fn cannot_be_dragged_away() {
        let mut view = View::default();
        view.zoom_to(1.0, Vec2::ZERO, 0.25);
        view.offset = vec2(9000.0, -9000.0);
        view.settle(PICTURE, WINDOW, 0.25);
        assert_eq!(view.offset, vec2(1500.0, -1000.0));
    }

    #[test]
    fn four_turns_change_nothing() {
        let mut view = View::default();
        view.zoom_to(1.0, vec2(50.0, 20.0), 0.25);
        let before = view;
        for _ in 0..4 {
            view.turn();
        }
        assert_eq!(view, before);
    }
}
