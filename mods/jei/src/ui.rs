//! Everything JEI has on the screen, tied together: `GuiEventHandler`, `JeiGuiStarter` and
//! `GuiKeyboardFocus`. What a key or a click does is in `ui/press.rs`.
//!
//! In Java the window with recipes is a screen of its own. Here it lies over the screen that is open,
//! which isn't drawn and gets no keys and clicks meanwhile: Horizon can't put a mod's screen over the
//! player's own inventory. Only when no screen is open JEI opens one of its own.
mod press;

use crate::api::*;
use crate::list::sides::Side;
use crate::overlay::{Ask, Seen};
use crate::config::{self, GiveMode, file::Shared};
use crate::gui::colors::{self, GuiColor};
use crate::gui::tooltip::quietly;
use crate::input::{self, Key, MOD};
use crate::jei::{Action, PauseKey};
use crate::list::element::Element;
use crate::list::filter::Filter;
use crate::list::keep::{HideList, Shelf};
use crate::list::preview::{Pinned, Previews, Tips};
use crate::list::sides::{Hand, List, Sides, Toggles};
use crate::load::Started;
use crate::net;
use crate::window::{Around, RecipesWindow};
use mod_api::{ClientHost, DrawContext, ItemStack, ScreenView, Text};
use press::Capture;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

/// Something that changes the game. It is done at the next tick: a screen's hooks may only look.
#[derive(Clone, Debug)]
pub enum Deed {
    /// Says something in the chat, only to this player.
    Say(Text),
    /// Opens the chat with this typed in.
    Chat(String),
    /// Opens a screen for JEI's window: none was open.
    OpenWindow,
    /// Closes that one.
    CloseWindow,
    /// Closes whatever is open.
    CloseScreen,
    /// Opens the settings.
    Settings,
    /// Without JEI on the server: puts so many in the inventory, as creative mode may.
    Give(ItemStack),
    /// In creative mode's inventory: puts it on the mouse.
    PickUp(ItemStack),
    /// In creative mode's inventory: throws away what is on the mouse.
    DropCarried,
}

/// JEI's part of the screen, while a world is open.
pub struct Ui {
    /// JEI and its plugins.
    pub started: Started,
    /// The search.
    pub filter: Filter,
    /// The lists on both sides.
    pub sides: Sides,
    /// What the player kept.
    pub shelf: Shelf,
    /// The window with recipes.
    pub window: RecipesWindow,
    hidden: HideList,
    previews: Previews,
    pinned: Option<Pinned>,
    /// The screen that is open below JEI's window.
    below: Option<Screen>,
    menu: Option<Menu>,
    kind: Option<MenuKind>,
    hand: Hand,
    size: [i32; 2],
    /// Whether JEI has lists on this screen.
    listed: bool,
    held: BTreeMap<i32, Capture>,
    /// Goes up when another screen opens, JEI's window among them.
    screens: u32,
    /// What the keyboard was on in the list when the window opened.
    selected: Option<Element>,
    /// Letters of this key aren't for the screen.
    swallowed: Option<String>,
    /// Whether the screen for JEI's window was asked for.
    own_screen: bool,
    changes: Arc<Mutex<Vec<IngredientChange>>>,
    deeds: Vec<Deed>,
}

macro_rules! around {
    ($ui:ident, $cx:expr) => {
        Around { cx: $cx, screen: $ui.size, menu: $ui.menu.as_ref(), kind: $ui.kind.as_ref(), buttons: &$ui.started.buttons, shelf: &mut $ui.shelf }
    };
}
use around;

/// Runs something with JEI and the game at hand.
macro_rules! context {
    ($ui:ident, $host:expr, $cx:ident) => {
        let jei = $ui.started.jei.clone();
        let $cx = &Context { host: $host, jei: &jei };
    };
}
use context;

