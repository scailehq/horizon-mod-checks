//! What JEI says at something in its lists, and the recipe of a bookmark in it:
//! `IngredientGridTooltipHelper`, `RecipeBookmarkElement`, `PreviewTooltipComponent` and
//! `BookmarkPreviewTooltip`.
use super::element::{Bookmark, Element, Kept};
use super::sides::{List, Sides};
use crate::api::*;
use crate::config::{self, SearchMode};
use crate::gui::grid_tooltip::IngredientSummary;
use crate::gui::icon_button::IconButton;
use crate::gui::pinned::Frame;
use crate::input::{Input, Key, Pressed};
use crate::window::shown::{MAX, ONCE, allows, draw_error, draw_transfer_extras, transfer_tooltip, update_transfer_button};
use crate::window::slot_element;
use mod_api::{CursorShape, DrawContext, Text};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// How long an answer about moving the recipe counts, in milliseconds.
const CHECK: u64 = 2000;

/// A recipe in a tooltip.
struct State {
    layout: RecipeLayout,
    transfer: TransferResult,
    checked: Option<u64>,
    /// The mouse and the least width, while the tooltip stays.
    live: Option<([f64; 2], i32)>,
}

struct Preview(Mutex<State>);

impl Preview {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl TooltipComponent for Preview {
    fn size(&self, _: &Context) -> [i32; 2] {
        let state = self.state();
        let area = state.layout.area();
        [(area.w + 4).max(state.live.map_or(0, |live| live.1)), area.h + 10]
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: f32, y: f32) {
        let state = &mut *self.state();
        let corner = [x as i32 + 2, y as i32 + 5];
        state.layout.set_position(corner[0], corner[1]);
        let mouse = state.live.map_or(corner.map(f64::from), |live| live.0);
        state.layout.draw(cx, draw, mouse);
        if state.live.is_none() {
            draw_error(cx, draw, &state.transfer, &state.layout, mouse);
        }
    }
}

/// What was made for a bookmarked recipe.
struct Made {
    bookmark: Arc<Bookmark>,
    preview: Option<Arc<Preview>>,
    summary: Option<Arc<IngredientSummary>>,
}

/// The recipes of bookmarks that were looked at.
#[derive(Default)]
pub struct Previews(Vec<Made>);

impl Previews {
    fn of(&mut self, cx: &Context, bookmark: &Arc<Bookmark>) -> &mut Made {
        let at = self.0.iter().position(|made| Arc::ptr_eq(&made.bookmark, bookmark)).unwrap_or_else(|| {
            let layout = bookmark.recipe().and_then(|(page, recipe, _)| cx.jei.recipes().layout_on(cx, page, recipe, &FocusGroup::EMPTY, Scalable::new("jei:recipe_preview_background_v2"), 4));
            let preview = layout.map(|layout| Arc::new(Preview(Mutex::new(State { layout, transfer: Ok(()), checked: None, live: None }))));
            self.0.push(Made { bookmark: bookmark.clone(), preview, summary: None });
            self.0.len() - 1
        });
        &mut self.0[at]
    }
    /// 20 times a second: the slots change, and what is gone is forgotten.
    pub fn tick(&mut self, cx: &Context, sides: &Sides) {
        self.0.retain(|made| Arc::strong_count(&made.bookmark) > 1);
        for made in &self.0 {
            let seen = sides.kept_in_sight().any(|element| element.bookmark().is_some_and(|bookmark| Arc::ptr_eq(bookmark, &made.bookmark)));
            if let Some(preview) = made.preview.as_ref().filter(|_| seen) {
                preview.state().layout.tick(cx);
            }
        }
    }
}

/// What the tooltips need.
pub struct Tips<'a> {
    /// The recipes that were made for them.
    pub previews: &'a mut Previews,
    /// The window of the game that is open, if the player looks at that.
    pub menu: Option<&'a Menu>,
}

