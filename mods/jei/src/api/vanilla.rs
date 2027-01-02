//! Minecraft's own pages for other mods: `RecipeTypes`, `IVanillaRecipeFactory`, `ICraftingGridHelper`
//! and `mezz.jei.api.recipe.category.extensions.vanilla`.
use super::*;
use crate::log;
use mod_api::{DrawContext, Identifier, ItemStack, Recipe};
use std::collections::HashMap;
use std::sync::Arc;

/// `RecipeTypes`: Minecraft's own pages. Name one of these to say that a block of yours crafts, smelts
/// and so on.
pub mod recipe_types {
    use super::*;
    macro_rules! types {
        ($($(#[$doc:meta])* $name:ident: $recipe:ty = $uid:literal;)*) => { $(
            $(#[$doc])*
            pub fn $name() -> RecipeType<$recipe> {
                RecipeType::new(Identifier::parse($uid).expect("a name"))
            }
        )* };
    }
    types! {
        /// The crafting table.
        crafting: GameRecipe = "minecraft:crafting";
        /// The stonecutter.
        stonecutting: GameRecipe = "minecraft:stonecutting";
        /// The furnace.
        smelting: GameRecipe = "minecraft:smelting";
        /// The smoker.
        smoking: GameRecipe = "minecraft:smoking";
        /// The blast furnace.
        blasting: GameRecipe = "minecraft:blasting";
        /// The campfire.
        campfire_cooking: GameRecipe = "minecraft:campfire_cooking";
        /// The smithing table.
        smithing: GameRecipe = "minecraft:smithing";
        /// What burns in a furnace.
        smelting_fuel: Fuel = "minecraft:smelting_fuel";
        /// What burns in a smoker.
        smoking_fuel: Fuel = "minecraft:smoking_fuel";
        /// What burns in a blast furnace.
        blasting_fuel: Fuel = "minecraft:blasting_fuel";
        /// The brewing stand.
        brewing: Brewing = "minecraft:brewing";
        /// The anvil.
        anvil: Anvil = "minecraft:anvil";
        /// The grindstone.
        grindstone: Grindstone = "minecraft:grindstone";
        /// The composter.
        composting: Compost = "minecraft:compostable";
    }
}

/// What a recipe of the game shows: the first `RecipeDisplay` of Minecraft's own.
#[derive(Clone, Debug)]
pub enum GameDisplay {
    /// Crafting where the places matter: row by row, empty places too.
    Shaped {
        /// Places in a row.
        width: usize,
        /// Rows.
        height: usize,
        /// The ingredients.
        ingredients: Vec<SlotDisplay>,
        /// What is made.
        result: SlotDisplay,
    },
    /// Crafting where the places don't matter.
    Shapeless {
        /// The ingredients.
        ingredients: Vec<SlotDisplay>,
        /// What is made.
        result: SlotDisplay,
    },
    /// A furnace, smoker, blast furnace or campfire.
    Cooking {
        /// What goes in.
        ingredient: SlotDisplay,
        /// What burns. [`SlotDisplay::WithRemainder`] shows what is left of it as well.
        fuel: SlotDisplay,
        /// What is made.
        result: SlotDisplay,
        /// Ticks.
        time: i32,
        /// Experience.
        experience: f32,
    },
    /// The stonecutter.
    Stonecutting {
        /// What goes in.
        input: SlotDisplay,
        /// What is made.
        result: SlotDisplay,
    },
}

/// `RecipeHolder`: a recipe of the game with its name, or one that looks like it and is only shown.
#[derive(Clone, Debug)]
pub struct GameRecipe {
    /// Its name. One that the game doesn't have starts with a `/`, after the mod.
    pub id: Identifier,
    /// Which kind of recipe file it is: `minecraft:crafting_shaped`. Extensions go by this.
    pub serializer: Arc<str>,
    /// What it shows. Recipes that depend on what is in them have none.
    pub display: Option<GameDisplay>,
    /// The recipe of the game that it was made from, when it isn't that itself.
    pub source: Option<Identifier>,
    recipe: Option<(Arc<[Recipe]>, usize)>,
}

impl GameRecipe {
    pub(crate) fn of(id: Identifier, all: &Arc<[Recipe]>, at: usize, display: Option<GameDisplay>) -> Self {
        let serializer = all[at].json.get("type").and_then(|ty| ty.as_str()).unwrap_or_default();
        Self { id, serializer: mod_api_id(serializer).into(), display, source: None, recipe: Some((all.clone(), at)) }
    }
    fn made(id: Identifier, serializer: &str, display: GameDisplay) -> Self {
        Self { id, serializer: serializer.into(), display: Some(display), source: None, recipe: None }
    }
    /// The same recipe under another name, made from the one with this name.
    #[must_use]
    pub fn named(&self, id: Identifier) -> Self {
        Self { id, source: Some(self.source.clone().unwrap_or_else(|| self.id.clone())), ..self.clone() }
    }
    /// Says which recipe of the game it was made from.
    #[must_use]
    pub fn made_from(mut self, source: Identifier) -> Self {
        self.source = Some(source);
        self
    }
    /// The recipe of the game, when it is one.
    pub fn recipe(&self) -> Option<&Recipe> {
        self.recipe.as_ref().map(|(all, at)| &all[*at])
    }
    /// `createShapedRecipeBuilder`: a crafting recipe where the places matter, `width` in a row.
    pub fn shaped(id: Identifier, width: usize, ingredients: Vec<SlotDisplay>, result: impl Into<SlotDisplay>) -> Self {
        assert!((1..=3).contains(&width) && !ingredients.is_empty() && ingredients.len().is_multiple_of(width) && ingredients.len() / width <= 3, "a crafting recipe is 1 to 3 wide and high");
        Self::made(id, "minecraft:crafting_shaped", GameDisplay::Shaped { width, height: ingredients.len() / width, ingredients, result: result.into() })
    }
    /// A crafting recipe where the places don't matter.
    pub fn shapeless(id: Identifier, ingredients: Vec<SlotDisplay>, result: impl Into<SlotDisplay>) -> Self {
        assert!((1..=9).contains(&ingredients.len()), "a crafting recipe has 1 to 9 ingredients");
        Self::made(id, "minecraft:crafting_shapeless", GameDisplay::Shapeless { ingredients, result: result.into() })
    }
    /// `createSmeltingRecipe`. `fuel` is mostly [`SlotDisplay::AnyFuel`].
    pub fn smelting(id: Identifier, ingredient: impl Into<SlotDisplay>, fuel: SlotDisplay, result: ItemStack, time: i32, experience: f32) -> Self {
        assert!(time > 0, "cookingTime must be greater than 0");
        assert!(experience.is_finite() && experience >= 0.0, "experience must be greater than or equal to 0");
        Self::made(id, "minecraft:smelting", GameDisplay::Cooking { ingredient: ingredient.into(), fuel, result: result.into(), time, experience })
    }
    pub(crate) fn sources(&self) -> Vec<Identifier> {
        self.source.clone().or_else(|| (!self.id.path().starts_with('/')).then(|| self.id.clone())).into_iter().collect()
    }
}

fn mod_api_id(id: &str) -> String {
    Identifier::parse(id).map_or_else(|_| id.into(), |id| id.to_string())
}

/// `IJeiFuelingRecipe`: something that burns.
#[derive(Clone, Debug)]
pub struct Fuel {
    /// What burns.
    pub inputs: Vec<ItemStack>,
    /// How many ticks, in a furnace.
    pub burn_time: i32,
}

/// `IJeiCompostingRecipe`: something for the composter.
#[derive(Clone, Debug)]
pub struct Compost {
    /// What goes in.
    pub inputs: Vec<ItemStack>,
    /// How often it fills a layer, from 0 to 1.
    pub chance: f32,
    /// Its name.
    pub uid: Identifier,
}

/// `IJeiAnvilRecipe`. With equally many on each side they belong together one by one.
#[derive(Clone, Debug)]
pub struct Anvil {
    /// In the left slot.
    pub left: Vec<ItemStack>,
    /// In the right slot.
    pub right: Vec<ItemStack>,
    /// What comes out.
    pub outputs: Vec<ItemStack>,
    /// Its name.
    pub uid: Option<Identifier>,
}

/// `IJeiGrindstoneRecipe`. With equally many on each side they belong together one by one.
#[derive(Clone, Debug)]
pub struct Grindstone {
    /// In the top slot.
    pub top: Vec<ItemStack>,
    /// In the bottom slot; `None` is nothing.
    pub bottom: Vec<Option<ItemStack>>,
    /// What comes out.
    pub outputs: Vec<ItemStack>,
    /// The least and the most experience. JEI works it out when there is none here.
    pub experience: Option<[i32; 2]>,
    /// Its name.
    pub uid: Option<Identifier>,
}

/// `IJeiBrewingRecipe`.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Brewing {
    /// What goes on top. More than one show one after another.
    pub ingredients: Vec<ItemStack>,
    /// The bottles before.
    pub inputs: Vec<ItemStack>,
    /// The bottles after.
    pub output: ItemStack,
    /// Its name. Two with the same name are the same recipe.
    pub uid: Identifier,
}

impl Brewing {
    /// `createBrewingRecipe`. JEI counts by itself how many brews it takes from a bottle of water.
    pub fn new(cx: &Context, ingredients: Vec<ItemStack>, inputs: Vec<ItemStack>, output: ItemStack, uid: Identifier) -> Self {
        assert!(!ingredients.is_empty() && !inputs.is_empty(), "a brewing recipe needs ingredients and bottles");
        cx.jei.brews().add(cx, &inputs, &output);
        Self { ingredients, inputs, output, uid }
    }
}

/// `ICraftingGridHelper`: puts recipes in the nine places of a crafting grid the way JEI always does.
/// For recipes without a shape, `width` and `height` are 0.
pub mod crafting_grid {
    use super::*;

