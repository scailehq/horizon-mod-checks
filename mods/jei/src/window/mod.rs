//! The window with recipes: `RecipesGui`.
pub mod lookup;
mod pinned;
pub mod shown;
mod tabs;

use crate::api::*;
use crate::config;
use crate::gui::clipped;
use crate::gui::colors::{self, GuiColor};
use crate::gui::icon_button::IconButton;
use crate::gui::scroll::{self, Scrollbar};
use crate::input::{Input, Key, Pressed};
use crate::list::element::{Bookmark, Element, ElementKind};
use crate::list::keep::Shelf;
use crate::list::panel::{Edges, Resizing};
use crate::text;
use lookup::Logic;
use mod_api::{ClientModifiers, DrawContext, Identifier, Text};
use pinned::Pinned;
use shown::{Did, Hold, Making, Shown};
use std::ops::Range;
use std::sync::Arc;
use tabs::{Options, Stations, TAB, Tabs, arrow};

const BORDER: i32 = 6;
const APART: i32 = 2;
/// Between the name of the page and the arrows beside it.
const TITLE_ROOM: i32 = 14;
const BUTTON: i32 = 13;
const LEAST: [i32; 2] = [198, 175];
/// Where a mouse is that is nowhere.
const AWAY: [f64; 2] = [i32::MIN as f64; 2];

/// Everything the window needs from around it.
pub struct Around<'a> {
    /// The game and JEI.
    pub cx: &'a Context<'a>,
    /// The size of the screen.
    pub screen: [i32; 2],
    /// The window of the game that is open below, as it is now.
    pub menu: Option<&'a Menu>,
    /// What the player has open for sorting the pages: their inventory when nothing else is.
    pub kind: Option<&'a MenuKind>,
    /// The buttons of other mods.
    pub buttons: &'a [RecipeButtonFactory],
    /// What the player kept.
    pub shelf: &'a mut Shelf,
}

impl Around<'_> {
    fn making(&self) -> Making<'_> {
        Making { cx: self.cx, menu: self.menu, buttons: self.buttons, bookmarks: &self.shelf.bookmarks }
    }
}

/// A slot in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// One of the places to craft.
    Station(usize),
    /// A slot of the recipe with this number.
    Slot(u64, usize),
    /// One in the tooltip that stays.
    Pinned(usize),
}

/// A command that has a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Closes the tooltip that stays.
    CloseTooltip,
    /// Closes the window.
    Close,
    /// To what was looked up before.
    Back,
    /// To what came after it.
    Forward,
    /// The next page's name.
    Category(i32),
    /// More recipes.
    Page(i32),
}

/// What the player holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// An edge of the window.
    Edge,
    /// The scroll bar.
    Bar,
    /// Something of a recipe.
    Recipe(u64, Hold),
    /// The name of the page.
    Title,
    /// One of the buttons for the order.
    Option(usize),
    /// A tab.
    Tab(usize),
    /// The arrows of the tabs: true is on.
    Tabs(bool),
    /// One of the four arrows in the window.
    Arrow(usize),
    /// The scroll bar of the tooltip that stays.
    PinnedBar,
    /// An ingredient in it. True: how to make it, and not what it's for.
    Pinned(Spot, bool),
    /// A command.
    Command(Command),
}

/// What comes of an action, for whoever has the window.
#[derive(Default)]
pub struct After {
    /// Something to say in the chat.
    pub say: Option<Text>,
    /// The window closed.
    pub closed: bool,
}

/// The arrows: next and previous page name, next and previous recipes.
const NEXT_CATEGORY: usize = 0;
const LAST_CATEGORY: usize = 1;
const NEXT_PAGE: usize = 2;
const LAST_PAGE: usize = 3;

/// The name of the page.
#[derive(Default)]
struct Title {
    shown: Option<Text>,
    /// The whole name, when it doesn't fit.
    whole: Option<Text>,
    area: Rect,
}

/// `RecipesGui`.
pub struct RecipesWindow {
    open: bool,
    logic: Logic,
    /// What the settings ask for.
    ideal: Rect,
    /// Wider, when a recipe needs it.
    area: Rect,
    header: i32,
    /// The size of the screen and the settings it was laid out for.
    fitted: Option<([i32; 2], Fit)>,
    resizing: Option<(Resizing, [i32; 2])>,
    title: Title,
    words: String,
    arrows: [IconButton; 4],
    bar: Scrollbar,
    options: Options,
    stations: Stations,
    tabs: Tabs,
    /// The recipes in sight.
    range: Range<usize>,
    viewport: Option<Rect>,
    pinned: Option<Pinned>,
}

