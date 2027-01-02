//! JEI's own pages.
pub mod info;
pub mod tags;

use crate::api::*;
use mod_api::Identifier;

/// `JeiInternalPlugin`. It comes last.
pub struct Internal;

impl Plugin for Internal {
    fn uid(&self) -> Identifier {
        Identifier::parse("jei:internal").expect("a name")
    }
    fn register_categories(&self, cx: &Context, categories: &mut Categories) {
        categories.add(info::Page);
        if crate::config::get().recipes.show_tag_recipes {
            for page in tags::Page::all(cx) {
                categories.add(page);
            }
        }
    }
    fn register_recipes(&self, cx: &Context, recipes: &mut RecipeRegistration) {
        if crate::config::get().recipes.show_tag_recipes {
            for page in tags::Page::all(cx) {
                recipes.add(cx, &page.recipe_type(), page.recipes(cx));
            }
        }
    }
}
