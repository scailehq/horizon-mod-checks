//! JEI's lists on both sides of a window: `IngredientListOverlay` on the right, `BookmarkOverlay`
//! on the left, and `LookupHistoryOverlay` below one of them, with their buttons.
use super::drag::{self, BookmarkDrag, Flip, Scrolling};
use super::element::Element;
use super::filter::Filter;
use super::ghost::{Ghosts, Start};
use super::keep::Shelf;
use super::layout::{BORDER, INNER, MARGIN, NAVIGATION, SLOT, Settings};
use super::panel::{Panel, Part};
use super::search_box::SearchBox;
use super::preview::Tips;
use crate::api::*;
use crate::config::{self, Config, GiveMode, HistoryDisplaySide};
use crate::gui::colors::{self, GuiColor};
use crate::gui::icon_button::IconButton;
use crate::input::{Input, Key};
use mod_api::{ClientHost, DrawContext, ItemStack, Text};
use std::sync::Arc;

const BUTTON: i32 = 20;
/// The two buttons of the bookmarks with the room between them.
const BUTTONS: i32 = 2 * BUTTON + INNER;

/// One of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    /// Every ingredient.
    Items,
    /// What was looked up last, below the ingredients.
    ItemsHistory,
    /// The bookmarks.
    Bookmarks,
    /// What was looked up last, below the bookmarks.
    BookmarksHistory,
}

impl List {
    const ALL: [Self; 4] = [Self::Items, Self::ItemsHistory, Self::Bookmarks, Self::BookmarksHistory];
    /// The two of a side, the big one first.
    fn of(side: Side) -> [Self; 2] {
        match side {
            Side::Left => [Self::Bookmarks, Self::BookmarksHistory],
            Side::Right => [Self::Items, Self::ItemsHistory],
        }
    }
    fn is_history(self) -> bool {
        matches!(self, Self::ItemsHistory | Self::BookmarksHistory)
    }
}

/// Left or right of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The bookmarks.
    Left,
    /// The ingredients.
    Right,
}

/// What is held of a side.
#[derive(Clone, Debug, PartialEq)]
pub enum Hold {
    /// Part of a list.
    Part(List, Part),
    /// The button for the settings.
    Config,
    /// The button for the bookmarks.
    Bookmarks,
    /// The button for what was looked up.
    History,
    /// What the player holds is thrown away.
    Delete(List, ItemStack),
}

/// What a button asks of whoever has the lists.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// Open the settings.
    Settings,
    /// Cheat mode on or off.
    Cheat,
    /// Throw this away: the player holds it.
    Delete(ItemStack),
}

/// What the player has in hand now, for deciding what a click does.
#[derive(Clone, Default)]
pub struct Hand {
    /// What hangs on the mouse.
    pub carried: Option<ItemStack>,
    /// Whether the server has JEI too.
    pub server: bool,
}

/// What can be turned on and off, and isn't kept: `IClientToggleState`.
#[derive(Clone, Copy, Debug)]
pub struct Toggles {
    /// Clicks give items.
    pub cheat: bool,
    /// The bookmarks show.
    pub bookmarks: bool,
}

impl Default for Toggles {
    fn default() -> Self {
        Self { cheat: false, bookmarks: true }
    }
}

/// `LookupHistoryOverlayLayout.getDisplayHeight`.
fn history_height(settings: &Settings) -> i32 {
    settings.rows.1 * SLOT + 2 * MARGIN + if settings.has_background() { 2 * (BORDER + INNER) } else { 0 } + if settings.scrolls() { 0 } else { NAVIGATION + INNER }
}

/// `cropBottomTo`.
fn end_at(area: Rect, bottom: i32) -> Rect {
    area.crop_bottom((area.bottom() - bottom).max(0))
}

/// `IngredientListOverlayLayout`.
#[derive(Debug, PartialEq)]
struct Right {
    gui: GuiProperties,
    display: Rect,
    list: Rect,
    history: Option<Rect>,
    centered: bool,
}

impl Right {
    fn new(gui: GuiProperties, centered: bool, history: Option<i32>) -> Self {
        let [w, h] = gui.window;
        let display = Rect::new(0, 0, w, h).crop_left(gui.area.right());
        let centered = centered && gui.area.bottom() + BUTTON < h;
        let list = if centered { display } else { display.crop_bottom(BUTTON + INNER) };
        let history = history.filter(|height| *height > 0).map(|height| display.crop_bottom(if centered { 0 } else { BUTTON + MARGIN }).keep_bottom(height));
        Self { gui, display, list: history.map_or(list, |history| end_at(list, history.y)), history, centered }
    }
    /// Where the search box and the button beside it go. `list` is where the list is, if it has room.
    fn search(&self, list: Option<Rect>) -> [Rect; 2] {
        let row = self.display.inset(MARGIN).keep_bottom(BUTTON);
        let row = if self.centered { row.match_x(self.gui.area) } else { list.map_or(row, |list| row.match_x(list)) };
        if row.w < BUTTON || row.h < BUTTON { [Rect::default(); 2] } else { [row.crop_right(BUTTON), row.keep_right(BUTTON)] }
    }
}

