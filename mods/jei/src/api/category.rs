//! A kind of recipe and its page: `IRecipeType`, `IRecipeCategory` and `IRecipeCategoryDecorator`.
use super::*;
use mod_api::{DrawContext, Identifier, Text};
use std::any::Any;
use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

/// `IRecipeType`: the name of a kind of recipe, and what its recipes are in Rust.
pub struct RecipeType<T> {
    uid: Identifier,
    recipe: PhantomData<fn() -> T>,
}

impl<T> RecipeType<T> {
    /// The kind of recipe with this name. Every mod that uses the name must use the same type.
    pub fn new(uid: Identifier) -> Self {
        Self { uid, recipe: PhantomData }
    }
    /// Its name.
    pub fn uid(&self) -> &Identifier {
        &self.uid
    }
}

impl<T> Clone for RecipeType<T> {
    fn clone(&self) -> Self {
        Self::new(self.uid.clone())
    }
}

impl<T> fmt::Debug for RecipeType<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RecipeType({})", self.uid)
    }
}

/// `IRecipeCategory`: a page for one kind of recipe.
#[allow(unused_variables)]
pub trait RecipeCategory: Send + Sync + 'static {
    /// What a recipe is.
    type Recipe: Send + Sync + 'static;
    /// Which kind of recipe it shows.
    fn recipe_type(&self) -> RecipeType<Self::Recipe>;
    /// The words above the page.
    fn title(&self) -> Text;
    /// The width of one recipe.
    fn width(&self) -> i32;
    /// The height of one recipe.
    fn height(&self) -> i32;
    /// The picture on its tab, 16 by 16. Without one, JEI shows where the recipe is made.
    fn icon(&self) -> Option<Picture>;
    /// Puts the slots of a recipe on the page. `focuses` is what the player looked up.
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &Self::Recipe, focuses: &FocusGroup);
    /// Puts more than slots on the page: arrows, words, buttons.
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &Self::Recipe, focuses: &FocusGroup) {}
    /// Draws below the slots.
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, recipe: &Self::Recipe, slots: &[RecipeSlot], mouse: [f64; 2]) {}
    /// Called when the slots begin to show something else, to change one after another with
    /// [`RecipeSlot::show_instead`].
    fn on_displayed_update(&self, cx: &Context, recipe: &Self::Recipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {}
    /// Adds to the tooltip where no slot is below the mouse.
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &Self::Recipe, slots: &[RecipeSlot], mouse: [f64; 2]) {}
    /// Whether the page can show this recipe.
    fn is_handled(&self, cx: &Context, recipe: &Self::Recipe) -> bool {
        true
    }
    /// The name of a recipe, when it has one. Only recipes with a name can be bookmarked, unless
    /// [`to_json`](Self::to_json) says how.
    fn identifier(&self, recipe: &Self::Recipe) -> Option<Identifier> {
        None
    }
    /// The recipes of the game that this one was made from, for its tooltip.
    fn source_recipe_ids(&self, cx: &Context, recipe: &Self::Recipe) -> Vec<Identifier> {
        self.identifier(recipe).filter(|id| !id.path().starts_with('/')).into_iter().collect()
    }
    /// When two recipes with the same name are the same recipe, that name (`equals`). Otherwise every
    /// recipe counts as another one.
    fn equality_id(&self, recipe: &Self::Recipe) -> Option<Identifier> {
        None
    }
    /// Whether JEI draws a box around a recipe.
    fn needs_border(&self) -> bool {
        true
    }
    /// How a bookmark keeps a recipe (`getCodec`). Without it, JEI keeps its name and output.
    fn to_json(&self, cx: &Context, recipe: &Self::Recipe) -> Option<mod_api::serde_json::Value> {
        None
    }
    /// The recipe that a bookmark kept with [`to_json`](Self::to_json).
    fn from_json(&self, cx: &Context, value: &mod_api::serde_json::Value) -> Option<Self::Recipe> {
        None
    }
}

/// `IRecipeCategoryDecorator`: adds to every recipe of another mod's page.
#[allow(unused_variables)]
pub trait CategoryDecorator<T>: Send + Sync {
    /// Changes which recipes of the game a recipe was made from.
    fn source_recipe_ids(&self, ids: &mut Vec<Identifier>, recipe: &T) {}
    /// Draws over the page.
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, recipe: &T, slots: &[RecipeSlot], mouse: [f64; 2]) {}
    /// Adds to the tooltip where no slot is below the mouse.
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &T, slots: &[RecipeSlot], mouse: [f64; 2]) {}
}

/// A recipe of any kind.
pub type AnyRecipe = Arc<dyn Any + Send + Sync>;

