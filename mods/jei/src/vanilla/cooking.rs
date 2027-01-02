//! The furnace, smoker, blast furnace and campfire: `AbstractCookingCategory` and
//! `CookingCategoryExtension`.
use crate::api::*;
use crate::gui::colors::{self, GuiColor};
use crate::ingredients::item;
use mod_api::{ClientHost, Identifier, ItemStack, Text};

pub struct Page {
    ty: RecipeType<GameRecipe>,
    title: &'static str,
    icon: Option<Picture>,
    /// Ticks, for a recipe that says none.
    time: i32,
    size: [i32; 2],
}

impl Page {
    pub fn all(host: &dyn ClientHost) -> [Self; 4] {
        let page = |ty, block, title, time, size| Self { ty, title, icon: super::icon(host, block), time, size };
        [
            page(recipe_types::smelting(), "furnace", "gui.jei.category.smelting", 200, [116, 54]),
            page(recipe_types::smoking(), "smoker", "gui.jei.category.smoking", 100, [82, 54]),
            page(recipe_types::blasting(), "blast_furnace", "gui.jei.category.blasting", 100, [82, 54]),
            page(recipe_types::campfire_cooking(), "campfire", "gui.jei.category.campfire", 400, [82, 44]),
        ]
    }
    fn has_fuel(&self) -> bool {
        self.ty.uid().path() != "campfire_cooking"
    }
    /// What burns, and what is left of it.
    fn fuel(&self, cx: &Context, recipe: &GameRecipe) -> (SlotDisplay, Option<SlotDisplay>) {
        if !self.has_fuel() {
            return (SlotDisplay::Empty, None);
        }
        split(fuel(cx, self.ty.uid(), recipe))
    }
}

/// `AbstractCookingCategory.getFuel`.
pub fn fuel(cx: &Context, page: &Identifier, recipe: &GameRecipe) -> SlotDisplay {
    let usual = if let Some(GameDisplay::Cooking { fuel, .. }) = &recipe.display { fuel.clone() } else { SlotDisplay::AnyFuel };
    cx.jei.extensions().cooking(page, recipe).fuel(recipe, usual)
}
fn split(fuel: SlotDisplay) -> (SlotDisplay, Option<SlotDisplay>) {
    match fuel {
        SlotDisplay::WithRemainder(input, left) => (*input, Some(*left)),
        fuel => (fuel, None),
    }
}
/// `isSpecificFuel`: only this burns for it.
pub fn is_specific(fuel: &SlotDisplay) -> bool {
    let fuel = if let SlotDisplay::WithRemainder(input, _) = fuel { input } else { fuel };
    !matches!(fuel, SlotDisplay::AnyFuel | SlotDisplay::Empty)
}

