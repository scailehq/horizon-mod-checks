//! The game's recipes as a page shows them, `RecipeDisplayEntry`.
use crate::ids;
use crate::json::Value;
use crate::api::{RecipePage, View};
use crate::model::page::{Fitting, Laid, Own, Shown};
use mod_api::{
    Compound, Host, Identifier, Ingredient, ItemStack, Recipe, RecipeRule, RecipeTemplate, RecipeTrimPattern, Tag,
};
use std::collections::HashMap;
use std::sync::Arc;

/// The kinds that the game itself has a block for, with that block.
const STATIONS: [(&str, &str); 7] = [
    ("minecraft:crafting", "minecraft:crafting_table"),
    ("minecraft:smelting", "minecraft:furnace"),
    ("minecraft:blasting", "minecraft:blast_furnace"),
    ("minecraft:smoking", "minecraft:smoker"),
    ("minecraft:campfire_cooking", "minecraft:campfire"),
    ("minecraft:stonecutting", "minecraft:stonecutter"),
    ("minecraft:smithing", "minecraft:smithing_table"),
];

/// How many examples there are of something with endless looks.
const EXAMPLES: usize = 16;

/// Every recipe by its name.
pub struct Recipes<'a> {
    host: &'a dyn Host,
    kinds: Vec<Arc<[Recipe]>>,
    places: HashMap<String, (usize, usize)>,
}

impl Recipes<'_> {
    pub fn new(host: &dyn Host) -> Recipes<'_> {
        let kinds: Vec<Arc<[Recipe]>> = host.recipe_types().iter().map(|kind| host.recipes_of_type(kind)).collect();
        let mut places = HashMap::new();
        for (kind, all) in kinds.iter().enumerate() {
            places.extend(all.iter().enumerate().map(|(at, recipe)| (recipe.id.clone(), (kind, at))));
        }
        Recipes { host, kinds, places }
    }

    /// What a page shows of it, and its kind. A recipe of a mod's own kind has nothing that every page can show.
    pub fn find(&self, id: &str) -> Option<(Option<Arc<Shown>>, String)> {
        let (kind, at) = *self.places.get(id)?;
        let recipe = &self.kinds[kind][at];
        let shown = Making { host: self.host }.show(recipe).map(Arc::new);
        Some((shown, recipe.kind.clone()))
    }

    /// What a page of another mod shows of it.
    pub fn find_for(&self, page: &dyn RecipePage, id: Option<&str>, second: bool) -> Option<Arc<Shown>> {
        let recipe = id.and_then(|id| self.places.get(id)).map(|(kind, at)| &self.kinds[*kind][*at]);
        shown_there(page, self.host, recipe, second)
    }
}

pub fn shown_there(page: &dyn RecipePage, host: &dyn Host, recipe: Option<&Recipe>, second: bool) -> Option<Arc<Shown>> {
    let View { result, data } = page.view(host, recipe, second)?;
    Some(Arc::new(Shown { laid: Laid::Own(Own(data)), result, station: Fitting::new() }))
}

struct Making<'a> {
    host: &'a dyn Host,
}