/// A page of any kind. A [`RecipeCategory`] is one by itself. A recipe of another kind than the
/// page's is a mistake of whoever passes it, and stops with an error.
pub trait AnyCategory: Send + Sync {
    /// The name of the kind of recipe.
    fn uid(&self) -> Identifier;
    /// [`RecipeCategory::title`].
    fn title(&self) -> Text;
    /// Width and height of one recipe.
    fn size(&self) -> [i32; 2];
    /// [`RecipeCategory::icon`].
    fn icon(&self) -> Option<Picture>;
    /// [`RecipeCategory::set_recipe`].
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &AnyRecipe, focuses: &FocusGroup);
    /// [`RecipeCategory::create_extras`].
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &AnyRecipe, focuses: &FocusGroup);
    /// [`RecipeCategory::draw`].
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]);
    /// [`RecipeCategory::on_displayed_update`].
    fn on_displayed_update(&self, cx: &Context, recipe: &AnyRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup);
    /// [`RecipeCategory::tooltip`].
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]);
    /// [`RecipeCategory::is_handled`]. Also false for a recipe of another kind.
    fn is_handled(&self, cx: &Context, recipe: &AnyRecipe) -> bool;
    /// [`RecipeCategory::identifier`].
    fn identifier(&self, recipe: &AnyRecipe) -> Option<Identifier>;
    /// [`RecipeCategory::source_recipe_ids`].
    fn source_recipe_ids(&self, cx: &Context, recipe: &AnyRecipe) -> Vec<Identifier>;
    /// [`RecipeCategory::equality_id`].
    fn equality_id(&self, recipe: &AnyRecipe) -> Option<Identifier>;
    /// [`RecipeCategory::needs_border`].
    fn needs_border(&self) -> bool;
    /// [`RecipeCategory::to_json`].
    fn to_json(&self, cx: &Context, recipe: &AnyRecipe) -> Option<mod_api::serde_json::Value>;
    /// [`RecipeCategory::from_json`].
    fn from_json(&self, cx: &Context, value: &mod_api::serde_json::Value) -> Option<AnyRecipe>;
}

fn of<T: 'static>(recipe: &AnyRecipe) -> &T {
    recipe.downcast_ref().expect("a recipe of another type than its category's")
}

impl<C: RecipeCategory> AnyCategory for C {
    fn uid(&self) -> Identifier {
        self.recipe_type().uid
    }
    fn title(&self) -> Text {
        RecipeCategory::title(self)
    }
    fn size(&self) -> [i32; 2] {
        [self.width(), self.height()]
    }
    fn icon(&self) -> Option<Picture> {
        RecipeCategory::icon(self)
    }
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &AnyRecipe, focuses: &FocusGroup) {
        RecipeCategory::set_recipe(self, cx, builder, of(recipe), focuses);
    }
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &AnyRecipe, focuses: &FocusGroup) {
        RecipeCategory::create_extras(self, cx, extras, of(recipe), focuses);
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]) {
        RecipeCategory::draw(self, cx, draw, of(recipe), slots, mouse);
    }
    fn on_displayed_update(&self, cx: &Context, recipe: &AnyRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {
        RecipeCategory::on_displayed_update(self, cx, of(recipe), slots, focuses);
    }
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]) {
        RecipeCategory::tooltip(self, cx, tooltip, of(recipe), slots, mouse);
    }
    fn is_handled(&self, cx: &Context, recipe: &AnyRecipe) -> bool {
        recipe.downcast_ref().is_some_and(|recipe| RecipeCategory::is_handled(self, cx, recipe))
    }
    fn identifier(&self, recipe: &AnyRecipe) -> Option<Identifier> {
        RecipeCategory::identifier(self, of(recipe))
    }
    fn source_recipe_ids(&self, cx: &Context, recipe: &AnyRecipe) -> Vec<Identifier> {
        RecipeCategory::source_recipe_ids(self, cx, of(recipe))
    }
    fn equality_id(&self, recipe: &AnyRecipe) -> Option<Identifier> {
        RecipeCategory::equality_id(self, of(recipe))
    }
    fn needs_border(&self) -> bool {
        RecipeCategory::needs_border(self)
    }
    fn to_json(&self, cx: &Context, recipe: &AnyRecipe) -> Option<mod_api::serde_json::Value> {
        RecipeCategory::to_json(self, cx, of(recipe))
    }
    fn from_json(&self, cx: &Context, value: &mod_api::serde_json::Value) -> Option<AnyRecipe> {
        RecipeCategory::from_json(self, cx, value).map(|recipe| Arc::new(recipe) as AnyRecipe)
    }
}

/// A decorator of any kind of recipe.
pub(crate) trait AnyDecorator: Send + Sync {
    fn source_recipe_ids(&self, ids: &mut Vec<Identifier>, recipe: &AnyRecipe);
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]);
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]);
}

pub(crate) struct DecoratorOf<T, D>(pub D, pub PhantomData<fn() -> T>);

impl<T: 'static, D: CategoryDecorator<T>> AnyDecorator for DecoratorOf<T, D> {
    fn source_recipe_ids(&self, ids: &mut Vec<Identifier>, recipe: &AnyRecipe) {
        self.0.source_recipe_ids(ids, of(recipe));
    }
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]) {
        self.0.draw(cx, draw, of(recipe), slots, mouse);
    }
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &AnyRecipe, slots: &[RecipeSlot], mouse: [f64; 2]) {
        self.0.tooltip(cx, tooltip, of(recipe), slots, mouse);
    }
}