impl Tips<'_> {
    /// `IElement.getTooltip`. `items`: it is in the list of all ingredients.
    pub fn of(&mut self, cx: &Context, element: &Element, items: bool) -> TooltipBuilder {
        let mut tooltip = TooltipBuilder::new();
        if let Some(bookmark) = element.bookmark().filter(|bookmark| bookmark.recipe().is_some()) {
            self.recipe(cx, &mut tooltip, bookmark, false);
        } else {
            ingredient(cx, &mut tooltip, &element.ingredient);
        }
        if items {
            creative_tabs(cx, &mut tooltip, &element.ingredient);
        }
        tooltip
    }
    /// `RecipeBookmarkElement.getTooltip`.
    fn recipe(&mut self, cx: &Context, tooltip: &mut TooltipBuilder, bookmark: &Arc<Bookmark>, pinned: bool) {
        let mut more = TooltipBuilder::new();
        let previewed = self.features(cx, &mut more, bookmark, pinned);
        let ingredient = &bookmark.ingredient;
        if let Kept::Recipe { page, recipe, shows_output: true, .. } = &bookmark.kept
            && let Some(id) = cx.jei.recipes().category(page).and_then(|category| category.identifier(recipe))
            && let Some(helper) = cx.jei.ingredients().helper(&ingredient.ty())
            && helper.identifier(cx.host, ingredient).namespace() != id.namespace()
        {
            tooltip.add(colored(Text::translate("jei.tooltip.recipe.by", vec![cx.jei.mod_names().formatted(cx.host, id.namespace())]), "gray"));
            tooltip.add(Text::literal(""));
        }
        cx.jei.ingredients().tooltip(cx.host, tooltip, ingredient);
        let pause = Key::PauseRecipeCycling;
        if previewed && !pinned && !pause.is_unbound(cx.host) {
            more.add_key_usage("jei.tooltip.bookmarks.preview.pin.usage", pause.name(cx.host));
        }
        if pinned {
            tooltip.lines.append(&mut more.lines);
        } else {
            tooltip.add_footer(more);
        }
    }
    /// `addBookmarkTooltipFeaturesIfEnabled`. True when the recipe is in it.
    fn features(&mut self, cx: &Context, tooltip: &mut TooltipBuilder, bookmark: &Arc<Bookmark>, pinned: bool) -> bool {
        let list = &config::get().bookmark_list;
        let transfer = if pinned { Vec::new() } else { self.transfer_keys(cx, bookmark) };
        if !list.preview && !list.ingredients && transfer.is_empty() {
            return false;
        }
        let pause = Key::PauseRecipeCycling;
        if !pinned && list.hold_shift {
            if pause.is_unbound(cx.host) {
                return false;
            }
            if !cx.jei.pause_key().is_down() {
                tooltip.add_key_usage("jei.tooltip.bookmarks.tooltips.usage", pause.name(cx.host));
                return false;
            }
        }
        let menu = self.menu;
        let made = self.previews.of(cx, bookmark);
        if let Some(preview) = &made.preview {
            if list.preview {
                if !pinned {
                    let state = &mut *preview.state();
                    state.live = None;
                    let now = cx.host.millis();
                    if state.checked.is_none_or(|then| now.saturating_sub(then) >= CHECK) {
                        state.checked = Some(now);
                        state.transfer = menu.map_or(Ok(()), |menu| cx.jei.transfers().check(cx, menu, &state.layout));
                    }
                }
                tooltip.lines.push(TooltipLine::Component(preview.clone()));
            }
            if list.ingredients {
                let summary = made.summary.get_or_insert_with(|| {
                    let mut state = preview.state();
                    let shown: Vec<_> = state.layout.slots_mut().iter_mut().filter(|slot| slot.role() == Role::Input).filter_map(|slot| slot.displayed(cx)).collect();
                    Arc::new(IngredientSummary::new(cx, shown))
                });
                tooltip.lines.push(TooltipLine::Component(summary.clone()));
            }
        }
        let previewed = list.preview && made.preview.is_some();
        tooltip.lines.extend(transfer);
        previewed
    }
    /// `createTransferComponents`: the keys that move the recipe into the open window.
    fn transfer_keys(&mut self, cx: &Context, bookmark: &Arc<Bookmark>) -> Vec<TooltipLine> {
        let mut keys = TooltipBuilder::new();
        if self.menu.is_some() && self.can_transfer(cx, bookmark, true) {
            for (words, key) in [(ONCE, Key::TransferRecipeBookmark), (MAX, Key::MaxTransferRecipeBookmark)] {
                if !key.is_unbound(cx.host) {
                    keys.add_key_usage(words, key.name(cx.host));
                }
            }
        }
        keys.lines
    }
    /// Whether the recipe can be moved into the open window. `unknown`: when it can't be shown.
    fn can_transfer(&mut self, cx: &Context, bookmark: &Arc<Bookmark>, unknown: bool) -> bool {
        let Some(menu) = self.menu else { return false };
        match &self.previews.of(cx, bookmark).preview {
            Some(preview) => allows(&cx.jei.transfers().check(cx, menu, &preview.state().layout)),
            None => unknown,
        }
    }
    /// `prepareAction`: whether this input moves the recipe of a bookmark. True: as often as it goes.
    pub fn transfer_for(&mut self, cx: &Context, element: &Element, input: &Input) -> Option<bool> {
        let (once, max) = (input.is(cx.host, Key::TransferRecipeBookmark), input.is(cx.host, Key::MaxTransferRecipeBookmark));
        let bookmark = element.bookmark().filter(|bookmark| (once || max) && bookmark.recipe().is_some())?;
        self.can_transfer(cx, bookmark, false).then_some(max)
    }
    /// Moves the recipe of a bookmark.
    pub fn transfer(&mut self, cx: &Context, element: &Element, max: bool) {
        if let (Some(menu), Some(bookmark)) = (self.menu, element.bookmark())
            && let Some(preview) = &self.previews.of(cx, bookmark).preview
        {
            cx.jei.transfers().transfer(cx, menu, &preview.state().layout, max);
        }
    }
}