/// `BookmarkOverlayLayout`: left of the window, and of what hangs on it.
fn left_area(gui: GuiProperties, blocked: &[Rect]) -> Rect {
    let area = Rect::new(0, 0, gui.area.x.max(0), gui.window[1]);
    let attached = |other: &&Rect| other.y < gui.area.bottom() && other.bottom() > gui.area.y && other.x > area.x && other.x < area.right() && other.right() >= area.right();
    let right = blocked.iter().filter(attached).map(|other| other.x).min().unwrap_or(area.right());
    area.crop_right(area.right() - right)
}

/// The settings that lay the lists out.
#[derive(PartialEq)]
struct Look {
    items: Settings,
    bookmarks: Settings,
    items_history: Settings,
    bookmarks_history: Settings,
    centered: bool,
    history: Option<HistoryDisplaySide>,
}

impl Look {
    fn of(config: &Config) -> Self {
        let (items, bookmarks) = (Settings::ingredients(config), Settings::bookmarks(config));
        Self { items_history: items.history(config), bookmarks_history: bookmarks.history(config), items, bookmarks, centered: config.search.bar_position.is_centered(), history: config.lookups.history.then_some(config.lookups.history_side) }
    }
}

/// How often what is in the lists changed.
#[derive(Clone, Copy, PartialEq)]
struct Seen {
    filter: u64,
    bookmarks: u64,
    history: u64,
}

/// `GuiPropertiesCache.validateGuiProperties`.
fn is_valid(gui: &GuiProperties) -> bool {
    const MOST: i32 = 1_000_000_000;
    let Rect { x, y, w, h } = gui.area;
    [w, h, gui.window[0], gui.window[1]].iter().all(|side| (1..=MOST).contains(side)) && [x, y].iter().all(|at| (-MOST..=MOST).contains(at))
}

/// Both sides.
pub struct Sides {
    /// What is on and off.
    pub toggles: Toggles,
    /// The search box.
    pub search: SearchBox,
    /// Ingredients that are dragged onto a screen.
    pub ghosts: Ghosts,
    panels: [Panel; 4],
    config_button: IconButton,
    bookmark_button: IconButton,
    history_button: IconButton,
    /// What was said about the screen, also when that is wrong.
    told: Option<GuiProperties>,
    /// Where the window is, if there are lists beside it.
    gui: Option<GuiProperties>,
    blocked: Vec<Rect>,
    /// The mouse, while it holds a bookmark: no other goes there.
    mouse: Option<[i32; 2]>,
    look: Option<Look>,
    seen: Option<Seen>,
    /// What was in the search box when it was last looked at.
    words: String,
    drag: Option<BookmarkDrag>,
}

fn icon(name: &str) -> Picture {
    Arc::new(Sprite::new(&format!("jei:icons/{name}"), 16, 16))
}

impl Default for Sides {
    fn default() -> Self {
        let config = Config::default();
        let look = Look::of(&config);
        let button = || IconButton::new(icon("config_button"));
        Self {
            toggles: Toggles::default(),
            search: SearchBox::default(),
            ghosts: Ghosts::default(),
            panels: [look.items, look.items_history, look.bookmarks, look.bookmarks_history].map(Panel::new),
            config_button: button(),
            bookmark_button: button(),
            history_button: button(),
            told: None,
            gui: None,
            blocked: Vec::new(),
            mouse: None,
            look: None,
            seen: None,
            words: String::new(),
            drag: None,
        }
    }
}

impl Sides {
    /// One of the lists.
    pub fn list(&self, list: List) -> &Panel {
        &self.panels[list as usize]
    }
    /// One of the lists.
    pub fn list_mut(&mut self, list: List) -> &mut Panel {
        &mut self.panels[list as usize]
    }
    /// What the screen blocks.
    pub fn blocked(&self) -> &[Rect] {
        &self.blocked
    }

    // What is where.

