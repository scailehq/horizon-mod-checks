//! What keys and the mouse do: `GuiInputController`, `ClientInputHandler`, `GuiInputScene`,
//! `InputCommands` and the commands in `gui.input.handlers`.
//!
//! A click does what it does when the button is let go, if the mouse is still on the same thing. A
//! key does it at once.
use super::*;
use crate::input::{Input, Pressed};
use crate::list::keep::HideMode;
use crate::list::panel::Step;
use crate::list::preview;
use crate::list::sides::{self, Side, Wish, cheat_stack};
use crate::window::{Grip, Spot};
use mod_api::ClientModifiers;

/// What can be below the mouse. The first one that is there gets the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Area {
    /// The search box and the words below it.
    Search,
    /// The tooltip of the window that stays.
    RecipeTooltip,
    /// The recipe of a bookmark that stays.
    BookmarkTooltip,
    /// JEI's window.
    Recipes,
    /// The lists of a side.
    Side(Side),
    /// The screen itself.
    Container,
    /// The chat.
    Chat,
}

impl Area {
    const ALL: [Self; 8] = [Self::Search, Self::RecipeTooltip, Self::BookmarkTooltip, Self::Recipes, Self::Side(Side::Right), Self::Side(Side::Left), Self::Container, Self::Chat];
    /// `blocksUnhandledMouseInput`: a click there never gets to the screen.
    fn blocks(self) -> bool {
        !matches!(self, Self::Container | Self::Chat)
    }
}

/// Where a [`Found`] is.
#[derive(Clone, Copy, Debug)]
enum Place {
    List(List, Rect),
    Window(Spot),
    Preview(usize),
    Screen(Rect),
    /// The keyboard is on it.
    Keyboard,
}

/// `IClickableIngredientInternal`: an ingredient that a key or a click is for.
#[derive(Clone)]
pub(super) struct Found {
    element: Element,
    place: Place,
    /// `canClickToCheat`.
    gives: bool,
    /// `canClickToFocus`: a plain click does something. Not on what is in a screen's own slots.
    clicks: bool,
}

/// What is done with a [`Found`].
#[derive(Clone)]
pub(super) enum Do {
    /// Looks it up.
    Look(&'static [Role]),
    Hide(HideMode),
    /// Gives it in cheat mode. True: a whole stack.
    Give(ItemStack, bool, GiveMode),
    /// Moves the recipe of a bookmark. True: as often as it goes.
    Transfer(bool),
    Share,
    Bookmark,
    /// Puts it into a screen of another mod.
    QuickMove,
    Hotbar(ItemStack, i32),
}

/// What a key or a click is going to do: `IInputInteraction`.
#[derive(Clone)]
pub(super) enum Act {
    /// Nothing, but it isn't for anybody else.
    Nothing,
    /// The same, and the letter of the key is still to come.
    Letter,
    /// Takes the word that is suggested.
    Accept,
    /// Closes the suggestions.
    Dismiss,
    /// Takes the word below the mouse.
    Pick,
    /// Another word: `moveCompletion`.
    Move(i32),
    /// From the search box to the list.
    ToList,
    /// Out of the search box.
    Leave,
    /// Empties the search box.
    Clear,
    /// Into the search box, where this was clicked.
    Click(Input),
    /// A search from before. True: a newer one.
    History(bool),
    FocusSearch,
    Window(Grip),
    Preview(preview::Hold),
    Side(sides::Hold),
    /// The next page of a side, or the one before.
    Turn(Side, bool),
    /// The lists wait for a search or don't.
    Waiting,
    Overlay,
    Bookmarks,
    Cheat,
    Edit,
    On(Found, Do),
    BookmarkRecipe(Arc<crate::list::element::Bookmark>),
    /// A place on the screen that shows recipes.
    Screen(ClickArea, Rect),
}

const MAKE: &[Role] = &[Role::Output];
const USE: &[Role] = &[Role::Input, Role::CraftingStation];

/// `MouseCapture`: what a button of the mouse began.
pub(super) struct Capture {
    act: Option<Act>,
    /// Something is dragged with it.
    drags: bool,
}

impl Ui {
    /// `findTarget`.
    pub(super) fn area_under(&self, host: &dyn ClientHost, mouse: [f64; 2]) -> Option<Area> {
        Area::ALL.into_iter().find(|area| match area {
            Area::Search => self.is_over_search(host, mouse),
            Area::RecipeTooltip => self.window.is_over_pinned(mouse),
            Area::BookmarkTooltip => self.pinned.as_ref().is_some_and(|pinned| pinned.is_over(mouse)),
            Area::Recipes => self.window.is_over(mouse),
            Area::Side(side) => self.sides.is_over(host, *side, mouse),
            Area::Container => self.is_over_screen(host, mouse),
            Area::Chat => self.is_chat(),
        })
    }
    fn is_chat(&self) -> bool {
        !self.window.is_open() && self.below.as_ref().is_some_and(|screen| screen.id == "chat")
    }
    /// `GuiContainerWrapper.isMouseOver`.
    fn is_over_screen(&self, host: &dyn ClientHost, [x, y]: [f64; 2]) -> bool {
        context!(self, host, cx);
        let screen = self.shown();
        !self.window.is_open() && (cx.jei.screens().properties(cx, &screen).is_some_and(|gui| gui.area.contains(x, y)) || self.sides.blocked().iter().any(|area| area.contains(x, y)))
    }
    fn target(&self, host: &dyn ClientHost, input: &Input) -> Option<Area> {
        if !input.is_mouse() && self.list_focused(host) { Some(Area::Side(Side::Right)) } else { self.area_under(host, input.mouse) }
    }

