//! Putting bookmarks in another order by dragging them: `BookmarkDrag`, `BookmarkDragScroll`,
//! `BookmarkDragTarget` and `PageFlipHover`.
use super::element::{Bookmark, Element};
use super::ghost::Start;
use super::layout::SLOT;
use super::panel::Slot;
use crate::api::*;
use std::sync::Arc;

/// How long the mouse waits at an edge before the page turns.
const FLIP: u64 = 500;
/// How near to the edge the list scrolls.
const EDGE: f64 = 20.0;
const SPEED: f64 = 120.0;

/// `BookmarkDragScroll`.
pub struct Scrolling {
    last: u64,
    left: f64,
}

impl Scrolling {
    /// From now on.
    pub fn new(now: u64) -> Self {
        Self { last: now, left: 0.0 }
    }
    /// How many pixels a list with a scroll bar moves, with the mouse near its top or bottom.
    pub fn update(&mut self, now: u64, area: Rect, scrolls: bool, smooth: bool, mouse: [f64; 2]) -> f64 {
        let seconds = (now.saturating_sub(self.last) as f64 / 1000.0).clamp(0.0, 0.05);
        self.last = now;
        let speed = if scrolls { speed(area, mouse) } else { 0.0 };
        // Java's `signum` of nothing is nothing.
        let sign = |value: f64| if value == 0.0 { 0.0 } else { value.signum() };
        if speed == 0.0 || sign(speed) != sign(self.left) {
            self.left = 0.0;
        }
        let pixels = speed * seconds;
        if smooth {
            self.left = 0.0;
            return pixels;
        }
        self.left += pixels;
        let rows = (self.left / f64::from(SLOT)).trunc() * f64::from(SLOT);
        self.left -= rows;
        rows
    }
}

