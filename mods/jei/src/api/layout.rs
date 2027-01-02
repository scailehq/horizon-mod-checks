//! A recipe on the screen: `IRecipeLayoutBuilder`, `IRecipeExtrasBuilder` and `RecipeLayout`.
use super::*;
use crate::ingredients::{self, SlotIngredient};
use crate::log;
use mod_api::ClientModifiers;
use mod_api::{DrawContext, Identifier, Text};
use std::any::Any;
use std::collections::BTreeSet;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// What a recipe's page is made with, and what is read from it to look recipes up.
pub struct LayoutBuilder<'a> {
    cx: Context<'a>,
    slots: Vec<SlotBuilder<'a>>,
    links: Vec<Vec<usize>>,
    /// Only these roles are asked for.
    roles: Option<&'a [Role]>,
    output_tooltip: Option<Arc<OutputTooltip>>,
    shapeless: Option<Option<[i32; 2]>>,
    transfer_button: Option<[i32; 2]>,
}

impl<'a> LayoutBuilder<'a> {
    fn new(cx: Context<'a>, roles: Option<&'a [Role]>) -> Self {
        Self { cx, slots: Vec::new(), links: Vec::new(), roles, output_tooltip: None, shapeless: None, transfer_button: None }
    }
    /// Adds a slot. Its place comes with [`SlotBuilder::position`].
    pub fn slot(&mut self, role: Role) -> &mut SlotBuilder<'a> {
        let slot = self.push(role, true);
        if role == Role::Output
            && let Some(tooltip) = slot.1
        {
            slot.0.tooltip(move |cx, slot, lines| tooltip.add(cx, slot, lines));
        }
        slot.0
    }
    fn push(&mut self, role: Role, visible: bool) -> (&mut SlotBuilder<'a>, Option<Arc<OutputTooltip>>) {
        let mut slot = SlotBuilder::new(self.cx, self.slots.len(), role, visible);
        slot.ignored = self.roles.is_some_and(|roles| !roles.contains(&role));
        self.slots.push(slot);
        (self.slots.last_mut().expect("just added"), self.output_tooltip.clone())
    }
    /// A slot for something that is used up.
    pub fn input(&mut self, x: i32, y: i32) -> &mut SlotBuilder<'a> {
        self.slot(Role::Input).position(x, y)
    }
    /// A slot for something that is made.
    pub fn output(&mut self, x: i32, y: i32) -> &mut SlotBuilder<'a> {
        self.slot(Role::Output).position(x, y)
    }
    /// Ingredients that aren't shown, but find the recipe when they are looked up.
    pub fn invisible(&mut self, role: Role) -> &mut SlotBuilder<'a> {
        self.push(role, false).0
    }
    /// Links slots, so that the first of each show together, the second of each, and so on. They
    /// must have equally many.
    pub fn link(&mut self, slots: &[SlotId]) {
        let linked: Vec<usize> = slots.iter().map(|slot| slot.0).filter(|slot| !self.slots[*slot].ignored).collect();
        let counts: Vec<usize> = linked.iter().map(|slot| self.slots[*slot].all.len()).collect();
        assert!(counts.windows(2).all(|two| two[0] == two[1]), "All slots must have the same number of ingredients in order to create a focus link. {counts:?}");
        if !linked.is_empty() {
            self.links.push(linked);
        }
    }
    /// Shows that the places of the ingredients don't matter.
    pub fn shapeless(&mut self) {
        self.shapeless = Some(None);
    }
    /// The same, with the sign at this place.
    pub fn shapeless_at(&mut self, x: i32, y: i32) {
        self.shapeless = Some((x >= 0 && y >= 0).then_some([x, y]));
    }
    /// Moves the button that puts the ingredients in place.
    pub fn move_transfer_button(&mut self, x: i32, y: i32) {
        self.transfer_button = (x >= 0 && y >= 0).then_some([x, y]);
    }
    /// A slot that was added before.
    pub fn at(&mut self, slot: SlotId) -> &mut SlotBuilder<'a> {
        &mut self.slots[slot.0]
    }
    fn link_of(&self, link: &[usize]) -> FocusLink {
        FocusLink(link.iter().map(|slot| (self.slots[*slot].role, self.slots[*slot].all.clone())).collect())
    }
}

/// Slots that show together (`RecipeIngredientSupplier.FocusLink`).
#[derive(Clone, Debug)]
pub(crate) struct FocusLink(pub Vec<(Role, Vec<Option<SlotIngredient>>)>);

