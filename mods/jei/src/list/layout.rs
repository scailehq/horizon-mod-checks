//! Where the places of a list are, its arrows and its scroll bar: `IngredientGridLayout`,
//! `IngredientGridWithNavigationLayout`, `IngredientGridButtonNavigationLayout` and
//! `IngredientGridScrollbarLayout`.
use crate::api::{HorizontalAlignment, Rect, VerticalAlignment};
use crate::config::{BackgroundStyle, Config, LayoutMode, NavigationMode, NavigationVisibility};
use crate::gui::scroll;

/// The width and height of a place, with 1 pixel of room around the 16 of an ingredient.
pub const SLOT: i32 = 18;
/// The height of the arrows.
pub const NAVIGATION: i32 = 20;
/// Between a list and the window's edge.
pub const MARGIN: i32 = 6;
/// The edge of the background.
pub const BORDER: i32 = 5;
/// Between the parts of a list.
pub const INNER: i32 = 2;
const LEAST_NAVIGATION: i32 = NAVIGATION + BORDER + INNER;

/// The settings of one list: `IIngredientGridConfig`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Fewest and most columns.
    pub columns: (i32, i32),
    /// Fewest and most rows.
    pub rows: (i32, i32),
    /// What is behind it.
    pub background: BackgroundStyle,
    /// Which places it uses.
    pub mode: LayoutMode,
    /// Pages or a scroll bar.
    pub navigation: NavigationMode,
    /// When those show.
    pub visibility: NavigationVisibility,
    /// Left, middle or right.
    pub horizontal: HorizontalAlignment,
    /// Top, middle or bottom.
    pub vertical: VerticalAlignment,
    /// No higher than what is in it.
    pub shrink: bool,
    /// Scrolls by dots.
    pub smooth: bool,
}

impl Settings {
    /// Those of the list of ingredients.
    pub fn ingredients(config: &Config) -> Self {
        let own = &config.ingredient_list;
        Self::with(config, own.max_columns, own.max_rows, own.layout, own.horizontal, own.vertical)
    }
    /// Those of the list of bookmarks.
    pub fn bookmarks(config: &Config) -> Self {
        let own = &config.bookmark_list;
        Self::with(config, own.max_columns, own.max_rows, own.layout, own.horizontal, own.vertical)
    }
    /// Those of what was looked up last, below this list: `LookupHistoryGridConfig`.
    pub fn history(self, config: &Config) -> Self {
        Self { columns: (self.columns.0, config.lookups.history_columns), rows: (self.rows.0, config.lookups.history_rows), ..self }
    }
    fn with(config: &Config, columns: i32, rows: i32, mode: LayoutMode, horizontal: HorizontalAlignment, vertical: VerticalAlignment) -> Self {
        Self {
            columns: (2, columns),
            rows: (1, rows),
            background: config.lists.background,
            mode,
            navigation: config.lists.navigation_mode,
            visibility: config.lists.navigation_visibility,
            horizontal,
            vertical,
            shrink: config.lists.shrink_to_fit,
            smooth: config.input.smooth_scrolling,
        }
    }
    /// Whether anything is behind it.
    pub fn has_background(&self) -> bool {
        self.background != BackgroundStyle::None
    }
    /// Whether it has a scroll bar and not pages.
    pub fn scrolls(&self) -> bool {
        self.navigation == NavigationMode::Scrolling
    }
    fn align(&self, [w, h]: [i32; 2], area: Rect) -> Rect {
        Rect::new(area.x + self.horizontal.x(area.w, w), area.y + self.vertical.y(area.h, h), w, h)
    }
    /// `calculateSize`. `partial`: the last row may be cut off.
    fn size(&self, area: Rect, partial: bool) -> [i32; 2] {
        let (columns, rows) = ((area.w / SLOT).min(self.columns.1), (area.h / SLOT).min(self.rows.1));
        if rows < self.rows.0 || columns < self.columns.0 {
            return [0, 0];
        }
        [columns * SLOT, if partial && rows < self.rows.1 { area.h } else { rows * SLOT }]
    }
    fn bounds(&self, area: Rect, partial: bool) -> Rect {
        self.align(self.size(area, partial), area)
    }
    /// `getAvailableGridArea`: what is left for the places. `navigation`: with room for the arrows.
    fn room(&self, area: Rect, navigation: bool) -> Rect {
        let mut room = area.inset(MARGIN);
        if navigation {
            room = room.crop_top(NAVIGATION + INNER);
        }
        if self.has_background() {
            room = room.inset(BORDER + INNER);
        }
        if self.bounds(room, false).is_empty() { Rect::default() } else { room }
    }
    fn slot_background(&self, grid: Rect) -> Rect {
        match grid.is_empty() {
            true => Rect::default(),
            false if self.has_background() => grid.expand(INNER),
            false => grid,
        }
    }
}