    /// Looks at the screen, the settings and what is in the lists. Before every frame, and before
    /// every key and click.
    pub fn update(&mut self, cx: &Context, gui: Option<GuiProperties>, mut blocked: Vec<Rect>, filter: &mut Filter, shelf: &Shelf) {
        let config = config::get();
        let mut changed = false;
        blocked.sort_by_key(|area| (area.x, area.y, area.w, area.h));
        blocked.dedup();
        if self.told != gui {
            self.told = gui;
            let before = self.gui;
            self.gui = gui.filter(is_valid);
            if let Some(gui) = gui.filter(|_| self.gui.is_none()) {
                crate::log::error(format_args!("Received invalid gui properties for a screen: {gui:?}"));
            }
            changed |= before.is_some() || self.gui.is_some();
        }
        if self.blocked != blocked {
            self.blocked = blocked;
            changed = true;
        }
        let look = Look::of(&config);
        if self.look.as_ref() != Some(&look) {
            for (panel, settings) in self.panels.iter_mut().zip([look.items, look.items_history, look.bookmarks, look.bookmarks_history]) {
                panel.settings = settings;
            }
            self.look = Some(look);
            changed = true;
        }
        let emptied = self.read_words(filter);
        let found = filter.found(cx);
        let now = Seen { filter: filter.changes(), bookmarks: shelf.bookmarks.changes(), history: shelf.history.changes() };
        if self.seen != Some(now) {
            let before = self.seen.replace(now);
            let differs = |of: fn(&Seen) -> u64| before.as_ref().map(of) != Some(of(&now));
            if differs(|seen| seen.filter) {
                self.list_mut(List::Items).set_elements(found.iter().cloned().map(Element::plain).collect());
            }
            if differs(|seen| seen.bookmarks) {
                self.list_mut(List::Bookmarks).set_elements(shelf.bookmarks.elements());
                if before.is_some() {
                    self.toggles.bookmarks = !shelf.bookmarks.is_empty();
                }
            }
            if differs(|seen| seen.history) {
                for list in [List::ItemsHistory, List::BookmarksHistory] {
                    self.list_mut(list).set_elements(shelf.history.elements());
                }
            }
            changed = true;
        }
        if changed {
            self.arrange(cx);
        }
        if emptied {
            self.list_mut(List::Items).to_start();
        }
        self.look_at_buttons(&config);
    }
    /// The words of the box and those that are searched for become the same. True when there were
    /// some and now there are none.
    fn read_words(&mut self, filter: &mut Filter) -> bool {
        if self.search.text() != self.words {
            filter.set_text(self.search.text());
        } else if filter.text() != self.words {
            let words = filter.text().to_owned();
            self.search.set_text(&words);
        }
        // The box may keep fewer letters than it got.
        let emptied = !self.words.is_empty() && self.search.text().is_empty();
        self.search.text().clone_into(&mut self.words);
        emptied
    }
    /// `onGuiPropertiesChanged` of both sides.
    fn arrange(&mut self, cx: &Context) {
        let Some(gui) = self.gui else {
            self.panels.iter_mut().for_each(Panel::close);
            self.search.set_focused(cx.host, false);
            self.ghosts.stop(cx);
            return;
        };
        let blocked = self.blocked.clone();
        let look = self.look.as_ref().expect("it is read before this");
        let height = |side: HistoryDisplaySide, settings: &Settings| (look.history == Some(side)).then(|| history_height(settings));
        let right = Right::new(gui, look.centered, height(HistoryDisplaySide::Right, &look.items_history));
        let left_history = height(HistoryDisplaySide::Left, &look.bookmarks_history);

        self.list_mut(List::Items).place(right.list, blocked.clone(), None);
        if let Some(area) = right.history {
            let list = self.list_mut(List::ItemsHistory);
            list.set_resize_room(Rect::new(right.display.x, right.display.y, right.display.w, area.bottom() - right.display.y));
            list.place(area, blocked.clone(), None);
        }
        let list = self.list(List::Items);
        let [search, config] = right.search(list.has_room().then(|| list.layout().background));
        self.search.place(search);
        self.config_button.area = config;

        let mouse = self.mouse;
        let display = left_area(gui, &blocked);
        let mut room = display.crop_bottom(BUTTON + INNER);
        if let Some(height) = left_history {
            let whole = display.crop_bottom(BUTTON + MARGIN);
            let area = whole.keep_bottom(height);
            room = end_at(room, area.y - (MARGIN - INNER));
            let list = self.list_mut(List::BookmarksHistory);
            list.set_resize_room(whole);
            list.place(area, blocked.clone(), mouse);
        }
        self.list_mut(List::Bookmarks).place(room, blocked, mouse);
        let inside = display.inset(MARGIN);
        let list = self.list(List::Bookmarks);
        let behind = list.layout().background;
        [self.bookmark_button.area, self.history_button.area] = if inside.w < BUTTONS || inside.h < BUTTON {
            [Rect::default(); 2]
        } else {
            let row = if list.has_room() && behind.w >= BUTTONS { inside.match_x(behind) } else { inside };
            let first = row.keep_bottom(BUTTON).keep_left(BUTTON);
            [first, first.offset(BUTTON + INNER, 0)]
        };
    }
    /// `updateState` of the three buttons.
    fn look_at_buttons(&mut self, config: &Config) {
        self.config_button.icon = Some(icon(if self.toggles.cheat { "config_button_cheat" } else { "config_button" }));
        let on = self.shows_bookmarks(config);
        self.bookmark_button.icon = Some(icon(if on { "bookmark_button_enabled" } else { "bookmark_button_disabled" }));
        self.bookmark_button.forced = on;
        let on = config.lookups.history;
        self.history_button.icon = Some(icon(if on { "history_button_enabled" } else { "history_button_disabled" }));
        self.history_button.forced = on;
    }
    /// `isBookmarkOverlayEnabled`.
    fn shows_bookmarks(&self, config: &Config) -> bool {
        config.ingredient_list.overlays && self.toggles.bookmarks
    }
    /// `isSearchDisplayed`. Without a key for it the lists can't be turned back on, so then they stay.
    pub fn shows_search(&self, host: &dyn ClientHost) -> bool {
        self.gui.is_some() && self.list(List::Items).has_room() && (config::get().ingredient_list.overlays || Key::ToggleOverlay.is_unbound(host))
    }
    /// `isListHiddenWhenNotSearching`.
    fn waits_for_search(&self) -> bool {
        config::get().ingredient_list.hide_when_not_searching && self.search.text().trim().is_empty()
    }
    /// `isListDisplayed`.
    pub fn shows(&self, host: &dyn ClientHost, list: List) -> bool {
        let config = config::get();
        let panel = self.list(list);
        match list {
            List::Items => self.shows_search(host) && !self.waits_for_search() && !panel.elements().is_empty(),
            List::Bookmarks => self.shows_bookmarks(&config) && self.gui.is_some() && panel.has_room() && !panel.elements().is_empty(),
            _ => self.gui.is_some() && config.ingredient_list.overlays && self.has_history(list),
        }
    }
    /// `LookupHistoryOverlay.isListDisplayed`, which doesn't look whether JEI's lists are on.
    fn has_history(&self, list: List) -> bool {
        let lookups = &config::get().lookups;
        lookups.history && (lookups.history_side == HistoryDisplaySide::Right) == (list == List::ItemsHistory) && self.list(list).has_room()
    }
    fn lists_shown(&self, host: &dyn ClientHost, side: Side) -> impl Iterator<Item = List> {
        List::of(side).map(|list| self.shows(host, list).then_some(list)).into_iter().flatten()
    }
    /// Whether a side has a list now.
    pub fn has_lists(&self, host: &dyn ClientHost, side: Side) -> bool {
        self.lists_shown(host, side).next().is_some()
    }
    /// `isMouseOver`.
    pub fn is_over(&self, host: &dyn ClientHost, side: Side, mouse: [f64; 2]) -> bool {
        if self.gui.is_none() {
            return false;
        }
        let button = match side {
            Side::Right => self.config_button.is_over(mouse) || (self.shows_search(host) && self.search.is_over(mouse)),
            Side::Left => self.bookmark_button.is_over(mouse) || self.history_button.is_over(mouse),
        };
        button || self.lists_shown(host, side).any(|list| self.list(list).is_over(mouse))
    }
    /// What the mouse is on: `getIngredientUnderMouse`.
    pub fn element_under(&self, host: &dyn ClientHost, side: Side, mouse: [f64; 2]) -> Option<(List, Rect, Element)> {
        self.lists_shown(host, side).find_map(|list| self.list(list).slot_under(mouse).and_then(|slot| Some((list, slot.area, slot.element.clone()?))))
    }
    /// Where a recipe can be looked at closely: a bookmark, or something on the left that was
    /// looked up. That second list counts too when JEI's lists are off, as in the original.
    pub fn previewable(&self, mouse: [f64; 2]) -> Option<(List, Element)> {
        let at = |list: List| Some((list, self.list(list).slot_under(mouse)?.element.clone()?));
        at(List::Bookmarks).or_else(|| if self.has_history(List::BookmarksHistory) { at(List::BookmarksHistory) } else { None })
    }
    /// `isPresentAndVisible`: whether an element still shows there.
    pub fn still_has(&self, host: &dyn ClientHost, list: List, element: &Element) -> bool {
        let shown = if list.is_history() { self.has_history(list) } else { self.shows(host, list) };
        shown && element.is_visible() && self.list(list).elements().iter().any(|other| other.is(element))
    }
    /// `shouldRenderCompactInventoryEffects` without its setting: whether one of these places is in the
    /// way of the lists on the right.
    pub fn is_beside(&self, host: &dyn ClientHost, areas: &[Rect]) -> bool {
        let mut mine: Vec<Rect> = self.lists_shown(host, Side::Right).map(|list| self.list(list).layout().background).collect();
        if self.shows_search(host) {
            mine.push(self.search.area);
        }
        if self.gui.is_some() && self.config_button.visible {
            mine.push(self.config_button.area);
        }
        areas.iter().any(|area| mine.iter().any(|other| other.intersects(area)))
    }

