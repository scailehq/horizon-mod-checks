//! The crafting table's page: `CraftingRecipeCategory`, `CraftingCategoryExtension` and
//! `ShieldDecorationRecipeMaker`.
use super::stacks;
use crate::api::*;
use crate::log;
use mod_api::{ClientHost, DrawContext, Identifier, Ingredient, ItemStack, RecipeRule, RecipeTemplate, Tag, Text};

const SIZE: [i32; 2] = [116, 54];

pub struct Page {
    icon: Option<Picture>,
}

impl Page {
    pub fn new(host: &dyn ClientHost) -> Self {
        Self { icon: super::icon(host, "crafting_table") }
    }
}

/// What a mod's extension draws itself.
struct Drawn(GameRecipe);
impl RecipeWidget for Drawn {
    fn position(&self) -> [i32; 2] {
        [0, 0]
    }
    fn draw(&mut self, cx: &Context, draw: &mut dyn DrawContext, _: &mut [RecipeSlot], mouse: [f64; 2]) {
        if let Some(extension) = cx.jei.extensions().crafting(cx, &self.0) {
            extension.draw(cx, draw, &self.0, mouse);
        }
    }
}

impl RecipeCategory for Page {
    type Recipe = GameRecipe;
    fn recipe_type(&self) -> RecipeType<GameRecipe> {
        recipe_types::crafting()
    }
    fn title(&self) -> Text {
        Text::translate("gui.jei.category.craftingTable", vec![])
    }
    fn width(&self) -> i32 {
        SIZE[0]
    }
    fn height(&self) -> i32 {
        SIZE[1]
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &GameRecipe, focuses: &FocusGroup) {
        let extension = cx.jei.extensions().crafting(cx, recipe).expect("only recipes that can be shown are on the page");
        extension.set_recipe(cx, builder, recipe, focuses);
    }
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &GameRecipe, focuses: &FocusGroup) {
        extras.widget(Drawn(recipe.clone()));
        let area = Rect::new(61, 0, SIZE[0] - 61, SIZE[1]);
        extras.arrow().place_in(area, HorizontalAlignment::Left, VerticalAlignment::Center);
        if let Some(extension) = cx.jei.extensions().crafting(cx, recipe) {
            extension.create_extras(cx, extras, recipe, focuses);
        }
    }
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {
        if let Some(extension) = cx.jei.extensions().crafting(cx, recipe) {
            extension.on_displayed_update(cx, recipe, slots, focuses);
        }
    }
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &GameRecipe, _: &[RecipeSlot], mouse: [f64; 2]) {
        if let Some(extension) = cx.jei.extensions().crafting(cx, recipe) {
            extension.tooltip(cx, tooltip, recipe, mouse);
        }
    }
    fn is_handled(&self, cx: &Context, recipe: &GameRecipe) -> bool {
        cx.jei.extensions().crafting(cx, recipe).is_some()
    }
    fn identifier(&self, recipe: &GameRecipe) -> Option<Identifier> {
        Some(recipe.id.clone())
    }
    fn source_recipe_ids(&self, cx: &Context, recipe: &GameRecipe) -> Vec<Identifier> {
        cx.jei.extensions().crafting(cx, recipe).and_then(|extension| extension.source_recipe_ids(recipe)).unwrap_or_else(|| recipe.sources())
    }
    fn equality_id(&self, recipe: &GameRecipe) -> Option<Identifier> {
        Some(recipe.id.clone())
    }
    fn to_json(&self, _: &Context, recipe: &GameRecipe) -> Option<mod_api::serde_json::Value> {
        Some(super::to_json(recipe))
    }
    fn from_json(&self, cx: &Context, value: &mod_api::serde_json::Value) -> Option<GameRecipe> {
        super::from_json(cx, &self.recipe_type(), value)
    }
}

/// `CraftingCategoryExtension`: recipes that show their ingredients themselves.
pub struct Default;

impl CraftingExtension for Default {
    fn is_handled(&self, _: &Context, recipe: &GameRecipe) -> bool {
        matches!(recipe.display, Some(GameDisplay::Shaped { .. } | GameDisplay::Shapeless { .. }))
    }
    fn ingredients(&self, _: &Context, recipe: &GameRecipe) -> Vec<SlotDisplay> {
        match &recipe.display {
            Some(GameDisplay::Shaped { ingredients, .. } | GameDisplay::Shapeless { ingredients, .. }) => ingredients.clone(),
            _ => Vec::new(),
        }
    }
    fn size(&self, recipe: &GameRecipe) -> [usize; 2] {
        match &recipe.display {
            Some(GameDisplay::Shaped { width, height, .. }) => [*width, *height],
            _ => [0, 0],
        }
    }
}

/// `replaceSpecialCraftingRecipes`: a page for a shield with each colour of banner, instead of the
/// one recipe that has no page.
pub fn replacements(cx: &Context, unhandled: &[GameRecipe]) -> Vec<GameRecipe> {
    let mut out = Vec::new();
    for recipe in unhandled {
        if let Some(RecipeRule::ShieldDecoration { banner, target, result }) = recipe.recipe().and_then(|recipe| recipe.rule.as_ref()) {
            out.extend(shields(cx.host, recipe, banner, target, result));
        }
    }
    out
}

fn shields(host: &dyn ClientHost, recipe: &GameRecipe, banner: &Ingredient, target: &Ingredient, result: &RecipeTemplate) -> Vec<GameRecipe> {
    let skip = |why: &str| {
        log::warn(format_args!("Skipping shield decoration recipe {} because {why}.", recipe.id));
        Vec::new()
    };
    let Some(first) = target.order.iter().find_map(|id| crate::ingredients::item(host, id)) else {
        return skip("its target ingredient has no item stacks");
    };
    // A banner is an item with patterns, named after its colour.
    let banners: Vec<_> = host
        .item_keys()
        .into_iter()
        .filter(|item| banner.items.contains(&item.id(host)))
        .filter_map(|item| {
            let color = item.id(host).to_string().split_once(':')?.1.strip_suffix("_banner")?.to_owned();
            Some((item, host.item_default_component(item, "minecraft:banner_patterns")?, color))
        })
        .collect();
    if banners.is_empty() {
        return skip("its banner ingredient has no banner items");
    }
    let shown = recipe.recipe().and_then(|recipe| recipe.json.get("target")).map_or(SlotDisplay::Empty, |json| super::displays::ingredient(host, json));
    banners
        .into_iter()
        .filter_map(|(item, patterns, color)| {
            let mut output = stacks::transmute(host, result, &ItemStack::of(first))?;
            stacks::set(host, &mut output, "minecraft:banner_patterns", patterns);
            stacks::set(host, &mut output, "minecraft:base_color", Tag::String(color.as_str().into()));
            let path = format!("/jei.shield.decoration.{}.{}", recipe.id.path(), item.id(host).to_string().replacen(':', ".", 1));
            let id = Identifier::from_parts(recipe.id.namespace(), &path).ok()?;
            let ingredients = vec![shown.clone(), SlotDisplay::Composite(vec![SlotDisplay::Item(item)])];
            Some(GameRecipe::shapeless(id, ingredients, output).made_from(recipe.id.clone()))
        })
        .collect()
}