    // What the game says.

    /// A key went down on a screen. True: it isn't for the screen. `late`: the screen didn't take it.
    pub fn key_pressed(&mut self, host: &dyn ClientHost, view: &ScreenView, key: &str, modifiers: ClientModifiers, late: bool) -> bool {
        context!(self, host, cx);
        let input = Input { pressed: Pressed::Key(key.into()), modifiers, mouse: view.mouse.map(f64::from) };
        self.look(cx, view);
        if !late {
            self.swallowed = None;
        }
        let elsewhere = self.types_elsewhere(host);
        let first = self.is_chat() || is_search_key(host, &input) || !elsewhere;
        if late == first || (late && self.is_chat()) {
            return false;
        }
        self.key(cx, &input)
    }
    /// Whether the player types in a text box of the screen, and not in JEI's.
    pub(super) fn types_elsewhere(&self, host: &dyn ClientHost) -> bool {
        !self.window.is_open() && crate::link::is_typing() && !self.search_focused(host) && !self.list_focused(host)
    }
    pub(super) fn key(&mut self, cx: &Context, input: &Input) -> bool {
        self.read_menu(cx);
        // The screen's own text box is still there, and may not get what is typed in JEI's.
        let ours = self.search_focused(cx.host) || self.window.is_open();
        let before = self.screens;
        let act = self.resolve(cx, input);
        if self.screens != before {
            self.swallowed = Some(input.name());
            return true;
        }
        let Some(act) = act else { return ours && !input.is_vanilla(cx.host, "key.screenshot") };
        self.swallowed = (!matches!(act, Act::Letter)).then(|| input.name());
        self.finish(cx, act, input);
        self.act(cx);
        true
    }
    /// A key is let go.
    pub fn key_released(&mut self, key: &str) {
        if self.swallowed.as_deref() == Some(key) {
            self.swallowed = None;
        }
    }
    /// `onKeyboardCharTypedPre`. True: the letter isn't for the screen.
    pub fn typed(&mut self, host: &dyn ClientHost, letter: char) -> bool {
        if self.swallowed.is_some() {
            return true;
        }
        if self.search_focused(host) {
            self.sides.search.typed(host, letter);
            return true;
        }
        self.list_focused(host) || self.window.is_open()
    }
    /// A button of the mouse went down. True: it isn't for the screen.
    pub fn mouse_pressed(&mut self, host: &dyn ClientHost, view: &ScreenView, button: i32, modifiers: ClientModifiers) -> bool {
        context!(self, host, cx);
        let input = Input { pressed: Pressed::Mouse(button), modifiers, mouse: view.mouse.map(f64::from) };
        self.look(cx, view);
        self.swallowed = None;
        self.press(cx, &input)
    }
    pub(super) fn press(&mut self, cx: &Context, input: &Input) -> bool {
        let Pressed::Mouse(button) = input.pressed else { return false };
        self.sides.list_mut(List::Items).set_focused(false);
        if self.held.get(&button).is_some_and(|capture| capture.drags) {
            return true;
        }
        if let Some(capture) = self.held.remove(&button) {
            self.cancel(cx, capture);
        }
        self.read_menu(cx);
        let target = self.area_under(cx.host, input.mouse);
        let before = self.screens;
        let mut act = self.resolve(cx, input);
        let mut drags = false;
        if self.screens == before
            && input.is_left()
            && let Some(Area::Side(side)) = target
        {
            let screen = self.shown();
            drags = self.sides.begin_drag(cx, &screen, side, input.mouse, &self.hand);
        }
        if act.is_none() && !drags && (self.window.is_open() || target.is_some_and(Area::blocks)) {
            act = Some(Act::Nothing);
        }
        if act.is_none() && !drags {
            return false;
        }
        let capture = Capture { act, drags };
        if self.screens == before {
            self.held.insert(button, capture);
        } else {
            self.cancel(cx, capture);
        }
        true
    }
    /// A button is let go.
    pub fn mouse_released(&mut self, host: &dyn ClientHost, view: &ScreenView, button: i32, modifiers: ClientModifiers) -> bool {
        context!(self, host, cx);
        let input = Input { pressed: Pressed::Mouse(button), modifiers, mouse: view.mouse.map(f64::from) };
        self.look(cx, view);
        self.release(cx, &input)
    }
    pub(super) fn release(&mut self, cx: &Context, input: &Input) -> bool {
        let Pressed::Mouse(button) = input.pressed else { return false };
        let capture = self.held.remove(&button);
        if self.area_under(cx.host, input.mouse) != Some(Area::Search) {
            self.sides.search.set_focused(cx.host, false);
        }
        let Some(capture) = capture else { return self.window.is_open() };
        self.read_menu(cx);
        let before = self.screens;
        if let Some(act) = capture.act {
            self.finish(cx, act, input);
        }
        if capture.drags {
            if self.screens == before {
                self.sides.drop(cx, input.mouse, &mut self.shelf);
            } else {
                self.sides.cancel_drag(cx);
            }
        }
        self.act(cx);
        true
    }
    /// The mouse moves with a button held.
    pub fn mouse_dragged(&mut self, host: &dyn ClientHost, view: &ScreenView, button: i32, by: [f64; 2], modifiers: ClientModifiers) -> bool {
        context!(self, host, cx);
        let mouse = view.mouse.map(f64::from);
        let Some(capture) = self.held.get(&button) else {
            return self.window.is_open() || self.area_under(host, mouse).is_some_and(Area::blocks);
        };
        match capture.act.clone() {
            Some(Act::Window(grip)) => self.window.drag(&around!(self, cx), grip, mouse, button, modifiers, by),
            Some(Act::Side(hold)) => self.sides.drag(&hold, mouse),
            _ => {}
        }
        true
    }
    /// The wheel turned.
    pub fn mouse_scrolled(&mut self, host: &dyn ClientHost, view: &ScreenView, by: [f64; 2], modifiers: ClientModifiers) -> bool {
        context!(self, host, cx);
        self.look(cx, view);
        self.sides.list_mut(List::Items).set_focused(false);
        let mouse = view.mouse.map(f64::from);
        let target = self.area_under(host, mouse);
        match target {
            Some(Area::Search) => {
                let search = &mut self.sides.search;
                if search.suggests() && search.completion.is_over(mouse) && by[1] != 0.0 {
                    search.completion.scroll(cx, &mut self.filter, if by[1] < 0.0 { 1 } else { -1 });
                }
            }
            Some(Area::RecipeTooltip) => _ = self.window.scroll_pinned(by),
            Some(Area::Recipes) => _ = self.window.scroll(&around!(self, cx), mouse, by, modifiers.bits & 1 != 0),
            Some(Area::Side(side)) => self.sides.scroll(host, side, mouse, by[1]),
            _ => {}
        }
        self.window.is_open() || target.is_some_and(Area::blocks)
    }

