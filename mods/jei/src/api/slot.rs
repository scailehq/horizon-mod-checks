//! One slot of a recipe: `IRecipeSlotBuilder`, `IRecipeSlotDrawable` and `RendererOverrides`.
use super::*;
use crate::gui::grid_tooltip::{IngredientGrid, PauseHint};
use crate::ingredients::{self, SlotIngredient};
use mod_api::{DrawContext, FluidKey, FluidStack, ItemKey, ItemStack, Text};
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Changes a slot's tooltip (`IRecipeSlotRichTooltipCallback`).
pub(crate) type SlotTooltip = Arc<dyn Fn(&Context, &RecipeSlot, &mut TooltipBuilder) + Send + Sync>;

macro_rules! displays {
    ($($from:ty => $make:expr;)*) => { $(impl From<$from> for SlotDisplay {
        fn from(value: $from) -> Self { #[allow(clippy::redundant_closure_call)] ($make)(value) }
    })* };
}
displays! {
    ItemKey => |item| SlotDisplay::Stack(ItemStack::of(item));
    ItemStack => SlotDisplay::Stack;
    FluidKey => |fluid| SlotDisplay::FluidStack(FluidStack::new(fluid, 1000));
    FluidStack => SlotDisplay::FluidStack;
    TypedIngredient => SlotDisplay::Ingredient;
    CustomIngredient => |custom| SlotDisplay::Ingredient(TypedIngredient::Custom(custom));
}

/// What goes through the ingredients of a slot, so that all slots of a recipe change together.
#[derive(Clone, Debug)]
pub(crate) enum Cycler {
    /// With the recipe's own count.
    Shared(Arc<AtomicUsize>),
    /// Each second (`CycleTimer`).
    Clock(Arc<AtomicUsize>, usize),
}

impl Cycler {
    pub(crate) const START: usize = 100_000;

    pub(crate) fn clock(offset: usize) -> Self {
        Self::Clock(Arc::new(AtomicUsize::new(Self::now() + offset)), offset)
    }
    fn now() -> usize {
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
        (seconds % Self::START as u64) as usize
    }
    fn index(&self, cx: &Context) -> usize {
        match self {
            Self::Shared(index) => index.load(Ordering::Relaxed),
            Self::Clock(index, offset) => {
                if !cx.jei.pause_key().is_down() {
                    index.store(Self::now() + offset, Ordering::Relaxed);
                }
                index.load(Ordering::Relaxed)
            }
        }
    }
}

/// `OffsetDrawable`: a picture and where it goes.
#[derive(Clone)]
pub struct PlacedPicture {
    pub(crate) picture: Picture,
    pub(crate) at: [i32; 2],
}

impl PlacedPicture {
    /// A picture with its left top corner at `x`, `y`.
    pub fn new(picture: Picture, x: i32, y: i32) -> Self {
        Self { picture, at: [x, y] }
    }
    pub(crate) fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, x: i32, y: i32) {
        self.picture.draw(cx, draw, (x + self.at[0]) as f32, (y + self.at[1]) as f32, RenderContext::Icon);
    }
    fn area(&self) -> Rect {
        Rect::new(self.at[0], self.at[1], self.picture.width(), self.picture.height())
    }
}

type Renderers = Vec<(IngredientType, Arc<dyn IngredientRenderer>)>;

/// A slot being made. Every method gives it back, so that they can be written after each other.
pub struct SlotBuilder<'a> {
    cx: Context<'a>,
    /// Its number in the recipe.
    pub(crate) index: usize,
    /// What it does.
    pub(crate) role: Role,
    pub(crate) visible: bool,
    /// Nobody asks for what it does, so nothing is worked out.
    pub(crate) ignored: bool,
    pub(crate) all: Vec<Option<SlotIngredient>>,
    rect: Rect,
    /// Top, bottom, left, right.
    hover: [i32; 4],
    renderers: Renderers,
    background: Option<PlacedPicture>,
    overlay: Option<PlacedPicture>,
    name: Option<String>,
    tooltips: Vec<SlotTooltip>,
    pub(crate) summary: bool,
}

