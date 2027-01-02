//! What Minecraft's recipes show: `Recipe.display()` and `Ingredient.display()`. Horizon gives the
//! recipes as their files, so the same is read from those here.
use super::stacks;
use crate::api::*;
use mod_api::{ClientHost, Identifier, Ingredient, ItemStack, Recipe, RecipeRule, RecipeTemplate, Tag};
use mod_api::serde_json::Value;
use std::sync::Arc;

fn item(host: &dyn ClientHost, id: &str) -> Option<SlotDisplay> {
    crate::ingredients::item(host, id).map(SlotDisplay::Item)
}

/// `Ingredient.display()`, from the ingredient in a recipe's file.
pub fn ingredient(host: &dyn ClientHost, json: &Value) -> SlotDisplay {
    let read = || match host.recipe_ingredient(&json.to_string()) {
        Ok(Some(ingredient)) => of_ingredient(host, json, &ingredient),
        _ => SlotDisplay::Empty,
    };
    match json {
        Value::String(id) => match id.strip_prefix('#') {
            Some(tag) => Identifier::parse(tag).map_or(SlotDisplay::Empty, SlotDisplay::Tag),
            None => SlotDisplay::Composite(item(host, id).into_iter().collect()),
        },
        Value::Array(all) => SlotDisplay::Composite(all.iter().map(|one| ingredient(host, one)).collect()),
        Value::Object(fields) => {
            let kind = ["neoforge:ingredient_type", "fabric:type", "type"].iter().find_map(|key| fields.get(*key)?.as_str());
            match (kind, fields.get("children").and_then(Value::as_array)) {
                (Some("neoforge:compound"), Some(children)) => SlotDisplay::Composite(children.iter().map(|child| ingredient(host, child)).collect()),
                _ => read(),
            }
        }
        _ => SlotDisplay::Empty,
    }
}
/// The same for one that was read already. Its tags are lists of items by now.
fn of_ingredient(host: &dyn ClientHost, json: &Value, ingredient: &Ingredient) -> SlotDisplay {
    if let Some(display) = &ingredient.display {
        return slot_display(host, &Tag::Compound((**display).clone()));
    }
    let components = json.get("components").filter(|_| ingredient.rule.is_some());
    let with = |components: &Value| {
        let stack = |id: &String| host.item_from_json(&mod_api::serde_json::json!({"id": id, "count": 1, "components": components}).to_string()).ok()?;
        SlotDisplay::Composite(ingredient.order.iter().filter_map(stack).map(SlotDisplay::Stack).collect())
    };
    if let Some(components) = components {
        return with(components);
    }
    SlotDisplay::Composite(ingredient.order.iter().filter_map(|id| item(host, id)).collect())
}

fn text(tag: Option<&Tag>) -> Option<String> {
    if let Some(Tag::String(text)) = tag { Some(text.to_string_lossy()) } else { None }
}
/// A `SlotDisplay` that a data pack wrote out.
fn slot_display(host: &dyn ClientHost, tag: &Tag) -> SlotDisplay {
    let Tag::Compound(fields) = tag else { return SlotDisplay::Empty };
    let get = |key: &str| fields.get(&key.into());
    let child = |key: &str| get(key).map_or(SlotDisplay::Empty, |tag| slot_display(host, tag));
    let kind = text(get("type")).unwrap_or_default();
    match kind.strip_prefix("minecraft:").unwrap_or(&kind) {
        "any_fuel" => SlotDisplay::AnyFuel,
        "item" => text(get("item")).and_then(|id| item(host, &id)).unwrap_or_default(),
        "item_stack" => get("item")
            .and_then(|stack| match stack {
                Tag::String(id) => Some(ItemStack::of(crate::ingredients::item(host, &id.to_string_lossy())?)),
                stack => host.item_from_snbt(&crate::snbt::write(stack)),
            })
            .map_or(SlotDisplay::Empty, SlotDisplay::Stack),
        "tag" => text(get("tag")).and_then(|tag| Identifier::parse(&tag).ok()).map_or(SlotDisplay::Empty, SlotDisplay::Tag),
        "with_any_potion" => SlotDisplay::WithAnyPotion(Box::new(child("display"))),
        "only_with_component" => SlotDisplay::OnlyWithComponent(Box::new(child("source")), text(get("component")).unwrap_or_default()),
        "with_remainder" => SlotDisplay::WithRemainder(Box::new(child("input")), Box::new(child("remainder"))),
        "dyed" => dyed(child("target"), child("dye")),
        "composite" => match get("contents") {
            Some(Tag::List(all)) => SlotDisplay::Composite(all.iter().map(|one| slot_display(host, one)).collect()),
            _ => SlotDisplay::Empty,
        },
        _ => SlotDisplay::Empty,
    }
}