impl Making<'_> {
    fn show(&self, recipe: &Recipe) -> Option<Shown> {
        let station = STATIONS.iter().find(|station| station.0 == recipe.kind)?.1;
        let crafting = recipe.kind == "minecraft:crafting";
        let (laid, result) = match &recipe.rule {
            None => {
                // The game's own kind of JSON, which isn't ours when a player's launcher builds this.
                let json: Value = serde_json::from_str(&recipe.json.to_string()).ok()?;
                let written = written(&json);
                let each = recipe.ingredients.iter().enumerate();
                let inputs: Vec<Fitting> = each.map(|(at, one)| self.fitting(one, written.get(at).copied())).collect();
                let laid = match pattern(&json) {
                    Some(rows) if crafting => shaped(&rows, inputs),
                    _ if crafting => Laid::Shapeless(inputs),
                    _ => Laid::One(inputs.into_iter().next()?),
                };
                (laid, recipe.results.iter().take(1).cloned().collect())
            }
            Some(RecipeRule::Stonecutting { input, result }) => (Laid::One(self.any(input)), vec![result.clone()]),
            Some(RecipeRule::SmithingTransform { template, base, addition, result }) => {
                let maybe = |part: &Option<Ingredient>| part.as_ref().map(|part| self.any(part)).unwrap_or_default();
                let laid = Laid::Smithing([maybe(template), self.any(base), maybe(addition)]);
                (laid, self.template(result, result.count, &[]))
            }
            Some(RecipeRule::SmithingTrim { template, base, addition, pattern }) => {
                let (base, material) = (self.any(base), self.any(addition));
                let result = self.trimmed(&base, &material, pattern);
                (Laid::Smithing([self.any(template), base, material]), result)
            }
            // One display for each number of things that go in: a page has room for the first.
            Some(RecipeRule::Transmute { input, material, min, add_count, result, .. }) => {
                let kept = self.any(input);
                let mut slots = vec![kept.clone()];
                slots.extend((0..*min).map(|_| self.any(material)));
                let more = if *add_count { *min as u32 } else { 0 };
                (Laid::Shapeless(slots), self.template(result, result.count + more, &kept))
            }
            Some(RecipeRule::Dye { target, dye, .. }) => {
                let target = self.any(target);
                let mut dyes = self.any(dye);
                dyes.retain(|dye| self.dye(dye).is_some());
                let mixes = dyes.iter().flat_map(|dye| target.iter().map(move |target| (target, dye)));
                let dyed = mixes.filter_map(|(target, dye)| {
                    self.with(target, "minecraft:dyed_color", Tag::Int(self.dye(dye)?))
                });
                let dyed = dyed.take(EXAMPLES).collect();
                (Laid::Shapeless(vec![target, dyes]), dyed)
            }
            Some(RecipeRule::Imbue { source, material, result }) => {
                let mut slots = vec![Some(self.any(material)); 9];
                slots[4] = Some(self.potions(self.any(source)));
                let result = self.potions(self.template(result, result.count, &[]));
                (Laid::Shaped { width: 3, height: 3, slots }, result)
            }
            // Fireworks and the like: the original finds nothing to show of them either.
            Some(_) => return None,
        };
        let station = self.host.item_key(&Identifier::parse(station).ok()?).map(ItemStack::of);
        Some(Shown { laid, result, station: station.into_iter().collect() })
    }

    fn any(&self, ingredient: &Ingredient) -> Fitting {
        self.fitting(ingredient, None)
    }

    /// Everything that fits. The file can ask for components too, which the list of names doesn't know.
    fn fitting(&self, ingredient: &Ingredient, written: Option<&Value>) -> Fitting {
        let patch = written
            .filter(|written| written["neoforge:ingredient_type"] == "neoforge:components")
            .and_then(|written| written.get("components"))
            .map(crate::marks::to_tag);
        let mut names: Vec<&String> = ingredient.order.iter().collect();
        if names.is_empty() {
            names = ingredient.items.iter().collect();
            names.sort();
        }
        names.into_iter().filter_map(|id| self.stack(id, 1, patch.as_ref())).collect()
    }

    fn stack(&self, id: &str, count: u32, components: Option<&Tag>) -> Option<ItemStack> {
        let Some(components) = components else {
            return ItemStack::new(self.host.item_key(&Identifier::parse(id).ok()?)?, count);
        };
        let mut saved = Compound::new();
        saved.insert("id".into(), Tag::String(ids::parse(id).ok()?.as_str().into()));
        saved.insert("count".into(), Tag::Int(count as i32));
        saved.insert("components".into(), components.clone());
        ItemStack::from_nbt(self.host, &saved)
    }

    /// Without an item of its own it stays what went in.
    fn template(&self, template: &RecipeTemplate, count: u32, kept: &[ItemStack]) -> Fitting {
        let make = |id: &str| self.stack(id, count, template.components.as_ref());
        match &template.item {
            Some(id) => make(id).into_iter().collect(),
            None => kept.iter().filter_map(|stack| make(&stack.item().id(self.host))).collect(),
        }
    }

    fn with(&self, stack: &ItemStack, name: &str, value: Tag) -> Option<ItemStack> {
        let mut components = Compound::new();
        components.insert(name.into(), value);
        self.stack(&stack.item().id(self.host), stack.count(), Some(&Tag::Compound(components)))
    }

    /// The color that a dye gives.
    fn dye(&self, stack: &ItemStack) -> Option<i32> {
        let Tag::String(name) = self.host.item_default_component(stack.item(), "minecraft:dye")? else { return None };
        COLORS.iter().find(|color| color.0 == name.to_string_lossy()).map(|color| color.1)
    }

    fn potions(&self, stacks: Fitting) -> Fitting {
        let known = self.host.registry_entries("minecraft:potion").unwrap_or_default();
        let filled = known.iter().flat_map(|potion| {
            let mut contents = Compound::new();
            contents.insert("potion".into(), Tag::String(potion.to_string().as_str().into()));
            let contents = Tag::Compound(contents);
            stacks.iter().filter_map(move |stack| self.with(stack, "minecraft:potion_contents", contents.clone()))
        });
        filled.collect()
    }

    /// The original picks mixes by chance. These go through all of them instead.
    fn trimmed(&self, base: &Fitting, material: &Fitting, pattern: &RecipeTrimPattern) -> Fitting {
        let pattern = match pattern {
            RecipeTrimPattern::Reference(id) => Tag::String(id.as_str().into()),
            RecipeTrimPattern::Inline { asset_id, description, decal } => Tag::compound([
                ("asset_id", Tag::String(asset_id.as_str().into())),
                ("description", description.clone()),
                ("decal", Tag::Byte(i8::from(*decal))),
            ]),
            _ => return Fitting::new(),
        };
        if base.is_empty() || material.is_empty() {
            return Fitting::new();
        }
        let mixes = (0..EXAMPLES).filter_map(|at| {
            let (base, material) = (&base[at * 7 % base.len()], &material[at % material.len()]);
            let material = self.host.item_default_component(material.item(), "minecraft:provides_trim_material")?;
            self.with(base, "minecraft:trim", Tag::compound([("material", material), ("pattern", pattern.clone())]))
        });
        mixes.collect()
    }
}

