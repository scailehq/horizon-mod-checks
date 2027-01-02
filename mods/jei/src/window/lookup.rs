//! What the recipes window shows, without the window: `RecipeGuiLogic`, `RecipeGuiGrid`,
//! `RecipeGuiScrollState`, `NavigationHistory` and the lookup states.
use super::shown::{Making, RecipeList};
use crate::api::*;
use crate::config::{self, RecipeNavigationMode};
use mod_api::{Identifier, MenuRef};
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;

const ROOM: i32 = 4;

/// `MathUtil.divideCeil`.
pub fn div_up(a: i32, b: i32) -> i32 {
    (a + b - 1).div_euclid(b.max(1))
}

/// `RecipeGuiGrid`: how many recipes stand beside and below each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// Below each other.
    pub rows: i32,
    /// Beside each other.
    pub columns: i32,
}

impl Grid {
    /// As many as fit.
    pub fn of(room: [i32; 2], recipe: [i32; 2], most_columns: i32) -> Self {
        Self { rows: ((room[1] + ROOM) / (recipe[1] + ROOM)).max(1), columns: ((room[0] + ROOM) / (recipe[0] + ROOM)).clamp(1, most_columns.max(1)) }
    }
    /// How many in all.
    pub fn count(self) -> i32 {
        self.rows * self.columns
    }
    /// Where one stands. `recipe` is its size without its buttons.
    pub fn place(self, index: i32, room: Rect, recipe: [i32; 2], width_with_buttons: i32) -> Rect {
        let column_width = (room.w - (self.columns - 1) * ROOM) / self.columns;
        let (column, row) = (index % self.columns, index / self.columns);
        let left = room.x + column * (column_width + ROOM);
        let buttons = width_with_buttons - recipe[0];
        let centered = if column_width > recipe[0] + 2 * buttons { recipe[0] } else { width_with_buttons };
        let space = (room.h.max(recipe[1]) - self.rows * recipe[1]) / (self.rows + 1);
        Rect::new(left + (column_width - centered) / 2, room.y + space + row * (recipe[1] + space), width_with_buttons, recipe[1])
    }
}

/// `RecipeGuiScrollState`.
#[derive(Clone, Debug)]
pub struct Scroll {
    columns: i32,
    row: i32,
    count: i32,
    visible: i32,
    most: i32,
    y: f64,
}

impl Default for Scroll {
    fn default() -> Self {
        Self { columns: 1, row: 1, count: 0, visible: 0, most: 0, y: 0.0 }
    }
}

impl Scroll {
    /// The window or the recipes changed: the recipe on top stays on top.
    pub fn update(&mut self, columns: i32, recipe_height: i32, count: i32, visible: i32) {
        let anchor = self.y / f64::from(self.row) * f64::from(self.columns);
        self.columns = columns;
        self.row = recipe_height + ROOM;
        self.count = count;
        self.visible = visible.max(0);
        self.most = (div_up(count, columns) * self.row + ROOM - self.visible).max(0);
        self.set(anchor / f64::from(columns) * f64::from(self.row));
    }
    fn set(&mut self, y: f64) -> bool {
        let before = self.y;
        self.y = y.clamp(0.0, f64::from(self.most));
        before != self.y
    }
    /// Puts a recipe on top.
    pub fn to_recipe(&mut self, index: i32) {
        self.set(f64::from(index / self.columns) * f64::from(self.row));
    }
    /// By pixels. False when nothing moved.
    pub fn by(&mut self, pixels: f64) -> bool {
        self.set(self.y + pixels)
    }
    /// From 0 to 1. False when nothing moved.
    pub fn set_offset(&mut self, offset: f32) -> bool {
        self.set(f64::from(offset * self.most as f32))
    }
    /// From 0 to 1.
    pub fn offset(&self) -> f32 {
        if self.most == 0 { 0.0 } else { (self.y / f64::from(self.most)) as f32 }
    }
    /// In pixels.
    pub fn amount(&self) -> crate::gui::scroll::Amount {
        crate::gui::scroll::Amount { visible: self.visible, hidden: self.most }
    }
    /// The recipes in sight.
    pub fn in_sight(&self) -> Range<i32> {
        let rows = div_up((self.y as i32 + self.visible - ROOM).max(0), self.row);
        self.count.min(self.y as i32 / self.row * self.columns)..self.count.min(rows * self.columns)
    }
    /// How far below the top one of those in sight is.
    pub fn recipe_y(&self, index: i32) -> i32 {
        ROOM + (self.in_sight().start / self.columns + index / self.columns) * self.row - self.y as i32
    }
}