impl Ui {
    /// The screens for JEI, once it is started. `toggles` are those of before, when it starts again.
    pub fn new(host: &dyn ClientHost, started: Started, filter: Filter, shelf: Shelf, hidden: HideList, toggles: Option<Toggles>) -> Self {
        let changes = Arc::<Mutex<Vec<IngredientChange>>>::default();
        let heard = changes.clone();
        started.jei.ingredients().listen(Arc::new(move |_, change| heard.lock().unwrap_or_else(PoisonError::into_inner).push(change.clone())));
        started.jei.overlay_for_ui().set_hidden(hidden.clone());
        let list = hidden.clone();
        started.jei.ingredients().visibility.ask_player(Arc::new(move |_, _, uid, group| list.has(uid, group)));
        let mut sides = Sides::default();
        if let Some(toggles) = toggles {
            sides.toggles = toggles;
        }
        let mut ui = Self {
            started,
            filter,
            sides,
            shelf,
            window: RecipesWindow::default(),
            hidden,
            previews: Previews::default(),
            pinned: None,
            below: None,
            menu: None,
            kind: Some(MenuKind::Inventory),
            hand: Hand::default(),
            size: [0; 2],
            listed: false,
            held: BTreeMap::new(),
            screens: 0,
            selected: None,
            swallowed: None,
            own_screen: false,
            changes,
            deeds: Vec::new(),
        };
        context!(ui, host, cx);
        ui.filter.update_hidden(cx);
        ui
    }
    /// Everything that is to be done since the last time.
    pub fn take_deeds(&mut self) -> Vec<Deed> {
        std::mem::take(&mut self.deeds)
    }
    /// Does something at the next tick.
    pub fn wish(&mut self, deed: Deed) {
        self.deeds.push(deed);
    }

    // What is open.

    /// Another screen opened, or the one there was closed: `onGuiChanged`. `ours`: it is the one JEI
    /// asked for.
    pub fn screen_changed(&mut self, host: &dyn ClientHost, ours: bool) {
        context!(self, host, cx);
        if !ours {
            self.own_screen = false;
            if self.window.is_open() {
                self.window.close();
                self.selected = None;
            }
        }
        self.below = None;
        self.reset(cx);
    }
    /// `screenChanged`: what is held doesn't count any more.
    fn reset(&mut self, cx: &Context) {
        self.screens += 1;
        self.swallowed = None;
        for (_, capture) in std::mem::take(&mut self.held) {
            self.cancel(cx, capture);
        }
        self.pinned = None;
        self.sides.search.set_focused(cx.host, false);
        self.sides.list_mut(List::Items).set_focused(false);
    }
    /// Looks at the screen: what is open, what is in it and where JEI may be.
    fn look(&mut self, cx: &Context, view: &ScreenView) {
        let screen = Screen::read(cx.host, view);
        self.look_at(cx, screen);
    }
    fn look_at(&mut self, cx: &Context, screen: Screen) {
        self.size = screen.window;
        self.hand = Hand { carried: screen.handle.and_then(|menu| menu.carried(cx.host)).flatten(), server: net::jei_on_server(cx.host) };
        self.below = Some(screen);
        self.look_at_keys(cx);
        self.arrange(cx);
    }
    fn look_at_keys(&self, cx: &Context) {
        let key = Key::PauseRecipeCycling;
        cx.jei.set_pause_key(PauseKey { name: (!key.is_unbound(cx.host)).then(|| key.name(cx.host)), down: key.is_down(cx.host) });
    }
    /// The screen as the handlers of mods see it: JEI's own window, when that is open.
    fn shown(&self) -> Screen {
        match &self.below {
            Some(screen) if !self.window.is_open() => screen.clone(),
            _ => Screen { id: "jei".into(), area: self.window.whole_area(), window: self.size, ..Screen::default() },
        }
    }
    /// Where the screen lies that the lists stay beside.
    fn properties(&self, cx: &Context, screen: &Screen) -> Option<GuiProperties> {
        if self.window.is_open() {
            return Some(GuiProperties { area: self.window.whole_area(), window: self.size });
        }
        cx.jei.screens().properties(cx, screen)
    }
    /// `updateOverlayProperties`.
    fn arrange(&mut self, cx: &Context) {
        for change in std::mem::take(&mut *self.changes.lock().unwrap_or_else(PoisonError::into_inner)) {
            self.filter.change(cx, &change);
        }
        let screen = self.shown();
        let gui = self.properties(cx, &screen);
        self.listed = gui.is_some();
        let blocked = cx.jei.screens().exclusion_areas(cx, &screen);
        self.sides.update(cx, gui, blocked, &mut self.filter, &self.shelf);
    }
    /// Reads the slots of the open window.
    fn read_menu(&mut self, cx: &Context) {
        let creative = self.below.as_ref().is_some_and(|screen| screen.id == "creative");
        self.menu = self.below.as_ref().filter(|_| !creative).and_then(|screen| screen.handle).and_then(|menu| Menu::read(cx.host, menu));
        // Creative mode's inventory is a window without a name.
        self.kind = if creative { None } else { Some(self.menu.as_ref().map_or(MenuKind::Inventory, |menu| menu.kind.clone())) };
    }

