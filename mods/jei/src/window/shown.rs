//! A recipe in the window with the buttons beside it: `RecipeLayoutWithButtons`,
//! `RecipeTransferButtonController`, `RecipeBookmarkButtonController` and `LazyRecipeLayoutList`.
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use crate::gui::icon_button::IconButton;
use crate::input::{Input, Key, Pressed};
use crate::list::element::Bookmark;
use crate::list::keep::Bookmarks;
use crate::log;
use mod_api::{ClientModifiers, DrawContext, Identifier, MenuRef, Text};
use std::collections::VecDeque;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const MOST_KEPT: usize = 128;

/// What is needed to make recipes and to keep them up to date.
pub struct Making<'a> {
    /// The game and JEI.
    pub cx: &'a Context<'a>,
    /// The window a recipe would be moved into.
    pub menu: Option<&'a Menu>,
    /// The buttons of other mods.
    pub buttons: &'a [RecipeButtonFactory],
    /// What is bookmarked.
    pub bookmarks: &'a Bookmarks,
}

enum Does {
    Transfer,
    Bookmark,
    Other(Box<dyn ButtonController>),
}

/// What of a recipe is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// A button beside it.
    Button(usize),
    /// Something of its page.
    Widget,
    /// The key that copies its id.
    Copy,
    /// The key that moves it. True: as often as it goes.
    Transfer(bool),
    /// Nothing more: it did its work already.
    Done,
}

/// What came of it.
pub enum Did {
    /// Nothing the window has to know.
    Nothing,
    /// The bookmark is to be added or taken away.
    Toggle(Arc<Bookmark>),
    /// The recipe was moved.
    Transferred,
    /// Words for the chat.
    Say(Text),
}

/// A recipe on the screen, and its buttons.
pub struct Shown {
    /// Its own number: no other one ever has it.
    pub serial: u64,
    /// The recipe.
    pub layout: RecipeLayout,
    bookmark: Option<Arc<Bookmark>>,
    transfer: TransferResult,
    buttons: Vec<(Does, IconButton)>,
    crashed: bool,
}

/// Whether `result` lets a recipe be moved.
pub fn allows(result: &TransferResult) -> bool {
    result.as_ref().map_or_else(|error| error.kind().allows_transfer(), |()| true)
}

/// The colour over the button for an error that lets the recipe be moved.
fn highlight(error: &dyn TransferError) -> u32 {
    match error.button_highlight() {
        0x80FF_A500 => colors::get(GuiColor::TransferButton),
        color => color,
    }
}

/// `updateStateForTransferError`.
pub fn update_transfer_button(button: &mut IconButton, result: &TransferResult) {
    button.active = allows(result);
    button.visible = button.active || result.as_ref().is_err_and(|error| error.kind() == TransferErrorType::UserFacing);
}
/// `showError`: marks what is missing in the recipe.
pub fn draw_error(cx: &Context, draw: &mut dyn DrawContext, result: &TransferResult, layout: &RecipeLayout, mouse: [f64; 2]) {
    if let Err(error) = result {
        let area = layout.area();
        let mouse = [mouse[0] - f64::from(area.x), mouse[1] - f64::from(area.y)];
        at(draw, area.x as f32, area.y as f32, |draw| error.show(cx, draw, mouse, layout.slots()));
    }
}
/// `drawExtras` of the button that moves a recipe.
pub fn draw_transfer_extras(cx: &Context, draw: &mut dyn DrawContext, result: &TransferResult, layout: &RecipeLayout, button: Rect, mouse: [f64; 2]) {
    let Err(error) = result else { return };
    if error.kind() == TransferErrorType::Cosmetic {
        draw.fill(button.f32(), highlight(&**error));
    }
    if button.contains(mouse[0], mouse[1]) {
        draw_error(cx, draw, result, layout, mouse);
    }
}
/// `addTransferRecipeTooltip`.
pub fn transfer_tooltip(cx: &Context, tooltip: &mut TooltipBuilder, result: &TransferResult) {
    match result {
        Ok(()) => tooltip.add(Text::translate("jei.tooltip.transfer", vec![])),
        Err(error) => error.tooltip(cx, tooltip),
    }
}
/// The words for the key that moves a recipe once.
pub const ONCE: &str = "jei.tooltip.bookmarks.tooltips.transfer.usage";
/// The words for the key that moves it as often as it goes.
pub const MAX: &str = "jei.tooltip.bookmarks.tooltips.transfer.max.usage";