fn speed(area: Rect, [x, y]: [f64; 2]) -> f64 {
    if area.is_empty() || x < f64::from(area.x) || x >= f64::from(area.right()) {
        return 0.0;
    }
    let edge = EDGE.min(f64::from(area.h) / 2.0);
    let (top, bottom) = (f64::from(area.y) + edge, f64::from(area.bottom()) - edge);
    if y < top {
        -SPEED * ((top - y) / edge).clamp(0.0, 1.0)
    } else if y > bottom {
        SPEED * ((y - bottom) / edge).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// `PageFlipHover`: over which arrow or edge the mouse is, and since when. True is forward.
#[derive(Default)]
pub struct Flip {
    over: Option<bool>,
    since: u64,
}

impl Flip {
    /// Says when a page has to be turned, and to which side.
    pub fn update(&mut self, now: u64, over: Option<bool>) -> Option<bool> {
        if self.over != over {
            self.over = over;
            self.since = now;
            return None;
        }
        if over.is_none() || now.saturating_sub(self.since) < FLIP {
            return None;
        }
        self.since = now;
        over
    }
}

/// `createSlotTargets`: which place in the list each slot stands for. An empty slot stands for the
/// place after the last one.
pub fn targets(slots: &[Slot], elements: &[Element], dragged: &Element) -> Vec<(Rect, usize)> {
    let place = |element: &Element| elements.iter().position(|other| other.is(element));
    let from = place(dragged);
    let mut next: Option<usize> = None;
    let mut all = Vec::new();
    for slot in slots.iter().rev() {
        if let Some(at) = slot.element.as_ref().and_then(place) {
            all.push((slot.area, at));
            next = Some(at);
            if from.is_none_or(|from| from < at) {
                next = at.checked_sub(1);
            }
        } else if let Some(next) = next {
            all.push((slot.area, next));
        }
    }
    all.reverse();
    all
}

/// A bookmark that is held.
pub struct BookmarkDrag {
    /// Which.
    pub bookmark: Arc<Bookmark>,
    /// When it begins to move.
    pub start: Start,
    /// At the top and the bottom.
    pub scrolling: Scrolling,
    /// At the sides.
    pub flip: Flip,
}

impl BookmarkDrag {
    /// `isDragging`: it moves, so it isn't in the list.
    pub fn is_moving(&self) -> bool {
        !self.bookmark.is_visible()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::word;

    const AREA: Rect = Rect::new(10, 20, 100, 100);

    fn after(area: Rect, scrolls: bool, smooth: bool, mouse: [f64; 2]) -> f64 {
        Scrolling::new(1000).update(1050, area, scrolls, smooth, mouse)
    }

    #[test]
    fn a_list_scrolls_near_its_edges() {
        for (y, pixels) in [(110.0, 3.0), (120.0, 6.0), (140.0, 6.0), (30.0, -3.0), (20.0, -6.0), (70.0, 0.0)] {
            assert_eq!(after(AREA, true, true, [50.0, y]), pixels, "{y}");
        }
        assert_eq!(after(AREA, false, true, [50.0, 120.0]), 0.0);
        assert_eq!(after(AREA, true, true, [9.0, 120.0]), 0.0);
        assert_eq!(after(AREA, true, true, [110.0, 120.0]), 0.0);
        assert_eq!(after(Rect::default(), true, true, [0.0, 0.0]), 0.0);
        let low = Rect::new(10, 20, 100, 18);
        assert_eq!((after(low, true, true, [50.0, 29.0]), after(low, true, true, [50.0, 38.0])), (0.0, 6.0));
        // A long wait isn't one big jump.
        assert_eq!(Scrolling::new(0).update(5000, AREA, true, true, [50.0, 120.0]), 6.0);
        // As far with many frames as with few.
        let mut fast = Scrolling::new(0);
        let whole: f64 = (1..=20).map(|i| fast.update(i * 5, AREA, true, true, [50.0, 120.0])).sum();
        assert!((whole - 12.0).abs() < 1e-9, "{whole}");
    }
    #[test]
    fn whole_rows_wait_for_enough() {
        let mut scrolling = Scrolling::new(0);
        let mut now = 0;
        let mut step = |y: f64| {
            now += 50;
            scrolling.update(now, AREA, true, false, [50.0, y])
        };
        assert_eq!([120.0; 4].map(&mut step), [0.0, 0.0, 18.0, 0.0]);
        assert_eq!([20.0; 3].map(&mut step), [0.0, 0.0, -18.0]);
        // Away from the edge the rest is forgotten.
        assert_eq!([120.0, 120.0, 70.0, 120.0, 120.0, 120.0].map(&mut step), [0.0, 0.0, 0.0, 0.0, 0.0, 18.0]);
    }
    #[test]
    fn a_page_turns_after_half_a_second() {
        let mut flip = Flip::default();
        assert_eq!([0, 499, 500, 999, 1000].map(|now| flip.update(now, Some(true))), [None, None, Some(true), None, Some(true)]);
        assert_eq!(flip.update(1400, None), None);
        assert_eq!([1600, 2000, 2100].map(|now| flip.update(now, Some(true))), [None, None, Some(true)]);
        assert_eq!([2500, 2600, 3000].map(|now| flip.update(now, Some(false))), [None, None, Some(false)]);
    }
    #[test]
    fn where_a_bookmark_can_be_dropped() {
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|text| Element::bookmarked(Arc::new(Bookmark::new(word(text), super::super::element::Kept::Ingredient(text.into())))));
        let places = |slots: &[Option<&Element>], elements: &[&Element], dragged: &Element| {
            let slots: Vec<_> = slots.iter().enumerate().map(|(i, element)| Slot { area: Rect::new(0, i as i32 * SLOT, SLOT, SLOT), blocked: false, element: element.cloned() }).collect();
            let elements: Vec<_> = elements.iter().map(|element| (*element).clone()).collect();
            targets(&slots, &elements, dragged).into_iter().map(|(area, to)| (area.y / SLOT, to)).collect::<Vec<_>>()
        };
        for dragged in [&a, &d] {
            assert_eq!(places(&[Some(&b), Some(&c)], &[&a, &b, &c, &d], dragged), [(0, 1), (1, 2)]);
        }
        // A gap means the same, wherever the bookmark comes from.
        assert_eq!(places(&[Some(&b), None, Some(&c)], &[&a, &b, &c], &a)[1], (1, 1));
        assert_eq!(places(&[Some(&b), None, Some(&c)], &[&b, &c, &a], &a)[1], (1, 1));
        assert_eq!(places(&[None, None, Some(&b)], &[&b, &a], &a), [(0, 0), (1, 0), (2, 0)]);
        assert_eq!(places(&[Some(&b), None], &[&b, &a], &a), [(0, 0)]);
        assert_eq!(places(&[None], &[&a], &a), []);
    }
}