    // JEI's window.

    /// Whether the screen below isn't to be drawn, and gets nothing.
    pub fn covers(&self) -> bool {
        self.window.is_open()
    }
    /// Shows something in the window, which may open it.
    fn open(&mut self, cx: &Context, show: impl FnOnce(&mut RecipesWindow, &mut Around) -> bool) {
        if !self.started.features.is_gui_enabled() {
            return;
        }
        let before = self.window.is_open();
        let selected = self.sides.list(List::Items).focused().and_then(|slot| slot.element.clone());
        if self.size == [0; 2] {
            let scale = cx.host.gui_scale().unwrap_or(1).max(1);
            self.size = cx.host.window_size().unwrap_or_default().map(|side| side.div_ceil(scale) as i32);
        }
        self.read_menu(cx);
        show(&mut self.window, &mut around!(self, cx));
        if self.window.is_open() {
            // In Java this opens the screen again, also when it was open.
            self.reset(cx);
            if !before {
                self.selected = selected;
                if self.below.is_none() {
                    self.own_screen = true;
                    self.wish(Deed::OpenWindow);
                }
            }
            self.arrange(cx);
        }
    }
    /// The window closed: back to the screen below.
    fn closed(&mut self, cx: &Context) {
        self.reset(cx);
        self.arrange(cx);
        if std::mem::take(&mut self.own_screen) {
            self.wish(Deed::CloseWindow);
        }
        if let Some(selected) = self.selected.take()
            && self.sides.shows(cx.host, List::Items)
        {
            self.sides.list_mut(List::Items).select(&selected);
        }
    }
    /// `openedBySomething`: whatever mods and JEI's own parts asked to be shown.
    fn act(&mut self, cx: &Context) {
        for action in cx.jei.take_actions() {
            self.open(cx, |window, around| match &action {
                Action::Show(focuses) => window.show(around, focuses),
                Action::ShowPages(pages) => window.show_pages(around, pages),
                Action::ShowRecipes(page, recipes, focuses) => window.show_recipes(around, page, recipes.clone(), focuses),
            });
        }
    }
    /// What other mods asked of the lists.
    fn act_on_lists(&mut self, cx: &Context) {
        for ask in cx.jei.overlay_for_ui().take_asks() {
            match ask {
                Ask::Search(text) => self.sides.search.set_text(&text),
                Ask::Add(bookmark) => {
                    self.shelf.bookmarks.add(bookmark);
                }
                Ask::Remove(bookmark) => {
                    self.shelf.bookmarks.remove(&bookmark);
                }
                Ask::HidingChanged => self.hiding_changed(cx),
            }
        }
    }
    /// Tells other mods what there is, once one of them asked. `mouse`: where it is, on a screen.
    fn tell(&mut self, cx: &Context, mouse: Option<[f64; 2]>) {
        let overlay = cx.jei.overlay_for_ui();
        if !overlay.is_wanted() {
            return;
        }
        let found = self.filter.found(cx);
        overlay.set_lists(self.sides.search.text(), found, self.shelf.bookmarks.all());
        let Some(mouse) = mouse else { return overlay.set_seen(Seen::default()) };
        let under = |side| self.sides.element_under(cx.host, side, mouse).map(|(_, _, element)| element.ingredient);
        let shown = self.sides.shows(cx.host, List::Items);
        let mut seen = Seen { shown, focused: self.search_focused(cx.host), under_list: under(Side::Right), under_bookmarks: under(Side::Left), ..Seen::default() };
        if shown {
            seen.visible = self.sides.list(List::Items).visible().map(|element| element.ingredient.clone()).collect();
        }
        seen.under_recipes = self.window.element_under(cx, mouse).map(|(_, element)| element.ingredient);
        overlay.set_seen(seen);
    }