/// The settings that lay the window out.
#[derive(Clone, Copy, PartialEq)]
struct Fit {
    centered: bool,
    size: [i32; 2],
    scrolls: bool,
    columns: i32,
}

impl Fit {
    fn now() -> Self {
        let config = config::get();
        let recipes = &config.recipes;
        Self { centered: config.search.bar_position.is_centered(), size: [recipes.gui_width, recipes.gui_height], scrolls: lookup::scrolls(), columns: recipes.max_columns }
    }
}

/// `RecipeGuiSizing.calculateInitialSize`: how high the window is, and what is left over.
fn height(screen: i32, centered: bool, most: i32) -> (i32, i32) {
    let height = (screen - if centered { 76 } else { 58 }).max(LEAST[1]);
    if height > most { (most, height - most) } else { (height, 0) }
}

/// `MathUtil.union`.
fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y)
}

/// `createFocuses`: looks an ingredient up in these ways.
pub fn focuses(cx: &Context, ingredient: &TypedIngredient, roles: &[Role]) -> FocusGroup {
    let fluid = config::get().lookups.fluid_contents.then(|| crate::ingredients::fluids::contained(cx.host, ingredient)).flatten();
    let ingredients: Vec<_> = [ingredient.clone()].into_iter().chain(fluid.and_then(|fluid| cx.jei.ingredients().checked(cx.host, fluid))).collect();
    roles.iter().flat_map(|role| ingredients.iter().map(|ingredient| Focus::new(*role, ingredient.clone()))).collect::<Vec<_>>().into()
}

/// `RecipeSlotClickTargetFactory`: what a click on a slot looks up. `tags`: a whole tag, if the slot
/// stands for one.
pub fn slot_element(cx: &Context, slot: &mut RecipeSlot, tags: bool) -> Option<Element> {
    let mut element = Element::plain(slot.displayed(cx)?);
    if tags
        && !cx.jei.pause_key().is_down()
        && let Some(tag) = slot.tag(cx)
        && slot.possible(cx).len() > 1
    {
        element.kind = ElementKind::Tag(tag);
    }
    Some(element)
}

impl Default for RecipesWindow {
    fn default() -> Self {
        Self {
            open: false,
            logic: Logic::default(),
            ideal: Rect::default(),
            area: Rect::default(),
            header: 0,
            fitted: None,
            resizing: None,
            title: Title::default(),
            words: "1/1".into(),
            arrows: [arrow(true), arrow(false), arrow(true), arrow(false)],
            bar: Scrollbar::default(),
            options: Options::default(),
            stations: Stations::default(),
            tabs: Tabs::default(),
            range: 0..0,
            viewport: None,
            pinned: None,
        }
    }
}