impl Shown {
    /// `RecipeLayoutWithButtons.create`.
    pub fn new(make: &Making, layout: RecipeLayout, bookmark: Option<Arc<Bookmark>>) -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        let icon = |name: &str, side| IconButton::new(Arc::new(Sprite::new(name, side, side)));
        let mut buttons = vec![(Does::Transfer, icon("jei:icons/recipe_transfer", 7)), (Does::Bookmark, icon("jei:icons/recipe_bookmark", 9))];
        let others = make.buttons.iter().filter_map(|button| log::guard(|| "A recipe button factory crashed".into(), || button(make.cx, &layout)).flatten());
        buttons.extend(others.map(|other| (Does::Other(other), IconButton::default())));
        let mut shown = Self { serial: LAST.fetch_add(1, Ordering::Relaxed), layout, bookmark, transfer: Err(internal_error()), buttons, crashed: false };
        shown.guarded(make.cx, |shown| shown.update_buttons(make));
        shown
    }
    fn of_recipe(make: &Making, page: &Identifier, recipe: &AnyRecipe, focuses: &FocusGroup, bookmark: Option<Arc<Bookmark>>) -> Self {
        let layout = make.cx.jei.recipes().layout_or_error(make.cx, page, recipe, focuses);
        let bookmark = bookmark.or_else(|| Bookmark::of_layout(make.cx, &layout).map(Arc::new));
        Self::new(make, layout, bookmark)
    }
    /// `safeCallOnRecipeLayouts`: a recipe that crashes makes place for a word about it.
    fn guarded<T>(&mut self, cx: &Context, run: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let done = log::guard(|| "Recipe crashed".into(), || run(self));
        if done.is_none() {
            let old = &self.layout;
            log::error(format_args!("Recipe crashed: {}", describe(&**old.category(), old.recipe())));
            let area = old.area();
            let mut layout = RecipeLayout::crashed(cx, &old.category().clone(), &old.recipe().clone(), Some(pictures::recipe_background()), BORDER);
            layout.set_position(area.x, area.y);
            *self = Self { serial: self.serial, layout, bookmark: None, transfer: Err(internal_error()), buttons: Vec::new(), crashed: true };
        }
        done
    }
    /// Its bookmark, whether the player has it or not.
    pub fn bookmark(&self) -> Option<Arc<Bookmark>> {
        self.bookmark.clone()
    }
    #[cfg(test)]
    pub fn button_area(&self, i: usize) -> Rect {
        self.buttons[i].1.area
    }
    /// The bookmarks changed.
    pub fn look_at_buttons(&mut self, make: &Making) {
        self.guarded(make.cx, |shown| shown.update_buttons(make));
    }
    fn update_buttons(&mut self, make: &Making) {
        for i in 0..self.buttons.len() {
            self.update_button(make, i);
        }
    }
    fn update_button(&mut self, make: &Making, i: usize) {
        let (does, button) = &mut self.buttons[i];
        match does {
            Does::Transfer => {
                self.transfer = make.menu.map_or_else(|| Err(internal_error()), |menu| make.cx.jei.transfers().check(make.cx, menu, &self.layout));
                update_transfer_button(button, &self.transfer);
            }
            Does::Bookmark => {
                button.active = self.bookmark.is_some();
                button.visible = button.active;
                button.forced = self.bookmark.as_ref().is_some_and(|bookmark| make.bookmarks.contains(bookmark));
            }
            Does::Other(other) => {
                let mut state = ButtonState { icon: button.icon.take(), active: button.active, visible: button.visible, force_pressed: button.forced };
                other.update(make.cx, &self.layout, &mut state);
                (button.icon, button.active, button.visible, button.forced) = (state.icon, state.active, state.visible, state.force_pressed);
            }
        }
    }
    /// 20 times a second, and whenever the window changes.
    pub fn tick(&mut self, make: &Making) {
        self.guarded(make.cx, |shown| {
            shown.layout.tick(make.cx);
            shown.update_buttons(make);
        });
    }

    /// `getMissingCountHint`: how many ingredients are missing, if known.
    fn missing(&self) -> Option<usize> {
        match &self.transfer {
            _ if self.crashed => Some(i32::MAX as usize),
            Ok(()) => Some(0),
            Err(error) => error.missing_count(),
        }
    }
    /// `RecipeSortUtil.getComparator`: how much of it is there in percent, below 0. 0 when unknown.
    fn rank(&self) -> i64 {
        let inputs = self.layout.slots_of(Role::Input).filter(|slot| !slot.is_empty()).count() as i64;
        match self.missing() {
            Some(missing) if inputs > 0 => -(100 * (inputs - missing as i64) / inputs),
            _ => 0,
        }
    }

    /// `totalWidth`: with its box and its buttons.
    pub fn width(&self) -> i32 {
        let (area, around) = (self.layout.area(), self.layout.area_with_border());
        let left = area.x - around.x;
        let visible = self.buttons.iter().filter(|(_, button)| button.visible).count() as i32;
        left + (0..visible).map(|i| self.layout.side_button(i).right()).fold(around.w - left, i32::max)
    }
    /// `updateBounds`: puts the corner of its box there.
    pub fn place(&mut self, x: i32, y: i32) {
        let (area, around) = (self.layout.area(), self.layout.area_with_border());
        self.layout.set_position(x + area.x - around.x, y + area.y - around.y);
        let area = self.layout.area();
        for (i, (_, button)) in self.buttons.iter_mut().filter(|(_, button)| button.visible).enumerate() {
            let place = self.layout.side_button(i as i32);
            if !place.is_empty() {
                button.area = place.offset(area.x, area.y);
            }
        }
    }

    fn over_free_part(&mut self, cx: &Context, mouse: [f64; 2]) -> bool {
        self.layout.contains(mouse) && self.layout.slot_under_mouse(cx, mouse).is_none()
    }
    /// Draws it, without what it says.
    pub fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        self.guarded(cx, |shown| {
            shown.layout.draw(cx, draw, mouse);
            if !shown.crashed && allows(&shown.transfer) && shown.over_free_part(cx, mouse) {
                draw_error(cx, draw, &shown.transfer, &shown.layout, mouse);
            }
            for (does, button) in shown.buttons.iter().filter(|(_, button)| button.visible && !button.area.is_empty()) {
                button.draw(cx, draw, mouse);
                let area = button.area;
                match does {
                    Does::Transfer => draw_transfer_extras(cx, draw, &shown.transfer, &shown.layout, area, mouse),
                    Does::Bookmark if button.forced => draw.fill(area.f32(), colors::get(GuiColor::BookmarkedRecipe)),
                    Does::Bookmark => {}
                    Does::Other(other) => other.draw_extras(cx, &shown.layout, draw, area, mouse),
                }
            }
        });
    }
    /// `drawTooltips`: what the button below the mouse says, or how the recipe can be moved.
    pub fn tooltip(&mut self, cx: &Context, mouse: [f64; 2]) -> TooltipBuilder {
        self.guarded(cx, |shown| shown.make_tooltip(cx, mouse)).unwrap_or_default()
    }
    fn make_tooltip(&mut self, cx: &Context, mouse: [f64; 2]) -> TooltipBuilder {
        let mut tooltip = TooltipBuilder::new();
        if let Some((does, button)) = self.buttons.iter().find(|(_, button)| button.is_over(mouse)) {
            match does {
                Does::Transfer => {
                    transfer_tooltip(cx, &mut tooltip, &self.transfer);
                    if allows(&self.transfer) {
                        let left = crate::input::key_name("key.mouse.left");
                        tooltip.add_key_usage(ONCE, left.clone());
                        tooltip.add_key_usage(MAX, Text::translate("jei.key.combo.shift", vec![left]));
                    }
                }
                Does::Bookmark => tooltip.add(Text::translate(if button.forced { "jei.tooltip.bookmarks.recipe.remove" } else { "jei.tooltip.bookmarks.recipe.add" }, vec![])),
                Does::Other(other) => other.tooltip(cx, &self.layout, &mut tooltip),
            }
            return tooltip;
        }
        if !self.crashed && allows(&self.transfer) && self.over_free_part(cx, mouse) {
            for (words, key) in [(ONCE, Key::TransferRecipeGui), (MAX, Key::MaxTransferRecipeGui)] {
                if !key.is_unbound(cx.host) {
                    tooltip.add_key_usage(words, key.name(cx.host));
                }
            }
        }
        tooltip
    }

    fn can_transfer(&self, make: &Making) -> bool {
        !self.crashed && make.menu.is_some_and(|menu| allows(&make.cx.jei.transfers().check(make.cx, menu, &self.layout)))
    }
    fn transfer(&self, make: &Making, max: bool) -> Did {
        let moved = !self.crashed && make.menu.is_some_and(|menu| make.cx.jei.transfers().transfer(make.cx, menu, &self.layout, max));
        if moved { Did::Transferred } else { Did::Nothing }
    }
    fn click(input: &Input) -> Option<Click> {
        let Pressed::Mouse(button) = input.pressed else { return None };
        Some(Click { mouse: input.mouse, button, modifiers: input.modifiers })
    }
    /// Something is pressed. None when it isn't for this recipe.
    pub fn press(&mut self, make: &Making, input: &Input) -> Option<Hold> {
        self.guarded(make.cx, |shown| shown.try_press(make, input)).flatten()
    }
    fn try_press(&mut self, make: &Making, input: &Input) -> Option<Hold> {
        let cx = make.cx;
        if let Some(i) = self.buttons.iter_mut().position(|(_, button)| button.press(input, false)) {
            if let Does::Other(other) = &mut self.buttons[i].0 {
                other.press(cx, &self.layout, true, input.modifiers);
            }
            return Some(Hold::Button(i));
        }
        if !self.layout.contains(input.mouse) {
            return None;
        }
        match (&input.pressed, Self::click(input)) {
            (_, Some(click)) if self.layout.pressed(cx, click) => return Some(Hold::Widget),
            (Pressed::Key(key), _) if self.layout.key(cx, input.mouse, key, input.modifiers) => return Some(Hold::Done),
            _ => {}
        }
        if self.crashed {
            return None;
        }
        if input.is(cx.host, Key::CopyRecipeId) {
            return Some(Hold::Copy);
        }
        let (once, max) = (input.is(cx.host, Key::TransferRecipeGui), input.is(cx.host, Key::MaxTransferRecipeGui));
        ((once || max) && self.layout.slot_under_mouse(cx, input.mouse).is_none() && self.can_transfer(make)).then_some(Hold::Transfer(max))
    }
    /// It is let go. `on`: whether the mouse is still where recipes are.
    pub fn release(&mut self, make: &Making, hold: Hold, input: &Input, on: bool) -> Did {
        self.guarded(make.cx, |shown| shown.try_release(make, hold, input, on)).unwrap_or(Did::Nothing)
    }
    fn try_release(&mut self, make: &Making, hold: Hold, input: &Input, on: bool) -> Did {
        let cx = make.cx;
        if !on {
            self.cancel(hold);
            return Did::Nothing;
        }
        let key = !input.is_mouse();
        match hold {
            Hold::Button(i) => {
                let Some((_, button)) = self.buttons.get_mut(i) else { return Did::Nothing };
                if !button.release(cx, input) {
                    return Did::Nothing;
                }
                match &mut self.buttons[i].0 {
                    Does::Transfer => {
                        let did = self.transfer(make, input.modifiers.bits & 1 != 0);
                        self.update_button(make, i);
                        return did;
                    }
                    Does::Bookmark => return self.bookmark.clone().map_or(Did::Nothing, Did::Toggle),
                    Does::Other(other) => {
                        if other.press(cx, &self.layout, false, input.modifiers) {
                            self.update_button(make, i);
                        }
                    }
                }
            }
            Hold::Widget => match Self::click(input).filter(|_| self.layout.contains(input.mouse)) {
                Some(click) => {
                    self.layout.released(cx, click);
                }
                None => self.layout.cancelled(),
            },
            Hold::Copy if key || self.layout.contains(input.mouse) => return Did::Say(self.copy_id(cx)),
            Hold::Transfer(max) if key || self.over_free_part(cx, input.mouse) => return self.transfer(make, max),
            Hold::Copy | Hold::Transfer(_) | Hold::Done => {}
        }
        Did::Nothing
    }
    /// What was held doesn't count.
    pub fn cancel(&mut self, hold: Hold) {
        match hold {
            Hold::Button(i) => {
                if let Some((_, button)) = self.buttons.get_mut(i) {
                    button.cancel();
                }
            }
            Hold::Widget => self.layout.cancelled(),
            _ => {}
        }
    }
    /// The mouse moves with something of its page held.
    pub fn drag(&mut self, cx: &Context, mouse: [f64; 2], button: i32, modifiers: ClientModifiers, by: [f64; 2]) {
        self.guarded(cx, |shown| shown.layout.dragged(cx, Click { mouse, button, modifiers }, by));
    }
    /// The wheel.
    pub fn scroll(&mut self, cx: &Context, mouse: [f64; 2], by: [f64; 2]) -> bool {
        self.layout.contains(mouse) && self.guarded(cx, |shown| shown.layout.scrolled(cx, mouse, by)).unwrap_or(false)
    }
    /// The mouse moves.
    pub fn moved(&mut self, cx: &Context, mouse: [f64; 2]) {
        if self.layout.contains(mouse) {
            self.guarded(cx, |shown| shown.layout.moved(cx, mouse));
        }
    }
    /// `copyRecipeId`: puts its id on the clipboard, and says so.
    fn copy_id(&self, cx: &Context) -> Text {
        let id = match self.layout.source_recipe_ids() {
            [] => return Text::translate("jei.message.copy.recipe.id.failure", vec![]),
            [id] => id.to_string(),
            several => format!("[{}]", several.iter().map(Identifier::to_string).collect::<Vec<_>>().join(", ")),
        };
        // The kit also checks mods as WebAssembly, which has no clipboard. This one always runs as native code.
        #[cfg(not(target_arch = "wasm32"))]
        cx.host.set_clipboard_text(&id);
        Text::translate("jei.message.copy.recipe.id.success", vec![Text::literal(&id)])
    }
}