/// `SlotDisplay.DyedSlotDemo`: up to 16 examples of a thing in the colour of a dye.
fn dyed(target: SlotDisplay, dye: SlotDisplay) -> SlotDisplay {
    SlotDisplay::Computed(Arc::new(move |cx| {
        let targets = crate::ingredients::stacks_of(cx, &target);
        let dyes = crate::ingredients::stacks_of(cx, &dye);
        (0..(targets.len() * dyes.len()).min(16))
            .map(|i| {
                let mut stack = targets[i % targets.len()].clone();
                let color = super::dyes::mixed(super::dyes::worn(cx.host, &stack), super::dyes::of(cx.host, &dyes[i / targets.len()]));
                stacks::set(cx.host, &mut stack, "minecraft:dyed_color", Tag::Int(color));
                stack.into()
            })
            .collect()
    }))
}

fn made(host: &dyn ClientHost, template: &RecipeTemplate) -> SlotDisplay {
    stacks::create(host, template, None).map_or(SlotDisplay::Empty, SlotDisplay::Stack)
}
fn result(host: &dyn ClientHost, recipe: &Recipe) -> SlotDisplay {
    let from_file = || recipe.json.get("result").and_then(|json| host.recipe_result(&json.to_string()).ok()?);
    recipe.results.first().cloned().or_else(from_file).map_or(SlotDisplay::Empty, SlotDisplay::Stack)
}

/// `ShapedRecipePattern`: the ingredients row by row, without empty rows and columns around them.
fn shaped(host: &dyn ClientHost, json: &Value) -> Option<(usize, usize, Vec<SlotDisplay>)> {
    let rows: Vec<Vec<char>> = json.get("pattern")?.as_array()?.iter().filter_map(|row| Some(row.as_str()?.chars().collect())).collect();
    let key = json.get("key")?.as_object()?;
    let filled = |row: usize, column: usize| rows[row].get(column).is_some_and(|symbol| *symbol != ' ');
    let wide = rows.iter().map(Vec::len).max()?;
    let columns: Vec<usize> = (0..wide).filter(|column| (0..rows.len()).any(|row| filled(row, *column))).collect();
    let used: Vec<usize> = (0..rows.len()).filter(|row| (0..wide).any(|column| filled(*row, column))).collect();
    let (left, right, top, bottom) = (*columns.first()?, *columns.last()?, *used.first()?, *used.last()?);
    let at = |row: usize, column: usize| {
        let symbol = rows[row].get(column).filter(|symbol| **symbol != ' ')?;
        key.get(&symbol.to_string()).map(|json| ingredient(host, json))
    };
    let all = (top..=bottom).flat_map(|row| (left..=right).map(move |column| (row, column))).map(|(row, column)| at(row, column).unwrap_or_default()).collect();
    Some((right - left + 1, bottom - top + 1, all))
}

