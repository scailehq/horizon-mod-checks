//! The stonecutter's page: `StoneCuttingRecipeCategory`.
use crate::api::*;
use mod_api::{ClientHost, Identifier, Text};

pub struct Page {
    icon: Option<Picture>,
}

impl Page {
    pub fn new(host: &dyn ClientHost) -> Self {
        Self { icon: super::icon(host, "stonecutter") }
    }
}

impl RecipeCategory for Page {
    type Recipe = GameRecipe;
    fn recipe_type(&self) -> RecipeType<GameRecipe> {
        recipe_types::stonecutting()
    }
    fn title(&self) -> Text {
        super::words("gui.jei.category.stoneCutter")
    }
    fn width(&self) -> i32 {
        82
    }
    fn height(&self) -> i32 {
        34
    }
    fn icon(&self) -> Option<Picture> {
        self.icon.clone()
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, recipe: &GameRecipe, _: &FocusGroup) {
        if let Some(GameDisplay::Stonecutting { input, result }) = &recipe.display {
            builder.input(1, 9).standard_background().add(input.clone());
            builder.output(61, 9).output_background().add(result.clone());
        }
    }
    fn create_extras(&self, _: &Context, extras: &mut Extras, _: &GameRecipe, _: &FocusGroup) {
        extras.arrow().position(26, 9);
    }
    fn identifier(&self, recipe: &GameRecipe) -> Option<Identifier> {
        Some(recipe.id.clone())
    }
    fn source_recipe_ids(&self, _: &Context, recipe: &GameRecipe) -> Vec<Identifier> {
        recipe.sources()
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
