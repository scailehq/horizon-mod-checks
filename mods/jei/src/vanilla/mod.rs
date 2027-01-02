//! Minecraft's own pages: `VanillaPlugin`.
mod anvil;
pub mod brewing;
mod compost;
pub mod cooking;
pub mod crafting;
mod displays;
mod dyes;
pub(crate) mod fireworks;
mod fuel;
mod grindstone;
mod smithing;
pub mod stacks;
mod stonecutting;
mod transfer;

use crate::api::*;
use mod_api::{ClientHost, Identifier, Text};
use std::sync::Arc;

/// A block of Minecraft as a picture.
fn icon(host: &dyn ClientHost, block: &str) -> Option<Picture> {
    crate::ingredients::item(host, &format!("minecraft:{block}")).map(ingredient_picture)
}
fn words(key: &str) -> Text {
    Text::translate(key, vec![])
}
fn items(cx: &Context) -> Vec<mod_api::ItemStack> {
    cx.jei.ingredients().all(&IngredientType::item()).iter().filter_map(|ingredient| ingredient.item().cloned()).collect()
}

/// A bookmark of a recipe is only its name.
fn to_json(recipe: &GameRecipe) -> mod_api::serde_json::Value {
    recipe.id.to_string().into()
}
/// Finds the recipe with this name on its page. Older versions of JEI wrote the ones it makes itself
/// without the `/`, and put the whole recipe after the name.
fn from_json(cx: &Context, page: &RecipeType<GameRecipe>, value: &mod_api::serde_json::Value) -> Option<GameRecipe> {
    let id = Identifier::parse(value.as_str().or_else(|| value.get(0)?.as_str())?).ok()?;
    let old = id.path().starts_with("jei.shield.decoration.") || id.path().starts_with("jei.tipped.arrow.") || id.path().contains("/jei_samples/") || id.to_string() == "minecraft:sponge_with_bucket";
    let named = |id: &Identifier| {
        let all = cx.jei.recipes().lookup(cx, page, &FocusGroup::EMPTY, true);
        all.iter().map(|recipe| &**recipe).find(|recipe| recipe.id == *id).cloned()
    };
    named(&id).or_else(|| named(&Identifier::from_parts(id.namespace(), &format!("/{}", id.path())).ok().filter(|_| old)?))
}

/// The plugin with everything of Minecraft itself. It is always the first.
#[derive(Default)]
pub struct Vanilla {
    stars: fireworks::Shared,
}

fn page(name: &str) -> Identifier {
    Identifier::parse(&format!("minecraft:{name}")).expect("a name")
}

