//! Every item in the list, from the creative tabs: `ItemStackListFactory`.
use super::items::Items;
use super::{component, item};
use crate::api::{Uid, UidContext};
use mod_api::Compound;
use mod_api::ClientHost;
use mod_api::{CreativeModeTabInfo, Identifier, ItemStack, Tag};
use std::collections::{HashMap, HashSet};

/// The tabs that aren't a category (`CreativeModeTab.Type`).
const NOT_A_CATEGORY: [&str; 4] = ["minecraft:search", "minecraft:hotbar", "minecraft:inventory", "minecraft:survival_inventory"];

/// The creative tabs that are a category.
pub fn category_tabs(host: &dyn ClientHost) -> Vec<CreativeModeTabInfo> {
    tabs_and_search(host).0
}

/// The category tabs, and everything the search tab shows.
fn tabs_and_search(host: &dyn ClientHost) -> (Vec<CreativeModeTabInfo>, Vec<ItemStack>) {
    match host.built_creative_tabs().or_else(|_| host.creative_tabs()) {
        Ok(tabs) => {
            let (others, categories): (Vec<_>, Vec<_>) = tabs.tabs.into_iter().partition(|tab| NOT_A_CATEGORY.contains(&tab.id.to_string().as_str()));
            let search = others.into_iter().find(|tab| tab.id.to_string() == "minecraft:search");
            let categories = with_operator_tab(host, categories);
            (categories, search.map(|tab| tab.display_items).unwrap_or_default())
        }
        Err(error) => {
            crate::log::error(format_args!("The creative tabs can't be read, so the ingredient list is empty: {error:?}"));
            Default::default()
        }
    }
}

const OPERATOR_TAB: &str = "minecraft:op_blocks";
/// The operator tab of 26.4.1 without its paintings: an item, and a state of its block.
const OPERATOR_ITEMS: [(&str, Option<(&str, &str)>); 30] = {
    const fn plain(id: &str) -> (&str, Option<(&str, &str)>) {
        (id, None)
    }
    const fn test(mode: &str) -> (&str, Option<(&str, &str)>) {
        ("minecraft:test_block", Some(("mode", mode)))
    }
    const fn light(level: &str) -> (&str, Option<(&str, &str)>) {
        ("minecraft:light", Some(("level", level)))
    }
    [
        plain("minecraft:command_block"),
        plain("minecraft:chain_command_block"),
        plain("minecraft:repeating_command_block"),
        plain("minecraft:command_block_minecart"),
        plain("minecraft:jigsaw"),
        plain("minecraft:structure_block"),
        plain("minecraft:structure_void"),
        plain("minecraft:barrier"),
        plain("minecraft:debug_stick"),
        plain("minecraft:test_instance_block"),
        plain("minecraft:test_block"),
        test("log"),
        test("fail"),
        test("accept"),
        plain("minecraft:light"),
        light("14"),
        light("13"),
        light("12"),
        light("11"),
        light("10"),
        light("9"),
        light("8"),
        light("7"),
        light("6"),
        light("5"),
        light("4"),
        light("3"),
        light("2"),
        light("1"),
        light("0"),
    ]
};

/// `hasOperatorItemsTabPermissions`: JEI fills the operator tab in more cases than the game does. Horizon gives a mod
/// that tab only as the game fills it, so what is in it stands here.
fn with_operator_tab(host: &dyn ClientHost, mut tabs: Vec<CreativeModeTabInfo>) -> Vec<CreativeModeTabInfo> {
    let filled = tabs.iter().any(|tab| tab.id.to_string() == OPERATOR_TAB && !tab.display_items.is_empty());
    let shown = crate::config::get().cheating.show_hidden || crate::link::is_operator().unwrap_or_else(|| option_is_on(host));
    if filled || !shown {
        return tabs;
    }
    let (Ok(id), Some(icon)) = (Identifier::parse(OPERATOR_TAB), item(host, OPERATOR_ITEMS[0].0)) else { return tabs };
    tabs.retain(|tab| tab.id != id);
    let name = host.translate("itemGroup.op").unwrap_or_else(|| "Operator Utilities".into());
    let tab = CreativeModeTabInfo::new(id, name, ItemStack::of(icon), operator_items(host));
    tabs.insert(after_the_games_own(tabs.iter().map(|tab| tab.id.namespace())), tab);
    tabs
}

/// The game's option "Operator Items Tab", from its file: who joins right at the start has no frame before the list is made.
fn option_is_on(host: &dyn ClientHost) -> bool {
    std::fs::read_to_string(host.instance_dir().join("options.txt")).is_ok_and(|options| says_on(&options))
}
fn says_on(options: &str) -> bool {
    options.lines().any(|line| line.trim() == "operatorItemsTab:true")
}