    /// Everything in sight that is a bookmark or was looked up.
    pub fn kept_in_sight(&self) -> impl Iterator<Item = &Element> {
        [List::ItemsHistory, List::Bookmarks, List::BookmarksHistory].into_iter().filter(|list| self.gui.is_some() && (!list.is_history() || self.has_history(*list))).flat_map(|list| self.list(list).visible())
    }

    // Drawing.

    /// What is behind both sides.
    pub fn draw_background(&self, cx: &Context, draw: &mut dyn DrawContext) {
        if self.shows_search(cx.host) {
            self.search.draw_background(draw);
        }
        for side in [Side::Right, Side::Left] {
            for list in self.lists_shown(cx.host, side) {
                self.list(list).draw_background(draw, if side == Side::Right { "ingredient" } else { "bookmark" });
            }
        }
    }
    /// `drawOnForeground`: where a dragged ingredient can go.
    pub fn draw_places(&mut self, cx: &Context, draw: &mut dyn DrawContext, screen: &Screen, mouse: [f64; 2]) {
        let hovered = [Side::Right, Side::Left].into_iter().find_map(|side| self.element_under(cx.host, side, mouse));
        self.ghosts.draw_places(cx, draw, screen, mouse, hovered.as_ref().map(|found| &found.2.ingredient), self.toggles.cheat);
    }
    /// `drawForeground` of both sides. `hidden` says what the player hid, while that is chosen.
    pub fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], hand: &Hand, hidden: Option<&dyn Fn(&Element) -> [bool; 2]>) {
        let host = cx.host;
        self.draw_list(cx, draw, mouse, hand, List::Items, hidden);
        if self.shows_search(host) {
            let nothing = self.list(List::Items).elements().is_empty();
            self.search.draw(cx, draw, mouse, nothing);
        }
        if self.gui.is_some() {
            self.config_button.draw(cx, draw, mouse);
        }
        self.draw_list(cx, draw, mouse, hand, List::ItemsHistory, None);

        if self.shows(host, List::Bookmarks) {
            self.move_bookmark(cx, mouse);
            self.draw_page_edges(draw, mouse);
        }
        self.draw_list(cx, draw, mouse, hand, List::Bookmarks, None);
        self.draw_list(cx, draw, mouse, hand, List::BookmarksHistory, None);
        if self.gui.is_some() {
            self.bookmark_button.draw(cx, draw, mouse);
            self.history_button.draw(cx, draw, mouse);
        }
    }
    fn draw_list(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], hand: &Hand, list: List, hidden: Option<&dyn Fn(&Element) -> [bool; 2]>) {
        if !self.shows(cx.host, list) {
            return;
        }
        let panel = self.list(list);
        panel.draw(cx, draw, mouse, self.deletes(cx, list, mouse, hand), hidden);
        if list.is_history() && !panel.settings.has_background() {
            let behind = panel.layout().background;
            draw_line(draw, Rect::new(behind.x, behind.y - 3, behind.w, 1), &self.blocked);
        }
    }
    /// The words at the mouse. `preview`: a recipe is looked at closely, so the bookmarks say nothing.
    pub fn draw_tooltips(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], hand: &Hand, tips: &mut Tips, preview: bool) {
        let host = cx.host;
        let at = mouse.map(|at| at.floor() as i32);
        let shown = List::ALL.map(|list| self.shows(host, list));
        self.ghosts.draw_items(cx, draw, mouse, |list| shown[list as usize]);
        self.list_tooltip(cx, draw, mouse, hand, tips, List::Items);
        if self.gui.is_some() && self.config_button.is_over(mouse) {
            self.config_tooltip(host).show(cx, at);
        }
        self.list_tooltip(cx, draw, mouse, hand, tips, List::ItemsHistory);

        if let Some(drag) = self.drag.as_ref().filter(|drag| drag.is_moving()) {
            cx.jei.ingredients().draw(host, draw, &drag.bookmark.ingredient, (at[0] - 8) as f32, (at[1] - 8) as f32, RenderContext::Ingredient);
            return;
        }
        if !preview {
            self.list_tooltip(cx, draw, mouse, hand, tips, List::Bookmarks);
        }
        self.list_tooltip(cx, draw, mouse, hand, tips, List::BookmarksHistory);
        if self.gui.is_some() {
            if self.bookmark_button.is_over(mouse) {
                self.bookmark_tooltip(host).show(cx, at);
            }
            if self.history_button.is_over(mouse) {
                history_tooltip().show(cx, at);
            }
        }
    }
    fn list_tooltip(&self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2], hand: &Hand, tips: &mut Tips, list: List) {
        let panel = self.list(list);
        if !self.shows(cx.host, list) || panel.is_resizing(mouse) {
            return;
        }
        let at = mouse.map(|at| at.floor() as i32);
        if let Some(slot) = panel.focused() {
            if let Some(element) = &slot.element {
                let area = slot.area;
                tips.of(cx, element, list == List::Items).show_at(cx, draw, [area.x, area.y], |screen, _, size| beside_slot(screen, area, size));
            }
        } else if panel.is_over_grid(mouse) {
            if self.deletes(cx, list, mouse, hand) {
                let mut tooltip = TooltipBuilder::new();
                tooltip.add(Text::translate("jei.tooltip.delete.item", vec![]));
                tooltip.show(cx, at);
            } else if let Some(element) = panel.slot_under(mouse).and_then(|slot| slot.element.as_ref()) {
                tips.of(cx, element, list == List::Items).show(cx, at);
            }
        }
    }
    /// `ConfigButtonController.getTooltips`.
    fn config_tooltip(&self, host: &dyn ClientHost) -> TooltipBuilder {
        let config = config::get();
        let list = &config.ingredient_list;
        let mut tooltip = TooltipBuilder::new();
        let words = |key: &str| Text::translate(key, vec![]);
        let gold = |key: &str| colored(words(key), "gold");
        tooltip.add(words("jei.tooltip.config"));
        if list.overlays {
            // Only with MezzConfigGui, which the pack doesn't have, it says something else.
            tooltip.add(colored(words("jei.tooltip.config.open.full"), "gray"));
        }
        if !list.overlays {
            tooltip.add(gold("jei.tooltip.ingredient.list.disabled"));
            tooltip.add_key_usage("jei.tooltip.ingredient.list.disabled.how.to.fix", Key::ToggleOverlay.name(host));
        } else if !self.shows_search(host) {
            tooltip.add(gold("jei.tooltip.not.enough.space"));
        } else if self.waits_for_search() {
            tooltip.add(gold("jei.tooltip.ingredient.list.hidden.when.not.searching"));
        }
        let key = Key::ToggleHideIngredientsWhenNotSearching;
        if list.overlays && list.hide_when_not_searching && !key.is_unbound(host) {
            tooltip.add_key_usage("jei.tooltip.ingredient.list.show.always.hotkey", key.name(host));
        }
        if self.toggles.cheat {
            tooltip.add(colored(words("jei.tooltip.cheat.mode.button.enabled"), "red"));
            if !Key::ToggleCheatMode.is_unbound(host) {
                tooltip.add_key_usage("jei.tooltip.cheat.mode.how.to.disable.hotkey", Key::ToggleCheatMode.name(host));
            } else if !Key::ToggleCheatModeConfigButton.is_unbound(host) {
                tooltip.add_key_usage("jei.tooltip.cheat.mode.how.to.disable.hover.config.button.hotkey", Key::ToggleCheatModeConfigButton.name(host));
            }
        }
        tooltip
    }
    /// `BookmarkButtonController.getTooltips`.
    fn bookmark_tooltip(&self, host: &dyn ClientHost) -> TooltipBuilder {
        let mut tooltip = TooltipBuilder::new();
        let words = |key: &str| Text::translate(key, vec![]);
        tooltip.add(words(if self.shows_bookmarks(&config::get()) { "jei.tooltip.bookmarks.disable" } else { "jei.tooltip.bookmarks.enable" }));
        if Key::Bookmark.is_unbound(host) {
            tooltip.add(colored(words("jei.tooltip.bookmarks.usage.nokey"), "red"));
        } else if !self.list(List::Bookmarks).has_room() {
            tooltip.add(colored(words("jei.tooltip.bookmarks.not.enough.space"), "gold"));
        } else {
            tooltip.add_key_usage("jei.tooltip.bookmarks.usage.key", Key::Bookmark.name(host));
        }
        tooltip
    }

    // The mouse.

    /// `shouldDeleteItemOnClick`: a click on this list throws away what the player holds.
    fn deletes(&self, cx: &Context, list: List, mouse: [f64; 2], hand: &Hand) -> bool {
        let Some(carried) = hand.carried.as_ref().filter(|_| self.toggles.cheat && hand.server) else { return false };
        if config::get().cheating.give_mode != GiveMode::MousePickup {
            return true;
        }
        // On the same item as the one that is held a click gives one more.
        let slot = self.list(list).slots().iter().find(|slot| !slot.blocked && slot.element.is_some() && slot.area.contains(mouse[0], mouse[1]));
        let stack = slot.filter(|_| self.list(list).is_over_grid(mouse)).and_then(|slot| slot.element.as_ref()).and_then(|element| cheat_stack(cx, &element.ingredient));
        slot.is_none() || !stack.is_some_and(|stack| carried.is_stackable_with(&stack))
    }
    /// Something is pressed on a side. None when it isn't for its own parts.
    pub fn press(&mut self, cx: &Context, side: Side, input: &Input, hand: &Hand) -> Option<Hold> {
        let shown: Vec<List> = self.lists_shown(cx.host, side).collect();
        for list in shown.iter().rev() {
            if let Some(part) = self.list_mut(*list).press_edge(input) {
                return Some(Hold::Part(*list, part));
            }
        }
        let main = shown.iter().copied().find(|list| !list.is_history());
        if let Some(list) = main.filter(|list| input.is_left() && self.list(*list).is_over_grid(input.mouse) && self.deletes(cx, *list, input.mouse, hand)) {
            return hand.carried.clone().map(|carried| Hold::Delete(list, carried));
        }
        let button = side == Side::Right && self.gui.is_some() && self.config_button.press(input, input.is(cx.host, Key::ToggleCheatModeConfigButton));
        if button {
            return Some(Hold::Config);
        }
        if let Some((list, part)) = main.and_then(|list| Some((list, self.list_mut(list).press(input)?))) {
            return Some(Hold::Part(list, part));
        }
        if side == Side::Left {
            if self.bookmark_button.press(input, false) {
                return Some(Hold::Bookmarks);
            }
            if self.history_button.press(input, false) {
                return Some(Hold::History);
            }
        }
        shown.iter().copied().find(|list| list.is_history()).and_then(|list| Some(Hold::Part(list, self.list_mut(list).press(input)?)))
    }
    /// The mouse moves while it holds a part.
    pub fn drag(&mut self, hold: &Hold, mouse: [f64; 2]) {
        let Hold::Part(list, part) = hold else { return };
        let Some([columns, rows]) = self.list_mut(*list).drag(*part, mouse) else { return };
        config::change(|config| match list {
            List::Items => [config.ingredient_list.max_columns, config.ingredient_list.max_rows] = [columns, rows],
            List::Bookmarks => [config.bookmark_list.max_columns, config.bookmark_list.max_rows] = [columns, rows],
            _ => [config.lookups.history_columns, config.lookups.history_rows] = [columns, rows],
        });
    }
    /// A part is let go.
    pub fn release(&mut self, cx: &Context, hold: Hold, input: &Input, hand: &Hand) -> Option<Wish> {
        match hold {
            Hold::Part(list, part) => self.list_mut(list).release(cx, part, input),
            Hold::Config => {
                if self.config_button.release(cx, input) && config::get().ingredient_list.overlays {
                    if input.is(cx.host, Key::ToggleCheatModeConfigButton) {
                        return Some(Wish::Cheat);
                    }
                    if !input.is(cx.host, Key::ToggleHideIngredientsWhenNotSearching) {
                        return Some(Wish::Settings);
                    }
                    self.toggle_waiting();
                }
            }
            Hold::Bookmarks => {
                let bookmarks = self.list(List::Bookmarks);
                let works = !bookmarks.elements().is_empty() && bookmarks.has_room();
                if self.bookmark_button.release(cx, input) && works {
                    self.toggles.bookmarks = !self.toggles.bookmarks;
                }
            }
            Hold::History => {
                if self.history_button.release(cx, input) {
                    config::change(|config| config.lookups.history = !config.lookups.history);
                }
            }
            Hold::Delete(list, held) => {
                let on = self.list(list).is_over_grid(input.mouse) && hand.carried.as_ref() == Some(&held) && self.deletes(cx, list, input.mouse, hand);
                return on.then_some(Wish::Delete(held));
            }
        }
        None
    }
    /// What was held doesn't count.
    pub fn cancel(&mut self, hold: &Hold) {
        match hold {
            Hold::Part(list, part) => self.list_mut(*list).cancel(*part),
            Hold::Config => self.config_button.cancel(),
            Hold::Bookmarks => self.bookmark_button.cancel(),
            Hold::History => self.history_button.cancel(),
            Hold::Delete(..) => {}
        }
    }
    /// Whether the mouse is on the button for the settings.
    pub fn is_over_config(&self, mouse: [f64; 2]) -> bool {
        self.gui.is_some() && self.config_button.is_over(mouse)
    }
    /// `toggleHideIngredientsWhenNotSearching`.
    pub fn toggle_waiting(&self) {
        config::change(|config| config.ingredient_list.hide_when_not_searching = !config.ingredient_list.hide_when_not_searching);
    }
    /// The wheel turned over a side.
    pub fn scroll(&mut self, host: &dyn ClientHost, side: Side, mouse: [f64; 2], turn: f64) {
        let rate = config::get().input.smooth_scroll_rate;
        let shown: Vec<List> = self.lists_shown(host, side).collect();
        for list in shown {
            if self.list_mut(list).wheel(mouse, turn, rate) {
                return;
            }
        }
    }
    /// "Next Page" and "Previous Page": the first list of a side that has more.
    pub fn turn(&mut self, host: &dyn ClientHost, side: Side, forward: bool) -> bool {
        let Some(list) = self.lists_shown(host, side).next() else { return false };
        let list = self.list_mut(list);
        if forward { list.next_page() } else { list.previous_page() };
        true
    }

    // Dragging what is on the lists.

    /// Takes up what the mouse is on: an ingredient for a screen, or a bookmark for another place.
    pub fn begin_drag(&mut self, cx: &Context, screen: &Screen, side: Side, mouse: [f64; 2], hand: &Hand) -> bool {
        if hand.carried.is_some() {
            return false;
        }
        for list in List::of(side) {
            let slot = if self.shows(cx.host, list) { self.list(list).slot_under(mouse) } else { None };
            let Some((area, ingredient)) = slot.and_then(|slot| Some((slot.area, slot.element.as_ref()?.ingredient.clone()))) else { continue };
            if self.ghosts.take(cx, screen, list, &ingredient, Start::new(cx, mouse, area)) {
                return true;
            }
        }
        if side == Side::Right {
            return false;
        }
        if !config::get().bookmark_list.drag {
            self.stop_bookmark(cx);
            return false;
        }
        // As in JEI, something of the history can be taken too. It only goes somewhere when the same
        // ingredient is bookmarked.
        let Some((_, area, element)) = self.element_under(cx.host, side, mouse) else { return false };
        let Some(bookmark) = element.bookmark().cloned().filter(|_| self.shows(cx.host, List::Bookmarks)) else { return false };
        let now = cx.host.millis();
        self.drag = Some(BookmarkDrag { bookmark, start: Start::new(cx, mouse, area), scrolling: Scrolling::new(now), flip: Flip::default() });
        true
    }
    /// What is dragged is let go.
    pub fn drop(&mut self, cx: &Context, mouse: [f64; 2], shelf: &mut Shelf) {
        let width = self.gui.map_or(0, |gui| gui.window[0]);
        self.ghosts.drop(cx, width, mouse);
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.is_moving()) else {
            self.drag = None;
            return;
        };
        let bookmark = drag.bookmark.clone();
        let element = Element::bookmarked(bookmark.clone());
        let to = self.bookmark_places(&element).into_iter().find(|(area, _)| area.contains(mouse[0], mouse[1]));
        if let Some((_, to)) = to {
            shelf.bookmarks.move_to(&bookmark, to);
            let list = self.list_mut(List::Bookmarks);
            list.set_elements(shelf.bookmarks.elements());
            list.set_anchor(&element);
        }
        self.stop_bookmark(cx);
    }
    /// Something came in between.
    pub fn cancel_drag(&mut self, cx: &Context) {
        self.ghosts.stop(cx);
        self.stop_bookmark(cx);
    }
    fn stop_bookmark(&mut self, cx: &Context) {
        if let Some(drag) = self.drag.take() {
            self.list_mut(List::Bookmarks).force_arrows(false, false);
            drag.bookmark.set_visible(true);
            self.mouse = None;
            self.arrange(cx);
        }
    }
    /// `createBookmarkDragTargets`.
    fn bookmark_places(&self, dragged: &Element) -> Vec<(Rect, usize)> {
        let list = self.list(List::Bookmarks);
        let elements = list.elements();
        let mut all = drag::targets(list.slots(), elements, dragged);
        let page = list.page_elements();
        let place = |element: Option<&Element>| element.and_then(|element| elements.iter().position(|other| other.is(element)));
        let (Some(first), Some(last)) = (place(page.first()), place(page.last())) else { return all };
        let count = elements.len();
        if self.turns() {
            let [next, back] = list.arrows();
            all.push((next, (last + 1) % count));
            all.push((back, (first + count - 1) % count));
        }
        all.push((list.layout().slot_background, last));
        all
    }
    /// `canFlipPage`.
    fn turns(&self) -> bool {
        let list = self.list(List::Bookmarks);
        !list.settings.scrolls() && list.pages() > 1
    }
    /// The edges that turn the page while a bookmark is dragged: forward and back.
    fn page_edges(&self) -> [Rect; 2] {
        let area = self.list(List::Bookmarks).layout().slot_background;
        [area.keep_right(SLOT / 2), area.keep_left(SLOT / 2)]
    }
    /// `getHoveredPageEdge`. True is forward.
    fn edge_under(&self, [x, y]: [f64; 2]) -> Option<bool> {
        let [next, back] = self.page_edges();
        if !self.turns() {
            None
        } else if next.contains(x, y) {
            Some(true)
        } else {
            back.contains(x, y).then_some(false)
        }
    }
    /// `BookmarkDrag.update`.
    fn move_bookmark(&mut self, cx: &Context, mouse: [f64; 2]) {
        let mouse = mouse.map(f64::floor);
        let Some(drag) = &self.drag else { return };
        if !drag.is_moving() && !drag.start.is_dragged(cx, mouse) {
            return;
        }
        drag.bookmark.set_visible(false);
        let at = Some(mouse.map(|at| at as i32));
        if self.mouse != at {
            self.mouse = at;
            self.arrange(cx);
        }
        let now = cx.host.millis();
        let list = self.list(List::Bookmarks);
        let (area, scrolls, smooth) = (list.layout().slot_background, list.settings.scrolls(), list.settings.smooth);
        let over = self.edge_under(mouse);
        let Some(drag) = &mut self.drag else { return };
        let pixels = drag.scrolling.update(now, area, scrolls, smooth, mouse);
        let flip = drag.flip.update(now, over);
        let list = self.list_mut(List::Bookmarks);
        if pixels != 0.0 {
            list.scroll_pixels(pixels);
        }
        match flip {
            Some(true) => _ = list.next_page(),
            Some(false) => _ = list.previous_page(),
            None => {}
        }
        list.force_arrows(over == Some(true), over == Some(false));
    }
    /// `drawPageFlipEdgeHighlights`.
    fn draw_page_edges(&self, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        if !self.drag.as_ref().is_some_and(BookmarkDrag::is_moving) || !self.turns() {
            return;
        }
        let over = self.edge_under(mouse);
        for (area, forward) in self.page_edges().into_iter().zip([true, false]) {
            draw.fill(area.f32(), colors::get(if over == Some(forward) { GuiColor::PageFlipHighlight } else { GuiColor::PageFlipHint }));
        }
    }
}

