//! Recipes that a mod finds by itself: `IRecipeManagerPlugin` and `ISimpleRecipeManagerPlugin`.
pub use crate::recipes::{Recipes, Station};
use super::*;
use std::sync::Arc;

/// `IRecipeManagerPlugin`: finds recipes of any page when the player looks something up, for recipes
/// that are too many or too different to hand over beforehand. Answer quickly: it is asked often.
pub trait RecipePlugin: Send + Sync {
    /// Its name, for the log.
    fn name(&self) -> String;
    /// The pages that have a recipe for what was looked up.
    fn recipe_types(&self, cx: &Context, focus: &Focus) -> Vec<Identifier>;
    /// The recipes of a page: those for what was looked up, or all of them.
    fn recipes(&self, cx: &Context, page: &Identifier, focus: Option<&Focus>) -> Vec<AnyRecipe>;
}

/// `ISimpleRecipeManagerPlugin`: the same for one page.
pub trait SimpleRecipePlugin<T>: Send + Sync {
    /// Whether there are recipes that use this.
    fn is_handled_input(&self, cx: &Context, input: &TypedIngredient) -> bool;
    /// Whether there are recipes that make this.
    fn is_handled_output(&self, cx: &Context, output: &TypedIngredient) -> bool;
    /// The recipes that use it.
    fn recipes_for_input(&self, cx: &Context, input: &TypedIngredient) -> Vec<T>;
    /// The recipes that make it.
    fn recipes_for_output(&self, cx: &Context, output: &TypedIngredient) -> Vec<T>;
    /// All of them, or some examples when there is no end to them.
    fn all_recipes(&self, cx: &Context) -> Vec<T>;
}

/// `SingleTypeRecipeManagerPluginAdapter`.
pub(crate) struct OnePage<T, P> {
    pub page: RecipeType<T>,
    pub plugin: P,
}

impl<T: Send + Sync + 'static, P: SimpleRecipePlugin<T>> OnePage<T, P> {
    fn handles(&self, cx: &Context, focus: &Focus) -> bool {
        cx.jei.recipes().is_station(cx, self.page.uid(), focus)
            || match focus.role {
                Role::Input => self.plugin.is_handled_input(cx, &focus.value),
                Role::Output => self.plugin.is_handled_output(cx, &focus.value),
                Role::CraftingStation | Role::RenderOnly => false,
            }
    }
}

impl<T: Send + Sync + 'static, P: SimpleRecipePlugin<T>> RecipePlugin for OnePage<T, P> {
    fn name(&self) -> String {
        format!("{} of {}", std::any::type_name::<P>(), self.page.uid())
    }
    fn recipe_types(&self, cx: &Context, focus: &Focus) -> Vec<Identifier> {
        self.handles(cx, focus).then(|| self.page.uid().clone()).into_iter().collect()
    }
    fn recipes(&self, cx: &Context, page: &Identifier, focus: Option<&Focus>) -> Vec<AnyRecipe> {
        if page != self.page.uid() {
            return Vec::new();
        }
        let found = match focus {
            None => self.plugin.all_recipes(cx),
            Some(focus) if !self.handles(cx, focus) => Vec::new(),
            Some(focus) => {
                let mut found = match focus.role {
                    Role::Input => self.plugin.recipes_for_input(cx, &focus.value),
                    Role::Output => self.plugin.recipes_for_output(cx, &focus.value),
                    Role::CraftingStation | Role::RenderOnly => Vec::new(),
                };
                if cx.jei.recipes().is_station(cx, page, focus) && focus.role != Role::RenderOnly {
                    found.extend(self.plugin.all_recipes(cx));
                }
                found
            }
        };
        found.into_iter().map(|recipe| Arc::new(recipe) as AnyRecipe).collect()
    }
}