/// `getIngredientTooltip`.
fn ingredient(cx: &Context, tooltip: &mut TooltipBuilder, ingredient: &TypedIngredient) {
    let ingredients = cx.jei.ingredients();
    ingredients.tooltip(cx.host, tooltip, ingredient);
    let search = &config::get().search;
    let words = |key: &str| Text::translate(key, vec![]);
    if search.color != SearchMode::Disabled
        && let Some(helper) = ingredients.helper(&ingredient.ty())
    {
        let known = config::colors();
        let names: Vec<String> = helper.colors(cx.host, ingredient).into_iter().map(|color| crate::color::closest_name(&known.colors.search_colors, color)).collect();
        let names = names.join(", ");
        if !names.is_empty() {
            tooltip.add(colored(Text::translate("jei.tooltip.item.colors", vec![Text::literal(&names)]), "gray"));
        }
    }
    if search.ingredient_aliases {
        let aliases = ingredients.aliases(cx.host, ingredient);
        if !aliases.is_empty() {
            tooltip.add(Text::literal(""));
            tooltip.add(colored(words("jei.tooltip.item.search.aliases"), "gray"));
            tooltip.add_all(aliases.iter().map(|alias| colored(Text::literal(format!("• {alias}")), "gray")));
        }
    }
    if cx.jei.edit_mode() {
        tooltip.add(Text::literal(""));
        tooltip.add(colored(words("gui.jei.editMode.description"), "dark_green"));
        tooltip.add_key_usage("gui.jei.editMode.description.hide", Key::ToggleHideIngredient.name(cx.host));
        tooltip.add_key_usage("gui.jei.editMode.description.hide.wild", Key::ToggleWildcardHideIngredient.name(cx.host));
    }
}

/// `addCreativeTabs`.
fn creative_tabs(cx: &Context, tooltip: &mut TooltipBuilder, ingredient: &TypedIngredient) {
    let Some(stack) = ingredient.item().filter(|_| config::get().tooltips.creative_tabs) else { return };
    for tab in crate::ingredients::item_list::category_tabs(cx.host) {
        if tab.display_items.iter().any(|item| item.is_stackable_with(stack)) {
            tooltip.add(colored(Text::literal(&tab.display_name), "blue"));
        }
    }
}

/// What is held of the recipe that stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The button that moves it.
    Button,
    /// A slot. True: how to make it, and not what it's for.
    Slot(usize, bool),
    /// Nothing, but the click isn't for anything below it either.
    Nothing,
}

/// The recipe of a bookmark that stays while the key is held.
pub struct Pinned {
    element: Element,
    list: List,
    preview: Arc<Preview>,
    button: IconButton,
    transfer: TransferResult,
    /// It was moved once: from now on as often as it goes.
    moved: bool,
    frame: Frame,
}

