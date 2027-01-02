//! What hangs on the recipes window: a tab for every page, the places to craft, and two buttons for
//! the order. `RecipeGuiTabs`, `CraftingStations` and `RecipeOptionButtons`.
use super::lookup::div_up;
use crate::api::*;
use crate::config;
use crate::gui::icon_button::{IconButton, draw_pages};
use crate::input::Input;
use mod_api::{DrawContext, Text};
use std::sync::Arc;

/// The side of a tab.
pub const TAB: i32 = 24;
/// The edge of a panel with the edge of a place in it.
const EDGE: i32 = 5 + 1;
/// How far panels go behind the window.
const OVERLAP: i32 = 6;
const PLACE: i32 = 16;
/// The room of the panel above the buttons.
const APART: i32 = 8;

/// A small arrow: `getArrowNext` and `getArrowPrevious`.
pub fn arrow(next: bool) -> IconButton {
    IconButton::new(Arc::new(Sprite::new(if next { "jei:icons/arrow_next_v2" } else { "jei:icons/arrow_previous_v2" }, 9, 7)))
}

/// `RecipeGuiTabs`.
pub struct Tabs {
    area: Rect,
    navigation: Rect,
    per_page: usize,
    pages: usize,
    page: usize,
    count: usize,
    /// To more tabs.
    pub next: IconButton,
    /// To the tabs before.
    pub back: IconButton,
}

impl Default for Tabs {
    fn default() -> Self {
        Self { area: Rect::default(), navigation: Rect::default(), per_page: 1, pages: 1, page: 0, count: 0, next: arrow(true), back: arrow(false) }
    }
}

impl Tabs {
    /// `initLayout`: `count` tabs above the window, with `selected` in sight.
    pub fn place(&mut self, window: Rect, count: usize, selected: usize) {
        if count == 0 {
            return;
        }
        let room = window.keep_top(TAB).offset(0, 3 - TAB).crop_left(2).crop_right(2);
        self.count = count;
        self.per_page = ((room.w / TAB).max(1) as usize).min(count);
        self.area = room.keep_left(self.per_page as i32 * TAB);
        self.pages = count.div_ceil(self.per_page);
        self.page = selected / self.per_page;
        self.navigation = room.keep_top(20).offset(0, -22);
        let side = self.navigation.h.min(self.navigation.w / 2);
        self.back.area = self.navigation.keep_left(side);
        self.next.area = self.navigation.keep_right(side);
        self.next.active = self.pages > 1;
        self.back.active = self.pages > 1;
    }
    /// The tabs in sight: the number of the page, and where.
    fn all(&self) -> impl Iterator<Item = (usize, Rect)> + '_ {
        let start = self.page * self.per_page;
        (start..self.count.min(start + self.per_page)).map(move |i| (i, Rect::new(self.area.x + (i - start) as i32 * TAB, self.area.y, TAB, TAB)))
    }
    /// The tab below the mouse.
    pub fn under(&self, mouse: [f64; 2]) -> Option<usize> {
        self.all().find(|(_, area)| area.contains(mouse[0], mouse[1])).map(|(i, _)| i)
    }
    /// Whether the mouse is on them or on their arrows.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.area.contains(mouse[0], mouse[1]) || (self.pages > 1 && self.navigation.contains(mouse[0], mouse[1]))
    }
    /// To the next tabs or those before. After the last come the first.
    pub fn turn(&mut self, forward: bool) {
        self.page = (self.page + if forward { 1 } else { self.pages - 1 }) % self.pages;
    }
    /// Draws them, and what the one below the mouse says.
    pub fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], categories: &[Arc<dyn AnyCategory>], selected: usize) {
        for (i, area) in self.all() {
            Sprite::new(if i == selected { "jei:tab_selected" } else { "jei:tab_unselected" }, TAB, TAB).draw(cx, draw, area.x as f32, area.y as f32, RenderContext::Icon);
            if let Some(icon) = cx.jei.recipes().icon(cx, &categories[i].uid()) {
                let at = |start: i32, size: i32| (start + (TAB - size) / 2) as f32;
                icon.draw(cx, draw, at(area.x, icon.width()), at(area.y, icon.height()), RenderContext::Icon);
            }
        }
        if self.pages > 1 {
            draw_pages(cx, draw, mouse, self.navigation, &format!("{}/{}", self.page + 1, self.pages), &self.next, &self.back);
        }
        if let Some(category) = self.under(mouse).map(|i| &categories[i]) {
            let mut tooltip = TooltipBuilder::new();
            tooltip.add(category.title());
            if cx.jei.mod_names().shown(cx.host) {
                tooltip.add(cx.jei.mod_names().formatted(cx.host, category.uid().namespace()));
            }
            tooltip.show(cx, mouse.map(|at| at as i32));
        }
    }
}