    /// Someone's link in the chat: how the ingredient is made.
    pub fn show_link(&mut self, host: &dyn ClientHost, link: &crate::chat::Link) {
        context!(self, host, cx);
        if let Some(ingredient) = link.find(cx) {
            cx.jei.show(Focus::new(Role::Output, ingredient));
        }
    }

    // The keyboard's place: the search box or the list.

    fn search_focused(&self, host: &dyn ClientHost) -> bool {
        self.sides.shows_search(host) && self.sides.search.is_focused()
    }
    fn list_focused(&self, host: &dyn ClientHost) -> bool {
        self.sides.shows(host, List::Items) && self.sides.list(List::Items).focused().is_some()
    }
    fn focus_search(&mut self, host: &dyn ClientHost) {
        if self.sides.shows_search(host) {
            self.sides.list_mut(List::Items).set_focused(false);
            self.sides.search.set_focused(host, true);
        }
    }
    fn focus_list(&mut self, host: &dyn ClientHost) {
        if !self.sides.list(List::Items).elements().is_empty() && self.sides.shows(host, List::Items) {
            self.sides.search.set_focused(host, false);
            self.sides.list_mut(List::Items).set_focused(true);
        }
    }
    /// Whether the player types in JEI's search box: then nobody else gets the letters.
    pub fn is_typing(&self, host: &dyn ClientHost) -> bool {
        self.search_focused(host)
    }

    // Cheat mode and edit mode.

    /// `CheatModeUtil.toggleCheatMode`.
    fn toggle_cheat(&mut self, host: &dyn ClientHost) {
        self.sides.toggles.cheat = !self.sides.toggles.cheat;
        if self.sides.toggles.cheat {
            net::ask_permission(host);
        }
    }
    /// The server doesn't let the player cheat.
    pub fn forbid_cheats(&mut self) {
        self.sides.toggles.cheat = false;
    }
    /// `toggleEditModeEnabled`.
    fn toggle_edit(&mut self, cx: &Context) {
        cx.jei.set_edit_mode(!cx.jei.edit_mode());
        self.hiding_changed(cx);
    }
    fn hiding_changed(&mut self, cx: &Context) {
        cx.jei.recipes().forget_visible();
        self.filter.update_hidden(cx);
    }
    /// `CommandUtil.giveStack`.
    fn give(&mut self, cx: &Context, stack: &ItemStack, max: bool, mode: GiveMode) {
        let mut stack = stack.clone();
        let count = if max { crate::vanilla::stacks::max_stack(cx.host, &stack) } else { 1 };
        if stack.set_count(count).is_err() {
            return;
        }
        let creative = self.below.as_ref().is_some_and(|screen| screen.id == "creative") && !self.window.is_open();
        if creative && mode == GiveMode::MousePickup {
            self.wish(Deed::PickUp(stack));
        } else if net::jei_on_server(cx.host) {
            net::give(cx.host, &stack, mode);
        } else if cx.host.local_player().and_then(|player| player.is_creative(cx.host)) == Some(true) {
            self.wish(Deed::Give(stack));
        }
    }

    // Time.

    /// 20 times a second. `open`: a screen is.
    pub fn tick(&mut self, host: &dyn ClientHost, open: bool) {
        context!(self, host, cx);
        self.act(cx);
        self.act_on_lists(cx);
        if open {
            self.look_at_keys(cx);
            self.read_menu(cx);
            self.window.tick(&mut around!(self, cx));
            self.previews.tick(cx, &self.sides);
        } else {
            self.tell(cx, None);
        }
        let now = Some(Instant::now());
        self.shelf.history.trim();
        self.shelf.bookmarks.save(cx, &Shared(host), now);
        self.shelf.history.save(cx, &Shared(host), now);
    }
    /// Before JEI stops: writes what isn't written yet.
    pub fn save(&mut self, host: &dyn ClientHost) {
        context!(self, host, cx);
        self.shelf.bookmarks.save(cx, &Shared(host), None);
        self.shelf.history.save(cx, &Shared(host), None);
    }