impl FocusLink {
    /// `getVisibleIngredientIndexes`: which numbers can be shown. Empty is all of them; `None` is that
    /// the whole recipe can't be shown.
    pub fn visible(&self, cx: &Context, focuses: &FocusGroup) -> Option<BTreeSet<usize>> {
        let mut found = BTreeSet::new();
        for (role, all) in &self.0 {
            found.extend(ingredients::matches(cx, all, focuses, *role));
        }
        let focused = !found.is_empty();
        let count = self.0.first().map_or(0, |slot| slot.1.len());
        let candidates = if focused { found } else { (0..count).collect() };
        let is_visible = |(role, all): &(Role, Vec<Option<SlotIngredient>>), index: usize| match all.get(index) {
            None => false,
            Some(None) => true,
            Some(slot) => {
                let focuses: Vec<_> = focuses.of(*role).map(|focus| &focus.value).collect();
                ingredients::expand(cx, std::slice::from_ref(slot), &focuses)
                    .iter()
                    .any(|slot| slot.as_ref().is_none_or(|slot| cx.jei.ingredients().is_visible(cx, &slot.ingredient, UidContext::Recipe)))
            }
        };
        let visible: BTreeSet<usize> = candidates.iter().copied().filter(|index| self.0.iter().all(|slot| is_visible(slot, *index))).collect();
        if visible.is_empty() && !candidates.is_empty() {
            return None;
        }
        Some(if !focused && visible == candidates { BTreeSet::new() } else { visible })
    }
}

/// The ingredients of a recipe by what they do, to look it up (`RecipeIngredientSupplier`).
#[derive(Clone, Debug, Default)]
pub struct RecipeIngredients {
    pub(crate) slots: Vec<(Role, SlotIngredient)>,
    pub(crate) links: Vec<FocusLink>,
}

impl RecipeIngredients {
    /// Those with this role (`getIngredients`).
    pub fn of(&self, role: Role) -> impl Iterator<Item = &TypedIngredient> {
        self.slots.iter().filter(move |slot| slot.0 == role).map(|slot| &slot.1.ingredient)
    }
    /// `IngredientSupplierHelper`: what a category says of a recipe, for these roles. A category that
    /// fails has none.
    pub(crate) fn collect(cx: &Context, category: &dyn AnyCategory, recipe: &AnyRecipe, roles: &[Role]) -> Self {
        log::guard(
            || format!("Found a broken recipe, failed to set_recipe with the recipe category: {}", describe(category, recipe)),
            || {
                let mut builder = LayoutBuilder::new(*cx, Some(roles));
                category.set_recipe(cx, &mut builder, recipe, &FocusGroup::default());
                let links = builder.links.iter().map(|link| builder.link_of(link)).collect();
                let slots = builder.slots.into_iter().flat_map(|slot| slot.all.into_iter().flatten().map(move |ingredient| (slot.role, ingredient))).collect();
                Self { slots, links }
            },
        )
        .unwrap_or_default()
    }
}

/// `ErrorUtil.getRecipeInfo`: which recipe this is, for the log.
pub(crate) fn describe(category: &dyn AnyCategory, recipe: &AnyRecipe) -> String {
    let id = log::guard(|| "recipe without a name".into(), || category.identifier(recipe)).flatten();
    format!("{} {}", category.uid(), id.map_or_else(|| "(no name)".into(), |id| id.to_string()))
}

/// `OutputSlotTooltipCallback`: whose recipe it is, when not the mod's that the item is from.
struct OutputTooltip {
    id: Option<Identifier>,
    sources: Vec<Identifier>,
    category: Identifier,
}

impl OutputTooltip {
    fn add(&self, cx: &Context, slot: &RecipeSlot, tooltip: &mut TooltipBuilder) {
        let Some(shown) = slot.displayed(cx) else { return };
        if let Some(id) = &self.id
            && id.namespace() != self.category.namespace()
            && cx.jei.mod_names().shown(cx.host)
            && let Some(helper) = cx.jei.ingredients().helper(&shown.ty())
            && helper.display_mod_id(cx.host, &shown) != id.namespace()
        {
            let name = cx.jei.mod_names().formatted(cx.host, id.namespace());
            tooltip.add(colored(Text::translate("jei.tooltip.recipe.by", vec![name]), "gray"));
        }
        if cx.host.gui_options().advanced_item_tooltips || cx.host.modifiers().shift() {
            for id in &self.sources {
                tooltip.add(colored(Text::translate("jei.tooltip.recipe.id", vec![Text::literal(id.to_string())]), "dark_gray"));
            }
        }
    }
}

/// A slot below the mouse (`RecipeSlotUnderMouse`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotUnderMouse {
    /// Its number in [`RecipeLayout::slots`].
    pub slot: usize,
    /// What its own place counts from.
    pub offset: [i32; 2],
}

/// The side buttons of a recipe, and the room between them.
const BUTTON: i32 = 13;
const BUTTON_ROOM: i32 = 2;
/// The box around a recipe is this much larger.
pub(crate) const BORDER: i32 = 4;