/// `calculateSlots`: every place, and whether something is in its way. `mouse` is a place that
/// stays free for what the player drags.
pub fn slots(area: Rect, blocked: &[Rect], mouse: Option<[i32; 2]>, row_offset: i32) -> Vec<(Rect, bool)> {
    let mut all = Vec::new();
    let mut y = area.y - row_offset.clamp(0, SLOT - 1);
    while y < area.bottom() {
        let mut x = area.x;
        while x < area.right() {
            let slot = Rect::new(x, y, SLOT, SLOT);
            let around = slot.expand(2);
            all.push((slot, blocked.iter().any(|area| around.intersects(area)) || mouse.is_some_and(|[x, y]| slot.contains(x.into(), y.into()))));
            x += SLOT;
        }
        y += SLOT;
    }
    all
}

/// `calculateAvailableSlotCount`.
pub fn free_slots(area: Rect, blocked: &[Rect]) -> i32 {
    slots(area, blocked, None, 0).iter().filter(|slot| !slot.1).count() as i32
}

/// `getPageCount`.
pub fn pages(items: i32, per_page: i32) -> i32 {
    if per_page == 0 { 1 } else { scroll::total_rows(items, per_page).max(1) }
}

/// `IngredientGridWithNavigationLayout`: where everything of a list is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// The places.
    pub grid: Rect,
    /// How many of them can be used.
    pub free: i32,
    /// The box behind the places.
    pub slot_background: Rect,
    /// The arrows and the page number.
    pub navigation: Rect,
    /// The scroll bar.
    pub scrollbar: Rect,
    /// All of it.
    pub background: Rect,
    pub(super) navigation_on: bool,
    pub(super) scrollbar_on: bool,
}

impl Layout {
    /// Lays out a list in `area`, around what is `blocked`, for so many `items`.
    pub fn new(settings: &Settings, area: Rect, blocked: &[Rect], items: i32) -> Self {
        let layout = |on| if settings.scrolls() { Self::scrollbar(settings, area, blocked, on) } else { Self::buttons(settings, area, blocked, on) };
        let made = match settings.visibility {
            NavigationVisibility::Enabled => layout(true),
            NavigationVisibility::Disabled => layout(false),
            NavigationVisibility::AutoHide => {
                let without = layout(false);
                let cut = without.grid.h % SLOT;
                let whole = if settings.scrolls() && settings.smooth && cut != 0 { free_slots(without.grid.crop_bottom(cut), blocked) } else { without.free };
                if without.has_room() && pages(items, whole) > 1 { layout(true) } else { without }
            }
        };
        made.shrunk(settings, blocked, items)
    }

    /// Whether there is any place, and room for the arrows or the bar.
    pub fn has_room(&self) -> bool {
        !self.grid.is_empty() && self.free > 0 && (!self.navigation_on || !self.navigation.is_empty()) && (!self.scrollbar_on || !self.scrollbar.is_empty())
    }

    /// `behind` is what the arrows take of the background.
    fn of(settings: &Settings, grid: Rect, free: i32, navigation: Rect, behind: Rect, navigation_on: bool, bar: Option<Rect>) -> Self {
        let slot_background = settings.slot_background(grid);
        let scrollbar = bar.unwrap_or_default();
        let mut background = slot_background.union(behind).union(scrollbar);
        if settings.has_background() && !background.is_empty() {
            background = background.expand(BORDER);
        }
        Self { grid, free, slot_background, navigation, scrollbar, background, navigation_on, scrollbar_on: bar.is_some() }
    }

    fn shrunk(self, settings: &Settings, blocked: &[Rect], items: i32) -> Self {
        if !settings.shrink || !self.has_room() || items > self.free {
            return self;
        }
        let needed = items.max(1);
        let mut rows = settings.rows.0.max(scroll::total_rows(needed, self.grid.w / SLOT));
        while rows * SLOT < self.grid.h {
            let grid = settings.align([self.grid.w, rows * SLOT], self.grid);
            rows += 1;
            let free = free_slots(grid, blocked);
            if free < needed {
                continue;
            }
            let navigation = if self.navigation_on { self.navigation.offset(0, grid.y - self.grid.y) } else { Rect::default() };
            if blocked.iter().any(|area| navigation.intersects(area)) {
                continue;
            }
            let slot_background = settings.slot_background(grid);
            let bar = self.scrollbar_on.then(|| Rect::new(self.scrollbar.x, slot_background.y, self.scrollbar.w, slot_background.h));
            return Self::of(settings, grid, free, navigation, navigation_above(slot_background, self.navigation_on), self.navigation_on, bar);
        }
        self
    }

