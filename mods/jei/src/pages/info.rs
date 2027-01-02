//! What a mod tells about its items: `IngredientInfoRecipeCategory`.
use crate::api::*;
use mod_api::{Identifier, Text};

const WIDTH: i32 = 170;
const HEIGHT: i32 = 125;

/// `IngredientInfoRecipe`.
pub struct Info {
    /// What it is about.
    pub ingredients: Vec<TypedIngredient>,
    /// The words.
    pub description: Vec<Text>,
}

/// The page.
pub struct Page;

/// `RecipeTypes.INFORMATION`.
pub fn recipe_type() -> RecipeType<Info> {
    RecipeType::new(Identifier::parse("jei:information").expect("a name"))
}

/// What a mod asked for with [`RecipeRegistration::add_info`], without what isn't valid.
pub fn recipe(cx: &Context, ingredients: Vec<TypedIngredient>, description: Vec<Text>) -> Info {
    let all = cx.jei.ingredients();
    let ingredients = ingredients.into_iter().filter_map(|ingredient| all.checked(cx.host, ingredient)).map(|ingredient| all.normalize(&ingredient)).collect();
    Info { ingredients, description }
}

impl RecipeCategory for Page {
    type Recipe = Info;
    fn recipe_type(&self) -> RecipeType<Info> {
        recipe_type()
    }
    fn title(&self) -> Text {
        Text::translate("gui.jei.category.itemInformation", vec![])
    }
    fn width(&self) -> i32 {
        WIDTH
    }
    fn height(&self) -> i32 {
        HEIGHT
    }
    fn icon(&self) -> Option<Picture> {
        Some(std::sync::Arc::new(Sprite::new("jei:icons/info", 16, 16)))
    }
    fn set_recipe(&self, _: &Context, builder: &mut LayoutBuilder, info: &Info, _: &FocusGroup) {
        builder.input((WIDTH - 16) / 2, 1).standard_background().add_all(info.ingredients.iter().cloned());
        builder.invisible(Role::Output).add_all(info.ingredients.iter().cloned());
    }
    fn create_extras(&self, _: &Context, extras: &mut Extras, info: &Info, _: &FocusGroup) {
        extras.scroll_text(Rect::new(0, 22, WIDTH, HEIGHT - 22), &info.description);
    }
}