/// The number of a slot, to link it with others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotId(pub(crate) usize);

impl<'a> SlotBuilder<'a> {
    pub(crate) fn new(cx: Context<'a>, index: usize, role: Role, visible: bool) -> Self {
        Self {
            cx,
            index,
            role,
            visible,
            ignored: false,
            all: Vec::new(),
            rect: Rect::new(0, 0, 16, 16),
            hover: [0; 4],
            renderers: Vec::new(),
            background: None,
            overlay: None,
            name: None,
            tooltips: Vec::new(),
            summary: false,
        }
    }
    /// Its number, for [`LayoutBuilder::link`].
    pub fn id(&self) -> SlotId {
        SlotId(self.index)
    }
    /// Adds what a [`SlotDisplay`] stands for: an item, a stack, a fluid, a tag and so on.
    pub fn add(&mut self, display: impl Into<SlotDisplay>) -> &mut Self {
        self.add_display(&display.into(), None)
    }
    /// Adds only one kind of what a display stands for.
    pub fn add_of(&mut self, ty: &IngredientType, display: impl Into<SlotDisplay>) -> &mut Self {
        self.add_display(&display.into(), Some(ty))
    }
    fn add_display(&mut self, display: &SlotDisplay, only: Option<&IngredientType>) -> &mut Self {
        if self.ignored {
            return self;
        }
        match display {
            // One plain ingredient has nothing said about it. When it isn't valid, its place stays empty.
            SlotDisplay::Stack(stack) => self.one(stack.clone().into(), only),
            SlotDisplay::FluidStack(stack) => self.one(stack.clone().into(), only),
            SlotDisplay::Ingredient(ingredient) => self.one(ingredient.clone(), only),
            display => {
                self.all.extend(ingredients::resolve(&self.cx, self.role, display, only).into_iter().map(Some));
                self
            }
        }
    }
    fn one(&mut self, ingredient: TypedIngredient, only: Option<&IngredientType>) -> &mut Self {
        let valid = only.is_none_or(|only| *only == ingredient.ty()).then(|| self.cx.jei.ingredients().checked(self.cx.host, ingredient)).flatten();
        self.all.push(valid.map(Into::into));
        self
    }
    /// Adds several, one after the other. What isn't valid is left out.
    pub fn add_all<T: Into<TypedIngredient>>(&mut self, all: impl IntoIterator<Item = T>) -> &mut Self {
        self.add_or_empty(all.into_iter().map(Some))
    }
    /// The same, where `None` is a moment that the slot is empty.
    pub fn add_or_empty<T: Into<TypedIngredient>>(&mut self, all: impl IntoIterator<Item = Option<T>>) -> &mut Self {
        if self.ignored {
            return self;
        }
        for ingredient in all {
            match ingredient {
                None => self.all.push(None),
                Some(ingredient) => self.all.extend(self.cx.jei.ingredients().checked(self.cx.host, ingredient).map(|ingredient| Some(ingredient.into()))),
            }
        }
        self
    }
    /// Its left top corner.
    pub fn position(&mut self, x: i32, y: i32) -> &mut Self {
        self.rect = self.rect.at(x, y);
        self
    }
    /// Its place in an area.
    pub fn place_in(&mut self, area: Rect, horizontal: HorizontalAlignment, vertical: VerticalAlignment) -> &mut Self {
        self.position(area.x + horizontal.x(area.w, self.rect.w), area.y + vertical.y(area.h, self.rect.h))
    }
    /// `setStandardSlotBackground`: Minecraft's slot around it.
    pub fn standard_background(&mut self) -> &mut Self {
        self.background(Arc::new(pictures::slot()), -1, -1).hover_padding(1, 1, 1, 1)
    }
    /// `setOutputSlotBackground`: the large slot around it.
    pub fn output_background(&mut self) -> &mut Self {
        self.background(Arc::new(pictures::output_slot()), -5, -5)
    }
    /// A picture behind it.
    pub fn background(&mut self, picture: Picture, x: i32, y: i32) -> &mut Self {
        self.background = Some(PlacedPicture::new(picture, x, y));
        self
    }
    /// A picture over it.
    pub fn overlay(&mut self, picture: Picture, x: i32, y: i32) -> &mut Self {
        self.overlay = Some(PlacedPicture::new(picture, x, y));
        self
    }
    /// How far around it the mouse still counts as on it.
    pub fn hover_padding(&mut self, top: i32, bottom: i32, left: i32, right: i32) -> &mut Self {
        self.hover = [top, bottom, left, right].map(|side| side.max(0));
        self
    }
    /// `setFluidRenderer`: draws fluids as in a tank. `capacity` is a full tank; `show_capacity` puts it in
    /// the tooltip.
    pub fn fluid_renderer(&mut self, capacity: u64, show_capacity: bool, width: i32, height: i32) -> &mut Self {
        self.fluid_renderer_tiled(capacity, show_capacity, width, height, TilingDirection::UpRight)
    }
    /// The same, with the corner where the pictures of the fluid begin.
    pub fn fluid_renderer_tiled(&mut self, capacity: u64, show_capacity: bool, width: i32, height: i32, tiling: TilingDirection) -> &mut Self {
        self.renderer(IngredientType::fluid(), Arc::new(FluidRenderer::tank(capacity, show_capacity, width, height, tiling)))
    }
    /// `setCustomRenderer`: draws one kind of ingredient in another way. The slot gets its size.
    pub fn renderer(&mut self, ty: IngredientType, renderer: Arc<dyn IngredientRenderer>) -> &mut Self {
        let (w, h) = (renderer.width(), renderer.height());
        assert!(w > 0 && h > 0, "ingredient renderer width and height must be > 0");
        if let Some((_, other)) = self.renderers.first() {
            assert!(other.width() == w && other.height() == h, "All ingredient render overrides for one slot must have the same size.");
        }
        self.renderers.retain(|entry| entry.0 != ty);
        self.renderers.push((ty, renderer));
        self.rect = Rect::new(self.rect.x, self.rect.y, w, h);
        self
    }
    /// Changes its tooltip after all else.
    pub fn tooltip(&mut self, change: impl Fn(&Context, &RecipeSlot, &mut TooltipBuilder) + Send + Sync + 'static) -> &mut Self {
        self.tooltips.push(Arc::new(change));
        self
    }
    /// A name to find it by later.
    pub fn name(&mut self, name: &str) -> &mut Self {
        self.name = Some(name.into());
        self
    }
    /// Which of its ingredients the player looked up.
    pub(crate) fn matches(&self, focuses: &FocusGroup) -> BTreeSet<usize> {
        ingredients::matches(&self.cx, &self.all, focuses, self.role)
    }
    /// The slot itself. With `only`, just those numbers are shown first.
    pub(crate) fn build(self, only: &BTreeSet<usize>, focuses: &FocusGroup, cycler: Cycler) -> RecipeSlot {
        let focused = (!only.is_empty()).then(|| {
            let shown: Vec<_> = self.all.iter().enumerate().filter(|(i, _)| only.contains(i)).map(|(_, slot)| slot.clone()).collect();
            let focuses = focuses.of(self.role).map(|focus| focus.value.clone()).collect();
            (shown, focuses)
        });
        let [top, bottom, left, right] = self.hover;
        RecipeSlot {
            index: self.index,
            role: self.role,
            hover: Rect::new(self.rect.x - left, self.rect.y - top, self.rect.w + left + right, self.rect.h + top + bottom),
            rect: self.rect,
            all: self.all,
            focused,
            overrides: None,
            overrides_changed: false,
            cycler,
            renderers: self.renderers,
            background: self.background,
            overlay: self.overlay,
            name: self.name,
            tooltips: self.tooltips,
            summary: self.summary,
            shown: OnceCell::new(),
            candidates: OnceCell::new(),
            details: None,
        }
    }
}