/// `CraftingStations`.
#[derive(Default)]
pub struct Stations {
    area: Rect,
    /// The places.
    pub slots: Vec<RecipeSlot>,
}

impl Stations {
    /// `calculateLayout`: the panel for `count` of them beside the window, and how many are below each
    /// other.
    fn panel(count: i32, window: Rect, options: Rect) -> (Rect, i32) {
        if count <= 0 {
            return (Rect::default(), 0);
        }
        let fit = ((window.h - options.h - APART - 2 * EDGE) / PLACE).max(1);
        let columns = div_up(count, fit);
        let rows = div_up(count, columns);
        let width = 2 * EDGE + columns * PLACE;
        (Rect::new(window.x - width + OVERLAP, window.y, width, 2 * EDGE + rows * PLACE), rows)
    }
    /// `updateLayout`.
    pub fn place(&mut self, cx: &Context, page: &mod_api::Identifier, window: Rect, options: Rect) {
        let stations = cx.jei.recipes().station_groups(cx, page, false);
        let (area, rows) = Self::panel(stations.len() as i32, window, options);
        self.area = area;
        let slot = |(i, station): (usize, crate::recipes::Station)| {
            let i = i as i32;
            let mut slot = cx.jei.recipes().slot(cx, Role::CraftingStation, 0, |slot| station(slot));
            slot.set_position(area.x + EDGE + i / rows * PLACE, area.y + EDGE + i % rows * PLACE);
            slot
        };
        self.slots = stations.into_iter().enumerate().map(slot).collect();
    }
    /// How far it sticks out.
    pub fn width(&self) -> i32 {
        (self.area.w - OVERLAP).max(0)
    }
    /// Whether the mouse is on it.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.area.contains(mouse[0], mouse[1])
    }
    /// The one below the mouse.
    pub fn under(&self, mouse: [f64; 2]) -> Option<usize> {
        self.slots.iter().position(|slot| slot.contains(mouse))
    }
    /// Draws them.
    pub fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        if self.slots.is_empty() {
            return;
        }
        Scalable::new("jei:catalyst_tab_v2").draw(draw, self.area);
        Scalable::new("jei:recipe_catalyst_slot_background_v2").draw(draw, self.area.inset(EDGE - 1));
        for slot in &self.slots {
            slot.draw(cx, draw, slot.contains(mouse));
        }
    }
}

/// `RecipeOptionButtons`: bookmarked recipes first, and craftable ones first.
pub struct Options {
    /// Where the panel is.
    pub area: Rect,
    on: [bool; 2],
    buttons: [IconButton; 2],
}

impl Default for Options {
    fn default() -> Self {
        let button = |name| IconButton::new(Arc::new(Sprite::new(name, 16, 16)));
        let mut options = Self { area: Rect::default(), on: [false; 2], buttons: [button("jei:icons/bookmarks_first"), button("jei:icons/craftable_first")] };
        options.tick();
        options
    }
}

