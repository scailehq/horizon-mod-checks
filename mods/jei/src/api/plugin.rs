//! How a mod signs up: `IModPlugin`.
use super::*;
use crate::ingredients::subtypes::Subtypes;
use crate::log;
use crate::screens::ScreenHandlers;
use crate::transfer::Transfers;
use mod_api::Text;
use std::any::Any;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// `IModPlugin`: everything a mod adds to JEI. Every part is optional but its name. JEI asks for the
/// parts in this order, each time a world opens and when the recipes change. When a part fails, the
/// log says so and the rest goes on.
///
/// ```ignore
/// struct MyPlugin;
/// impl jei::api::Plugin for MyPlugin {
///     fn uid(&self) -> Identifier { Identifier::parse("mymod:jei").unwrap() }
///     fn register_categories(&self, _: &Context, all: &mut Categories) { all.add(MyMachinePage); }
///     fn register_recipes(&self, cx: &Context, all: &mut RecipeRegistration) { all.add(cx, &my_type(), my_recipes()); }
///     fn register_crafting_stations(&self, _: &Context, all: &mut Stations) { all.add(&[my_type().uid()], my_machine()); }
/// }
/// // In `Hooks::register` or a static:
/// jei::api::register_plugin(MyPlugin);
/// ```
#[allow(unused_variables)]
pub trait Plugin: Send + Sync {
    /// Its name: your mod's id and a word.
    fn uid(&self) -> Identifier;
    /// `configureJei`: before anything else, to turn parts of JEI off.
    fn configure(&self, features: &Features) {}
    /// `registerItemSubtypes` and `registerFluidSubtypes`: which data makes an item another one.
    fn register_subtypes(&self, host: &dyn ClientHost, subtypes: &mut Subtypes) {}
    /// `registerIngredients`: a kind of ingredient of your own, such as a gas.
    fn register_ingredients(&self, cx: &Context, ingredients: &mut IngredientRegistration) {}
    /// `registerExtraIngredients`: items that are in no creative tab.
    fn register_extra_ingredients(&self, cx: &Context, extra: &mut Vec<TypedIngredient>) {}
    /// `registerIngredientAliases`: other words to find an ingredient by.
    fn register_aliases(&self, cx: &Context, aliases: &mut Aliases) {}
    /// `registerModInfo`: other names of a mod, for the search.
    fn register_mod_info(&self, cx: &Context, mods: &ModNames) {}
    /// `registerCategories`: new pages.
    fn register_categories(&self, cx: &Context, categories: &mut Categories) {}
    /// `registerVanillaCategoryExtensions`: how your own kinds of recipe look on Minecraft's pages.
    fn register_vanilla_extensions(&self, cx: &Context, extensions: &mut VanillaExtensions) {}
    /// `registerRecipeCatalysts`: which blocks and items make the recipes of a page.
    fn register_crafting_stations(&self, cx: &Context, stations: &mut Stations) {}
    /// `registerAdvanced`: recipes found by the mod itself, changes to pages of others, and buttons
    /// next to recipes. From here on [`Jei::recipes`] is there.
    fn register_advanced(&self, cx: &Context, advanced: &mut Advanced) {}
    /// `registerRecipes`.
    fn register_recipes(&self, cx: &Context, recipes: &mut RecipeRegistration) {}
    /// `registerRecipeTransferHandlers`: moving a recipe into a window with one click.
    fn register_transfer_handlers(&self, cx: &Context, transfers: &mut Transfers) {}
    /// `registerGuiHandlers`: about the mod's screens.
    fn register_gui_handlers(&self, cx: &Context, screens: &mut ScreenHandlers) {}
    /// `onRuntimeAvailable`: JEI is ready.
    fn on_runtime_available(&self, cx: &Context) {}
    /// `onRuntimeUnavailable`: JEI stops, because the world closes or the recipes change.
    fn on_runtime_unavailable(&self, cx: &Context) {}
}

static PLUGINS: Mutex<Vec<Arc<dyn Plugin>>> = Mutex::new(Vec::new());