    // Drawing.

    /// `updateForScreenRender`: before anything of a frame is drawn.
    pub fn before_frame(&mut self, host: &dyn ClientHost, view: &ScreenView) {
        context!(self, host, cx);
        self.act_on_lists(cx);
        self.look(cx, view);
        self.update_layers(cx, view.mouse.map(f64::from));
        self.tell(cx, Some(view.mouse.map(f64::from)));
    }
    /// The parts that lie above everything: the words to complete, and the tooltips that stay.
    fn update_layers(&mut self, cx: &Context, mouse: [f64; 2]) {
        if self.sides.shows_search(cx.host) {
            self.sides.search.update_completion(cx, &mut self.filter, self.size, mouse.map(|at| at as i32));
        } else {
            self.sides.search.completion.close();
            self.sides.search.set_focused(cx.host, false);
        }
        // There is one tooltip that stays: the newest.
        let before = (self.window.has_pinned(), self.pinned.is_some());
        self.window.moved(cx, mouse, false);
        if self.window.has_pinned() && !before.0 {
            self.pinned = None;
        }
        let menu = if self.window.is_open() { None } else { self.menu.as_ref() };
        Pinned::update(&mut self.pinned, cx, &self.sides, &mut Tips { previews: &mut self.previews, menu }, mouse);
        if self.pinned.is_some() && !before.1 {
            self.window.unpin();
        }
    }
    /// `shouldSuppressExternalTooltip`: only the tooltip that stays may show.
    pub fn is_pinned(&self) -> bool {
        self.pinned.is_some() || self.window.has_pinned()
    }
    /// `drawForScreenBackground`: behind the items of a window with slots.
    pub fn draw_background(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext) {
        context!(self, host, cx);
        if self.shown().is_container() {
            self.sides.draw_background(cx, draw);
        }
    }
    /// JEI's window itself, over the screen that isn't drawn.
    pub fn draw_window(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        context!(self, host, cx);
        quietly(self.pinned.is_some(), || self.window.draw(&mut around!(self, cx), draw, mouse));
        if self.window.has_pinned() {
            self.pinned = None;
        }
    }
    /// `drawForScreenForeground`: the lists and all tooltips.
    pub fn draw_foreground(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        context!(self, host, cx);
        let screen = self.shown();
        let container = screen.is_container();
        if container {
            self.sides.draw_places(cx, draw, &screen, mouse);
        } else {
            self.sides.draw_background(cx, draw);
        }
        let hidden = self.hidden.clone();
        let modes = |element: &Element| hidden.modes(cx, &element.ingredient);
        let edits: Option<&dyn Fn(&Element) -> [bool; 2]> = if cx.jei.edit_mode() { Some(&modes) } else { None };
        self.sides.draw(cx, draw, mouse, &self.hand, edits);

        quietly(self.is_pinned(), || self.draw_tooltips(cx, draw, &screen, mouse));
        let menu = if self.window.is_open() { None } else { self.menu.as_ref() };
        if let Some(pinned) = &mut self.pinned {
            pinned.draw(cx, draw, &mut Tips { previews: &mut self.previews, menu }, mouse);
        }
        self.window.draw_pinned(cx, draw, mouse);
        if self.sides.shows_search(host) && self.sides.search.suggests() {
            self.sides.search.completion.draw(cx, draw);
        }
        if config::debug().debug.guis {
            self.draw_areas(cx, draw, &screen);
        }
    }
    fn draw_tooltips(&mut self, cx: &Context, draw: &mut dyn DrawContext, screen: &Screen, mouse: [f64; 2]) {
        let above = self.is_over_layer(cx.host, mouse);
        if !above
            && screen.is_container()
            && let Some(gui) = cx.jei.screens().properties(cx, screen)
        {
            let at = Screen { area: gui.area, ..screen.clone() };
            if let Some(area) = cx.jei.screens().click_areas(cx, &at, mouse).into_iter().find(|area| area.tooltip_enabled) {
                let mut tooltip = TooltipBuilder::new();
                tooltip.add_all(area.tooltip);
                if tooltip.lines.is_empty() {
                    tooltip.add(Text::translate("jei.tooltip.show.recipes", vec![]));
                }
                tooltip.show(cx, mouse.map(|at| at.floor() as i32));
            }
        }
        if !above || self.list_focused(cx.host) {
            let menu = if self.window.is_open() { None } else { self.menu.as_ref() };
            self.sides.draw_tooltips(cx, draw, mouse, &self.hand, &mut Tips { previews: &mut self.previews, menu }, self.pinned.is_some());
        }
    }
    /// Whether the mouse is on something that lies above the lists.
    fn is_over_layer(&self, host: &dyn ClientHost, mouse: [f64; 2]) -> bool {
        self.is_over_search(host, mouse) || self.window.is_over_pinned(mouse) || self.pinned.as_ref().is_some_and(|pinned| pinned.is_over(mouse))
    }
    fn is_over_search(&self, host: &dyn ClientHost, mouse: [f64; 2]) -> bool {
        self.sides.shows_search(host) && (self.sides.search.is_over(mouse) || self.sides.search.suggests() && self.sides.search.completion.is_over(mouse))
    }
    /// `drawDebugInfoForScreen`.
    fn draw_areas(&self, cx: &Context, draw: &mut dyn DrawContext, screen: &Screen) {
        let Some(gui) = self.properties(cx, screen) else { return };
        for area in cx.jei.screens().exclusion_areas(cx, screen) {
            draw.fill(area.f32(), colors::get(GuiColor::DebugExclusion));
        }
        draw.fill(gui.area.f32(), colors::get(GuiColor::DebugGui));
    }
    /// `renderCompactPotionIndicators`: whether the effects beside the inventory show small, so that
    /// JEI's lists have room. `areas`: where they would be.
    pub fn makes_effects_small(&self, host: &dyn ClientHost, areas: &[Rect]) -> bool {
        config::get().ingredient_list.compact_effects && !self.window.is_open() && self.sides.is_beside(host, areas)
    }
}