impl Plugin for Vanilla {
    fn uid(&self) -> Identifier {
        Identifier::parse("jei:minecraft").expect("a name")
    }
    fn register_subtypes(&self, host: &dyn ClientHost, subtypes: &mut crate::ingredients::subtypes::Subtypes) {
        subtypes.vanilla(host);
    }
    fn register_ingredients(&self, cx: &Context, _: &mut IngredientRegistration) {
        cx.jei.ingredients().register_vanilla(cx.host);
    }
    fn register_mod_info(&self, _: &Context, mods: &ModNames) {
        mods.add_aliases("minecraft", ["mc".to_owned()]);
    }
    fn register_categories(&self, cx: &Context, categories: &mut Categories) {
        categories.add(crafting::Page::new(cx.host));
        categories.add(stonecutting::Page::new(cx.host));
        for page in cooking::Page::all(cx.host) {
            categories.add(page);
        }
        categories.add(smithing::Page::new(cx.host));
        categories.add(compost::Page::new(cx.host));
        for page in fuel::Page::all(cx.host) {
            categories.add(page);
        }
        categories.add(brewing::Page::new(cx.host));
        categories.add(anvil::Page::new(cx.host));
        categories.add(grindstone::Page::new(cx.host));
    }
    fn register_vanilla_extensions(&self, _: &Context, extensions: &mut VanillaExtensions) {
        extensions.add_crafting("minecraft:crafting_special_firework_rocket", fireworks::Rocket);
        extensions.add_crafting("minecraft:crafting_special_firework_star", self.stars.clone());
        extensions.add_crafting("minecraft:crafting_special_firework_star_fade", self.stars.clone());
        extensions.add_smithing("minecraft:smithing_transform", smithing::Transform);
        extensions.add_smithing("minecraft:smithing_trim", smithing::Trim);
    }
    fn register_crafting_stations(&self, cx: &Context, stations: &mut Stations) {
        for (pages, blocks) in [
            (&["crafting"] as &[&str], &["crafting_table", "crafter"] as &[&str]),
            (&["campfire_cooking"], &["campfire", "soul_campfire"]),
            (&["stonecutting"], &["stonecutter"]),
            (&["smelting", "smelting_fuel"], &["furnace"]),
            (&["smoking", "smoking_fuel"], &["smoker"]),
            (&["blasting", "blasting_fuel"], &["blast_furnace"]),
            (&["brewing"], &["brewing_stand"]),
            (&["anvil"], &["anvil"]),
            (&["grindstone"], &["grindstone"]),
            (&["smithing"], &["smithing_table"]),
            (&["compostable"], &["composter"]),
        ] {
            let pages: Vec<Identifier> = pages.iter().map(|name| page(name)).collect();
            for block in blocks {
                if let Some(item) = crate::ingredients::item(cx.host, &format!("minecraft:{block}")) {
                    stations.add(&pages.iter().collect::<Vec<_>>(), item);
                }
            }
        }
    }
    fn register_advanced(&self, cx: &Context, advanced: &mut Advanced) {
        advanced.add_simple_recipe_plugin(recipe_types::crafting(), fireworks::Lookup::new(cx, self.stars.clone()));
    }
    fn register_recipes(&self, cx: &Context, recipes: &mut RecipeRegistration) {
        let host = cx.host;
        if host.recipe_types().iter().all(|kind| host.recipes_of_type(kind).is_empty()) {
            return;
        }
        let (handled, unhandled): (Vec<_>, Vec<_>) = displays::recipes(host, "minecraft:crafting").into_iter().partition(|recipe| cx.jei.extensions().crafting(cx, recipe).is_some());
        recipes.add(cx, &recipe_types::crafting(), handled);
        recipes.add(cx, &recipe_types::crafting(), crafting::replacements(cx, &unhandled));
        recipes.add(cx, &recipe_types::stonecutting(), displays::recipes(host, "minecraft:stonecutting"));
        for ty in [recipe_types::smelting(), recipe_types::smoking(), recipe_types::blasting(), recipe_types::campfire_cooking()] {
            let mut all = displays::recipes(host, &ty.uid().to_string());
            all.retain(|recipe| cx.jei.extensions().cooking(ty.uid(), recipe).is_handled(recipe));
            if ty.uid().path() == "smelting" {
                all.extend(cooking::sponge(host, &all));
            }
            recipes.add(cx, &ty, all);
        }
        for ty in [recipe_types::smelting_fuel(), recipe_types::smoking_fuel(), recipe_types::blasting_fuel()] {
            recipes.add(cx, &ty, fuel::recipes(cx));
        }
        recipes.add(cx, &recipe_types::anvil(), anvil::recipes(cx));
        recipes.add(cx, &recipe_types::smithing(), displays::recipes(host, "minecraft:smithing"));
        recipes.add(cx, &recipe_types::composting(), compost::recipes(cx));
        recipes.add(cx, &recipe_types::brewing(), brewing::recipes(cx));
        recipes.add(cx, &recipe_types::grindstone(), grindstone::recipes(cx));
    }
    fn register_transfer_handlers(&self, _: &Context, transfers: &mut crate::transfer::Transfers) {
        transfer::register(transfers);
    }
    fn register_gui_handlers(&self, _: &Context, screens: &mut crate::screens::ScreenHandlers) {
        let menu = |name: &str| Screens::Menu(format!("minecraft:{name}"));
        for (on, [x, y, w, h], pages) in [
            (menu("crafting"), [88, 32, 28, 23], &["crafting"] as &[&str]),
            (menu("crafter_3x3"), [88, 32, 28, 23], &["crafting"]),
            (Screens::Inventory, [137, 29, 10, 13], &["crafting"]),
            (menu("brewing_stand"), [97, 16, 14, 30], &["brewing"]),
            (menu("furnace"), [78, 32, 28, 23], &["smelting", "smelting_fuel"]),
            (menu("smoker"), [78, 32, 28, 23], &["smoking", "smoking_fuel"]),
            (menu("blast_furnace"), [78, 32, 28, 23], &["blasting", "blasting_fuel"]),
            (menu("anvil"), [102, 48, 22, 15], &["anvil"]),
            (menu("grindstone"), [92, 31, 28, 21], &["grindstone"]),
            (menu("smithing"), [68, 49, 22, 15], &["smithing"]),
        ] {
            screens.add_recipe_click_area(on, Rect::new(x, y, w, h), pages.iter().map(|name| page(name)).collect());
        }
    }
}

/// It as the first plugin.
pub fn plugin() -> Arc<dyn Plugin> {
    Arc::new(Vanilla::default())
}