enum Order {
    /// As they come. Only some are kept, the newest last.
    Direct { recipes: Vec<AnyRecipe>, made: VecDeque<(usize, Shown)> },
    /// What can be made now comes first, and then by how much of it is there.
    Craftable { ready: Vec<Shown>, left: std::vec::IntoIter<AnyRecipe>, missing: Vec<Shown> },
}

/// `LazyRecipeLayoutList`: the recipes of a page, made when they are needed.
pub struct RecipeList {
    page: Identifier,
    focuses: FocusGroup,
    sorting: [bool; 2],
    menu: Option<MenuRef>,
    order: Order,
}

impl RecipeList {
    /// `sorting`: bookmarked first, and craftable first.
    pub fn new(make: &Making, page: &Identifier, mut recipes: Vec<AnyRecipe>, focuses: &FocusGroup, sorting: [bool; 2], menu: Option<MenuRef>) -> Self {
        let cx = make.cx;
        let bookmark = |recipe: &AnyRecipe| make.bookmarks.of_recipe(cx, page, recipe).cloned();
        let craftable = sorting[1] && make.menu.is_some_and(|menu| cx.jei.transfers().handler(&menu.kind, page).is_some());
        let order = if craftable {
            let mut ready = Vec::new();
            if sorting[0] {
                recipes.retain(|recipe| {
                    let found = bookmark(recipe);
                    if let Some(found) = &found {
                        ready.push(Shown::of_recipe(make, page, recipe, focuses, Some(found.clone())));
                    }
                    found.is_none()
                });
            }
            Order::Craftable { ready, left: recipes.into_iter(), missing: Vec::new() }
        } else {
            if sorting[0] && !make.bookmarks.is_empty() {
                recipes.sort_by_cached_key(|recipe| bookmark(recipe).is_none());
            }
            Order::Direct { recipes, made: VecDeque::new() }
        };
        Self { page: page.clone(), focuses: focuses.clone(), sorting, menu, order }
    }
    /// Whether it was made for this.
    pub fn is_for(&self, page: &Identifier, sorting: [bool; 2], menu: &Option<MenuRef>) -> bool {
        self.page == *page && self.sorting == sorting && self.menu == *menu
    }
    /// `calculateNextResult`.
    fn find_next(&mut self, make: &Making) -> bool {
        let Order::Craftable { ready, left, missing } = &mut self.order else { return false };
        for recipe in left.by_ref() {
            let shown = Shown::of_recipe(make, &self.page, &recipe, &self.focuses, None);
            if shown.missing() == Some(0) {
                ready.push(shown);
                return true;
            }
            missing.push(shown);
        }
        missing.sort_by_key(Shown::rank);
        let any = !missing.is_empty();
        ready.append(missing);
        any
    }
    /// Makes these, so that [`Self::get`] has them.
    pub fn make(&mut self, make: &Making, range: Range<usize>) {
        if let Order::Direct { recipes, made } = &mut self.order {
            for (i, recipe) in recipes.iter().enumerate().take(range.end).skip(range.start) {
                if !made.iter().any(|(at, _)| *at == i) {
                    made.push_back((i, Shown::of_recipe(make, &self.page, recipe, &self.focuses, None)));
                }
            }
            while made.len() > MOST_KEPT.max(range.len()) {
                let Some(old) = made.iter().position(|(at, _)| !range.contains(at)) else { break };
                made.remove(old);
            }
            return;
        }
        while matches!(&self.order, Order::Craftable { ready, .. } if ready.len() < range.end) && self.find_next(make) {}
    }
    /// One that was made.
    pub fn get(&mut self, index: usize) -> Option<&mut Shown> {
        match &mut self.order {
            Order::Direct { made, .. } => made.iter_mut().find(|(at, _)| *at == index).map(|(_, shown)| shown),
            Order::Craftable { ready, .. } => ready.get_mut(index),
        }
    }
    /// How big the first one is, with its buttons.
    pub fn first_size(&mut self, make: &Making) -> Option<[i32; 2]> {
        self.make(make, 0..1);
        self.get(0).map(|first| [first.width(), first.layout.area_with_border().h])
    }
    /// 20 times a second: looks for one more that can be made.
    pub fn tick(&mut self, make: &Making) {
        self.find_next(make);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Player, jei};

