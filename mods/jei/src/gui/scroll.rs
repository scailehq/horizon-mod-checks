//! Scroll bars, and which rows of a grid are in sight: `Scrollbar` and `GridScrollMath`.
use crate::api::{Rect, Scalable};
use mod_api::{CursorShape, DrawContext};

/// How wide a scroll bar is.
pub const WIDTH: i32 = 14;
const LEAST_MARKER: i32 = 14;
const BORDER: i32 = 1;

/// Java's `Math.round`: halves go up.
pub fn round(value: f32) -> i32 {
    (f64::from(value) + 0.5).floor() as i32
}

/// How much is in sight and how much isn't, in rows or in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Amount {
    /// In sight.
    pub visible: i32,
    /// Not in sight.
    pub hidden: i32,
}

/// `Scrollbar`.
#[derive(Clone, Debug, Default)]
pub struct Scrollbar {
    /// Where it is.
    pub area: Rect,
    grab: Option<f64>,
}

impl Scrollbar {
    /// One at a place.
    pub fn new(area: Rect) -> Self {
        Self { area, grab: None }
    }
    /// Whether the player holds it.
    pub fn is_dragging(&self) -> bool {
        self.grab.is_some()
    }
    /// The player lets go.
    pub fn stop(&mut self) {
        self.grab = None;
    }
    fn marker(&self, amount: Amount, offset: f32) -> Rect {
        let (w, h) = ((self.area.w - 2 * BORDER).max(0), (self.area.h - 2 * BORDER).max(0));
        let total = amount.visible.max(0) + amount.hidden.max(0);
        let height = if amount.hidden > 0 && total > 0 { round(h as f32 * (amount.visible as f32 / total as f32)).clamp(LEAST_MARKER.min(h), h) } else { h };
        Rect::new(self.area.x + BORDER, self.area.y + BORDER + round((h - height) as f32 * offset.clamp(0.0, 1.0)), w, height)
    }
    fn offset_at(&self, marker: Rect, top: f64, otherwise: f32) -> f32 {
        let travel = (self.area.h - 2 * BORDER).max(0) - marker.h;
        if travel <= 0 {
            return otherwise.clamp(0.0, 1.0);
        }
        (((top - f64::from(self.area.y + BORDER)) / f64::from(travel)) as f32).clamp(0.0, 1.0)
    }
    /// Draws it.
    pub fn draw(&self, draw: &mut dyn DrawContext, amount: Amount, offset: f32) {
        if self.area.is_empty() {
            return;
        }
        Scalable::new("jei:scrollbar_background_v2").draw(draw, self.area);
        Scalable::new("jei:scrollbar_marker_v2").draw(draw, self.marker(amount, offset));
    }
    /// The mouse's shape over it.
    pub fn cursor(&self, draw: &mut dyn DrawContext, mouse: [f64; 2], amount: Amount) {
        if self.is_dragging() {
            draw.request_cursor(CursorShape::ResizeNs);
        } else if self.area.contains(mouse[0], mouse[1]) {
            draw.request_cursor(if amount.hidden > 0 { CursorShape::PointingHand } else { CursorShape::NotAllowed });
        }
    }
    /// `startDrag`: a press on it. Beside the marker, the marker jumps there. None when it isn't for it.
    pub fn start(&mut self, mouse: [f64; 2], amount: Amount, offset: f32) -> Option<f32> {
        if amount.hidden <= 0 || !self.area.contains(mouse[0], mouse[1]) {
            return None;
        }
        let mut offset = offset;
        let mut marker = self.marker(amount, offset);
        if !marker.contains(mouse[0], mouse[1]) {
            offset = self.offset_at(marker, mouse[1] - f64::from(marker.h) / 2.0, offset);
            marker = self.marker(amount, offset);
        }
        self.grab = Some(mouse[1] - f64::from(marker.y)).filter(|grab| *grab >= 0.0);
        Some(offset)
    }
    /// `dragTo`: the mouse moved while it was held.
    pub fn drag(&self, mouse_y: f64, amount: Amount, offset: f32) -> Option<f32> {
        let grab = self.grab?;
        Some(self.offset_at(self.marker(amount, offset), mouse_y - grab, offset))
    }
}

/// `getTotalRows`.
pub fn total_rows(items: i32, columns: i32) -> i32 {
    if items == 0 || columns == 0 { 0 } else { (items + columns - 1) / columns }
}

/// `getMaxFirstItemIndex`, for a grid where `visible` places of its rows can be used.
pub fn last_first_item(items: i32, columns: i32, rows: i32, visible: i32) -> i32 {
    if items == 0 || columns == 0 || rows == 0 || visible == 0 {
        return 0;
    }
    let by_rows = (total_rows(items, columns) - rows).max(0) * columns;
    by_rows.max((items - visible).max(0)).min(items - 1)
}

/// `getHiddenRows`: how many rows a full grid can scroll.
pub fn hidden_rows(items: i32, columns: i32, rows: i32) -> i32 {
    hidden_rows_of(items, columns, rows, columns * rows)
}

/// The same for a grid with places that can't be used.
pub fn hidden_rows_of(items: i32, columns: i32, rows: i32, visible: i32) -> i32 {
    total_rows(last_first_item(items, columns, rows, visible), columns)
}

/// `getFirstRowForScrollOffset`.
pub fn first_row(hidden: i32, offset: f32) -> i32 {
    ((f64::from(offset * hidden as f32) + 0.5) as i32).max(0)
}

/// `getSmoothScrollPixelOffset`.
pub fn pixels(hidden: i32, row: i32, offset: f32) -> i32 {
    let hidden = hidden * row;
    round(hidden as f32 * offset).clamp(0, hidden)
}

/// How far a grid is scrolled in pixels: whole rows, unless scrolling is smooth.
pub fn scrolled(hidden: i32, row: i32, offset: f32) -> i32 {
    if smooth() { pixels(hidden, row, offset) } else { first_row(hidden, offset) * row }
}

/// Whether the player wants scrolling by pixels.
pub fn smooth() -> bool {
    crate::config::get().input.smooth_scrolling
}

/// What a turn of the wheel does to a grid's offset.
pub fn wheel(hidden: i32, row: i32, turn: f64) -> f32 {
    if hidden == 0 {
        return 0.0;
    }
    if smooth() { (turn * f64::from(crate::config::get().input.smooth_scroll_rate) / f64::from(hidden * row)) as f32 } else { (turn / f64::from(hidden)) as f32 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_follows_the_mouse() {
        let mut bar = Scrollbar::new(Rect::new(0, 0, 14, 102));
        let amount = Amount { visible: 5, hidden: 5 };
        assert_eq!(bar.marker(amount, 0.0), Rect::new(1, 1, 12, 50));
        assert_eq!(bar.start([5.0, 101.0], amount, 0.0), Some(1.0));
        assert_eq!(bar.drag(76.0, amount, 1.0), Some(0.5));
        bar.stop();
        assert_eq!(bar.drag(10.0, amount, 1.0), None);
        assert_eq!(bar.start([50.0, 50.0], amount, 0.0), None);
        assert_eq!(bar.start([5.0, 50.0], Amount { visible: 5, hidden: 0 }, 0.0), None);
    }

    #[test]
    fn rows_that_dont_fit_are_hidden() {
        assert_eq!(hidden_rows(45, 9, 4), 1);
        assert_eq!(hidden_rows(36, 9, 4), 0);
        assert_eq!(hidden_rows_of(36, 9, 4, 30), 1);
        assert_eq!(first_row(3, 0.5), 2);
        assert_eq!(pixels(3, 18, 0.5), 27);
    }
}