/// What the tooltip of a slot needs, kept for as long as the same group is shown.
struct Details {
    group: Option<Arc<ingredients::SlotData>>,
    candidates: Vec<TypedIngredient>,
    group_size: usize,
    tag: Option<TagKey>,
    grid: Arc<IngredientGrid>,
}

/// A slot of a recipe on the screen.
pub struct RecipeSlot {
    pub(crate) index: usize,
    role: Role,
    rect: Rect,
    hover: Rect,
    all: Vec<Option<SlotIngredient>>,
    focused: Option<(Vec<Option<SlotIngredient>>, Vec<TypedIngredient>)>,
    overrides: Option<Vec<Option<SlotIngredient>>>,
    pub(crate) overrides_changed: bool,
    cycler: Cycler,
    renderers: Renderers,
    background: Option<PlacedPicture>,
    overlay: Option<PlacedPicture>,
    name: Option<String>,
    tooltips: Vec<SlotTooltip>,
    summary: bool,
    /// What it goes through.
    shown: OnceCell<Vec<Option<SlotIngredient>>>,
    /// Whether there are several, and the tag they are in.
    candidates: OnceCell<(bool, Option<TagKey>)>,
    details: Option<Details>,
}

impl RecipeSlot {
    /// What it does.
    pub fn role(&self) -> Role {
        self.role
    }
    /// The name the category gave it.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    /// Its place in the recipe, without its background.
    pub fn rect(&self) -> Rect {
        self.rect
    }
    /// Its place with its background.
    pub fn area(&self) -> Rect {
        self.background.as_ref().map_or(self.rect, |background| self.rect.union(background.area().offset(self.rect.x, self.rect.y)))
    }
    /// Moves it.
    pub fn set_position(&mut self, x: i32, y: i32) {
        self.hover = self.hover.offset(x - self.rect.x, y - self.rect.y);
        self.rect = self.rect.at(x, y);
    }
    /// Whether the mouse is on it.
    pub fn contains(&self, mouse: [f64; 2]) -> bool {
        self.hover.contains(mouse[0], mouse[1])
    }
    /// Whether nothing was put in it.
    pub fn is_empty(&self) -> bool {
        self.all.iter().all(Option::is_none)
    }
    /// `getAllIngredients`: everything it can hold, also what the player didn't look up.
    pub fn all(&self, cx: &Context) -> Vec<TypedIngredient> {
        ingredients::expand(cx, &self.all, &[]).into_iter().flatten().map(|slot| slot.ingredient).collect()
    }
    fn shown(&self, cx: &Context) -> &[Option<SlotIngredient>] {
        self.shown.get_or_init(|| match (&self.overrides, &self.focused) {
            (Some(overrides), _) => ingredients::display_list(cx, overrides, &[]),
            (None, Some((focused, focuses))) => ingredients::display_list(cx, focused, &focuses.iter().collect::<Vec<_>>()),
            (None, None) => ingredients::display_list(cx, &self.all, &[]),
        })
    }
    fn now(&self, cx: &Context) -> Option<&SlotIngredient> {
        let shown = self.shown(cx);
        if shown.is_empty() {
            return None;
        }
        let index = if crate::config::get().input.slot_cycling { self.cycler.index(cx) % shown.len() } else { 0 };
        shown[index].as_ref()
    }
    /// `getDisplayedIngredient`: what is in it now.
    pub fn displayed(&self, cx: &Context) -> Option<TypedIngredient> {
        self.now(cx).map(|slot| slot.ingredient.clone())
    }
    /// The stack in it now, when it is one of items.
    pub fn displayed_item(&self, cx: &Context) -> Option<ItemStack> {
        self.now(cx)?.ingredient.item().cloned()
    }
    fn source(&self) -> &[Option<SlotIngredient>] {
        self.overrides.as_deref().unwrap_or(&self.all)
    }
    /// `getEffectiveDisplayGroupIngredients`: those that came together with what is in it now.
    fn group(&self, cx: &Context, now: &SlotIngredient) -> Vec<Option<SlotIngredient>> {
        if self.overrides.as_ref().is_some_and(|overrides| overrides.len() == 1) {
            // One that the category puts in belongs to the group it came from.
            let same = |slot: &SlotIngredient| cx.jei.ingredients().same(cx.host, &slot.ingredient, &now.ingredient, UidContext::Ingredient);
            if let Some(from) = ingredients::expand(cx, &self.all, &[]).into_iter().flatten().find(same) {
                return ingredients::group_of(&self.all, &from);
            }
        }
        ingredients::group_of(self.source(), now)
    }
    /// `getDisplayedIngredients`: all it can be now, of the group that is shown.
    pub fn possible(&self, cx: &Context) -> Vec<TypedIngredient> {
        if self.overrides.is_none() {
            return ingredients::visible(cx, &self.all);
        }
        self.now(cx).map(|now| ingredients::visible(cx, &self.group(cx, now))).unwrap_or_default()
    }
    /// `getSingleDisplayGroupTagKey`: the tag of all of these, when they came together.
    fn tag_of_group(cx: &Context, group: &[Option<SlotIngredient>], all: impl FnOnce() -> Vec<TypedIngredient>) -> Option<TagKey> {
        let mut slots = group.iter().flatten();
        let first = slots.next()?;
        if !slots.all(|slot| slot.same_group(first)) {
            return None;
        }
        ingredients::tag_of(cx, first.data.as_deref(), &all())
    }
    /// `getTagKey`: the tag its ingredients come from.
    pub fn tag(&self, cx: &Context) -> Option<TagKey> {
        self.badge(cx).1.clone()
    }
    fn badge(&self, cx: &Context) -> &(bool, Option<TagKey>) {
        self.candidates.get_or_init(|| {
            let tag = if self.overrides.is_none() {
                Self::tag_of_group(cx, &self.all, || self.all(cx))
            } else {
                self.now(cx).and_then(|now| {
                    let group = self.group(cx, now);
                    Self::tag_of_group(cx, &group, || ingredients::expand(cx, &group, &[]).into_iter().flatten().map(|slot| slot.ingredient).collect())
                })
            };
            (self.possible(cx).len() > 1, tag)
        })
    }