    struct Wrong(TransferErrorType);
    impl TransferError for Wrong {
        fn kind(&self) -> TransferErrorType {
            self.0
        }
        fn tooltip(&self, _: &Context, tooltip: &mut TooltipBuilder) {
            tooltip.add(Text::literal("Partial transfer"));
        }
    }

    #[test]
    fn the_button_shows_what_the_player_can_help() {
        let look = |result: TransferResult| {
            let mut button = IconButton::default();
            update_transfer_button(&mut button, &result);
            (button.active, button.visible)
        };
        assert_eq!(look(Ok(())), (true, true));
        assert_eq!(look(Err(Box::new(Wrong(TransferErrorType::Cosmetic)))), (true, true));
        assert_eq!(look(Err(Box::new(Wrong(TransferErrorType::UserFacing)))), (false, true));
        assert_eq!(look(Err(internal_error())), (false, false));
    }

    #[test]
    fn the_words_come_from_the_error() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let words = |result: TransferResult| {
            let mut tooltip = TooltipBuilder::default();
            transfer_tooltip(&cx, &mut tooltip, &result);
            format!("{:?}", tooltip.lines.iter().map(|line| if let TooltipLine::Text(text) = line { text.clone() } else { Text::default() }).collect::<Vec<_>>())
        };
        let list = |text: Text| format!("{:?}", [text]);
        assert_eq!(words(Err(Box::new(Wrong(TransferErrorType::Cosmetic)))), list(Text::literal("Partial transfer")));
        assert_eq!(words(Ok(())), list(Text::translate("jei.tooltip.transfer", vec![])));
    }
}