    /// Something in a place, with a name to find the slot by.
    pub type Named<'n> = (&'n str, SlotDisplay);

    fn size([width, height]: [usize; 2], count: usize) -> [usize; 2] {
        if width == 0 || height == 0 {
            let size = match count {
                5.. => 3,
                2..=4 => 2,
                _ => 1,
            };
            return [size, size];
        }
        assert!(width * height <= 9, "There are not enough slots (9) to hold a recipe of this size. ({width}x{height})");
        [width, height]
    }
    /// `getCraftingIndex`: which of the nine places the ingredient with this number gets.
    pub fn index(at: usize, width: usize, height: usize) -> usize {
        match (width, height) {
            (1, 2 | 3) => at * 3 + 1,
            (1, _) => 4,
            (_, 1) => at + 3,
            (2, _) => at + usize::from(at > 1) + usize::from(at > 3),
            (_, 2) => at + 3,
            _ => at,
        }
    }
    /// The place of each ingredient, for a recipe of this size.
    pub fn places(size: [usize; 2], count: usize) -> impl Iterator<Item = usize> {
        let [width, height] = self::size(size, count);
        (0..count).map(move |at| index(at, width, height))
    }
    fn set(builder: &mut LayoutBuilder, count: usize, shape: [usize; 2], mut fill: impl FnMut(usize, &mut SlotBuilder)) -> Vec<SlotId> {
        if shape.contains(&0) {
            builder.shapeless();
        }
        let mut at = [None; 9];
        for (ingredient, place) in places(shape, count).enumerate() {
            at[place] = Some(ingredient);
        }
        (0..9)
            .map(|place| {
                let slot = builder.input((place % 3) as i32 * 18 + 1, (place / 3) as i32 * 18 + 1).standard_background();
                if let Some(ingredient) = at[place] {
                    fill(ingredient, slot);
                }
                slot.id()
            })
            .collect()
    }
    /// `createAndSetIngredientsFromDisplays`: nine slots with the ingredients in them.
    pub fn inputs(builder: &mut LayoutBuilder, ingredients: &[SlotDisplay], width: usize, height: usize) -> Vec<SlotId> {
        set(builder, ingredients.len(), [width, height], |at, slot| {
            slot.add(ingredients[at].clone());
        })
    }
    /// `createAndSetNamedIngredients`: the same with names. `None` is an empty place.
    pub fn named_inputs(builder: &mut LayoutBuilder, ingredients: &[Option<Named>], width: usize, height: usize) -> Vec<SlotId> {
        set(builder, ingredients.len(), [width, height], |at, slot| {
            if let Some((name, display)) = &ingredients[at] {
                slot.name(name).add(display.clone());
            }
        })
    }
    /// `createAndSetInputs`: the same with lists of ingredients, shown one after another.
    pub fn listed_inputs<T: Into<TypedIngredient> + Clone>(builder: &mut LayoutBuilder, ingredients: &[Vec<T>], width: usize, height: usize) -> Vec<SlotId> {
        set(builder, ingredients.len(), [width, height], |at, slot| {
            slot.add_all(ingredients[at].iter().cloned());
        })
    }
    /// `createAndSetOutputs`: the slot of what is made.
    pub fn output<'b, 'a>(builder: &'b mut LayoutBuilder<'a>, output: impl Into<SlotDisplay>) -> &'b mut SlotBuilder<'a> {
        builder.output(95, 19).output_background().add(output)
    }
}