impl Options {
    /// `updateLayout`: at the bottom left of the window.
    pub fn place(&mut self, window: Rect) {
        let (w, h) = (2 * EDGE + PLACE, 2 * EDGE + 2 * PLACE);
        self.area = Rect::new(window.x - w + OVERLAP, window.bottom() - h, w, h);
        for (i, button) in self.buttons.iter_mut().enumerate() {
            button.area = Rect::new(self.area.x + EDGE, self.area.y + EDGE + i as i32 * PLACE, PLACE, PLACE);
        }
    }
    /// How far it sticks out.
    pub fn width(&self) -> i32 {
        (self.area.w - OVERLAP).max(0)
    }
    /// Looks at the settings. True when they are not as they were.
    pub fn tick(&mut self) -> bool {
        let recipes = &config::get().recipes;
        let on = [recipes.sort_bookmarks, recipes.sort_craftable];
        for (button, on) in self.buttons.iter_mut().zip(on) {
            button.forced = on;
        }
        std::mem::replace(&mut self.on, on) != on
    }
    /// A press. Which button it was for.
    pub fn press(&mut self, input: &Input) -> Option<usize> {
        self.buttons.iter_mut().position(|button| button.press(input, false))
    }
    /// It is let go. True when the order is another one now.
    pub fn release(&mut self, cx: &Context, i: usize, input: &Input) -> bool {
        if !self.buttons[i].release(cx, input) {
            return false;
        }
        let on = !self.on[i];
        config::change(|config| if i == 0 { config.recipes.sort_bookmarks = on } else { config.recipes.sort_craftable = on });
        self.tick();
        true
    }
    /// The press doesn't count.
    pub fn cancel(&mut self, i: usize) {
        self.buttons[i].cancel();
    }
    /// Draws them.
    pub fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        Scalable::new("jei:recipe_options_tab_v2").draw(draw, self.area);
        for button in &self.buttons {
            button.draw(cx, draw, mouse);
        }
    }
    /// What the button below the mouse says.
    pub fn tooltip(&self, mouse: [f64; 2]) -> TooltipBuilder {
        let mut tooltip = TooltipBuilder::new();
        if let Some(i) = self.buttons.iter().position(|button| button.is_over(mouse)) {
            let what = ["bookmarks", "craftable"][i];
            tooltip.add(Text::translate(format!("jei.tooltip.recipe.sort.{what}.first.{}", if self.on[i] { "enabled" } else { "disabled" }), vec![]));
        }
        tooltip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_fill_columns() {
        let rows = |count, height, options| Stations::panel(count, Rect::new(100, 20, 80, height), Rect::new(0, 0, 28, options)).1;
        assert_eq!(Stations::panel(0, Rect::new(100, 20, 80, 100), Rect::default()), (Rect::default(), 0));
        for (count, height, options, expected) in [(1, 100, 0, 1), (10, 220, 0, 10), (11, 100, 0, 4), (3, 10, 0, 1), (3, 80, 100, 1), (1000, 10, 0, 1)] {
            assert_eq!(rows(count, height, options), expected, "{count} in {height}");
        }
        let (area, rows) = Stations::panel(11, Rect::new(100, 20, 80, 100), Rect::default());
        assert_eq!((area, rows), (Rect::new(46, 20, 60, 76), 4));
    }
    #[test]
    fn tabs_turn_round() {
        let mut tabs = Tabs::default();
        tabs.place(Rect::new(100, 45, 198, 200), 20, 9);
        assert_eq!((tabs.per_page, tabs.pages, tabs.page), (8, 3, 1));
        assert_eq!(tabs.under([102.0, 24.0]), Some(8));
        assert_eq!(tabs.under([102.0 + 7.0 * 24.0, 30.0]), Some(15));
        tabs.turn(true);
        assert_eq!(tabs.all().count(), 4);
        tabs.turn(true);
        assert_eq!(tabs.page, 0);
        tabs.turn(false);
        assert_eq!(tabs.page, 2);
        assert!(tabs.is_over([110.0, 5.0]));
        tabs.place(Rect::new(100, 45, 198, 200), 3, 2);
        assert!(!tabs.is_over([110.0, 5.0]) && !tabs.next.active);
        assert_eq!(tabs.under([102.0 + 3.0 * 24.0, 30.0]), None);
    }
}