    /// `createDisplayOverrides`: puts something else in it until the ingredients change again.
    pub fn show_instead(&mut self, cx: &Context, change: impl FnOnce(&mut SlotBuilder)) {
        let mut builder = SlotBuilder::new(*cx, 0, self.role, true);
        builder.all = self.overrides.take().unwrap_or_default();
        change(&mut builder);
        self.overrides = Some(builder.all);
        self.changed();
    }
    /// `clearDisplayOverrides`.
    pub fn clear_overrides(&mut self) {
        if self.overrides.take().is_some() {
            self.changed();
        }
    }
    fn changed(&mut self) {
        self.shown.take();
        self.candidates.take();
        self.details = None;
        self.overrides_changed = true;
    }

    fn renderer_for(&self, cx: &Context, ty: &IngredientType) -> Option<Arc<dyn IngredientRenderer>> {
        self.renderers.iter().find(|entry| entry.0 == *ty).map(|entry| entry.1.clone()).or_else(|| cx.jei.ingredients().renderer(ty))
    }
    fn highlight(&self, draw: &mut dyn DrawContext, sprite: &str) {
        let Rect { x, y, w, h } = self.rect;
        Scalable::new(sprite).draw_at(draw, Rect::new(x - 4, y - 4, w + 8, h + 8).f32());
    }
    /// `drawHighlight`: a colour over it, as for what is missing.
    pub fn draw_highlight(&self, draw: &mut dyn DrawContext, color: u32) {
        draw.fill(self.rect.f32(), color);
    }
    /// Draws it.
    pub fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, hovered: bool) {
        let Rect { x, y, w, .. } = self.rect;
        if let Some(background) = &self.background {
            background.draw(cx, draw, x, y);
        }
        if hovered {
            self.highlight(draw, "container/slot_highlight_back");
        }
        let now = self.now(cx);
        if let Some(now) = now
            && let Some(renderer) = self.renderer_for(cx, &now.ingredient.ty())
        {
            cx.jei.ingredients().draw_with(cx.host, draw, &*renderer, &now.ingredient, x as f32, y as f32, RenderContext::Ingredient);
        }
        if let Some(overlay) = &self.overlay {
            overlay.draw(cx, draw, x, y);
        }
        if now.is_some() {
            let (several, tag) = self.badge(cx);
            if *several {
                let badge = Sprite::new(if tag.is_some() { "jei:icons/tag_badge" } else { "jei:icons/list_badge" }, 9, 9);
                badge.draw(cx, draw, (x + w - badge.width() + 1) as f32, (y - 1) as f32, RenderContext::Icon);
            }
        }
        if hovered {
            self.highlight(draw, "container/slot_highlight_front");
        }
    }

    fn details(&mut self, cx: &Context, now: &SlotIngredient) -> &Details {
        let same = |details: &Details| match (&details.group, &now.data) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        if !self.details.as_ref().is_some_and(same) {
            let group = ingredients::visible(cx, &self.group(cx, now));
            let candidates = if self.overrides.is_some() { group.clone() } else { ingredients::visible(cx, &self.all) };
            let tag = if group.is_empty() { None } else { ingredients::tag_of(cx, now.data.as_deref(), &group) };
            let grid = IngredientGrid::new(candidates.iter().map(|ingredient| cx.jei.ingredients().normalize(ingredient)).collect());
            self.details = Some(Details { group: now.data.clone(), candidates, group_size: group.len(), tag, grid: Arc::new(grid) });
        }
        self.details.as_ref().expect("made above")
    }
    /// The grid of everything it can hold, when there is more than one.
    pub(crate) fn grid(&mut self, cx: &Context) -> Option<Arc<IngredientGrid>> {
        let now = self.now(cx)?.clone();
        let details = self.details(cx, &now);
        (details.candidates.len() > 1).then(|| details.grid.clone())
    }

    /// `getTooltip`: its tooltip. `needs` is what the recipe needs in all, for below its output.
    pub(crate) fn add_tooltip(&mut self, cx: &Context, tooltip: &mut TooltipBuilder, needs: impl FnOnce() -> Vec<TypedIngredient>) {
        if let Some(now) = self.now(cx).cloned() {
            if let Some(renderer) = self.renderer_for(cx, &now.ingredient.ty()) {
                cx.jei.ingredients().tooltip_with(cx.host, tooltip, &*renderer, &now.ingredient);
            }
            if let Some(Said::This(header)) = now.data.as_ref().map(|data| &data.info.tooltip_header) {
                tooltip.lines.insert(0, TooltipLine::Text(header.clone()));
            }
            let config = crate::config::get();
            let details = self.details(cx, &now);
            if let Some(tag) = &details.tag
                && details.group_size > 0
                && !(details.group_size == 1 && config.tooltips.hide_single_tag)
            {
                let registry = tag.registry.rsplit('/').next().unwrap_or_default().replace('_', " ");
                let mut letters = registry.chars();
                let registry: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
                tooltip.add(colored(Text::translate("jei.tooltip.recipe.tag", vec![Text::literal(registry)]), "gray"));
                tooltip.add(colored(tag.title(), "gray"));
            }
            if details.candidates.len() > 1 {
                if config.tooltips.tag_content {
                    tooltip.lines.push(TooltipLine::Component(details.grid.clone()));
                }
                let pause = cx.jei.pause_key();
                if let Some(key) = pause.name.clone()
                    && !pause.is_down()
                {
                    tooltip.add_component(PauseHint(key));
                }
            }
        }
        for change in &self.tooltips {
            change(cx, self, tooltip);
        }
        if self.summary && crate::config::get().recipes.ingredients_summary {
            tooltip.add(colored(Text::translate("jei.tooltip.recipe.tooltips.craft.ingredients", Vec::new()), "gray"));
            tooltip.add_component(crate::gui::grid_tooltip::IngredientSummary::new(cx, needs()));
        }
    }
}

impl TagKey {
    /// Its name as shown: translated when there are words for it, or else `#mod:path`.
    ///
    /// NeoForge's `Tags.getTagTranslationKey`: `tag.item.c.ingots.iron`.
    pub fn title(&self) -> Text {
        let part = |text: &str| text.replace('/', ".");
        Text::translate_with_fallback(format!("tag.{}.{}.{}", part(&self.registry), self.id.namespace(), part(self.id.path())), format!("#{}", self.id), Vec::new())
    }
}