/// `ICraftingCategoryExtension`: how a mod's own kind of crafting recipe is shown.
#[allow(unused_variables)]
pub trait CraftingExtension: Send + Sync {
    /// Whether it can be shown.
    fn is_handled(&self, cx: &Context, recipe: &GameRecipe) -> bool {
        true
    }
    /// The ingredients.
    fn ingredients(&self, cx: &Context, recipe: &GameRecipe) -> Vec<SlotDisplay>;
    /// Width and height, or zeros when the places don't matter.
    fn size(&self, recipe: &GameRecipe) -> [usize; 2] {
        [0, 0]
    }
    /// Puts it on the page.
    fn set_recipe(&self, cx: &Context, builder: &mut LayoutBuilder, recipe: &GameRecipe, focuses: &FocusGroup) {
        if let Some(GameDisplay::Shaped { result, .. } | GameDisplay::Shapeless { result, .. }) = &recipe.display {
            crafting_grid::output(builder, result.clone());
        }
        let [width, height] = self.size(recipe);
        crafting_grid::inputs(builder, &self.ingredients(cx, recipe), width, height);
    }
    /// Puts more on the page: words, buttons.
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &GameRecipe, focuses: &FocusGroup) {}
    /// Draws on the page.
    fn draw(&self, cx: &Context, draw: &mut dyn DrawContext, recipe: &GameRecipe, mouse: [f64; 2]) {}
    /// Adds to the tooltip where no slot is below the mouse.
    fn tooltip(&self, cx: &Context, tooltip: &mut TooltipBuilder, recipe: &GameRecipe, mouse: [f64; 2]) {}
    /// The slots begin to show something else.
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {}
    /// The recipes of the game it was made from, when that isn't itself.
    fn source_recipe_ids(&self, recipe: &GameRecipe) -> Option<Vec<Identifier>> {
        None
    }
}