    fn scrollbar(settings: &Settings, area: Rect, blocked: &[Rect], on: bool) -> Self {
        let room = settings.room(area, false);
        let gap = if settings.has_background() { 2 * INNER } else { 0 };
        let grid = if !on {
            settings.bounds(room, settings.smooth)
        } else {
            let reserved = gap + scroll::WIDTH - if settings.has_background() { INNER } else { 0 };
            let room = if room.is_empty() { Rect::default() } else { room.crop_right(reserved) };
            match settings.size(room, settings.smooth) {
                [0, 0] => Rect::default(),
                size => settings.align(size, room),
            }
        };
        let behind = settings.slot_background(grid);
        let bar = on.then(|| if grid.is_empty() { Rect::default() } else { Rect::new(grid.right() + gap, behind.y, scroll::WIDTH, behind.h) });
        Self::of(settings, grid, free_slots(grid, blocked), Rect::default(), Rect::default(), false, bar)
    }

    fn buttons(settings: &Settings, area: Rect, blocked: &[Rect], on: bool) -> Self {
        if on && settings.mode == LayoutMode::Rectangular {
            return Self::rectangular(settings, area, blocked);
        }
        let place = |area| {
            let grid = settings.bounds(settings.room(area, true), false);
            let behind = settings.slot_background(grid);
            let wanted = navigation_above(behind, on);
            (grid, behind, wanted, between(settings, wanted, behind, blocked))
        };
        let (mut grid, behind, mut wanted, mut navigation) = place(area);
        if on && navigation.is_empty() && !wanted.is_empty() {
            let top = below(settings, area, behind, blocked);
            if top > area.y {
                let top = top.min(area.bottom());
                (grid, _, wanted, navigation) = place(Rect::new(area.x, top, area.w, area.bottom() - top));
            }
        }
        let behind = if navigation.is_empty() { Rect::default() } else { wanted };
        Self::of(settings, grid, free_slots(grid, blocked), navigation, behind, on, None)
    }

    fn rectangle(settings: &Settings, grid: Rect, blocked: &[Rect]) -> Self {
        let mut navigation = navigation_above(settings.slot_background(grid), true);
        if blocked.iter().any(|area| navigation.intersects(area)) {
            navigation = Rect::default();
        }
        Self::of(settings, grid, free_slots(grid, blocked), navigation, navigation, true, None)
    }

    /// `calculateRectangularLayout`: when something is in the way of the arrows, the best rectangle
    /// beside or below it.
    fn rectangular(settings: &Settings, area: Rect, blocked: &[Rect]) -> Self {
        let room = settings.room(area, true);
        let first_grid = settings.bounds(room, false);
        let first = Self::rectangle(settings, first_grid, blocked);
        let (columns, rows) = ((room.w / SLOT).min(settings.columns.1), (room.h / SLOT).min(settings.rows.1));
        if first.has_room() || first_grid.is_empty() || columns < settings.columns.0 || rows < settings.rows.0 {
            return first;
        }
        let padding = if settings.has_background() { INNER } else { 0 };
        let above = NAVIGATION + INNER + padding;
        let mut tops = vec![first_grid.y, room.y, room.bottom() - rows * SLOT];
        tops.extend(blocked.iter().flat_map(|area| [area.bottom() + above, area.y - NAVIGATION + above]));
        let mut best: Option<((i32, i32, i32, i32, i32, i32), Self)> = None;
        for columns in settings.columns.0..=columns {
            let w = columns * SLOT;
            let mut lefts = vec![first_grid.x, room.x, room.right() - w, room.x + settings.horizontal.x(room.w, w)];
            lefts.extend(blocked.iter().flat_map(|area| [area.right() + padding, area.x - w - padding]));
            for &y in &tops {
                let rows = ((room.bottom() - y) / SLOT).min(rows);
                if rows < settings.rows.0 {
                    continue;
                }
                for &x in &lefts {
                    let grid = Rect::new(x, y, w, rows * SLOT);
                    if x < room.x || y < room.y || grid.right() > room.right() || grid.bottom() > room.bottom() {
                        continue;
                    }
                    let layout = Self::rectangle(settings, grid, blocked);
                    if !layout.has_room() {
                        continue;
                    }
                    // Most places, then the biggest, the nearest, the widest, the highest and the most left one.
                    let moved = (x - first_grid.x).abs() + (y - first_grid.y).abs();
                    let score = (layout.free, columns * rows, -moved, w, -y, -x);
                    if best.as_ref().is_none_or(|best| score > best.0) {
                        best = Some((score, layout));
                    }
                }
            }
        }
        best.map_or(first, |best| best.1)
    }
}