/// What cheat mode gives for an ingredient.
pub fn cheat_stack(cx: &Context, ingredient: &TypedIngredient) -> Option<ItemStack> {
    let helper = cx.jei.ingredients().helper(&ingredient.ty())?;
    crate::log::guard(|| "An ingredient's cheat item can't be made".into(), || helper.cheat_stack(cx.host, ingredient)).flatten()
}

/// `LookupHistoryButtonController.getTooltips`.
fn history_tooltip() -> TooltipBuilder {
    let mut tooltip = TooltipBuilder::new();
    tooltip.add(Text::translate(if config::get().lookups.history { "jei.tooltip.lookupHistory.disable" } else { "jei.tooltip.lookupHistory.enable" }, vec![]));
    tooltip.add(colored_italic(Text::translate("jei.tooltip.lookupHistory.usage", vec![]), "gray"));
    tooltip
}

/// `BelowOrAboveWidgetTooltipPositioner`: under what the keyboard is on, or above it.
fn beside_slot(screen: [i32; 2], slot: Rect, size: [i32; 2]) -> [i32; 2] {
    let (mut x, mut y) = (slot.x + 3, slot.bottom() + 4);
    if y + size[1] + 3 > screen[1] {
        y = slot.y - size[1] - 4;
    }
    if x + size[0] > screen[0] {
        x = (slot.right() - size[0] - 3).max(4);
    }
    [x, y]
}