/// The operator tab is the last of the game's own, and the tabs of mods follow.
fn after_the_games_own<'a>(namespaces: impl Iterator<Item = &'a str>) -> usize {
    namespaces.enumerate().filter(|(_, namespace)| *namespace == "minecraft").last().map_or(0, |(at, _)| at + 1)
}

fn operator_items(host: &dyn ClientHost) -> Vec<ItemStack> {
    let blocks = OPERATOR_ITEMS.iter().filter_map(|(id, state)| match state {
        None => item(host, id).map(ItemStack::of),
        Some((name, value)) => {
            let mut states = Compound::new();
            states.insert((*name).into(), Tag::String((*value).into()));
            with_component(host, id, "minecraft:block_state", Tag::Compound(states))
        }
    });
    // The paintings that can't be placed by chance.
    let variants = host.registry_entries("minecraft:painting_variant").unwrap_or_default();
    let paintings = variants.into_iter().filter_map(|variant| {
        let variant = variant.to_string();
        let entry = host.registry_entry("minecraft:painting_variant", &variant)?;
        let placeable = host.registry_entry_in_tag(&entry, "minecraft:placeable")?;
        (!placeable).then(|| with_component(host, "minecraft:painting", "minecraft:painting/variant", Tag::String(variant.as_str().into())))?
    });
    blocks.chain(paintings).collect()
}

/// `getSearchTabDisplayItems`, as far as no tab shows them: the enchanted books below their highest level.
/// Horizon keeps them only in the search tab, and they belong to the first tab that shows their item.
fn only_in_search(tabs: &[CreativeModeTabInfo], search: Vec<ItemStack>, uid: &dyn Fn(&ItemStack) -> Uid) -> HashMap<usize, Vec<ItemStack>> {
    let shown: HashSet<Uid> = tabs.iter().flat_map(|tab| &tab.display_items).map(uid).collect();
    let mut out: HashMap<usize, Vec<ItemStack>> = HashMap::new();
    for stack in search {
        if !shown.contains(&uid(&stack))
            && let Some(at) = tabs.iter().position(|tab| tab.display_items.iter().any(|other| other.item() == stack.item()))
        {
            out.entry(at).or_default().push(stack);
        }
    }
    out
}

/// The list, in the order of the creative tabs.
pub fn create(host: &dyn ClientHost, items: &Items) -> Vec<ItemStack> {
    let uid = |stack: &ItemStack| items.uid(host, stack, UidContext::Ingredient);
    let mut list: Vec<ItemStack> = Vec::new();
    let mut known: HashSet<Uid> = HashSet::new();
    let config = crate::config::get();
    let hidden_items = config.cheating.show_hidden;
    let (tabs, search) = tabs_and_search(host);
    let mut only_in_search = only_in_search(&tabs, search, &uid);
    for (at, tab) in tabs.into_iter().enumerate().filter(|(_, tab)| !crate::net::is_hidden_tab(&tab.id)) {
        // The operator tab is only filled when the game's own option for it is on.
        if tab.display_items.is_empty() && tab.id.to_string() != OPERATOR_TAB {
            crate::log::warn(format_args!("Item Group has no display items and no search tab display items. Items from this group will be missing from the JEI ingredient list. {}", tab.display_name));
        }
        for stack in tab.display_items.into_iter().chain(only_in_search.remove(&at).unwrap_or_default()) {
            if known.insert(uid(&stack)) {
                list.push(stack);
            }
        }
    }
    if hidden_items {
        for key in host.item_keys() {
            let stack = ItemStack::of(key);
            if key.id(host) != "minecraft:air" && known.insert(uid(&stack)) {
                list.push(stack);
            }
        }
    }
    let add = |list: &mut Vec<ItemStack>, known: &mut HashSet<Uid>, samples: Vec<ItemStack>, mut at: usize| {
        for sample in samples {
            if known.insert(uid(&sample)) {
                list.insert(at, sample);
                at += 1;
            }
        }
    };
    if let Some(star) = item(host, "minecraft:firework_star")
        && let Some(at) = list.iter().position(|stack| stack.item() == star && !has_colors(host, stack))
    {
        let plain = list.remove(at);
        known.remove(&uid(&plain));
        add(&mut list, &mut known, stars(host), at);
    }
    if let Some(rocket) = item(host, "minecraft:firework_rocket")
        && let Some(at) = list.iter().position(|stack| stack.item() == rocket)
    {
        add(&mut list, &mut known, rockets(host), at + 1);
    }
    list
}