/// `calculateNavigationArea`.
fn navigation_above(slot_background: Rect, on: bool) -> Rect {
    if on { slot_background.keep_top(NAVIGATION).offset(0, -NAVIGATION - INNER) } else { Rect::default() }
}

/// `calculateNavigationStripArea`.
fn strip(settings: &Settings, slot_background: Rect, y: i32, h: i32) -> Rect {
    let border = if settings.has_background() { BORDER } else { 0 };
    Rect::new(slot_background.x - border, y, slot_background.w + 2 * border, h)
}

/// `calculateNavigationShiftY`: below everything that is in the way at the top.
fn below(settings: &Settings, area: Rect, slot_background: Rect, blocked: &[Rect]) -> i32 {
    let padding = if settings.has_background() { BORDER + INNER } else { 0 };
    let strip = strip(settings, slot_background, area.y + MARGIN, NAVIGATION + INNER + 2 * padding);
    blocked.iter().filter(|area| area.intersects(&strip)).map(Rect::bottom).fold(area.y, i32::max)
}

/// `calculateNavigationAreaAvoidingExclusions`: the arrows in the gap nearest to where they'd be.
fn between(settings: &Settings, wanted: Rect, slot_background: Rect, blocked: &[Rect]) -> Rect {
    if wanted.is_empty() {
        return Rect::default();
    }
    if !blocked.iter().any(|area| wanted.intersects(area)) {
        return wanted;
    }
    let strip = strip(settings, slot_background, wanted.y, wanted.h);
    let mut taken: Vec<_> = blocked.iter().filter(|area| area.intersects(&strip)).map(|area| (area.x.max(strip.x), area.right().min(strip.right()))).filter(|(from, to)| from < to).collect();
    if taken.is_empty() {
        return wanted;
    }
    taken.sort_by_key(|range| range.0);
    taken.push((strip.right(), strip.right()));
    let mut x = strip.x;
    let mut best: Option<(i32, Rect)> = None;
    for (from, to) in taken {
        let (start, end) = (x.max(wanted.x), from.min(wanted.right()));
        if from > x && end - start >= LEAST_NAVIGATION {
            let w = wanted.w.min(end - start);
            let at = wanted.x.clamp(start, end - w);
            let moved = (at - wanted.x).abs();
            if best.is_none_or(|best| moved < best.0) {
                best = Some((moved, Rect::new(at, wanted.y, w, wanted.h)));
            }
        }
        x = x.max(to);
    }
    best.map_or(Rect::default(), |best| best.1)
}