    // What it is for.

    pub(super) fn resolve(&mut self, cx: &Context, input: &Input) -> Option<Act> {
        let host = cx.host;
        let target = self.target(host, input);
        if config::debug().debug.inputs {
            crate::log::info(format_args!("JEI input {input:?} targeting {target:?}"));
        }
        let editing = !input.is_mouse() && self.search_focused(host);
        if editing && let Some(act) = self.search(cx, input) {
            return Some(act);
        }
        let mut on_list = false;
        if let Some(target) = target {
            on_list = !input.is_mouse() && target == Area::Side(Side::Right) && self.list_focused(host);
            if on_list {
                if self.navigate(input) {
                    return Some(Act::Nothing);
                }
                if input.is_key("tab") {
                    return Some(Act::FocusSearch);
                }
            } else if !(editing && target == Area::Search)
                && let Some(act) = self.control(cx, target, input)
            {
                return Some(act);
            }
            if let Some(act) = self.command(cx, target, input, !on_list) {
                return Some(act);
            }
        }
        if self.listed && let Some(act) = self.everywhere(cx, target, input, on_list) {
            return Some(act);
        }
        Area::ALL.into_iter().filter(|area| Some(*area) != target).find_map(|area| self.command(cx, area, input, false))
    }
    /// The arrow keys and Tab in the list. False when it isn't one, or Tab has nowhere to go.
    fn navigate(&mut self, input: &Input) -> bool {
        let list = self.sides.list_mut(List::Items);
        let steps = [("up", Step::Up), ("down", Step::Down), ("left", Step::Left), ("right", Step::Right)];
        if let Some((_, step)) = steps.into_iter().find(|(key, _)| input.is_key(key)) {
            list.navigate(step);
            return true;
        }
        input.is_key("tab") && list.navigate(if input.modifiers.bits & 1 != 0 { Step::Previous } else { Step::Next })
    }
    /// The controls below the mouse.
    fn control(&mut self, cx: &Context, area: Area, input: &Input) -> Option<Act> {
        match area {
            Area::Search => self.search(cx, input),
            Area::RecipeTooltip => self.window.press_pinned(cx, input).map(Act::Window),
            Area::BookmarkTooltip => self.pinned.as_mut()?.press(cx, input).map(Act::Preview),
            Area::Recipes => self.window.press(&around!(self, cx), input).map(Act::Window),
            Area::Side(side) => self.sides.press(cx, side, input, &self.hand).map(Act::Side),
            Area::Container => {
                // `GuiAreaInputHandler`
                let screen = self.shown();
                if !input.is_left() || !screen.is_container() || self.hand.carried.is_some() {
                    return None;
                }
                let gui = cx.jei.screens().properties(cx, &screen)?;
                let area = cx.jei.screens().click_areas(cx, &Screen { area: gui.area, ..screen }, input.mouse).into_iter().next()?;
                let place = area.area.offset(gui.area.x, gui.area.y);
                Some(Act::Screen(area, place))
            }
            Area::Chat => None,
        }
    }
    /// `SearchInputLayer.beginInput`.
    fn search(&mut self, cx: &Context, input: &Input) -> Option<Act> {
        let host = cx.host;
        if !self.sides.shows_search(host) {
            return None;
        }
        let focused = self.search_focused(host);
        let search = &mut self.sides.search;
        if search.suggests() {
            if input.is_enter() || input.is_tab() {
                return Some(Act::Accept);
            }
            if input.is_escape() {
                return Some(Act::Dismiss);
            }
            if input.is_mouse() && search.completion.is_over(input.mouse) {
                return Some(Act::Pick);
            }
        }
        if focused && (input.is_enter() || input.is_tab()) {
            return Some(Act::ToList);
        }
        if focused && input.is_escape() {
            return Some(Act::Leave);
        }
        if input.is(host, Key::ClearSearchBar) && search.is_over(input.mouse) {
            return Some(Act::Clear);
        }
        if input.pressed == Pressed::Mouse(0) && search.is_over(input.mouse) {
            return Some(Act::Click(input.clone()));
        }
        if !focused {
            return None;
        }
        if search.key(host, input) {
            return Some(Act::Nothing);
        }
        if input.is(host, Key::PreviousSearch) {
            return Some(Act::History(false));
        }
        if input.is(host, Key::NextSearch) {
            return Some(Act::History(true));
        }
        if input.is_key("up") || input.is_key("down") {
            return Some(if search.suggests() { Act::Move(if input.is_key("up") { -1 } else { 1 }) } else { Act::ToList });
        }
        // Java asks whether the number of the key is a letter, and nearly every key's is.
        (!input.is_mouse()).then_some(Act::Letter)
    }
    /// The commands of one area. `hovered`: those too that need the mouse there.
    fn command(&mut self, cx: &Context, area: Area, input: &Input, hovered: bool) -> Option<Act> {
        let host = cx.host;
        match area {
            Area::Search => (is_search_key(host, input) && self.sides.shows_search(host)).then_some(Act::FocusSearch),
            Area::Recipes => self.window.command(cx, input).map(|command| Act::Window(Grip::Command(command))),
            Area::Side(side) => {
                if hovered && side == Side::Right && config::get().ingredient_list.overlays && input.is(host, Key::ToggleHideIngredientsWhenNotSearching) && self.sides.is_over_config(input.mouse) {
                    return Some(Act::Waiting);
                }
                if !self.sides.has_lists(host, side) {
                    return None;
                }
                for (key, forward) in [(Key::NextPage, true), (Key::PreviousPage, false)] {
                    if input.is(host, key) {
                        return Some(Act::Turn(side, forward));
                    }
                }
                if !hovered {
                    return None;
                }
                let (list, area, element) = self.sides.element_under(host, side, input.mouse)?;
                let found = Found { element, place: Place::List(list, area), gives: true, clicks: true };
                if input.is(host, Key::QuickMove) && self.hand.carried.is_none() && !cx.jei.screens().ghosts(&self.shown()).is_empty() {
                    return Some(Act::On(found, Do::QuickMove));
                }
                if config::get().cheating.hotbar_keys && self.sides.toggles.cheat && !self.window.is_open() {
                    let slot = (1..=9).find(|slot| input.is_vanilla(host, &format!("key.hotbar.{slot}")))?;
                    let stack = cheat_stack(cx, &found.element.ingredient)?;
                    return Some(Act::On(found, Do::Hotbar(stack, slot - 1)));
                }
                None
            }
            Area::Chat => {
                // `ChatCommands`
                if !self.is_chat() {
                    return None;
                }
                let action = if input.is(host, Key::ShowRecipe) {
                    Do::Look(MAKE)
                } else if input.is(host, Key::ShowUses) {
                    Do::Look(USE)
                } else if input.is(host, Key::Bookmark) {
                    Do::Bookmark
                } else {
                    return None;
                };
                self.on_screen(cx, input.mouse).into_iter().next().map(|found| Act::On(found, action))
            }
            Area::RecipeTooltip | Area::BookmarkTooltip | Area::Container => None,
        }
    }
    /// The commands that count wherever the mouse is: `IngredientCommands`, `BookmarkCommands` and the
    /// switches.
    fn everywhere(&mut self, cx: &Context, target: Option<Area>, input: &Input, on_list: bool) -> Option<Act> {
        let host = cx.host;
        let found = self.found(cx, target, input, on_list);
        let first = found.iter().find(|found| found.element.is_visible());
        let on = |found: Option<&Found>, action: Do| found.map(|found| Act::On(found.clone(), action));
        if input.is_enter() && on_list && let Some(act) = on(first, Do::Look(MAKE)) {
            return Some(act);
        }
        if cx.jei.edit_mode() {
            for (key, mode) in [(Key::ToggleHideIngredient, HideMode::Single), (Key::ToggleWildcardHideIngredient, HideMode::Wildcard)] {
                if input.is(host, key) && let Some(act) = on(found.first(), Do::Hide(mode)) {
                    return Some(act);
                }
            }
        }
        if self.sides.toggles.cheat {
            let give = |only_lists: bool, max: bool, mode: GiveMode| {
                found.iter().filter(|found| found.gives || !only_lists).find_map(|found| Some(Act::On(found.clone(), Do::Give(cheat_stack(cx, &found.element.ingredient)?, max, mode))))
            };
            for (key, max) in [(Key::CheatItemStackToInventory, true), (Key::CheatOneItemToInventory, false)] {
                if input.is(host, key) && let Some(act) = give(false, max, GiveMode::Inventory) {
                    return Some(act);
                }
            }
            if self.shown().is_container() {
                let mode = config::get().cheating.give_mode;
                for (keys, max) in [([Key::CheatItemStack, Key::CheatItemStack2], true), ([Key::CheatOneItem, Key::CheatOneItem2], false)] {
                    if input.is_any(host, &keys) && let Some(act) = give(true, max, mode) {
                        return Some(act);
                    }
                }
            }
        }
        let menu = if self.window.is_open() { None } else { self.menu.as_ref() };
        let mut tips = Tips { previews: &mut self.previews, menu };
        for found in &found {
            if let Some(max) = tips.transfer_for(cx, &found.element, input) {
                return Some(Act::On(found.clone(), Do::Transfer(max)));
            }
        }
        if self.matches(cx, input, &[Key::ShowRecipe, Key::ShowRecipe2]) && let Some(act) = on(first, Do::Look(MAKE)) {
            return Some(act);
        }
        if input.is(host, Key::ShareToChat) && let Some(act) = on(first, Do::Share) {
            return Some(act);
        }
        if self.matches(cx, input, &[Key::ShowUses, Key::ShowUses2]) && let Some(act) = on(first, Do::Look(USE)) {
            return Some(act);
        }
        if self.matches(cx, input, &[Key::Bookmark]) {
            if target == Some(Area::Recipes)
                && let Some((bookmark, role)) = self.window.recipe_under(cx, input.mouse)
                && role.is_none_or(|role| role == Role::Output && config::get().bookmark_list.output_as_recipe)
            {
                return Some(Act::BookmarkRecipe(bookmark));
            }
            if let Some(act) = on(found.first(), Do::Bookmark) {
                return Some(act);
            }
        }
        let switches = [(Key::ToggleOverlay, Act::Overlay), (Key::ToggleBookmarkOverlay, Act::Bookmarks), (Key::ToggleCheatMode, Act::Cheat), (Key::ToggleEditMode, Act::Edit)];
        switches.into_iter().find(|(key, _)| input.is(host, *key)).map(|(_, act)| act)
    }
    /// `PinnedTooltipManager.matchesInput`: while a tooltip stays, its key is held with every other.
    pub(super) fn matches(&self, cx: &Context, input: &Input, keys: &[Key]) -> bool {
        input.is_any(cx.host, keys) || (self.is_pinned() && cx.jei.pause_key().is_down() && !input.is_mouse() && keys.iter().any(|key| input.is_with_more(cx.host, *key)))
    }
    /// `IngredientFocusSource.getIngredientForInput`.
    fn found(&mut self, cx: &Context, target: Option<Area>, input: &Input, on_list: bool) -> Vec<Found> {
        if on_list {
            let element = self.sides.list(List::Items).focused().and_then(|slot| slot.element.clone());
            return element.map(|element| Found { element, place: Place::Keyboard, gives: true, clicks: true }).into_iter().collect();
        }
        let mut found = self.found_under(cx, target, input.mouse);
        if input.is_left() || input.is_right() || input.is_vanilla(cx.host, "key.pickItem") {
            found.retain(|found| found.clicks);
        }
        found
    }
    fn found_under(&mut self, cx: &Context, target: Option<Area>, mouse: [f64; 2]) -> Vec<Found> {
        let one = match target {
            Some(Area::RecipeTooltip | Area::Recipes) => self.window.element_under(cx, mouse).map(|(spot, element)| (element, Place::Window(spot), false)),
            Some(Area::BookmarkTooltip) => self.pinned.as_ref().and_then(|pinned| pinned.element_under(cx, mouse)).map(|(slot, element)| (element, Place::Preview(slot), false)),
            Some(Area::Side(side)) => self.sides.element_under(cx.host, side, mouse).map(|(list, area, element)| (element, Place::List(list, area), true)),
            Some(Area::Container) => return self.on_screen(cx, mouse),
            Some(Area::Search | Area::Chat) | None => None,
        };
        one.map(|(element, place, gives)| Found { element, place, gives, clicks: true }).into_iter().collect()
    }
    /// What the screen itself shows below the mouse.
    fn on_screen(&self, cx: &Context, mouse: [f64; 2]) -> Vec<Found> {
        let found = cx.jei.screens().ingredients_under_mouse(cx, &self.shown(), mouse);
        found.into_iter().map(|under| Found { element: Element::plain(under.ingredient), place: Place::Screen(under.area), gives: false, clicks: false }).collect()
    }
    /// Whether the mouse is still on it when the button is let go.
    fn is_still_on(&mut self, cx: &Context, found: &Found, input: &Input) -> bool {
        let mouse = input.mouse;
        if !found.element.is_visible() {
            return false;
        }
        if !input.is_mouse() {
            return true;
        }
        match found.place {
            Place::List(list, area) => area.contains(mouse[0], mouse[1]) && self.sides.shows(cx.host, list),
            Place::Window(spot) => self.window.element_under(cx, mouse).is_some_and(|(under, _)| under == spot),
            Place::Preview(slot) => self.pinned.as_ref().and_then(|pinned| pinned.element_under(cx, mouse)).is_some_and(|(under, _)| under == slot),
            Place::Screen(area) => {
                area.contains(mouse[0], mouse[1])
                    // In the chat the lines move on.
                    && (!self.is_chat() || self.on_screen(cx, mouse).first().is_some_and(|now| cx.jei.ingredients().same(cx.host, &now.element.ingredient, &found.element.ingredient, UidContext::Ingredient)))
            }
            Place::Keyboard => true,
        }
    }