impl Pinned {
    /// Opens for what the mouse is on, if that is a recipe.
    fn open(cx: &Context, sides: &Sides, tips: &mut Tips, mouse: [f64; 2]) -> Option<Self> {
        if !config::get().bookmark_list.preview || Key::PauseRecipeCycling.is_unbound(cx.host) {
            return None;
        }
        let (list, element) = sides.previewable(mouse)?;
        let bookmark = element.bookmark().filter(|bookmark| bookmark.recipe().is_some())?;
        let preview = tips.previews.of(cx, bookmark).preview.clone()?;
        let mut pinned = Self { list, preview, button: IconButton::new(Arc::new(Sprite::new("jei:icons/recipe_transfer", 7, 7))), transfer: Err(internal_error()), moved: false, frame: Frame::new(mouse), element };
        pinned.look_at_button(cx, tips.menu);
        Some(pinned)
    }
    /// `BookmarkPreviewTooltipController.update`: opens it, closes it, or keeps it up to date.
    pub fn update(this: &mut Option<Self>, cx: &Context, sides: &Sides, tips: &mut Tips, mouse: [f64; 2]) {
        if !cx.jei.pause_key().is_down() || !sides.shows(cx.host, List::Bookmarks) {
            *this = None;
        } else if let Some(pinned) = this {
            if sides.still_has(cx.host, pinned.list, &pinned.element) {
                pinned.look_at_button(cx, tips.menu);
            } else {
                *this = None;
            }
        } else {
            *this = Self::open(cx, sides, tips, mouse);
        }
    }
    fn look_at_button(&mut self, cx: &Context, menu: Option<&Menu>) {
        self.transfer = menu.map_or_else(|| Err(internal_error()), |menu| cx.jei.transfers().check(cx, menu, &self.preview.state().layout));
        update_transfer_button(&mut self.button, &self.transfer);
    }
    /// Whether the mouse is on it.
    pub fn is_over(&self, mouse: [f64; 2]) -> bool {
        self.frame.is_over(mouse) || self.button.is_over(mouse)
    }
    /// Draws it above everything.
    pub fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, tips: &mut Tips, mouse: [f64; 2]) {
        let mouse = mouse.map(f64::floor);
        let mut tooltip = TooltipBuilder::new();
        if let Some(bookmark) = self.element.bookmark() {
            tips.recipe(cx, &mut tooltip, bookmark, true);
        }
        {
            let state = &mut *self.preview.state();
            let width = if self.button.visible { 2 + state.layout.side_button(0).right() } else { 0 };
            state.live = Some((mouse, width));
        }
        self.frame.draw(cx, draw, tooltip);
        let state = &mut *self.preview.state();
        let area = state.layout.area();
        self.button.area = if self.button.visible { state.layout.side_button(0).offset(area.x, area.y) } else { Rect::default() };
        self.button.draw(cx, draw, mouse);
        if !self.button.area.is_empty() {
            draw_transfer_extras(cx, draw, &self.transfer, &state.layout, self.button.area, mouse);
        }
        let at = mouse.map(|at| at as i32);
        state.layout.tooltip(cx, mouse).show(cx, at);
        if self.button.is_over(mouse) {
            let mut tooltip = TooltipBuilder::new();
            transfer_tooltip(cx, &mut tooltip, &self.transfer);
            tooltip.show(cx, at);
        }
        if self.is_over(mouse) {
            let hand = self.button.is_over(mouse) || state.layout.slot_under_mouse(cx, mouse).is_some();
            draw.request_cursor(if hand { CursorShape::PointingHand } else { CursorShape::Arrow });
        }
    }
    /// What a key or a click looks up there.
    pub fn element_under(&self, cx: &Context, mouse: [f64; 2]) -> Option<(usize, Element)> {
        let state = &mut *self.preview.state();
        let slot = state.layout.slot_under_mouse(cx, mouse)?.slot;
        slot_element(cx, &mut state.layout.slots_mut()[slot], true).map(|element| (slot, element))
    }
    /// Something is pressed. None when it isn't for this.
    pub fn press(&mut self, cx: &Context, input: &Input) -> Option<Hold> {
        if self.button.press(input, false) {
            return Some(Hold::Button);
        }
        let make = match input.pressed {
            Pressed::Mouse(0) => true,
            Pressed::Mouse(1) => false,
            _ => return None,
        };
        self.is_over(input.mouse).then(|| self.element_under(cx, input.mouse).map_or(Hold::Nothing, |(slot, _)| Hold::Slot(slot, make)))
    }
    /// It is let go. Gives what is to be looked up; then this closes.
    pub fn release(&mut self, cx: &Context, menu: Option<&Menu>, hold: Hold, input: &Input) -> Option<(Element, bool)> {
        match hold {
            Hold::Nothing => {}
            Hold::Button => {
                if self.button.release(cx, input)
                    && let Some(menu) = menu
                    && cx.jei.transfers().transfer(cx, menu, &self.preview.state().layout, self.moved)
                {
                    self.moved = true;
                    self.look_at_button(cx, Some(menu));
                }
            }
            Hold::Slot(slot, make) => return self.element_under(cx, input.mouse).filter(|(under, _)| *under == slot).map(|(_, element)| (element, make)),
        }
        None
    }
    /// What was held doesn't count.
    pub fn cancel(&mut self) {
        self.button.cancel();
    }
}