/// Whether the key is one of JEI's for typing a search, which also counts while another box is typed in.
fn is_search_key(host: &dyn ClientHost, input: &input::Input) -> bool {
    input.is(host, Key::FocusSearch)
}

/// What `chat_options` calls the setting "Chat: Hidden".
const CHAT_HIDDEN: u8 = 2;

/// Does what can only be done between two frames.
pub fn run(host: &mut dyn ClientHost, deed: Deed) {
    match deed {
        // In Java this counts as something the server says, and a hidden chat doesn't show that. `chat_line` shows it all the same.
        Deed::Say(_) if host.chat_options().visibility == CHAT_HIDDEN => {}
        Deed::Say(words) => {
            if let Err(error) = host.chat_line(words) {
                crate::log::error(format_args!("Something can't be said: {error}"));
            }
        }
        Deed::Chat(text) => {
            host.close_screen();
            if let Err(error) = host.open_chat(&text) {
                crate::log::error(format_args!("The chat can't be opened: {error}"));
            }
        }
        Deed::OpenWindow => _ = host.mod_screen_open(MOD),
        Deed::CloseWindow => host.mod_screen_close(MOD),
        Deed::Settings => run(host, Deed::Say(crate::life::no_settings_screen())),
        Deed::CloseScreen => {
            host.close_screen();
        }
        Deed::Give(stack) => _ = host.give_stack(&stack),
        Deed::PickUp(stack) => crate::link::pick_up(stack),
        Deed::DropCarried => {
            if let Some(menu) = host.local_player().and_then(|player| player.container_menu(host)) {
                _ = menu.destroy_carried(host);
            }
        }
    }
}

#[cfg(test)]
mod tests;