/// `findNextSlot`: the next place with something in it, `step` places on. Up and down also find one
/// beside it.
pub fn next_slot(filled: &[bool], columns: i32, current: i32, step: i32, cross_rows: bool) -> Option<usize> {
    let size = filled.len() as i32;
    let is_filled = |at: i32| filled.get(at as usize).copied().unwrap_or(false);
    let mut next = current + step;
    while (0..size).contains(&next) {
        if !cross_rows && next / columns != current / columns {
            return None;
        }
        if is_filled(next) {
            return Some(next as usize);
        }
        next += step;
    }
    if step.abs() > 1 {
        let column = current.rem_euclid(columns);
        let mut row = (current.div_euclid(columns) + step.signum()) * columns;
        while (0..size).contains(&row) {
            for offset in 1..columns {
                let (left, right) = (row + column - offset, row + column + offset);
                if left >= row && is_filled(left) {
                    return Some(left as usize);
                }
                if right < row + columns && is_filled(right) {
                    return Some(right as usize);
                }
            }
            row += step;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            columns: (1, 9),
            rows: (1, 6),
            background: BackgroundStyle::Background,
            mode: LayoutMode::MaximizeAvailableSpace,
            navigation: NavigationMode::Paged,
            visibility: NavigationVisibility::AutoHide,
            horizontal: HorizontalAlignment::Left,
            vertical: VerticalAlignment::Top,
            shrink: false,
            smooth: false,
        }
    }
    const LARGE: Rect = Rect::new(0, 0, 16 * SLOT, 12 * SLOT);

    #[test]
    fn a_list_is_no_higher_than_what_is_in_it() {
        for navigation in [NavigationMode::Paged, NavigationMode::Scrolling] {
            for (items, rows) in [(0, 1), (1, 1), (9, 1), (10, 2), (18, 2), (19, 3), (54, 6), (55, 6)] {
                let layout = Layout::new(&Settings { shrink: true, navigation, ..settings() }, LARGE, &[], items);
                assert!(layout.has_room());
                assert_eq!(layout.grid.h, rows * SLOT);
                assert_eq!(layout.navigation_on || layout.scrollbar_on, items > 54);
            }
        }
    }

    #[test]
    fn the_arrows_go_around_what_is_in_the_way() {
        let settings = Settings { columns: (1, 4), rows: (1, 3), background: BackgroundStyle::None, visibility: NavigationVisibility::Enabled, ..settings() };
        let free = Layout::new(&settings, LARGE, &[], 0);
        let half = free.navigation.keep_left(free.navigation.w / 2);
        let beside = Layout::new(&settings, LARGE, &[half], 0);
        assert_eq!(beside.grid, free.grid);
        assert_eq!(beside.navigation, free.navigation.keep_right(free.navigation.w / 2));
        let all = Rect::new(0, free.navigation.y, LARGE.w, free.navigation.h);
        assert!(Layout::new(&settings, LARGE, &[all], 0).navigation.y >= all.bottom());
        let rectangle = Layout::new(&Settings { mode: LayoutMode::Rectangular, ..settings }, LARGE, &[half], 0);
        assert!(rectangle.navigation.y >= half.bottom());
        assert_eq!(rectangle.navigation.w, rectangle.grid.w);
    }

    #[test]
    fn the_keys_find_the_next_ingredient() {
        let filled = [true, true, false, true, false, false];
        assert_eq!(next_slot(&filled, 3, 0, 1, false), Some(1));
        assert_eq!(next_slot(&filled, 3, 1, 1, false), None);
        assert_eq!(next_slot(&filled, 3, 1, 1, true), Some(3));
        assert_eq!(next_slot(&filled, 3, 1, 3, true), Some(3));
        assert_eq!(next_slot(&filled, 3, 3, -3, true), Some(0));
    }

    /// Compares with what the original's own classes said about the same lists, when that file is
    /// there. It isn't kept in the repo: see `TESTING.md`.
    #[test]
    fn like_the_original() {
        let Some(file) = std::env::var_os("JEI_LAYOUTS") else { return };
        let text = std::fs::read_to_string(file).unwrap();
        for line in text.lines() {
            let all: Vec<i32> = line.split(' ').map(|number| number.parse().unwrap()).collect();
            let rect = |at: usize| Rect::new(all[at], all[at + 1], all[at + 2], all[at + 3]);
            use {HorizontalAlignment as H, VerticalAlignment as V};
            let settings = Settings {
                columns: (all[0], all[1]),
                rows: (all[2], all[3]),
                background: [BackgroundStyle::None, BackgroundStyle::Background][all[4] as usize],
                mode: [LayoutMode::Rectangular, LayoutMode::MaximizeAvailableSpace][all[5] as usize],
                navigation: [NavigationMode::Paged, NavigationMode::Scrolling][all[6] as usize],
                visibility: [NavigationVisibility::Enabled, NavigationVisibility::AutoHide, NavigationVisibility::Disabled][all[7] as usize],
                horizontal: [H::Left, H::Center, H::Right][all[8] as usize],
                vertical: [V::Top, V::Center, V::Bottom][all[9] as usize],
                shrink: all[10] == 1,
                smooth: all[11] == 1,
            };
            let (items, area, count) = (all[12], rect(13), all[17] as usize);
            let blocked: Vec<_> = (0..count).map(|i| rect(18 + 4 * i)).collect();
            let at = 18 + 4 * count;
            let ours = Layout::new(&settings, area, &blocked, items);
            let theirs = (rect(at), all[at + 4], rect(at + 5), rect(at + 9), rect(at + 13), rect(at + 17), all[at + 21] == 1);
            assert_eq!((ours.grid, ours.free, ours.slot_background, ours.navigation, ours.scrollbar, ours.background, ours.has_room()), theirs, "{line}");
        }
    }
}