impl RecipesWindow {
    /// Whether it shows.
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Where it is, with what hangs on its left: `getProperties`.
    pub fn whole_area(&self) -> Rect {
        let left = self.side();
        Rect::new(self.area.x - left, self.area.y, self.area.w + left, self.area.h)
    }
    /// `getLeftSideExtraWidth`.
    fn side(&self) -> i32 {
        self.stations.width().max(self.options.width())
    }
    fn opened(&mut self, around: &mut Around, found: bool) -> bool {
        if found {
            if !self.open {
                self.open = true;
                self.fitted = None;
            }
            self.fit(around);
            self.update(around);
        }
        found
    }
    /// `show`: what is known about an ingredient. False when nothing is.
    pub fn show(&mut self, around: &mut Around, focuses: &FocusGroup) -> bool {
        self.remember(around, focuses);
        let found = self.logic.show(around.cx, focuses, around.kind);
        self.opened(around, found)
    }
    fn remember(&self, around: &mut Around, focuses: &FocusGroup) {
        for focus in focuses.all() {
            around.shelf.history.add(Arc::new(Bookmark::of(around.cx, &focus.value)));
        }
    }
    /// `showTypes`: these pages with all their recipes.
    pub fn show_pages(&mut self, around: &mut Around, pages: &[Identifier]) -> bool {
        let found = self.logic.show_pages(around.cx, pages, around.kind);
        self.opened(around, found)
    }
    /// `showRecipes`: these recipes of a page.
    pub fn show_recipes(&mut self, around: &mut Around, page: &Identifier, mut recipes: Vec<AnyRecipe>, focuses: &FocusGroup) -> bool {
        let cx = around.cx;
        let Some(category) = cx.jei.recipes().category(page).cloned() else { return false };
        recipes.retain(|recipe| cx.jei.recipes().is_visible(cx, page, recipe, focuses));
        let bookmark = match &recipes[..] {
            [] => return false,
            [recipe] => cx.jei.recipes().layout(cx, page, recipe, focuses).and_then(|layout| Bookmark::of_layout(cx, &layout)),
            _ => None,
        };
        match bookmark {
            Some(bookmark) => around.shelf.history.add(Arc::new(bookmark)),
            None => self.remember(around, focuses),
        }
        let found = self.logic.show_recipes(&category, recipes, focuses);
        self.opened(around, found)
    }
    /// `IElement.show`: looks up what is on a place of a list or in a slot.
    pub fn show_element(&mut self, around: &mut Around, element: &Element, roles: &[Role]) -> bool {
        match &element.kind {
            ElementKind::Bookmark(bookmark) => {
                if let Some((page, recipe, _)) = bookmark.recipe() {
                    return self.show_recipes(around, page, vec![recipe.clone()], &focuses(around.cx, &element.ingredient, &[Role::Output]));
                }
            }
            ElementKind::Tag(tag) if !around.cx.jei.pause_key().is_down() && roles.contains(&Role::Output) && self.show_tag(around, tag) => return true,
            _ => {}
        }
        self.show(around, &focuses(around.cx, &element.ingredient, roles))
    }
    /// `showTagRecipe`. In JEI 29.54.0 the names of these recipes begin with a `/` that is not looked for, so none is ever found.
    /// Ours leaves the `/` out and finds it, the pack owner chose that (map, D106).
    fn show_tag(&mut self, around: &mut Around, tag: &TagKey) -> bool {
        let cx = around.cx;
        let page = crate::pages::tags::page_uid(&tag.registry);
        let recipes = cx.jei.recipes();
        let Some(category) = recipes.categories(cx, std::slice::from_ref(&page), &FocusGroup::EMPTY, false).into_iter().next() else { return false };
        let is_it = |name: Identifier| name.namespace() == tag.id.namespace() && name.path().trim_start_matches('/') == tag.id.path();
        let found = recipes.lookup_any(cx, &page, &FocusGroup::EMPTY, false).into_iter().find(|recipe| category.identifier(recipe).is_some_and(is_it));
        // It is there: also when it can't be shown, nothing else is looked up.
        found.is_some_and(|recipe| {
            self.show_recipes(around, &page, vec![recipe], &FocusGroup::EMPTY);
            true
        })
    }

    /// `onClose`.
    pub fn close(&mut self) {
        self.open = false;
        self.pinned = None;
        self.resizing = None;
        self.bar.stop();
        self.logic.clear_trail();
    }