/// A recipe on the screen.
pub struct RecipeLayout {
    category: Arc<dyn AnyCategory>,
    decorators: Vec<Arc<dyn AnyDecorator>>,
    recipe: AnyRecipe,
    focuses: FocusGroup,
    source_ids: Vec<Identifier>,
    slots: Vec<RecipeSlot>,
    /// Those that a widget draws.
    claimed: Vec<bool>,
    pictures: Vec<PlacedPicture>,
    widgets: Vec<Box<dyn RecipeWidget>>,
    /// The widget that a mouse button went down on.
    held: Option<usize>,
    background: Option<Scalable>,
    padding: i32,
    area: Rect,
    button: Option<[i32; 2]>,
    shapeless: Option<Rect>,
    index: Arc<AtomicUsize>,
    ticks: u32,
    extras_made: bool,
    /// Only says that the recipe can't be shown. Its page isn't asked for anything any more.
    crashed: bool,
}

impl RecipeLayout {
    /// `createRecipeLayoutDrawable`: `None` when what the player hid leaves nothing to show, or when
    /// the category fails.
    pub(crate) fn new(
        cx: &Context, category: &Arc<dyn AnyCategory>, decorators: Vec<Arc<dyn AnyDecorator>>, recipe: &AnyRecipe, focuses: &FocusGroup, background: Option<Scalable>, padding: i32,
    ) -> Option<Self> {
        log::guard(|| format!("Recipe crashed during Recipe Layout creation: {}", describe(&**category, recipe)), || Self::build(cx, category, decorators, recipe, focuses, background, padding)).flatten()
    }
    /// The background and its border that a category wants.
    pub(crate) fn background_of(category: &dyn AnyCategory) -> (Option<Scalable>, i32) {
        if category.needs_border() { (Some(pictures::recipe_background()), BORDER) } else { (None, 0) }
    }
    fn build(
        cx: &Context, category: &Arc<dyn AnyCategory>, decorators: Vec<Arc<dyn AnyDecorator>>, recipe: &AnyRecipe, focuses: &FocusGroup, background: Option<Scalable>, padding: i32,
    ) -> Option<Self> {
        let mut source_ids = category.source_recipe_ids(cx, recipe);
        for decorator in &decorators {
            decorator.source_recipe_ids(&mut source_ids, recipe);
        }
        let id = category.identifier(recipe);
        let mut builder = LayoutBuilder::new(*cx, None);
        if id.is_some() || !source_ids.is_empty() {
            builder.output_tooltip = Some(Arc::new(OutputTooltip { id, sources: source_ids.clone(), category: category.uid() }));
        }
        category.set_recipe(cx, &mut builder, recipe, focuses);

        let mut only: Vec<Option<BTreeSet<usize>>> = vec![None; builder.slots.len()];
        for link in &builder.links {
            let visible = builder.link_of(link).visible(cx, focuses)?;
            for slot in link {
                only[*slot] = Some(visible.clone());
            }
        }
        let index = Arc::new(AtomicUsize::new((RandomState::new().hash_one(0) % Cycler::START as u64) as usize));
        let slots: Vec<_> = builder
            .slots
            .into_iter()
            .zip(only)
            .filter(|(slot, _)| slot.visible)
            .enumerate()
            .map(|(place, (mut slot, linked))| {
                // From here on the slots without a place don't count.
                slot.index = place;
                slot.summary = linked.is_none() && slot.role == Role::Output;
                let only = linked.unwrap_or_else(|| slot.matches(focuses));
                slot.build(&only, focuses, Cycler::Shared(index.clone()))
            })
            .collect();
        let [w, h] = category.size();
        let mut layout = Self::empty(category, decorators, recipe, focuses, Rect::new(0, 0, w, h), background, padding);
        layout.source_ids = source_ids;
        layout.claimed = vec![false; slots.len()];
        layout.slots = slots;
        layout.index = index;
        layout.button = Some(builder.transfer_button.unwrap_or([w + padding + BUTTON_ROOM, h + padding - BUTTON]));
        layout.shapeless = builder.shapeless.map(|at| {
            let [x, y] = at.unwrap_or([w - SHAPELESS, 0]);
            Rect::new(x, y, SHAPELESS, SHAPELESS)
        });
        layout.category.on_displayed_update(cx, &layout.recipe, &mut layout.slots, &layout.focuses);
        layout.settle();
        Some(layout)
    }
    fn empty(
        category: &Arc<dyn AnyCategory>, decorators: Vec<Arc<dyn AnyDecorator>>, recipe: &AnyRecipe, focuses: &FocusGroup, area: Rect, background: Option<Scalable>, padding: i32,
    ) -> Self {
        Self {
            category: category.clone(),
            decorators,
            recipe: recipe.clone(),
            focuses: focuses.clone(),
            source_ids: Vec::new(),
            slots: Vec::new(),
            claimed: Vec::new(),
            pictures: Vec::new(),
            widgets: Vec::new(),
            held: None,
            background,
            padding,
            area,
            button: None,
            shapeless: None,
            index: Arc::default(),
            ticks: 0,
            extras_made: false,
            crashed: false,
        }
    }
    /// `RecipeLayoutDrawableErrored`: a page that says the recipe can't be shown.
    pub(crate) fn crashed(cx: &Context, category: &Arc<dyn AnyCategory>, recipe: &AnyRecipe, background: Option<Scalable>, padding: i32) -> Self {
        let [w, h] = category.size();
        let area = Rect::new(0, 0, w.max(100), h);
        let mut layout = Self::empty(category, Vec::new(), recipe, &FocusGroup::default(), area, background, padding);
        let id = log::guard(|| "recipe without a name".into(), || category.identifier(recipe)).flatten();
        let mut lines = vec![colored(Text::translate("gui.jei.category.recipe.crashed", Vec::new()), "red")];
        lines.extend(id.map(|id| colored(Text::literal(id.to_string()), "gray")));
        lines.push(Text::literal(""));
        lines.push(colored(Text::literal(category.uid().to_string()), "gray"));
        let mut words = ScrollBox::new(area);
        words.text(cx, &lines);
        layout.widgets.push(Box::new(words));
        layout.extras_made = true;
        layout.crashed = true;
        layout.source_ids = log::guard(|| "recipe without sources".into(), || category.source_recipe_ids(cx, recipe)).unwrap_or_default();
        layout
    }
    /// Changes made while the slots were told of are part of that.
    fn settle(&mut self) {
        for slot in &mut self.slots {
            slot.overrides_changed = false;
        }
    }
    fn make_extras(&mut self, cx: &Context) {
        if std::mem::replace(&mut self.extras_made, true) {
            return;
        }
        let (category, recipe, focuses) = (self.category.clone(), self.recipe.clone(), self.focuses.clone());
        category.create_extras(cx, &mut Extras { cx: *cx, layout: self }, &recipe, &focuses);
    }