const COLORS: [(&str, i32); 16] = [
    ("white", 0xF9FFFE),
    ("orange", 0xF9801D),
    ("magenta", 0xC74EBD),
    ("light_blue", 0x3AB3DA),
    ("yellow", 0xFED83D),
    ("lime", 0x80C71F),
    ("pink", 0xF38BAA),
    ("gray", 0x474F52),
    ("light_gray", 0x9D9D97),
    ("cyan", 0x169C9C),
    ("purple", 0x8932B8),
    ("blue", 0x3C44AA),
    ("brown", 0x835432),
    ("green", 0x5E7C16),
    ("red", 0xB02E26),
    ("black", 0x1D1D21),
];

fn pattern(json: &Value) -> Option<Vec<Vec<char>>> {
    let rows = json.get("pattern")?.as_array()?.iter();
    rows.map(|row| Some(row.as_str()?.chars().collect())).collect()
}

/// The ingredients as the file has them, in the order of the game's own list.
fn written(json: &Value) -> Vec<&Value> {
    if let (Some(rows), Some(key)) = (pattern(json), json.get("key")) {
        let signs = rows.into_iter().flatten().filter(|sign| *sign != ' ');
        return signs.map(|sign| &key[sign.to_string()]).collect();
    }
    match json.get("ingredients") {
        Some(Value::Array(all)) => all.iter().collect(),
        _ => json.get("ingredient").into_iter().collect(),
    }
}

/// Without the empty rows and columns around it, `ShapedRecipePattern.shrink`.
fn shaped(rows: &[Vec<char>], inputs: Vec<Fitting>) -> Laid {
    let filled = |x: usize, y: usize| rows[y].get(x).is_some_and(|sign| *sign != ' ');
    let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns: Vec<usize> = (0..widest).filter(|x| (0..rows.len()).any(|y| filled(*x, y))).collect();
    let lines: Vec<usize> = (0..rows.len()).filter(|y| (0..widest).any(|x| filled(x, *y))).collect();
    let (Some(left), Some(right), Some(top), Some(bottom)) =
        (columns.first(), columns.last(), lines.first(), lines.last())
    else {
        return Laid::Shaped { width: 0, height: 0, slots: Vec::new() };
    };
    let mut inputs = inputs.into_iter();
    let places = (*top..=*bottom).flat_map(|y| (*left..=*right).map(move |x| (x, y)));
    let slots = places.map(|(x, y)| if filled(x, y) { inputs.next() } else { None }).collect();
    Laid::Shaped { width: right - left + 1, height: bottom - top + 1, slots }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_edges_of_a_pattern_go_away() {
        let rows: Vec<Vec<char>> = ["   ", " a ", " bc"].iter().map(|row| row.chars().collect()).collect();
        let Laid::Shaped { width, height, slots } = shaped(&rows, vec![Vec::new(); 3]) else { panic!() };
        let filled: Vec<bool> = slots.iter().map(Option::is_some).collect();
        assert_eq!((width, height, filled), (2, 2, vec![true, false, true, true]));
    }
}