    /// `updateSize`, when the screen or a setting changed.
    fn fit(&mut self, around: &Around) -> bool {
        let fit = Fit::now();
        let now = Some((around.screen, fit));
        if self.fitted == now {
            return false;
        }
        self.fitted = now;
        let [width, screen_height] = around.screen;
        let most = (width - 2 * BORDER.max(self.side())).max(LEAST[0]);
        let w = fit.size[0].clamp(LEAST[0], most);
        let (h, left) = height(screen_height, fit.centered, fit.size[1]);
        self.ideal = Rect::new((width - w) / 2, TAB + 21 + left / 2, w, h);
        self.area = self.ideal;
        let top = self.ideal.y + text::LINE + BORDER - BUTTON + APART;
        let (right, left) = (self.ideal.right() - BORDER - BUTTON, self.ideal.x + BORDER);
        let below = top + BUTTON + APART;
        for (arrow, [x, y]) in self.arrows.iter_mut().zip([[right, top], [left, top], [right, below], [left, below]]) {
            arrow.area = Rect::new(x, y, BUTTON, BUTTON);
        }
        self.header = if fit.scrolls { top } else { below } + BUTTON - self.ideal.y;
        true
    }
    fn bar_room() -> i32 {
        if lookup::scrolls() { scroll::WIDTH + APART } else { 0 }
    }
    /// `getRecipeLayoutsArea`.
    fn recipes_area(&self, area: Rect) -> Rect {
        Rect::new(area.x + BORDER, area.y + self.header + APART, area.w - 2 * BORDER - Self::bar_room(), area.h - (self.header + BORDER + APART))
    }
    /// `updateLayout`: something else is to be seen.
    pub fn update(&mut self, around: &Around) {
        let cx = around.cx;
        let make = around.making();
        self.pinned = None;
        let Some(category) = self.logic.page().cloned() else { return };
        let room = union(self.arrows[LAST_CATEGORY].area, self.arrows[NEXT_CATEGORY].area).crop_left(BUTTON + TITLE_ROOM).crop_right(BUTTON + TITLE_ROOM);
        let whole = Text::literal(string_of(cx.host, &category.title()));
        let fits = text::width(cx.host, &whole) <= room.w;
        let shown = if fits { whole.clone() } else { text::truncate(cx.host, &whole, room.w) };
        self.title = Title { area: room.center(text::width(cx.host, &shown), text::LINE), shown: Some(shown), whole: (!fits).then_some(whole) };

        let ideal = self.recipes_area(self.ideal);
        self.range = self.logic.fill(&make, [ideal.w, ideal.h]);
        self.each(|shown| shown.tick(&make));
        let widest = self.recipe(0).map_or(0, |first| first.width());
        self.area = if widest + Self::bar_room() == 0 {
            self.ideal
        } else {
            let w = (widest + Self::bar_room()).max(self.ideal.w - 2 * BORDER) + 2 * BORDER;
            Rect::new((around.screen[0] - w) / 2, self.ideal.y, w, self.ideal.h)
        };
        let room = self.recipes_area(self.area);
        let scrolls = lookup::scrolls();
        self.viewport = scrolls.then_some(room);
        self.place_recipes(room);
        self.bar.area = if scrolls { Rect::new(room.right() + APART + 1, room.y, scroll::WIDTH, room.h) } else { Rect::default() };
        if !scrolls {
            self.bar.stop();
        }
        let several = self.logic.pages().len() > 1;
        let more = !scrolls && self.logic.has_more(cx);
        for (i, arrow) in self.arrows.iter_mut().enumerate() {
            let turns = i >= NEXT_PAGE;
            arrow.visible = !(turns && scrolls);
            arrow.active = if turns { more } else { several };
        }
        self.words = self.logic.page_words(cx);
        self.options.place(self.area);
        self.stations.place(cx, &category.uid(), self.area, self.options.area);
        self.tabs.place(self.ideal, self.logic.pages().len(), self.logic.page_index());
    }
    fn place_recipes(&mut self, room: Rect) {
        let (grid, scroll) = (self.logic.grid(), self.logic.scroll());
        let scrolls = self.viewport.is_some();
        let Some(first) = self.recipe(0).map(|shown| shown.layout.area_with_border()) else { return };
        for i in 0..self.range.len() {
            let Some(shown) = self.recipe(i) else { break };
            let place = grid.place(i as i32, room, [first.w, first.h], shown.width());
            shown.place(place.x, if scrolls { room.y + scroll.recipe_y(i as i32) } else { place.y });
        }
    }
    /// The recipe with this place among those in sight.
    fn recipe(&mut self, i: usize) -> Option<&mut Shown> {
        let at = self.range.start + i;
        if at >= self.range.end { None } else { self.logic.list()?.get(at) }
    }
    fn each(&mut self, mut run: impl FnMut(&mut Shown)) {
        for i in 0..self.range.len() {
            if let Some(shown) = self.recipe(i) {
                run(shown);
            }
        }
    }
    fn first<T>(&mut self, mut find: impl FnMut(&mut Shown) -> Option<T>) -> Option<T> {
        (0..self.range.len()).find_map(|i| find(self.recipe(i)?))
    }
    fn by_serial(&mut self, serial: u64) -> Option<&mut Shown> {
        let i = (0..self.range.len()).find(|i| self.recipe(*i).is_some_and(|shown| shown.serial == serial))?;
        self.recipe(i)
    }

    /// 20 times a second.
    pub fn tick(&mut self, around: &mut Around) {
        if !self.open {
            return;
        }
        let make = around.making();
        self.each(|shown| shown.tick(&make));
        if self.options.tick() {
            self.logic.to_start();
            self.update(around);
        }
        let make = around.making();
        if let Some(list) = self.logic.list() {
            list.tick(&make);
        }
    }