    /// Its page.
    pub fn category(&self) -> &Arc<dyn AnyCategory> {
        &self.category
    }
    /// The recipe.
    pub fn recipe(&self) -> &AnyRecipe {
        &self.recipe
    }
    /// The recipes of the game that it was made from.
    pub fn source_recipe_ids(&self) -> &[Identifier] {
        &self.source_ids
    }
    /// Its slots.
    pub fn slots(&self) -> &[RecipeSlot] {
        &self.slots
    }
    /// Its slots, to change them.
    pub fn slots_mut(&mut self) -> &mut [RecipeSlot] {
        &mut self.slots
    }
    /// Its slots that do this.
    pub fn slots_of(&self, role: Role) -> impl Iterator<Item = &RecipeSlot> {
        self.slots.iter().filter(move |slot| slot.role() == role)
    }
    /// The slot with this name.
    pub fn slot_named(&self, name: &str) -> Option<&RecipeSlot> {
        self.slots.iter().find(|slot| slot.name() == Some(name))
    }
    /// Moves it.
    pub fn set_position(&mut self, x: i32, y: i32) {
        self.area = self.area.at(x, y);
    }
    /// Where it is, without the box around it.
    pub fn area(&self) -> Rect {
        self.area
    }
    /// Where it is, with the box around it.
    pub fn area_with_border(&self) -> Rect {
        self.area.expand(self.padding)
    }
    /// The place of a button beside it, counted from its own corner. The first is the one that puts
    /// the ingredients in place; the others go up from there, and then in columns to the right.
    pub fn side_button(&self, number: i32) -> Rect {
        let Some([x, y]) = self.button else { return Rect::default() };
        let step = BUTTON + BUTTON_ROOM;
        let rows = ((self.area_with_border().h + BUTTON_ROOM) / step).max(1);
        Rect::new(x + number / rows * step, y - number % rows * step, BUTTON, BUTTON)
    }
    /// Whether the mouse is on it.
    pub fn contains(&self, mouse: [f64; 2]) -> bool {
        self.area.contains(mouse[0], mouse[1])
    }
    fn inside(&self, mouse: [f64; 2]) -> [f64; 2] {
        [mouse[0] - f64::from(self.area.x), mouse[1] - f64::from(self.area.y)]
    }
    /// The slot below the mouse.
    pub fn slot_under_mouse(&mut self, cx: &Context, mouse: [f64; 2]) -> Option<SlotUnderMouse> {
        self.make_extras(cx);
        let mouse = self.inside(mouse);
        for widget in &mut self.widgets {
            let at = widget.position();
            if let Some(slot) = widget.slot_under_mouse(&mut self.slots, relative(mouse, at)) {
                return Some(SlotUnderMouse { slot, offset: [self.area.x + at[0], self.area.y + at[1]] });
            }
        }
        let slot = (0..self.slots.len()).find(|slot| !self.claimed[*slot] && self.slots[*slot].contains(mouse))?;
        Some(SlotUnderMouse { slot, offset: [self.area.x, self.area.y] })
    }