/// `calculateLineSegments`: from where to where a line shows between what is in its way.
fn segments(line: Rect, blocked: &[Rect]) -> Vec<(i32, i32)> {
    if line.is_empty() {
        return Vec::new();
    }
    let mut cuts: Vec<_> = blocked.iter().filter(|area| line.intersects(area)).map(|area| (line.x.max(area.x), line.right().min(area.right()))).filter(|cut| cut.0 < cut.1).collect();
    cuts.sort_by_key(|cut| cut.0);
    let mut all = Vec::new();
    let mut from = line.x;
    for (start, end) in cuts {
        if start > from {
            all.push((from, start));
        }
        from = from.max(end);
    }
    if from < line.right() {
        all.push((from, line.right()));
    }
    all
}

/// The dashes above what was looked up.
fn draw_line(draw: &mut dyn DrawContext, line: Rect, blocked: &[Rect]) {
    const DASH: i32 = 8;
    const ROOM: i32 = 6;
    let color = colors::get(GuiColor::HistoryLine);
    for (from, to) in segments(line, blocked) {
        let width = to - from;
        let mut dash = |x1: i32, x2: i32| draw.fill([x1 as f32, line.y as f32, (x2 - x1) as f32, line.h as f32], color);
        if width < 2 * DASH + ROOM {
            dash(from, (from + DASH).min(to));
            continue;
        }
        let count = width / (DASH + ROOM) + 1;
        let apart = (width - DASH) as f32 / (count - 1) as f32;
        for i in 0..count {
            let x = from as f32 + i as f32 * apart;
            let edge = |x: f32| x.clamp(from as f32, to as f32) as i32;
            dash(edge(x), edge(x + DASH as f32));
        }
    }
}

#[cfg(test)]
mod tests;