impl RecipeCategory for Page {
    type Recipe = GameRecipe;
    fn recipe_type(&self) -> RecipeType<GameRecipe> {
        self.ty.clone()
    }
    fn title(&self) -> Text {
        super::words(self.title)
    }
    fn width(&self) -> i32 {
        self.size[0]
    }
    fn height(&self) -> i32 {
        self.size[1]
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &GameRecipe, focuses: &FocusGroup) {
        let (fuel, left) = self.fuel(cx, recipe);
        let x = self.size[0] - 21;
        let y = match (self.has_fuel(), &left) {
            (false, _) => 9,
            (true, None) => 19,
            (true, Some(_)) => 5,
        };
        let input = builder.input(1, 1).standard_background().id();
        if !fuel.is_empty() {
            let role = if is_specific(&fuel) { Role::Input } else { Role::RenderOnly };
            builder.slot(role).position(1, 37).standard_background().add(fuel);
        }
        let output = builder.output(x, y).output_background().id();
        if let Some(left) = left {
            builder.output(x, 33).output_background().add(left);
        }
        cx.jei.extensions().cooking(self.ty.uid(), recipe).set_recipe(cx, recipe, builder, input, output, focuses);
    }
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &GameRecipe, focuses: &FocusGroup) {
        let extension = cx.jei.extensions().cooking(self.ty.uid(), recipe);
        let (time, experience) = if let Some(GameDisplay::Cooking { time, experience, .. }) = &recipe.display { (*time, *experience) } else { (0, 0.0) };
        let time = extension.cooking_time(recipe, if time > 0 { time } else { self.time });
        assert!(time > 0, "Cooking time must be greater than zero: {time}");
        let [w, h] = self.size;
        let whole = Rect::new(0, 0, w, h);
        extras.animated_arrow(time).position(if w == 82 { 26 } else { (w - 24) / 2 }, if self.has_fuel() { 17 } else { 7 });
        extras.animated_flame(300).position(1, 20);
        let experience = extension.experience(recipe, if self.has_fuel() { experience } else { 0.0 });
        if experience > 0.0 {
            let words = vec![Text::translate("gui.jei.category.smelting.experience", vec![Text::literal(format!("{experience:?}"))])];
            let color = colors::get(GuiColor::CookingExperience);
            if self.fuel(cx, recipe).1.is_some() {
                extras.text(words, w - 42, 10).align(HorizontalAlignment::Center).color(color).position(20, 0);
            } else {
                extras.text(words, w - 20, 10).align(HorizontalAlignment::Right).color(color).place_in(whole, HorizontalAlignment::Right, VerticalAlignment::Top);
            }
        }
        let words = Text::translate("gui.jei.category.smelting.time.seconds", vec![Text::literal((time / 20).to_string())]);
        extras
            .text(vec![words], w - 42, 10)
            .align(HorizontalAlignment::Center)
            .align_vertical(VerticalAlignment::Bottom)
            .color(colors::get(GuiColor::CookingTime))
            .place_in(whole, HorizontalAlignment::Center, VerticalAlignment::Bottom);
        extension.create_extras(cx, extras, recipe, focuses);
    }
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {
        cx.jei.extensions().cooking(self.ty.uid(), recipe).on_displayed_update(cx, recipe, slots, focuses);
    }
    fn is_handled(&self, cx: &Context, recipe: &GameRecipe) -> bool {
        cx.jei.extensions().cooking(self.ty.uid(), recipe).is_handled(recipe)
    }
    fn identifier(&self, recipe: &GameRecipe) -> Option<Identifier> {
        Some(recipe.id.clone())
    }
    fn source_recipe_ids(&self, cx: &Context, recipe: &GameRecipe) -> Vec<Identifier> {
        cx.jei.extensions().cooking(self.ty.uid(), recipe).source_recipe_ids(recipe).unwrap_or_else(|| recipe.sources())
    }
    fn equality_id(&self, recipe: &GameRecipe) -> Option<Identifier> {
        Some(recipe.id.clone())
    }
    fn to_json(&self, _: &Context, recipe: &GameRecipe) -> Option<mod_api::serde_json::Value> {
        Some(super::to_json(recipe))
    }
    fn from_json(&self, cx: &Context, value: &mod_api::serde_json::Value) -> Option<GameRecipe> {
        super::from_json(cx, &self.ty, value)
    }
}

/// `CookingCategoryExtension`: recipes that say themselves what they show.
pub struct Default;

impl CookingExtension for Default {
    fn is_handled(&self, recipe: &GameRecipe) -> bool {
        matches!(recipe.display, Some(GameDisplay::Cooking { .. }))
    }
    fn set_recipe(&self, _: &Context, recipe: &GameRecipe, builder: &mut LayoutBuilder, input: SlotId, output: SlotId, _: &FocusGroup) {
        if let Some(GameDisplay::Cooking { ingredient, result, .. }) = &recipe.display {
            builder.at(input).add(ingredient.clone());
            builder.at(output).add(result.clone());
        }
    }
}

/// `FurnaceRecipeMaker`: a bucket below a wet sponge is filled with its water.
pub fn sponge(host: &dyn ClientHost, all: &[GameRecipe]) -> Option<GameRecipe> {
    let sponge = all.iter().find(|recipe| recipe.id.to_string() == "minecraft:sponge" && &*recipe.serializer == "minecraft:smelting")?;
    let recipe = sponge.recipe()?;
    let [wet, bucket, water] = ["wet_sponge", "bucket", "water_bucket"].map(|id| item(host, &format!("minecraft:{id}")));
    let wet = wet?;
    if !recipe.ingredients.first()?.test(host, &ItemStack::of(wet)) {
        return None;
    }
    let output = recipe.results.first()?.clone();
    let fuel = SlotDisplay::WithRemainder(Box::new(SlotDisplay::Item(bucket?)), Box::new(SlotDisplay::Item(water?)));
    let Some(GameDisplay::Cooking { time, experience, .. }) = sponge.display else { return None };
    if time <= 0 {
        return None;
    }
    let id = Identifier::parse("minecraft:/sponge_with_bucket").ok()?;
    Some(GameRecipe::smelting(id, SlotDisplay::Composite(vec![SlotDisplay::Item(wet)]), fuel, output, time, experience).made_from(sponge.id.clone()))
}