    /// Draws the recipe, not the tooltips.
    pub fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, mouse: [f64; 2]) {
        self.make_extras(cx);
        if let Some(background) = &self.background {
            background.draw(draw, self.area_with_border());
        }
        let hovered = self.slot_under_mouse(cx, mouse).map(|slot| slot.slot);
        let mouse = self.inside(mouse);
        at(draw, self.area.x as f32, self.area.y as f32, |draw| {
            if !self.crashed {
                self.category.draw(cx, draw, &self.recipe, &self.slots, mouse);
            }
            for (i, slot) in self.slots.iter().enumerate().filter(|(i, _)| !self.claimed[*i]) {
                slot.draw(cx, draw, hovered == Some(i));
            }
            for widget in &mut self.widgets {
                let [x, y] = widget.position();
                at(draw, x as f32, y as f32, |draw| widget.draw(cx, draw, &mut self.slots, relative(mouse, [x, y])));
            }
            for picture in &self.pictures {
                picture.draw(cx, draw, 0, 0);
            }
            for decorator in &self.decorators {
                decorator.draw(cx, draw, &self.recipe, &self.slots, mouse);
            }
            if let Some(shapeless) = self.shapeless {
                stretched(draw, "jei:icons/shapeless_icon_v2", [32.0; 2], shapeless.f32());
            }
        });
    }
    /// `drawOverlays`: the tooltip for where the mouse is.
    pub fn tooltip(&mut self, cx: &Context, mouse: [f64; 2]) -> TooltipBuilder {
        let mut tooltip = TooltipBuilder::new();
        if self.crashed {
            return tooltip;
        }
        if let Some(SlotUnderMouse { slot, .. }) = self.slot_under_mouse(cx, mouse) {
            self.slot_tooltip(cx, slot, &mut tooltip);
            return tooltip;
        }
        if !self.contains(mouse) {
            return tooltip;
        }
        let mouse = self.inside(mouse).map(f64::floor);
        log::guard(
            || format!("Error while getting tooltip from recipe: {}", describe(&*self.category, &self.recipe)),
            || {
                self.category.tooltip(cx, &mut tooltip, &self.recipe, &self.slots, mouse);
                for decorator in &self.decorators {
                    decorator.tooltip(cx, &mut tooltip, &self.recipe, &self.slots, mouse);
                }
            },
        );
        for widget in &mut self.widgets {
            if widget.area().is_none_or(|area| area.contains(mouse[0], mouse[1])) {
                let at = widget.position();
                widget.tooltip(cx, &mut tooltip, relative(mouse, at));
            }
        }
        if tooltip.is_empty() && self.shapeless.is_some_and(|icon| icon.contains(mouse[0], mouse[1])) {
            tooltip.add(Text::translate("jei.tooltip.shapeless.recipe", Vec::new()));
        }
        tooltip
    }
    /// The tooltip of one slot.
    pub(crate) fn slot_tooltip(&mut self, cx: &Context, slot: usize, tooltip: &mut TooltipBuilder) {
        let needs: Vec<_> = if self.slots[slot].role() == Role::Output { self.slots_of(Role::Input).filter_map(|slot| slot.displayed(cx)).collect() } else { Vec::new() };
        self.slots[slot].add_tooltip(cx, tooltip, || needs);
    }

    /// 20 times a second.
    pub fn tick(&mut self, cx: &Context) {
        if self.crashed {
            return;
        }
        self.make_extras(cx);
        for widget in &mut self.widgets {
            widget.tick(cx);
        }
        let mut cycled = false;
        if !self.slots.is_empty() && !cx.jei.pause_key().is_down() {
            self.ticks += 1;
            if self.ticks >= 20 {
                self.ticks = 0;
                self.index.fetch_add(1, Ordering::Relaxed);
                cycled = true;
            }
        }
        if cycled || self.slots.iter().any(|slot| slot.overrides_changed) {
            if cycled {
                self.slots.iter_mut().for_each(RecipeSlot::clear_overrides);
            }
            // What changes from here on is for the next tick, as in the original.
            self.settle();
            self.category.on_displayed_update(cx, &self.recipe, &mut self.slots, &self.focuses);
            self.settle();
        }
    }

    /// The widgets below the mouse that take clicks and keys, first to last.
    fn widgets_at(&self, mouse: [f64; 2]) -> Vec<(usize, Rect)> {
        let mouse_in = self.inside(mouse);
        if !self.contains(mouse) {
            return Vec::new();
        }
        self.widgets.iter().enumerate().filter_map(|(i, widget)| Some((i, widget.area()?))).filter(|(_, area)| area.contains(mouse_in[0], mouse_in[1])).collect()
    }
    fn click_in(&self, area: Rect, click: Click) -> Click {
        Click { mouse: relative(self.inside(click.mouse), [area.x, area.y]), ..click }
    }
    /// A mouse button goes down, `click.mouse` on the screen. True when a widget takes it.
    pub fn pressed(&mut self, cx: &Context, click: Click) -> bool {
        self.make_extras(cx);
        self.cancelled();
        for (i, area) in self.widgets_at(click.mouse) {
            let click = self.click_in(area, click);
            if self.widgets[i].pressed(cx, click) {
                self.held = Some(i);
                return true;
            }
        }
        false
    }
    /// The button goes up. True when a widget had it.
    pub fn released(&mut self, cx: &Context, click: Click) -> bool {
        let Some(i) = self.held.take() else { return false };
        let click = self.click_in(self.widgets[i].area().unwrap_or_default(), click);
        self.widgets[i].released(cx, click);
        true
    }
    /// The mouse moves with the button down. True when a widget has it.
    pub fn dragged(&mut self, cx: &Context, click: Click, by: [f64; 2]) -> bool {
        let Some(i) = self.held else { return false };
        let click = self.click_in(self.widgets[i].area().unwrap_or_default(), click);
        self.widgets[i].dragged(cx, click, by);
        true
    }
    /// What went down doesn't count any more.
    pub fn cancelled(&mut self) {
        if let Some(i) = self.held.take() {
            self.widgets[i].cancelled();
        }
    }
    /// The wheel turns. True when a widget takes it.
    pub fn scrolled(&mut self, cx: &Context, mouse: [f64; 2], by: [f64; 2]) -> bool {
        self.make_extras(cx);
        let inside = self.inside(mouse);
        self.widgets_at(mouse).into_iter().any(|(i, area)| self.widgets[i].scrolled(cx, relative(inside, [area.x, area.y]), by))
    }
    /// A key goes down. True when a widget takes it.
    pub fn key(&mut self, cx: &Context, mouse: [f64; 2], key: &str, modifiers: ClientModifiers) -> bool {
        self.make_extras(cx);
        let inside = self.inside(mouse);
        self.widgets_at(mouse).into_iter().any(|(i, area)| self.widgets[i].key(cx, relative(inside, [area.x, area.y]), key, modifiers))
    }
    /// The mouse moves.
    pub fn moved(&mut self, cx: &Context, mouse: [f64; 2]) {
        self.make_extras(cx);
        let inside = self.inside(mouse);
        for (i, area) in self.widgets_at(mouse) {
            self.widgets[i].moved(cx, relative(inside, [area.x, area.y]));
        }
    }
}