/// The first display of a crafting recipe. None for the ones that Minecraft calls special.
fn crafting(host: &dyn ClientHost, recipe: &Recipe) -> Option<GameDisplay> {
    let json = &*recipe.json;
    let field = |name: &str| json.get(name).map_or(SlotDisplay::Empty, |json| ingredient(host, json));
    match &recipe.rule {
        Some(RecipeRule::Transmute { min, add_count, result, .. }) => {
            let mut ingredients = vec![field("input")];
            ingredients.extend(std::iter::repeat_n(field("material"), *min));
            let mut result = result.clone();
            if *add_count {
                result.count += *min as u32;
            }
            Some(GameDisplay::Shapeless { ingredients, result: made(host, &result) })
        }
        Some(RecipeRule::Dye { .. }) => {
            let dye = SlotDisplay::OnlyWithComponent(Box::new(field("dye")), "minecraft:dye".into());
            Some(GameDisplay::Shapeless { ingredients: vec![field("target"), dye.clone()], result: dyed(field("target"), dye) })
        }
        Some(RecipeRule::Imbue { result, .. }) => {
            let mut ingredients = vec![field("material"); 9];
            ingredients[4] = SlotDisplay::WithAnyPotion(Box::new(field("source")));
            Some(GameDisplay::Shaped { width: 3, height: 3, ingredients, result: SlotDisplay::WithAnyPotion(Box::new(made(host, result))) })
        }
        Some(_) => None,
        None => {
            if let Some((width, height, ingredients)) = shaped(host, json) {
                return Some(GameDisplay::Shaped { width, height, ingredients, result: result(host, recipe) });
            }
            let ingredients: Vec<_> = json.get("ingredients")?.as_array()?.iter().map(|json| ingredient(host, json)).collect();
            Some(GameDisplay::Shapeless { ingredients, result: result(host, recipe) })
        }
    }
}

/// `Recipe.display().getFirst()`.
fn first(host: &dyn ClientHost, page: &str, recipe: &Recipe) -> Option<GameDisplay> {
    let json = &*recipe.json;
    match page {
        "minecraft:crafting" => crafting(host, recipe).filter(|display| match display {
            GameDisplay::Shaped { width, height, .. } => *width <= 3 && *height <= 3,
            GameDisplay::Shapeless { ingredients, .. } => (1..=9).contains(&ingredients.len()),
            _ => false,
        }),
        "minecraft:stonecutting" => {
            let result = match &recipe.rule {
                Some(RecipeRule::Stonecutting { result, .. }) => SlotDisplay::Stack(result.clone()),
                _ => result(host, recipe),
            };
            Some(GameDisplay::Stonecutting { input: ingredient(host, json.get("ingredient")?), result })
        }
        "minecraft:smelting" | "minecraft:smoking" | "minecraft:blasting" | "minecraft:campfire_cooking" => Some(GameDisplay::Cooking {
            ingredient: ingredient(host, json.get("ingredient")?),
            fuel: SlotDisplay::AnyFuel,
            result: result(host, recipe),
            time: cooking_time(page, recipe.cooking_time),
            experience: recipe.experience.unwrap_or(0.0),
        }),
        _ => None,
    }
}

/// How many ticks it takes. Since Minecraft 26.4 a recipe for the smoker or the blast furnace says twice the time, and
/// those two work twice as fast (`minecraft:cooking/speed_default`). Before, a recipe said what it took.
fn cooking_time(page: &str, said: Option<u32>) -> i32 {
    let said = said.and_then(|time| time.try_into().ok()).unwrap_or(0);
    if matches!(page, "minecraft:smoking" | "minecraft:blasting") { (said + 1) / 2 } else { said }
}

/// Every recipe of the game for one page, in the order of their names.
pub fn recipes(host: &dyn ClientHost, page: &str) -> Vec<GameRecipe> {
    let all = host.recipes_of_type(page);
    let mut out: Vec<GameRecipe> =
        all.iter().enumerate().filter_map(|(at, recipe)| Some(GameRecipe::of(Identifier::parse(&recipe.id).ok()?, &all, at, first(host, page, recipe)))).collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}