/// `NavigationHistory`: back and forward.
pub struct Trail<T> {
    back: VecDeque<T>,
    forward: VecDeque<T>,
}

impl<T> Default for Trail<T> {
    fn default() -> Self {
        Self { back: VecDeque::new(), forward: VecDeque::new() }
    }
}

impl<T> Trail<T> {
    /// Something new comes after this.
    pub fn record(&mut self, before: T) {
        self.back.push_front(before);
        self.forward.clear();
    }
    /// Swaps for the one before. False when there is none.
    pub fn go_back(&mut self, now: &mut T) -> bool {
        Self::step(&mut self.back, &mut self.forward, now)
    }
    /// Swaps for the one after. False when there is none.
    pub fn go_forward(&mut self, now: &mut T) -> bool {
        Self::step(&mut self.forward, &mut self.back, now)
    }
    fn step(from: &mut VecDeque<T>, to: &mut VecDeque<T>, now: &mut T) -> bool {
        let Some(next) = from.pop_front() else { return false };
        to.push_front(std::mem::replace(now, next));
        true
    }
    /// Forgets it all.
    pub fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }
}

/// `IngredientLookupState` and `SingleCategoryLookupState`: something the player looked up, and
/// how far they went through it.
pub struct Lookup {
    focuses: FocusGroup,
    pages: Vec<Arc<dyn AnyCategory>>,
    page: usize,
    index: i32,
    per_page: i32,
    scroll: Scroll,
    recipes: Option<Arc<[AnyRecipe]>>,
}

impl Lookup {
    fn new(focuses: FocusGroup, pages: Vec<Arc<dyn AnyCategory>>, recipes: Option<Arc<[AnyRecipe]>>) -> Self {
        Self { focuses, pages, page: 0, index: 0, per_page: 1, scroll: Scroll::default(), recipes }
    }
    fn category(&self) -> &Arc<dyn AnyCategory> {
        &self.pages[self.page]
    }
    fn recipes(&mut self, cx: &Context) -> Arc<[AnyRecipe]> {
        let uid = self.category().uid();
        self.recipes.get_or_insert_with(|| cx.jei.recipes().lookup_any(cx, &uid, &self.focuses, false).into()).clone()
    }
    fn to_page(&mut self, page: usize) -> bool {
        if self.page == page {
            return false;
        }
        self.page = page;
        self.index = 0;
        self.recipes = None;
        self.scroll.to_recipe(0);
        true
    }
    fn first_of_page(&self) -> i32 {
        self.index - self.index % self.per_page
    }
    fn page_count(count: i32, per_page: i32) -> i32 {
        if count <= 1 { 1 } else { div_up(count, per_page) }
    }
    fn next_page(&mut self, count: i32) -> bool {
        let from = self.first_of_page();
        self.index = if from + self.per_page >= count { 0 } else { from + self.per_page };
        self.index != from
    }
    fn previous_page(&mut self, count: i32) -> bool {
        let from = self.first_of_page();
        self.index = if from < self.per_page { (Self::page_count(count, self.per_page) - 1) * self.per_page } else { from - self.per_page };
        self.index != from
    }
}

/// `RecipeGuiLogic`.
#[derive(Default)]
pub struct Logic {
    now: Option<Lookup>,
    /// Nothing was looked up yet: what comes first isn't a step back.
    trail: Trail<Lookup>,
    grid: Option<Grid>,
    scrolls: bool,
    list: Option<RecipeList>,
}

/// Whether the player wants to scroll through recipes instead of turning pages.
pub fn scrolls() -> bool {
    config::get().recipes.navigation_mode == RecipeNavigationMode::Scrolling
}

/// `RecipeSortUtil.sortRecipeCategories`: first the pages whose recipes fit in the open window.
fn sorted(cx: &Context, mut pages: Vec<Arc<dyn AnyCategory>>, menu: Option<&MenuKind>) -> Vec<Arc<dyn AnyCategory>> {
    if let Some(menu) = menu {
        pages.sort_by_key(|page| cx.jei.transfers().handler(menu, &page.uid()).is_none());
    }
    pages
}