const SHAPELESS: i32 = 8;

fn relative(mouse: [f64; 2], at: [i32; 2]) -> [f64; 2] {
    [mouse[0] - f64::from(at[0]), mouse[1] - f64::from(at[1])]
}

/// What a category puts on a recipe besides its slots (`IRecipeExtrasBuilder`). Whatever is added can
/// be placed at once: `extras.arrow().position(26, 7)`.
pub struct Extras<'a> {
    cx: Context<'a>,
    layout: &'a mut RecipeLayout,
}

impl Extras<'_> {
    /// The recipe's slots.
    pub fn slots(&self) -> &[RecipeSlot] {
        &self.layout.slots
    }
    /// Adds a widget of your own.
    pub fn widget<W: RecipeWidget>(&mut self, widget: W) -> &mut W {
        self.layout.widgets.push(Box::new(widget));
        let last: &mut dyn Any = &mut **self.layout.widgets.last_mut().expect("just added");
        last.downcast_mut().expect("just added")
    }
    /// Adds a widget that draws these slots itself and finds them below the mouse.
    pub fn slotted_widget<W: RecipeWidget>(&mut self, widget: W, slots: &[usize]) -> &mut W {
        self.claim(slots);
        self.widget(widget)
    }
    fn claim(&mut self, slots: &[usize]) {
        for slot in slots {
            self.layout.claimed[*slot] = true;
        }
    }
    /// Adds a picture.
    pub fn picture(&mut self, picture: impl Drawable + 'static) -> &mut PlacedPicture {
        self.layout.pictures.push(PlacedPicture::new(Arc::new(picture), 0, 0));
        self.layout.pictures.last_mut().expect("just added")
    }
    /// Adds a picture that can have a tooltip.
    pub fn picture_widget(&mut self, picture: impl Drawable + 'static) -> &mut PictureWidget {
        self.widget(PictureWidget::new(Arc::new(picture)))
    }
    /// An area with a tooltip and nothing to see.
    pub fn tooltip_area(&mut self, area: Rect) -> &mut PictureWidget {
        self.picture_widget(Blank(area.w, area.h)).position(area.x, area.y)
    }
    /// An arrow.
    pub fn arrow(&mut self) -> &mut PlacedPicture {
        self.picture(pictures::arrow())
    }
    /// An arrow that can have a tooltip.
    pub fn arrow_widget(&mut self) -> &mut PictureWidget {
        self.picture_widget(pictures::arrow())
    }
    /// An arrow that fills in this many ticks, again and again.
    pub fn animated_arrow(&mut self, ticks: i32) -> &mut PlacedPicture {
        self.picture(pictures::arrow_animated(ticks))
    }
    /// The same, which can have a tooltip.
    pub fn animated_arrow_widget(&mut self, ticks: i32) -> &mut PictureWidget {
        self.picture_widget(pictures::arrow_animated(ticks))
    }
    /// A plus sign.
    pub fn plus_sign(&mut self) -> &mut PlacedPicture {
        self.picture(pictures::plus_sign())
    }
    /// A plus sign that can have a tooltip.
    pub fn plus_sign_widget(&mut self) -> &mut PictureWidget {
        self.picture_widget(pictures::plus_sign())
    }
    /// A flame that burns down in this many ticks, again and again.
    pub fn animated_flame(&mut self, ticks: i32) -> &mut PlacedPicture {
        self.picture(pictures::flame_animated(ticks))
    }
    /// The same, which can have a tooltip.
    pub fn animated_flame_widget(&mut self, ticks: i32) -> &mut PictureWidget {
        self.picture_widget(pictures::flame_animated(ticks))
    }
    /// Words in an area this wide and high.
    pub fn text(&mut self, text: Vec<Text>, width: i32, height: i32) -> &mut TextWidget {
        self.widget(TextWidget::new(text, width, height))
    }
    /// A button. A press gets the button too, to change what is on it.
    pub fn button(&mut self, width: i32, height: i32, press: impl FnMut(&Context, &mut Button) + Send + 'static) -> &mut Button {
        self.widget(Button::new(width, height, press))
    }
    /// A button that goes through values.
    pub fn cycle_button<T: PartialEq + Send + 'static>(&mut self, values: Vec<T>, first: &T, width: i32, height: i32, changed: impl FnMut(&Context, &T) + Send + 'static) -> &mut CycleButton<T> {
        self.widget(CycleButton::new(values, first, width, height, changed))
    }
    /// A box with something high in it.
    pub fn scroll_box(&mut self, area: Rect) -> &mut ScrollBox {
        self.widget(ScrollBox::new(area))
    }
    /// A box with words in it.
    pub fn scroll_text(&mut self, area: Rect, text: &[Text]) -> &mut ScrollBox {
        let cx = self.cx;
        self.scroll_box(area).text(&cx, text)
    }
    /// Puts these slots, by their numbers, in a grid that scrolls.
    pub fn scroll_grid(&mut self, slots: Vec<usize>, columns: i32, rows: i32) -> &mut ScrollGrid {
        self.claim(&slots);
        self.widget(ScrollGrid::new(slots, columns, rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;
    use std::sync::Mutex;

    fn slot(role: Role, all: &[&'static str]) -> (Role, Vec<Option<SlotIngredient>>) {
        (role, all.iter().map(|name| (!name.is_empty()).then(|| word(name).into())).collect())
    }
    /// The cases of JEI's own `RecipeFocusLinkTest`.
    #[test]
    fn linked_slots_show_what_javas_do() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let visible = |inputs: &[&'static str], outputs: &[&'static str], focuses: FocusGroup| {
            FocusLink(vec![slot(Role::Input, inputs), slot(Role::Output, outputs)]).visible(&cx, &focuses).map(|found| found.into_iter().collect::<Vec<_>>())
        };
        let none = FocusGroup::default;
        assert_eq!(visible(&["visible", "hidden"], &["visible", "visible"], none()), Some(vec![0]));
        assert_eq!(visible(&["focused", "focused", "not focused"], &["hidden", "visible", "other"], Focus::new(Role::Input, word("focused")).into()), Some(vec![1]));
        assert_eq!(visible(&["hidden", "visible"], &["visible", "hidden"], none()), None);
        assert_eq!(visible(&["", "hidden"], &["visible", "visible"], none()), Some(vec![0]));
        assert_eq!(visible(&["first", "second"], &["a", "b"], none()), Some(vec![]));
    }

    type Seen = Arc<Mutex<Vec<&'static str>>>;
    /// Two linked slots, a grid that scrolls, a button and a cycle button.
    struct Page(Seen);
    impl RecipeCategory for Page {
        type Recipe = bool;
        fn recipe_type(&self) -> RecipeType<bool> {
            RecipeType::new(Identifier::parse("test:page").unwrap())
        }
        fn title(&self) -> Text {
            Text::literal("Page")
        }
        fn width(&self) -> i32 {
            100
        }
        fn height(&self) -> i32 {
            60
        }
        fn icon(&self) -> Option<Picture> {
            None
        }
        fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, works: &bool, _: &FocusGroup) {
            let input = builder.input(1, 1).add_all([word("a"), word("b")]).id();
            let output = builder.output(30, 1).add_all([word("c"), word("d")]).name("out").id();
            for name in ["1", "2", "3", "4", "5", "6"] {
                builder.input(0, 0).add(word(name));
            }
            builder.link(&[input, output]);
            assert!(*works, "a broken recipe");
        }
        fn create_extras(&self, _: &Context, extras: &mut Extras, _: &bool, _: &FocusGroup) {
            let seen = self.0.clone();
            extras.scroll_grid((2..8).collect(), 2, 2).shows(move |_| if seen.lock().unwrap().contains(&"pressed") { vec![7, 3] } else { (2..8).collect() }).position(0, 20);
            let seen = self.0.clone();
            extras.button(10, 10, move |_, _| seen.lock().unwrap().push("pressed")).position(60, 20);
            let seen = self.0.clone();
            extras.cycle_button(vec!["x", "y", "z"], &"x", 10, 10, move |_, value| seen.lock().unwrap().push(value)).position(80, 20);
        }
    }
    fn page(cx: &Context, works: bool, focuses: FocusGroup) -> (Option<RecipeLayout>, Seen) {
        let seen = Seen::default();
        let category: Arc<dyn AnyCategory> = Arc::new(Page(seen.clone()));
        let (background, padding) = RecipeLayout::background_of(&*category);
        (RecipeLayout::new(cx, &category, Vec::new(), &(Arc::new(works) as AnyRecipe), &focuses, background, padding), seen)
    }
    #[test]
    fn a_page_finds_slots_and_passes_clicks_on() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        assert!(page(&cx, false, FocusGroup::default()).0.is_none());

        let (page, seen) = page(&cx, true, Focus::new(Role::Output, word("d")).into());
        let mut page = page.unwrap();
        page.set_position(200, 100);
        assert_eq!(page.area_with_border(), Rect::new(196, 96, 108, 68));
        assert_eq!(page.side_button(0), Rect::new(106, 51, 13, 13));
        assert_eq!(page.side_button(4), Rect::new(121, 51, 13, 13));
        // What was looked up decides what the linked slot shows.
        assert_eq!(page.slots()[0].displayed(&cx).as_ref().map(read), Some("b"));
        assert_eq!(page.slot_named("out").unwrap().displayed(&cx).as_ref().map(read), Some("d"));
        let mut under = |x: i32, y: i32| page.slot_under_mouse(&cx, [f64::from(200 + x), f64::from(100 + y)]).map(|slot| slot.slot);
        assert_eq!(under(1, 1), Some(0));
        assert_eq!(under(0, 1), None);
        assert_eq!(under(0, 20), Some(2));
        assert_eq!(under(35, 55), Some(5));
        // One turn moves half a slot, so the third row comes in sight.
        assert!(page.scrolled(&cx, [205.0, 125.0], [0.0, -1.0]));
        let mut under = |x: i32, y: i32| page.slot_under_mouse(&cx, [f64::from(200 + x), f64::from(100 + y)]).map(|slot| slot.slot);
        assert_eq!(under(0, 30), Some(4));
        assert_eq!(under(0, 50), Some(6));
        assert!(!page.scrolled(&cx, [201.0, 101.0], [0.0, -1.0]));
        assert_eq!(*seen.lock().unwrap(), Vec::<&str>::new());
    }
    #[test]
    fn a_grid_can_show_other_slots() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let (page, seen) = page(&cx, true, FocusGroup::default());
        let mut page = page.unwrap();
        (0..2).for_each(|_| _ = page.scrolled(&cx, [5.0, 25.0], [0.0, -1.0]));
        let first = |page: &mut RecipeLayout| {
            page.tick(&cx);
            [5.0, 25.0].map(|x| page.slot_under_mouse(&cx, [x, 25.0]).map(|slot| slot.slot))
        };
        assert_eq!(first(&mut page), [Some(4), Some(5)]);
        seen.lock().unwrap().push("pressed");
        assert_eq!(first(&mut page), [Some(7), Some(3)]);
    }
    #[test]
    fn a_page_goes_through_its_ingredients() {
        let jei = jei();
        let cx = Context { host: &Player, jei: &jei };
        let mut page = page(&cx, true, FocusGroup::default()).0.unwrap();
        let shown = |page: &RecipeLayout| [0, 1].map(|slot| read(&page.slots()[slot].displayed(&cx).unwrap()));
        let first = shown(&page);
        assert!([["a", "c"], ["b", "d"]].contains(&first));
        (0..19).for_each(|_| page.tick(&cx));
        assert_eq!(shown(&page), first);
        page.tick(&cx);
        assert_ne!(shown(&page), first);
        jei.set_pause_key(crate::jei::PauseKey { name: None, down: true });
        let now = shown(&page);
        (0..40).for_each(|_| page.tick(&cx));
        assert_eq!(shown(&page), now);
    }
}