    /// `isInsideViewport`.
    fn in_sight(&self, mouse: [f64; 2]) -> bool {
        self.viewport.is_none_or(|area| area.contains(mouse[0], mouse[1]))
    }
    /// `isMouseOver`.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.open && (self.area.contains(mouse[0], mouse[1]) || self.options.area.contains(mouse[0], mouse[1]) || self.tabs.is_over(mouse) || self.stations.is_over(mouse) || self.edges(mouse).any())
    }
    /// Whether it is on the tooltip that stays, which is above everything.
    pub fn is_over_pinned(&self, mouse: [f64; 2]) -> bool {
        self.open && self.pinned.as_ref().is_some_and(|pinned| pinned.is_over(mouse))
    }
    /// Whether that tooltip is there.
    pub fn has_pinned(&self) -> bool {
        self.pinned.is_some()
    }
    /// Another tooltip stays instead.
    pub fn unpin(&mut self) {
        self.pinned = None;
    }
    #[cfg(test)]
    pub(crate) fn pin_for_tests(&mut self, all: Vec<TypedIngredient>) {
        self.pinned = pinned::Pinned::new(Spot::Station(0), all, [0.0; 2]);
    }
    fn edges(&self, mouse: [f64; 2]) -> Edges {
        if !config::get().input.gui_resize || !self.open || self.tabs.is_over(mouse) || self.options.area.contains(mouse[0], mouse[1]) {
            return Edges::default();
        }
        Edges::at(self.area, mouse)
    }
    /// The recipe below the mouse: its page and itself.
    pub fn recipe_under(&mut self, cx: &Context, mouse: [f64; 2]) -> Option<(Arc<Bookmark>, Option<Role>)> {
        if !self.open || self.is_over_pinned(mouse) || !self.in_sight(mouse) {
            return None;
        }
        self.first(|shown| {
            if !shown.layout.contains(mouse) {
                return None;
            }
            let role = shown.layout.slot_under_mouse(cx, mouse).map(|under| shown.layout.slots()[under.slot].role());
            Some(shown.bookmark().map(|bookmark| (bookmark, role)))
        })
        .flatten()
    }
    /// The slot below the mouse, without the tooltip that stays.
    fn slot_under(&mut self, cx: &Context, mouse: [f64; 2]) -> Option<Spot> {
        if let Some(i) = self.stations.under(mouse) {
            return Some(Spot::Station(i));
        }
        if !self.in_sight(mouse) {
            return None;
        }
        self.first(|shown| shown.layout.slot_under_mouse(cx, mouse).map(|under| Spot::Slot(shown.serial, under.slot)))
    }
    fn slot(&mut self, spot: Spot) -> Option<&mut RecipeSlot> {
        match spot {
            Spot::Station(i) => self.stations.slots.get_mut(i),
            Spot::Slot(serial, i) => self.by_serial(serial)?.layout.slots_mut().get_mut(i),
            Spot::Pinned(_) => None,
        }
    }
    /// `getIngredientUnderMouse`: what a click or a key would look up.
    pub fn element_under(&mut self, cx: &Context, mouse: [f64; 2]) -> Option<(Spot, Element)> {
        if !self.open {
            return None;
        }
        if let Some(pinned) = self.pinned.as_ref().filter(|pinned| pinned.is_over(mouse)) {
            if let Some((i, ingredient)) = pinned.grid().ingredient_under(mouse) {
                return Some((Spot::Pinned(i), Element::plain(ingredient.clone())));
            }
            let source = pinned.source;
            return self.slot_under(cx, mouse).filter(|spot| *spot == source).and_then(|spot| self.element_of(cx, spot));
        }
        let spot = self.slot_under(cx, mouse)?;
        self.element_of(cx, spot)
    }
    /// `RecipeSlotClickTargetFactory`: a whole tag, or the ingredient that shows.
    fn element_of(&mut self, cx: &Context, spot: Spot) -> Option<(Spot, Element)> {
        let element = slot_element(cx, self.slot(spot)?, matches!(spot, Spot::Slot(..)))?;
        Some((spot, element))
    }

    /// The mouse moved, or a frame begins: `updateInteractiveIngredientTooltip`.
    pub fn moved(&mut self, cx: &Context, mouse: [f64; 2], really: bool) {
        if !self.open {
            return;
        }
        if !cx.jei.pause_key().is_down() {
            self.pinned = None;
        } else if self.pinned.is_none()
            && let Some(spot) = self.slot_under(cx, mouse)
        {
            let all = self.slot(spot).map(|slot| slot.possible(cx)).unwrap_or_default();
            self.pinned = Pinned::new(spot, all, mouse);
        }
        if really && self.in_sight(mouse) {
            self.each(|shown| shown.moved(cx, mouse));
        }
    }
    /// Draws the window, and the tooltips of its parts.
    pub fn draw(&mut self, around: &mut Around, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        if !self.open {
            return;
        }
        if self.fit(around) {
            self.update(around);
        }
        let cx = around.cx;
        let mouse = mouse.map(f64::floor);
        let scrolls = lookup::scrolls();
        Scalable::new("jei:gui_background_v2").draw(draw, self.area);
        self.resizing.map_or_else(|| self.edges(mouse), |(resizing, _)| resizing.edges).cursor(draw);
        for (next, last) in [(NEXT_CATEGORY, LAST_CATEGORY), (NEXT_PAGE, LAST_PAGE)] {
            if next == NEXT_PAGE && scrolls {
                continue;
            }
            let (next, last) = (self.arrows[next].area, self.arrows[last].area);
            draw.fill([last.right() as f32, last.y as f32, (next.x - last.right()) as f32, next.h as f32], colors::get(GuiColor::PageNavigationBackground));
        }
        if let Some(title) = &self.title.shown {
            text::draw(draw, title, [self.title.area.x as f32, self.title.area.y as f32], colors::get(GuiColor::CategoryTitle), true);
        }
        if !scrolls {
            let words = Text::literal(&self.words);
            let at = union(self.arrows[LAST_PAGE].area, self.arrows[NEXT_PAGE].area).center(text::width(cx.host, &words), text::LINE);
            text::draw(draw, &words, [at.x as f32, at.y as f32], colors::get(GuiColor::PageNavigationText), true);
        }
        for arrow in &self.arrows {
            arrow.draw(cx, draw, mouse);
        }
        if scrolls {
            let scroll = self.logic.scroll();
            self.bar.cursor(draw, mouse, scroll.amount());
            self.bar.draw(draw, scroll.amount(), scroll.offset());
        }
        self.moved(cx, mouse, false);
        let on_recipes = if self.in_sight(mouse) { mouse } else { AWAY };
        match self.viewport {
            Some(viewport) => clipped(draw, viewport, |draw| self.each(|shown| shown.draw(cx, draw, on_recipes))),
            None => self.each(|shown| shown.draw(cx, draw, on_recipes)),
        }
        self.options.draw(cx, draw, mouse);
        self.stations.draw(cx, draw, mouse);
        self.tabs.draw(cx, draw, mouse, self.logic.pages(), self.logic.page_index());
        if self.pinned.is_none() {
            self.ask_tooltips(cx, mouse);
        }
        if config::debug().debug.guis {
            for (area, color) in [(self.ideal, GuiColor::DebugRecipeIdeal), (self.area, GuiColor::DebugRecipeGui), (self.recipes_area(self.area), GuiColor::DebugRecipeLayouts)] {
                draw.fill(area.f32(), colors::get(color));
            }
        }
    }
    fn ask_tooltips(&mut self, cx: &Context, mouse: [f64; 2]) {
        let at = mouse.map(|at| at as i32);
        let mut all = Vec::new();
        if self.in_sight(mouse) {
            self.each(|shown| all.push(shown.tooltip(cx, mouse)));
        }
        all.push(self.options.tooltip(mouse));
        if self.in_sight(mouse) {
            all.extend(self.first(|shown| shown.layout.contains(mouse).then(|| shown.layout.tooltip(cx, mouse))));
        }
        if let Some(i) = self.stations.under(mouse) {
            let mut tooltip = TooltipBuilder::new();
            self.stations.slots[i].add_tooltip(cx, &mut tooltip, Vec::new);
            all.push(tooltip);
        }
        if self.title.area.contains(mouse[0], mouse[1]) {
            let mut tooltip = TooltipBuilder::new();
            tooltip.add_all(self.title.whole.clone());
            if !self.logic.has_all_pages(cx) {
                tooltip.add_key_usage("jei.tooltip.show.all.recipes.hotkey", crate::input::key_name("key.mouse.left"));
            }
            all.push(tooltip);
        }
        for tooltip in all {
            tooltip.show(cx, at);
        }
    }
    /// Draws the tooltip that stays. It goes above everything else.
    pub fn draw_pinned(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        let Some(mut pinned) = self.pinned.take().filter(|_| self.open) else { return };
        let mut tooltip = TooltipBuilder::new();
        match pinned.source {
            Spot::Slot(serial, i) => {
                if let Some(shown) = self.by_serial(serial).filter(|shown| i < shown.layout.slots().len()) {
                    shown.layout.slot_tooltip(cx, i, &mut tooltip);
                }
            }
            spot => {
                if let Some(slot) = self.slot(spot) {
                    slot.add_tooltip(cx, &mut tooltip, Vec::new);
                }
            }
        }
        let usual = self.slot(pinned.source).and_then(|slot| slot.grid(cx));
        pinned.draw(cx, draw, mouse.map(f64::floor), tooltip, usual);
        self.pinned = Some(pinned);
    }

    /// Something is pressed on the tooltip that stays.
    pub fn press_pinned(&mut self, cx: &Context, input: &Input) -> Option<Grip> {
        let make = match input.pressed {
            Pressed::Mouse(0) => true,
            Pressed::Mouse(1) => false,
            _ => return None,
        };
        let pinned = self.pinned.as_ref()?;
        if make && pinned.grid().press(input.mouse) {
            return Some(Grip::PinnedBar);
        }
        self.element_under(cx, input.mouse).map(|(spot, _)| Grip::Pinned(spot, make))
    }
    /// Something is pressed on the window. None when it isn't for its parts.
    pub fn press(&mut self, around: &Around, input: &Input) -> Option<Grip> {
        let mouse = input.mouse;
        if input.is_left() && self.edges(mouse).any() {
            let recipes = &config::get().recipes;
            self.resizing = Some((Resizing { edges: self.edges(mouse), start: mouse, size: [self.area.w, self.area.h] }, [recipes.gui_width, recipes.gui_height]));
            self.pinned = None;
            return Some(Grip::Edge);
        }
        if input.is_left() {
            let scroll = self.logic.scroll();
            if let Some(offset) = self.bar.start(mouse, scroll.amount(), scroll.offset()) {
                self.scroll_to(around, offset);
                return Some(Grip::Bar);
            }
        }
        if self.in_sight(mouse) {
            let make = around.making();
            if let Some(grip) = self.first(|shown| shown.press(&make, input).map(|hold| Grip::Recipe(shown.serial, hold))) {
                return Some(grip);
            }
        }
        if input.is_left() && self.is_over(mouse) && self.title.area.contains(mouse[0], mouse[1]) {
            return Some(Grip::Title);
        }
        if let Some(i) = self.options.press(input) {
            return Some(Grip::Option(i));
        }
        if let Some(i) = self.tabs.under(mouse).filter(|_| input.is_left()) {
            return Some(Grip::Tab(i));
        }
        if self.tabs.next.press(input, false) {
            return Some(Grip::Tabs(true));
        }
        if self.tabs.back.press(input, false) {
            return Some(Grip::Tabs(false));
        }
        self.arrows.iter_mut().position(|arrow| arrow.press(input, false)).map(Grip::Arrow)
    }
    /// The command for a key. They count wherever the mouse is.
    pub fn command(&self, cx: &Context, input: &Input) -> Option<Command> {
        if !self.open {
            return None;
        }
        if self.pinned.is_some() && input.is(cx.host, Key::CloseRecipeGui) {
            return Some(Command::CloseTooltip);
        }
        if input.is(cx.host, Key::CloseRecipeGui) || input.is_vanilla(cx.host, "key.inventory") {
            return Some(Command::Close);
        }
        let keys = [
            (Key::RecipeBack, Command::Back),
            (Key::RecipeForward, Command::Forward),
            (Key::NextCategory, Command::Category(1)),
            (Key::PreviousCategory, Command::Category(-1)),
            (Key::NextRecipePage, Command::Page(1)),
            (Key::PreviousRecipePage, Command::Page(-1)),
        ];
        keys.into_iter().find(|(key, _)| input.is(cx.host, *key)).map(|(_, command)| command)
    }
    fn run(&mut self, around: &mut Around, command: Command) -> After {
        let changed = match command {
            Command::CloseTooltip => {
                self.pinned = None;
                false
            }
            Command::Close => {
                self.close();
                return After { closed: true, ..After::default() };
            }
            Command::Back => self.logic.back(),
            Command::Forward => self.logic.forward(),
            Command::Category(by) => self.logic.turn_category(by),
            Command::Page(by) => self.logic.turn(around.cx, by),
        };
        if changed {
            self.update(around);
        }
        After::default()
    }
    fn scroll_to(&mut self, around: &Around, offset: f32) {
        if self.logic.set_scroll(offset) {
            self.update(around);
        }
    }

    /// The mouse moves with something held.
    pub fn drag(&mut self, around: &Around, grip: Grip, mouse: [f64; 2], button: i32, modifiers: ClientModifiers, by: [f64; 2]) {
        match grip {
            Grip::Edge if button == 0 => self.resize(around, mouse),
            Grip::Bar if button == 0 => {
                let scroll = self.logic.scroll();
                if let Some(offset) = self.bar.drag(mouse[1], scroll.amount(), scroll.offset()) {
                    self.scroll_to(around, offset);
                }
            }
            Grip::PinnedBar if button == 0 => {
                if let Some(pinned) = &self.pinned {
                    pinned.grid().drag(mouse[1]);
                }
            }
            Grip::Recipe(serial, Hold::Widget) => {
                if let Some(shown) = self.by_serial(serial) {
                    shown.drag(around.cx, mouse, button, modifiers, by);
                }
            }
            _ => {}
        }
    }
    fn resize(&mut self, around: &Around, mouse: [f64; 2]) {
        let Some((resizing, first)) = self.resizing else { return };
        let config = config::get();
        let most = [(around.screen[0] - 2 * BORDER.max(self.side())).max(LEAST[0]), height(around.screen[1], config.search.bar_position.is_centered(), i32::MAX).0];
        let size = resizing.size_at(mouse, [true, true], LEAST, most);
        let side = |i: usize, held: bool| if held && size[i] != resizing.size[i] { size[i] } else { first[i] };
        let wanted = [side(0, resizing.edges.horizontal()), side(1, resizing.edges.vertical())];
        config::change(|config| [config.recipes.gui_width, config.recipes.gui_height] = wanted);
        if self.fit(around) {
            self.update(around);
        }
    }
    /// What was held is let go.
    pub fn release(&mut self, around: &mut Around, grip: Grip, input: &Input) -> After {
        let (cx, mouse) = (around.cx, input.mouse);
        let mut after = After::default();
        let mut changed = false;
        match grip {
            Grip::Edge | Grip::Bar | Grip::PinnedBar => self.cancel(grip),
            Grip::Recipe(serial, hold) => {
                let on = !input.is_mouse() || self.in_sight(mouse);
                let make = around.making();
                let Some(shown) = self.by_serial(serial) else { return after };
                match shown.release(&make, hold, input, on) {
                    Did::Nothing => {}
                    Did::Toggle(bookmark) => {
                        around.shelf.bookmarks.toggle(bookmark);
                        let make = around.making();
                        if let Some(shown) = self.by_serial(serial) {
                            shown.look_at_buttons(&make);
                        }
                    }
                    Did::Transferred => {
                        self.close();
                        after.closed = true;
                    }
                    Did::Say(words) => after.say = Some(words),
                }
            }
            Grip::Title => changed = self.title.area.contains(mouse[0], mouse[1]) && self.logic.show_all(cx, around.kind),
            Grip::Option(i) => {
                if self.options.release(cx, i, input) {
                    self.logic.to_start();
                    changed = true;
                }
            }
            Grip::Tab(i) => {
                if self.tabs.under(mouse) == Some(i)
                    && let Some(page) = self.logic.pages().get(i).map(|page| page.uid())
                {
                    changed = self.logic.to_page(&page);
                    click_sound(cx);
                }
            }
            Grip::Tabs(forward) => {
                let arrow = if forward { &mut self.tabs.next } else { &mut self.tabs.back };
                if arrow.release(cx, input) {
                    self.tabs.turn(forward);
                }
            }
            Grip::Arrow(i) => {
                if self.arrows[i].release(cx, input) {
                    changed = match i {
                        NEXT_CATEGORY => self.logic.turn_category(1),
                        LAST_CATEGORY => self.logic.turn_category(-1),
                        NEXT_PAGE => self.logic.turn(cx, 1),
                        _ => self.logic.turn(cx, -1),
                    };
                }
            }
            Grip::Pinned(spot, make) => {
                if let Some((_, element)) = self.element_under(cx, mouse).filter(|(under, _)| *under == spot) {
                    self.show_element(around, &element, if make { &[Role::Output] } else { &[Role::Input, Role::CraftingStation] });
                }
            }
            Grip::Command(command) => return self.run(around, command),
        }
        if changed {
            self.update(around);
        }
        after
    }
    /// What was held doesn't count.
    pub fn cancel(&mut self, grip: Grip) {
        match grip {
            Grip::Edge => self.resizing = None,
            Grip::Bar => self.bar.stop(),
            Grip::PinnedBar => {
                if let Some(pinned) = &self.pinned {
                    pinned.grid().release();
                }
            }
            Grip::Recipe(serial, hold) => {
                if let Some(shown) = self.by_serial(serial) {
                    shown.cancel(hold);
                }
            }
            Grip::Option(i) => self.options.cancel(i),
            Grip::Tabs(true) => self.tabs.next.cancel(),
            Grip::Tabs(false) => self.tabs.back.cancel(),
            Grip::Arrow(i) => self.arrows[i].cancel(),
            Grip::Title | Grip::Tab(_) | Grip::Pinned(..) | Grip::Command(_) => {}
        }
    }

    /// The wheel over the tooltip that stays, which always takes it.
    pub fn scroll_pinned(&mut self, by: [f64; 2]) -> bool {
        let Some(pinned) = &self.pinned else { return false };
        pinned.grid().scroll(if by[0].abs() > by[1].abs() { by[0] } else { by[1] });
        true
    }
    /// The wheel over the window. `shift`: whether shift is held.
    pub fn scroll(&mut self, around: &Around, mouse: [f64; 2], by: [f64; 2], shift: bool) -> bool {
        if !self.is_over(mouse) {
            return false;
        }
        let cx = around.cx;
        let turn = if by[1] == 0.0 { by[0] } else { by[1] };
        let changed = if shift && turn != 0.0 {
            self.logic.turn_category(if turn < 0.0 { 1 } else { -1 })
        } else if self.in_sight(mouse) && self.first(|shown| shown.scroll(cx, mouse, by).then_some(())).is_some() {
            false
        } else if by[1] == 0.0 {
            return false;
        } else if lookup::scrolls() {
            self.logic.scroll_by(-by[1] * f64::from(config::get().input.smooth_scroll_rate))
        } else {
            self.logic.turn(cx, if by[1] < 0.0 { 1 } else { -1 })
        };
        if changed {
            self.update(around);
        }
        true
    }
}

#[cfg(test)]
pub(crate) mod tests;