/// `ISmithingCategoryExtension`: how a mod's own kind of smithing recipe is shown.
#[allow(unused_variables)]
pub trait SmithingExtension: Send + Sync {
    /// Fills the slot of the template.
    fn set_template(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder);
    /// Fills the slot of what is changed.
    fn set_base(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder);
    /// Fills the slot of what is added.
    fn set_addition(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder);
    /// Fills the slot of what is made, with a few examples if there are many.
    fn set_output(&self, cx: &Context, recipe: &GameRecipe, slot: &mut SlotBuilder) {}
    /// The slots (template, base, addition, output) begin to show something else.
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {}
    /// The recipes of the game it was made from, when that isn't itself.
    fn source_recipe_ids(&self, recipe: &GameRecipe) -> Option<Vec<Identifier>> {
        None
    }
}

/// `ICookingCategoryExtension`: how a mod's own kind of furnace, smoker, blast furnace or campfire
/// recipe is shown.
#[allow(unused_variables)]
pub trait CookingExtension: Send + Sync {
    /// Whether it can be shown.
    fn is_handled(&self, recipe: &GameRecipe) -> bool {
        true
    }
    /// Fills the slots of what goes in and what comes out.
    fn set_recipe(&self, cx: &Context, recipe: &GameRecipe, builder: &mut LayoutBuilder, input: SlotId, output: SlotId, focuses: &FocusGroup);
    /// What burns, instead of `fuel`. [`SlotDisplay::Empty`] is no slot for it.
    fn fuel(&self, recipe: &GameRecipe, fuel: SlotDisplay) -> SlotDisplay {
        fuel
    }
    /// How many ticks it takes, more than 0.
    fn cooking_time(&self, recipe: &GameRecipe, time: i32) -> i32 {
        time
    }
    /// How much experience it gives. 0 shows none.
    fn experience(&self, recipe: &GameRecipe, experience: f32) -> f32 {
        experience
    }
    /// Puts more on the page.
    fn create_extras(&self, cx: &Context, extras: &mut Extras, recipe: &GameRecipe, focuses: &FocusGroup) {}
    /// The slots begin to show something else.
    fn on_displayed_update(&self, cx: &Context, recipe: &GameRecipe, slots: &mut [RecipeSlot], focuses: &FocusGroup) {}
    /// The recipes of the game it was made from, when that isn't itself.
    fn source_recipe_ids(&self, recipe: &GameRecipe) -> Option<Vec<Identifier>> {
        None
    }
}