/// `@JeiPlugin`: hands a plugin over to JEI. Do this while your mod registers, once.
pub fn register_plugin(plugin: impl Plugin + 'static) {
    PLUGINS.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::new(plugin));
}
pub(crate) fn plugins() -> Vec<Arc<dyn Plugin>> {
    PLUGINS.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// `IJeiFeatures`: parts of JEI that a mod can turn off, for one that shows recipes itself.
#[derive(Clone, Default)]
pub struct Features {
    no_gui: Arc<AtomicBool>,
    no_effect_areas: Arc<AtomicBool>,
}

impl Features {
    /// `disableJeiGui`: no lists, no recipes, no keys.
    pub fn disable_gui(&self) {
        self.no_gui.store(true, Ordering::Relaxed);
    }
    /// `isJeiGuiEnabled`.
    pub fn is_gui_enabled(&self) -> bool {
        !self.no_gui.load(Ordering::Relaxed)
    }
    /// `disableInventoryEffectRendererGuiHandler`: the lists don't make room for the potion effects.
    pub fn disable_effect_areas(&self) {
        self.no_effect_areas.store(true, Ordering::Relaxed);
    }
    /// `getInventoryEffectRendererGuiHandlerEnabled`.
    pub(crate) fn has_effect_areas(&self) -> bool {
        !self.no_effect_areas.load(Ordering::Relaxed)
    }
}

/// `IModIngredientRegistration`.
pub struct IngredientRegistration {
    pub(crate) plugin: Identifier,
}

impl IngredientRegistration {
    /// A new kind of ingredient: all there are, how JEI handles them and how they look.
    pub fn register(&mut self, cx: &Context, all: Vec<TypedIngredient>, helper: impl IngredientHelper + 'static, renderer: impl IngredientRenderer + 'static) {
        cx.jei.ingredients().register(cx.host, all, Arc::new(helper), Arc::new(renderer), Some(self.plugin.clone()));
    }
}

/// `IIngredientAliasRegistration`. A name may be the key of a translation.
#[derive(Default)]
pub struct Aliases;

impl Aliases {
    /// Another name for exactly this one.
    pub fn add(&mut self, cx: &Context, ingredient: &TypedIngredient, name: &str) {
        cx.jei.ingredients().add_alias(cx.host, ingredient, name);
    }
    /// Another name for every version of an item or fluid.
    pub fn add_all_versions(&mut self, cx: &Context, ty: &IngredientType, of: Uid, name: &str) {
        cx.jei.ingredients().add_base_alias(ty, of, name);
    }
}

/// `IRecipeCategoryRegistration`.
#[derive(Default)]
pub struct Categories(pub(crate) Vec<Arc<dyn AnyCategory>>);

impl Categories {
    /// A new page. Pages are in this order until the player changes it.
    pub fn add(&mut self, category: impl RecipeCategory + 'static) {
        self.0.push(Arc::new(category));
    }
}

/// `IRecipeCatalystRegistration`.
#[derive(Default)]
pub struct Stations(pub(crate) HashMap<Identifier, Vec<Station>>);

impl Stations {
    /// Something that makes the recipes of these pages: a block, an item, or a tag of them. It gets
    /// a place beside the recipes, and looking up what it is used for shows the pages.
    pub fn add(&mut self, pages: &[&Identifier], station: impl Into<SlotDisplay>) {
        let station = station.into();
        for &page in pages {
            let station = station.clone();
            self.0.entry(page.clone()).or_default().push(Arc::new(move |slot| {
                slot.add(station.clone());
            }));
        }
    }
}

/// `IAdvancedRegistration`.
#[derive(Default)]
pub struct Advanced {
    pub(crate) buttons: Vec<RecipeButtonFactory>,
    pub(crate) plugins: Vec<Arc<dyn RecipePlugin>>,
    pub(crate) decorators: Vec<(Identifier, Arc<dyn AnyDecorator>)>,
    pub(crate) search: Option<Matches>,
}

/// Whether a text, the first, is found with a word, the second.
pub type Matches = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;

impl Advanced {
    /// `addRecipeManagerPlugin`: finds recipes of any page.
    pub fn add_recipe_plugin(&mut self, plugin: impl RecipePlugin + 'static) {
        self.plugins.push(Arc::new(plugin));
    }
    /// `addSimpleRecipeManagerPlugin`: finds recipes of one page.
    pub fn add_simple_recipe_plugin<T: Any + Send + Sync>(&mut self, page: RecipeType<T>, plugin: impl SimpleRecipePlugin<T> + 'static) {
        self.plugins.push(Arc::new(OnePage { page, plugin }));
    }
    /// `addRecipeCategoryDecorator`: draws on another mod's page.
    pub fn add_decorator<T: Any + Send + Sync>(&mut self, page: &RecipeType<T>, decorator: impl CategoryDecorator<T> + 'static) {
        self.decorators.push((page.uid().clone(), Arc::new(DecoratorOf(decorator, std::marker::PhantomData))));
    }
    /// `IAdvancedSearchRegistration.replaceSearchStorage`: finds words in texts another way, such as by how
    /// they sound. `matches` gets a text of an ingredient and one word of the search, both in small
    /// letters. The last mod to do this wins.
    pub fn replace_search(&mut self, matches: impl Fn(&str, &str) -> bool + Send + Sync + 'static) {
        self.search = Some(Arc::new(matches));
    }
    /// `addRecipeButtonFactory`: a button next to recipes.
    pub fn add_recipe_button(&mut self, button: impl Fn(&Context, &RecipeLayout) -> Option<Box<dyn ButtonController>> + Send + Sync + 'static) {
        self.buttons.push(Arc::new(button));
    }
}

/// `IRecipeRegistration`.
#[derive(Default)]
pub struct RecipeRegistration(pub(crate) Vec<(Vec<TypedIngredient>, Vec<Text>)>);

impl RecipeRegistration {
    /// The recipes of a page.
    pub fn add<T: Any + Send + Sync>(&mut self, cx: &Context, page: &RecipeType<T>, recipes: impl IntoIterator<Item = T>) {
        cx.jei.recipes().add(cx, page, recipes);
    }
    /// `addIngredientInfo`: a page of words about these ingredients. A long text gets more pages.
    pub fn add_info(&mut self, ingredients: Vec<TypedIngredient>, description: Vec<Text>) {
        if ingredients.is_empty() || description.is_empty() {
            log::error(format_args!("An information page needs ingredients and words"));
            return;
        }
        self.0.push((ingredients, description));
    }
}
