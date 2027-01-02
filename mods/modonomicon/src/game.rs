//! What the game itself knows, for reading books and building them.
use crate::api::RecipePage;
use crate::ids;
use crate::items::{Associated, Matcher};
use crate::json::{Object, Result, Value};
use crate::model::Known;
use crate::model::build::World;
use crate::model::page::Shown;
use crate::multiblock::{Blocks, Rotation};
use crate::recipes::Recipes;
use mod_api::{BlockKey, BlockState, Host, HostBlockStates, Identifier, Ingredient, ItemStack, Text};
use std::collections::HashSet;
use std::sync::Arc;

pub struct Game<'a>(pub &'a dyn Host);

fn told(why: impl std::fmt::Debug) -> String {
    format!("{why:?}")
}

/// The mods that are there. In Java the game and NeoForge are two of them.
pub fn mods(host: &dyn Host) -> Vec<String> {
    let mut mods = host.loaded_mod_ids();
    mods.extend(["minecraft", "neoforge"].map(str::to_owned));
    mods
}

/// The names of everything in it, one after the other.
fn in_order(ingredient: &Ingredient, all: &mut Vec<String>) {
    match &ingredient.children {
        _ if !ingredient.order.is_empty() => all.extend(ingredient.order.iter().cloned()),
        Some((_, children)) => children.iter().for_each(|child| in_order(child, all)),
        None => {}
    }
}

impl Known for Game<'_> {
    fn stack(&self, value: &Value) -> Result<ItemStack> {
        // `ItemStackTemplate.CODEC` takes a bare name too.
        let whole;
        let value = match value {
            Value::String(id) => {
                whole = serde_json::json!({ "id": id });
                &whole
            }
            Value::Object(_) => value,
            _ => return Err(format!("Not a json object: {value}")),
        };
        self.0.item_from_json(&value.to_string()).map_err(told)?.ok_or_else(|| "No key id".to_owned())
    }

    fn ingredient(&self, value: &Value) -> Result<Vec<ItemStack>> {
        let ingredient = self.0.recipe_ingredient(&value.to_string()).map_err(told)?;
        let ingredient = ingredient.ok_or_else(|| format!("Not an ingredient: {value}"))?;
        // The game gives them in any order. In Java they stand as in the file, or as in the tag.
        let mut order = Vec::new();
        in_order(&ingredient, &mut order);
        let keys = ingredient.item_keys(self.0).map_err(told)?;
        let mut found: Vec<_> = keys.iter().map(|item| (item.id(self.0), ItemStack::of(*item))).collect();
        found.sort_by_cached_key(|(id, _)| (order.iter().position(|name| name == id).unwrap_or(order.len()), id.clone()));
        Ok(found.into_iter().map(|(_, stack)| stack).collect())
    }

    fn text(&self, value: &Value) -> Result<Text> {
        self.0.text_from_json(&value.to_string()).map_err(told)?.ok_or_else(|| format!("Not a text: {value}"))
    }

    fn plain(&self, id: &str) -> Option<ItemStack> {
        self.0.item_key(&Identifier::parse(id).ok()?).map(ItemStack::of).filter(|_| id != "minecraft:air")
    }

    fn has_mod(&self, id: &str) -> bool {
        mods(self.0).iter().any(|there| there == id)
    }

    fn page(&self, kind: &str, json: &Object) -> Option<Result<Arc<dyn RecipePage>>> {
        crate::api::read_page(self.0, kind, &serde_json::to_string(json).unwrap_or_default())
    }
}

impl Blocks for Game<'_> {
    fn parse(&self, text: &str) -> Option<BlockState> {
        self.0.block_state_id(text)
    }

    fn default_of(&self, block: BlockKey) -> BlockState {
        let states = self.0.block_states();
        BlockState::of(&states, block, &[]).expect("a block that was found before")
    }

    fn tag(&self, id: &str) -> Option<Vec<BlockKey>> {
        let tags = self.0.tags();
        tags.blocks(tags.key(&Identifier::parse(id).ok()?)?)
    }

    fn property(&self, state: BlockState, name: &str) -> Option<String> {
        state.property(&self.0.block_states(), name).ok().flatten().map(str::to_owned)
    }

    fn is_air(&self, state: BlockState) -> bool {
        self.0.block_states().is_air(state) == Some(true)
    }

    fn is_solid(&self, state: BlockState) -> bool {
        crate::engine::is_solid(self.0, state)
    }

    fn rotated(&self, state: BlockState, rotation: Rotation) -> BlockState {
        self.0.block_states().rotated(state, [0; 3], rotation.of_game()).unwrap_or(state)
    }
}

/// The world that books are built in.
pub struct Around<'a> {
    pub game: Game<'a>,
    pub recipes: &'a Recipes<'a>,
    pub multiblocks: &'a HashSet<String>,
    pub say: &'a dyn Fn(&Text) -> String,
}

impl World for Around<'_> {
    fn recipe(&self, id: &str) -> Option<Arc<Shown>> {
        self.recipes.find(id)?.0
    }

    fn recipe_on(&self, page: &dyn RecipePage, id: Option<&str>, second: bool) -> Option<Arc<Shown>> {
        self.recipes.find_for(page, id, second)
    }

    fn recipe_kind(&self, id: &str) -> Option<String> {
        self.recipes.find(id).map(|found| found.1)
    }

    fn hover_name(&self, stack: &ItemStack) -> Text {
        self.game.0.hover_name_text(stack).unwrap_or_default()
    }

    fn entity_name(&self, id: &str) -> Option<String> {
        let id = ids::parse(id).ok()?;
        // `entity_type_exists` says no in a player's own game.
        self.game.0.registry_entry("minecraft:entity_type", &id).map(|_| ids::description("entity", &id))
    }

    fn has_multiblock(&self, id: &str) -> bool {
        self.multiblocks.contains(id)
    }

    fn say(&self, text: &Text) -> String {
        (self.say)(text)
    }
}

/// `ItemStackTemplate.matches` and the like, in the game.
pub fn fits(host: &dyn Host, item: &Matcher, stack: &ItemStack) -> bool {
    item.fits(stack, &|item, component| host.item_default_component(item, component))
}

pub fn belongs(host: &dyn Host, item: &Associated, stack: &ItemStack) -> bool {
    item.fits(stack, &|item, component| host.item_default_component(item, component))
}

pub fn wears(host: &dyn Host, stack: &ItemStack) -> bool {
    crate::items::wears(stack, &|item, component| host.item_default_component(item, component))
}