/// `IBrewingCategoryExtension`: turns a mod's own kind of brewing recipe into ones JEI can show.
pub trait BrewingExtension: Send + Sync {
    /// The recipes it stands for. Each needs a name of its own.
    fn recipes(&self, cx: &Context, recipe: &GameRecipe) -> Vec<Brewing>;
}

/// `IVanillaCategoryExtensionRegistration`: for a mod with its own kind of recipe that belongs on one
/// of Minecraft's pages. Kinds go by the `type` in the recipe's file, such as `mymod:crafting_shaped_nbt`.
#[derive(Default)]
pub struct VanillaExtensions {
    crafting: HashMap<String, Arc<dyn CraftingExtension>>,
    smithing: HashMap<String, Arc<dyn SmithingExtension>>,
    cooking: HashMap<(Identifier, String), Arc<dyn CookingExtension>>,
    brewing: HashMap<String, Arc<dyn BrewingExtension>>,
}

fn add<K: std::hash::Hash + Eq + std::fmt::Debug, V>(all: &mut HashMap<K, V>, key: K, value: V) {
    if all.contains_key(&key) {
        log::error(format_args!("An extension has already been registered for: {key:?}"));
        return;
    }
    all.insert(key, value);
}

impl VanillaExtensions {
    /// For the crafting page.
    pub fn add_crafting(&mut self, kind: &str, extension: impl CraftingExtension + 'static) {
        add(&mut self.crafting, kind.into(), Arc::new(extension));
    }
    /// For the smithing page.
    pub fn add_smithing(&mut self, kind: &str, extension: impl SmithingExtension + 'static) {
        add(&mut self.smithing, kind.into(), Arc::new(extension));
    }
    /// For one of the four cooking pages.
    pub fn add_cooking(&mut self, page: &RecipeType<GameRecipe>, kind: &str, extension: impl CookingExtension + 'static) {
        add(&mut self.cooking, (page.uid().clone(), kind.into()), Arc::new(extension));
    }
    /// For the brewing page.
    pub fn add_brewing(&mut self, kind: &str, extension: impl BrewingExtension + 'static) {
        add(&mut self.brewing, kind.into(), Arc::new(extension));
    }
    /// The one for a crafting recipe. One that can't show it is passed over for JEI's own.
    pub(crate) fn crafting(&self, cx: &Context, recipe: &GameRecipe) -> Option<&dyn CraftingExtension> {
        let own = self.crafting.get(&*recipe.serializer).map(|own| &**own);
        own.filter(|own| own.is_handled(cx, recipe)).or_else(|| Some(&crate::vanilla::crafting::Default as &dyn CraftingExtension).filter(|usual| usual.is_handled(cx, recipe)))
    }
    pub(crate) fn smithing(&self, recipe: &GameRecipe) -> Option<&dyn SmithingExtension> {
        self.smithing.get(&*recipe.serializer).map(|own| &**own)
    }
    pub(crate) fn cooking(&self, page: &Identifier, recipe: &GameRecipe) -> &dyn CookingExtension {
        self.cooking.get(&(page.clone(), recipe.serializer.to_string())).map_or(&crate::vanilla::cooking::Default, |own| &**own)
    }
    pub(crate) fn brewing(&self, recipe: &GameRecipe) -> Option<&dyn BrewingExtension> {
        self.brewing.get(&*recipe.serializer).map(|own| &**own)
    }
}