impl Logic {
    fn open(&mut self, lookup: Lookup) -> bool {
        if lookup.pages.is_empty() {
            return false;
        }
        if let Some(before) = self.now.replace(lookup) {
            self.trail.record(before);
        }
        self.list = None;
        true
    }
    /// `showFocus`: what is known about an ingredient. False when nothing is.
    pub fn show(&mut self, cx: &Context, focuses: &FocusGroup, menu: Option<&MenuKind>) -> bool {
        let pages = cx.jei.recipes().categories(cx, &[], focuses, false);
        self.open(Lookup::new(focuses.clone(), sorted(cx, pages, menu), None))
    }
    /// `showRecipes`: these recipes of a page.
    pub fn show_recipes(&mut self, page: &Arc<dyn AnyCategory>, recipes: Vec<AnyRecipe>, focuses: &FocusGroup) -> bool {
        self.open(Lookup::new(focuses.clone(), vec![page.clone()], Some(recipes.into())))
    }
    /// `showCategories`: these pages with all their recipes. None at all: every page.
    pub fn show_pages(&mut self, cx: &Context, only: &[Identifier], menu: Option<&MenuKind>) -> bool {
        let pages = cx.jei.recipes().categories(cx, only, &FocusGroup::EMPTY, false);
        self.open(Lookup::new(FocusGroup::EMPTY, sorted(cx, pages, menu), None))
    }
    /// `showAllRecipes`: every page, still at the one of now.
    pub fn show_all(&mut self, cx: &Context, menu: Option<&MenuKind>) -> bool {
        let Some(page) = self.page().map(|page| page.uid()) else { return false };
        let shown = self.show_pages(cx, &[], menu);
        if shown {
            self.to_page(&page);
        }
        shown
    }
    /// The page in sight.
    pub fn page(&self) -> Option<&Arc<dyn AnyCategory>> {
        self.now.as_ref().map(Lookup::category)
    }
    /// Every page there is a tab for.
    pub fn pages(&self) -> &[Arc<dyn AnyCategory>] {
        self.now.as_ref().map_or(&[], |now| &now.pages)
    }
    /// The number of the page in sight.
    pub fn page_index(&self) -> usize {
        self.now.as_ref().map_or(0, |now| now.page)
    }
    /// Whether every page is there.
    pub fn has_all_pages(&self, cx: &Context) -> bool {
        self.pages().len() == cx.jei.recipes().categories(cx, &[], &FocusGroup::EMPTY, false).len()
    }
    fn step(&mut self, forward: bool) -> bool {
        let Some(now) = &mut self.now else { return false };
        let moved = if forward { self.trail.go_forward(now) } else { self.trail.go_back(now) };
        if moved {
            self.list = None;
        }
        moved
    }
    /// To what was looked up before.
    pub fn back(&mut self) -> bool {
        self.step(false)
    }
    /// To what was looked up after it.
    pub fn forward(&mut self) -> bool {
        self.step(true)
    }
    /// The window closes.
    pub fn clear_trail(&mut self) {
        self.trail.clear();
    }
    /// `setRecipeCategory`. False when there is no such page here.
    pub fn to_page(&mut self, page: &Identifier) -> bool {
        let Some(now) = &mut self.now else { return false };
        let Some(at) = now.pages.iter().position(|other| other.uid() == *page) else { return false };
        now.to_page(at);
        true
    }
    /// To the page after (1) or before (-1) this one.
    pub fn turn_category(&mut self, by: i32) -> bool {
        let Some(now) = &mut self.now else { return false };
        let to = (now.page as i32 + by).rem_euclid(now.pages.len() as i32) as usize;
        now.to_page(to)
    }
    /// `goToFirstPage`.
    pub fn to_start(&mut self) {
        if let Some(now) = &mut self.now {
            now.index = 0;
            now.scroll.to_recipe(0);
        }
    }
    /// The next (1) or previous (-1) recipes of this page.
    pub fn turn(&mut self, cx: &Context, by: i32) -> bool {
        let Some(now) = &mut self.now else { return false };
        if scrolls() {
            return now.scroll.by(f64::from(by * now.scroll.visible));
        }
        let count = now.recipes(cx).len() as i32;
        if by > 0 { now.next_page(count) } else { now.previous_page(count) }
    }
    /// `scrollRecipes`: by pixels.
    pub fn scroll_by(&mut self, pixels: f64) -> bool {
        self.now.as_mut().is_some_and(|now| now.scroll.by(pixels))
    }
    /// The scroll bar moved.
    pub fn set_scroll(&mut self, offset: f32) -> bool {
        self.now.as_mut().is_some_and(|now| now.scroll.set_offset(offset))
    }
    /// How far it is scrolled.
    pub fn scroll(&self) -> Scroll {
        self.now.as_ref().map(|now| now.scroll.clone()).unwrap_or_default()
    }
    /// Whether the recipes take more than one page.
    pub fn has_more(&mut self, cx: &Context) -> bool {
        self.now.as_mut().is_some_and(|now| now.recipes(cx).len() as i32 > now.per_page)
    }
    /// Such as `1/4`.
    pub fn page_words(&mut self, cx: &Context) -> String {
        let Some(now) = &mut self.now else { return "1/1".into() };
        let count = now.recipes(cx).len() as i32;
        format!("{}/{}", div_up(now.index + 1, now.per_page), Lookup::page_count(count, now.per_page))
    }
    /// How they stand.
    pub fn grid(&self) -> Grid {
        self.grid.unwrap_or(Grid { rows: 1, columns: 1 })
    }
    /// The recipes with their buttons.
    pub fn list(&mut self) -> Option<&mut RecipeList> {
        self.list.as_mut()
    }
    /// `getVisibleRecipeLayoutsWithButtons`: makes those in sight, and says which they are.
    pub fn fill(&mut self, make: &Making, room: [i32; 2]) -> Range<usize> {
        let Some(now) = &mut self.now else { return 0..0 };
        let config = config::get();
        let sorting = [config.recipes.sort_bookmarks, config.recipes.sort_craftable];
        let menu: Option<MenuRef> = make.menu.and_then(|menu| menu.handle);
        let recipes = now.recipes(make.cx);
        let category = now.category().clone();
        if !self.list.as_ref().is_some_and(|list| list.is_for(&category.uid(), sorting, &menu)) {
            self.list = None;
        }
        let list = self.list.get_or_insert_with(|| RecipeList::new(make, &category.uid(), recipes.to_vec(), &now.focuses, sorting, menu));
        let size = list.first_size(make).unwrap_or(category.size());
        let grid = Grid::of(room, size, config.recipes.max_columns);
        self.grid = Some(grid);
        now.per_page = grid.count();
        now.scroll.update(grid.columns, size[1], recipes.len() as i32, room[1]);
        let scrolls = scrolls();
        if self.scrolls != scrolls {
            if scrolls {
                now.scroll.to_recipe(now.first_of_page());
            } else {
                now.index = now.scroll.in_sight().start;
            }
            self.scrolls = scrolls;
        }
        let range = if scrolls { now.scroll.in_sight() } else { now.first_of_page()..(now.first_of_page() + now.per_page).min(recipes.len() as i32) };
        let range = range.start as usize..range.end.max(range.start) as usize;
        list.make(make, range.clone());
        range
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECIPE: [i32; 2] = [100, 50];
    const WITH_BUTTONS: [i32; 2] = [120, 50];

    #[test]
    fn columns_only_when_recipes_and_buttons_fit() {
        for (width, columns, count) in [(243, 1, 3), (244, 2, 6), (367, 2, 6), (368, 3, 9)] {
            let grid = Grid::of([width, 158], WITH_BUTTONS, 10);
            assert_eq!((grid.columns, grid.count()), (columns, count));
        }
        for most in [1, 2, 10] {
            let grid = Grid::of([2000, 158], WITH_BUTTONS, most);
            assert_eq!((grid.columns, grid.count()), (most, 3 * most));
        }
    }
    #[test]
    fn a_recipe_that_is_too_big_still_shows() {
        let grid = Grid::of([80, 30], WITH_BUTTONS, 2);
        assert_eq!(grid.count(), 1);
        assert_eq!(grid.place(0, Rect::new(20, 30, 120, 30), RECIPE, 120), Rect::new(20, 30, 120, 50));
    }
    #[test]
    fn recipes_stand_in_reading_order() {
        let area = Rect::new(20, 30, 244, 158);
        let grid = Grid::of([244, 158], WITH_BUTTONS, 2);
        for (index, x, y) in [(0, 20, 32), (1, 144, 32), (2, 20, 84), (5, 144, 136)] {
            assert_eq!(grid.place(index, area, RECIPE, 120), Rect::new(x, y, 120, 50));
        }
        for (width, x) in [(120, 20), (140, 30), (200, 70)] {
            assert_eq!(Grid::of([width, 158], WITH_BUTTONS, 1).place(0, Rect::new(20, 30, width, 158), RECIPE, 120).x, x);
        }
    }
    #[test]
    fn recipes_never_overlap_while_resizing() {
        for width in 120..=1500 {
            let area = Rect::new(20, 30, width, 158);
            let grid = Grid::of([width, 158], WITH_BUTTONS, 10);
            for i in 0..grid.count() {
                let place = grid.place(i, area, RECIPE, 120);
                assert!(place.x >= area.x && place.y >= area.y && place.right() <= area.right() && place.bottom() <= area.bottom());
                assert!(i == 0 || !place.intersects(&grid.place(i - 1, area, RECIPE, 120)));
                assert!(i < grid.columns || !place.intersects(&grid.place(i - grid.columns, area, RECIPE, 120)));
            }
        }
    }

    #[test]
    fn scrolling_asks_for_exactly_the_rows_in_sight() {
        let mut state = Scroll::default();
        state.update(2, 50, 17, 158);
        for offset in 0..=state.most {
            if offset > 0 {
                state.by(1.0);
            }
            for index in 0..17 {
                let y = 4 + (index / 2) * 54 - offset;
                assert_eq!(y < 158 && y + 50 > 0, state.in_sight().contains(&index), "recipe {index} at {offset}");
                if state.in_sight().contains(&index) {
                    assert_eq!(state.recipe_y(index - state.in_sight().start), y);
                }
            }
        }
    }
    #[test]
    fn scrolling_stops_at_the_ends() {
        let mut state = Scroll::default();
        state.update(2, 50, 10_001, 158);
        state.set_offset(1.0);
        assert_eq!(state.in_sight().end, 10_001);
        assert!(state.in_sight().len() <= 8);
        assert!(!state.by(100.0));
        assert_eq!(state.offset(), 1.0);
        state.set_offset(-1.0);
        assert_eq!(state.in_sight().start, 0);
        assert!(!state.by(-100.0));
        let mut big = Scroll::default();
        big.update(1, 500, 1, 158);
        big.set_offset(1.0);
        assert_eq!(big.in_sight(), 0..1);
        assert_eq!(big.recipe_y(0) + 500, 154);
        let mut empty = Scroll::default();
        empty.update(2, 50, 0, 158);
        assert_eq!(empty.in_sight(), 0..0);
        assert!(!empty.set_offset(1.0));
    }
    #[test]
    fn resizing_keeps_the_recipe_on_top() {
        let mut state = Scroll::default();
        state.update(1, 50, 100, 158);
        state.to_recipe(20);
        state.update(2, 50, 100, 158);
        assert_eq!(state.in_sight().start, 20);
        state.update(1, 50, 100, 158);
        assert_eq!(state.in_sight().start, 20);
        state.update(2, 50, 3, 158);
        assert_eq!(state.in_sight(), 0..3);
        assert_eq!(state.most, 0);
    }

    #[test]
    fn back_and_forward() {
        let mut trail = Trail::default();
        trail.record("first");
        trail.record("second");
        let mut now = "third";
        let mut seen = Vec::new();
        for step in [Trail::go_back, Trail::go_back, Trail::go_forward, Trail::go_forward] {
            assert!(step(&mut trail, &mut now));
            seen.push(now);
        }
        assert_eq!(seen, ["second", "first", "second", "third"]);
        trail.go_back(&mut now);
        trail.record(now);
        now = "new";
        assert!(!trail.go_forward(&mut now), "a new step forgets what came after");
        assert!(trail.go_back(&mut now));
        assert_eq!(now, "second");
        trail.clear();
        assert!(!trail.go_back(&mut now) && !trail.go_forward(&mut now));
    }

    #[test]
    fn pages_turn_right_after_resizing() {
        let start = |width: i32| (Lookup::new(vec![].into(), vec![], None), width);
        let set_width = |state: &mut Lookup, width: i32| state.per_page = Grid::of([width, 158], [120, 50], 2).count();

        // Wider on the second page: the last recipes aren't skipped.
        let (mut state, width) = start(120);
        set_width(&mut state, width);
        state.next_page(7);
        assert_eq!(state.first_of_page(), 3);
        set_width(&mut state, 244);
        assert_eq!((Lookup::page_count(7, state.per_page), state.index), (2, 3));
        let mut seen = vec![];
        for _ in 0..2 {
            assert!(state.next_page(7));
            seen.push(state.first_of_page());
        }
        assert!(state.previous_page(7));
        seen.push(state.first_of_page());
        assert_eq!(seen, [6, 0, 6]);

        // Narrower.
        let (mut state, width) = start(244);
        set_width(&mut state, width);
        state.next_page(11);
        set_width(&mut state, 120);
        assert_eq!((Lookup::page_count(11, state.per_page), state.first_of_page()), (4, 6));
        assert!(state.next_page(11));
        assert_eq!(state.first_of_page(), 9);
        assert!(state.next_page(11));
        assert_eq!(state.first_of_page(), 0);
        assert!(state.previous_page(11));
        assert_eq!(state.first_of_page(), 9);

        // There and back.
        let (mut state, width) = start(120);
        set_width(&mut state, width);
        state.next_page(11);
        set_width(&mut state, 244);
        set_width(&mut state, 120);
        assert_eq!((state.first_of_page(), Lookup::page_count(11, state.per_page)), (3, 4));
    }
}