fn has_colors(host: &dyn ClientHost, star: &ItemStack) -> bool {
    let Some(Tag::Compound(explosion)) = component(host, star, "minecraft:firework_explosion") else { return false };
    match explosion.get(&"colors".into()) {
        Some(Tag::IntArray(colors)) => !colors.is_empty(),
        Some(Tag::List(colors)) => !colors.is_empty(),
        _ => false,
    }
}

const RED: i32 = 0xB3_312C;
const BLUE: i32 = 0x25_3192;
const YELLOW: i32 = 0xDE_CF2A;
const WHITE: i32 = 0xF0_F0F0;

/// One firework, as its component is saved. What is usual isn't written.
pub fn explosion(shape: &str, colors: &[i32], fade: &[i32], trail: bool, twinkle: bool) -> Tag {
    let mut out = Compound::new();
    out.insert("shape".into(), Tag::String(shape.into()));
    for (name, colors) in [("colors", colors), ("fade_colors", fade)] {
        if !colors.is_empty() {
            out.insert(name.into(), Tag::IntArray(colors.to_vec()));
        }
    }
    for (name, on) in [("has_trail", trail), ("has_twinkle", twinkle)] {
        if on {
            out.insert(name.into(), Tag::Byte(1));
        }
    }
    Tag::Compound(out)
}

/// `FireworkStarIngredientFactory.createExplosions`.
pub fn explosions() -> Vec<Tag> {
    let mut out: Vec<Tag> = ["small_ball", "large_ball", "star", "creeper", "burst"].map(|shape| explosion(shape, &[RED], &[], false, false)).into();
    out.push(explosion("small_ball", &[BLUE], &[], true, false));
    out.push(explosion("small_ball", &[YELLOW], &[], false, true));
    out.push(explosion("small_ball", &[RED, BLUE], &[], false, false));
    out.push(explosion("small_ball", &[RED, BLUE], &[YELLOW, WHITE], true, true));
    out
}

/// A stack of `id` with one component.
pub fn with_component(host: &dyn ClientHost, id: &str, name: &str, value: Tag) -> Option<ItemStack> {
    let mut stack = ItemStack::of(item(host, id)?);
    let mut patch = Compound::new();
    patch.insert(name.into(), value);
    stack.set_components(patch).ok()?;
    Some(stack)
}

fn stars(host: &dyn ClientHost) -> Vec<ItemStack> {
    explosions().into_iter().filter_map(|explosion| with_component(host, "minecraft:firework_star", "minecraft:firework_explosion", explosion)).collect()
}

/// A rocket that flies this long and has these fireworks in it.
pub fn rocket(host: &dyn ClientHost, duration: i8, explosions: &[Tag]) -> Option<ItemStack> {
    let mut fireworks = Compound::new();
    if duration != 0 {
        fireworks.insert("flight_duration".into(), Tag::Byte(duration));
    }
    if !explosions.is_empty() {
        fireworks.insert("explosions".into(), Tag::List(explosions.to_vec()));
    }
    with_component(host, "minecraft:firework_rocket", "minecraft:fireworks", Tag::Compound(fireworks))
}

/// `FireworkRocketIngredientFactory`: each duration plain and with fireworks.
fn rockets(host: &dyn ClientHost) -> Vec<ItemStack> {
    let all = explosions();
    let (simple, decorated) = (&all[0], &all[all.len() - 1]);
    let decorations = [vec![simple.clone()], vec![decorated.clone()], vec![simple.clone(), decorated.clone()]];
    (1..=3).zip(decorations).flat_map(|(duration, explosions)| [rocket(host, duration, &[]), rocket(host, duration, &explosions)]).flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operator_tab_comes_before_the_tabs_of_mods() {
        assert_eq!(after_the_games_own(["minecraft", "minecraft", "geore", "wits"].into_iter()), 2);
        assert_eq!(after_the_games_own(["minecraft"].into_iter()), 1);
        assert_eq!(after_the_games_own(["geore"].into_iter()), 0);
    }

    #[test]
    fn the_option_is_read_from_the_games_file() {
        assert!(says_on("guiScale:2\r\noperatorItemsTab:true\r\n"));
        assert!(!says_on("guiScale:2\noperatorItemsTab:false\n"));
        assert!(!says_on(""));
    }

    #[test]
    fn the_operator_tab_has_all_sixteen_lights() {
        let lights: Vec<_> = OPERATOR_ITEMS.iter().filter(|(id, _)| *id == "minecraft:light").map(|(_, state)| state.map_or("15", |(_, level)| level)).collect();
        assert_eq!(lights, (0..16).rev().map(|level| level.to_string()).collect::<Vec<_>>());
    }
}