    // Doing it.

    /// `complete`: the key, or the button that is let go.
    fn finish(&mut self, cx: &Context, act: Act, input: &Input) {
        let host = cx.host;
        match act {
            Act::Nothing | Act::Letter => {}
            Act::Accept => self.sides.search.accept(cx, &mut self.filter),
            Act::Dismiss => self.sides.search.dismiss(),
            Act::Pick => {
                let search = &mut self.sides.search;
                if search.completion.is_over(input.mouse) && search.completion.select_at(input.mouse) {
                    search.accept(cx, &mut self.filter);
                }
            }
            Act::Move(by) => self.sides.search.completion.select(cx, &mut self.filter, by),
            Act::ToList => self.focus_list(host),
            Act::Leave => self.sides.search.set_focused(host, false),
            Act::Clear => {
                if !input.is_mouse() || self.sides.search.is_over(input.mouse) {
                    self.sides.search.set_text("");
                    self.focus_search(host);
                }
            }
            Act::Click(pressed) => {
                if self.sides.shows_search(host) && self.sides.search.is_over(input.mouse) {
                    self.sides.search.click(host, &Input { mouse: input.mouse, ..pressed });
                    self.focus_search(host);
                }
            }
            Act::History(newer) => self.sides.search.from_history(newer),
            Act::FocusSearch => self.focus_search(host),
            Act::Window(grip) => {
                let after = self.window.release(&mut around!(self, cx), grip, input);
                if let Some(words) = after.say {
                    self.wish(Deed::Say(words));
                }
                if after.closed {
                    self.closed(cx);
                }
            }
            Act::Preview(hold) => {
                let Some(pinned) = &mut self.pinned else { return };
                if let Some((element, make)) = pinned.release(cx, self.menu.as_ref(), hold, input) {
                    self.pinned = None;
                    self.open(cx, |window, around| window.show_element(around, &element, if make { MAKE } else { USE }));
                }
            }
            Act::Side(hold) => match self.sides.release(cx, hold, input, &self.hand) {
                Some(Wish::Settings) => self.wish(Deed::Settings),
                Some(Wish::Cheat) => self.toggle_cheat(host),
                Some(Wish::Delete(stack)) => {
                    if self.below.as_ref().is_some_and(|screen| screen.id == "creative") {
                        self.wish(Deed::DropCarried);
                    } else {
                        net::delete(host, &stack);
                    }
                }
                None => {}
            },
            Act::Turn(side, forward) => _ = self.sides.turn(host, side, forward),
            Act::Waiting => {
                if config::get().ingredient_list.overlays && (!input.is_mouse() || self.sides.is_over_config(input.mouse)) {
                    self.sides.toggle_waiting();
                }
            }
            Act::Overlay => config::change(|config| config.ingredient_list.overlays = !config.ingredient_list.overlays),
            Act::Bookmarks => self.sides.toggles.bookmarks = !self.sides.toggles.bookmarks,
            Act::Cheat => self.toggle_cheat(host),
            Act::Edit => self.toggle_edit(cx),
            Act::BookmarkRecipe(bookmark) => {
                if !input.is_mouse() || self.window.recipe_under(cx, input.mouse).is_some_and(|(under, _)| *under == *bookmark) {
                    self.shelf.bookmarks.toggle(bookmark);
                }
            }
            Act::Screen(area, place) => {
                if place.contains(input.mouse[0], input.mouse[1]) {
                    crate::log::guard(|| "A mod's click area crashed".into(), || (area.click)(cx));
                }
            }
            Act::On(found, action) => {
                if self.is_still_on(cx, &found, input) {
                    self.do_to(cx, &found, action, input);
                }
            }
        }
        self.arrange(cx);
    }
    fn do_to(&mut self, cx: &Context, found: &Found, action: Do, input: &Input) {
        let element = &found.element;
        match action {
            Do::Look(roles) => {
                match found.place {
                    Place::List(list, _) => self.sides.list_mut(list).keep(element),
                    Place::Keyboard => self.sides.list_mut(List::Items).keep(element),
                    _ => {}
                }
                self.open(cx, |window, around| window.show_element(around, element, roles));
            }
            Do::Hide(mode) => {
                if !cx.jei.edit_mode() {
                    return;
                }
                let folder = Shared(cx.host);
                if self.hidden.modes(cx, &element.ingredient)[mode as usize] {
                    self.hidden.show(cx, &folder, &element.ingredient, mode);
                } else {
                    self.hidden.hide(cx, &folder, &element.ingredient, mode);
                }
                self.hiding_changed(cx);
            }
            Do::Give(stack, max, mode) => {
                if self.sides.toggles.cheat {
                    self.give(cx, &stack, max, mode);
                }
            }
            Do::Transfer(max) => {
                let menu = if self.window.is_open() { None } else { self.menu.as_ref() };
                Tips { previews: &mut self.previews, menu }.transfer(cx, element, max);
            }
            Do::Share => self.wish(Deed::Chat(crate::chat::marker(cx, &element.ingredient))),
            Do::Bookmark => self.bookmark(cx, found, input),
            Do::QuickMove => {
                if self.hand.carried.is_none() {
                    crate::list::ghost::quick_move(cx, &self.shown(), &element.ingredient);
                }
            }
            Do::Hotbar(mut stack, slot) => {
                if self.sides.toggles.cheat && net::jei_on_server(cx.host) && stack.set_count(crate::vanilla::stacks::max_stack(cx.host, &stack)).is_ok() {
                    net::set_hotbar(cx.host, &stack, slot);
                }
            }
        }
    }
    /// `BookmarkList.onElementBookmarked`: on a bookmark this takes it away.
    fn bookmark(&mut self, cx: &Context, found: &Found, input: &Input) {
        let list = List::Bookmarks;
        let under = self.sides.shows(cx.host, list).then(|| self.sides.list(list).slot_under(input.mouse)).flatten().and_then(|slot| slot.element.as_ref());
        if let Some(bookmark) = found.element.bookmark().filter(|_| under.is_some_and(|under| under.is(&found.element))) {
            self.shelf.bookmarks.remove(bookmark);
            return;
        }
        let bookmark = Arc::new(crate::list::element::Bookmark::of(cx, &found.element.ingredient));
        self.shelf.bookmarks.add(bookmark);
    }
    /// `cancel`: nothing comes of it.
    pub(super) fn cancel(&mut self, cx: &Context, capture: Capture) {
        match capture.act {
            Some(Act::Window(grip)) => self.window.cancel(grip),
            Some(Act::Side(hold)) => self.sides.cancel(&hold),
            Some(Act::Preview(_)) => {
                if let Some(pinned) = &mut self.pinned {
                    pinned.cancel();
                }
            }
            _ => {}
        }
        if capture.drags {
            self.sides.cancel_drag(cx);
        }
    }
}

#[cfg(test)]
pub(super) fn hides(act: &Act) -> bool {
    matches!(act, Act::On(_, Do::Hide(HideMode::Single)))
}
