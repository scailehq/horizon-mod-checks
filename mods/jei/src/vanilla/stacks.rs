//! What Minecraft does with stacks in an anvil, a grindstone and so on, for stacks that are only shown.
//! JEI asks a pretend menu of the game; Horizon lends none to mods, so the same sums are done here.
use crate::ingredients::component;
use mod_api::{ClientHost, Compound, EnchantmentInfo, Identifier, ItemKey, ItemStack, RecipeTemplate, Tag};

const ENCHANTMENTS: &str = "minecraft:enchantments";
const STORED: &str = "minecraft:stored_enchantments";
const REPAIR_COST: &str = "minecraft:repair_cost";

/// `ItemStack.set`: a value that the item has by itself isn't written.
pub fn set(host: &dyn ClientHost, stack: &mut ItemStack, id: &str, value: Tag) {
    stack.copy_component_from(&ItemStack::of(stack.item()), id);
    if host.item_default_component(stack.item(), id).as_ref() != Some(&value) {
        let mut patch = Compound::new();
        patch.insert(id.into(), value);
        // Only a component that can't be is refused, and these are right.
        _ = stack.apply_components(&patch);
    }
}
/// `ItemStackTemplate.create`. Without an item of its own, that of `input`.
pub fn create(host: &dyn ClientHost, template: &RecipeTemplate, input: Option<ItemKey>) -> Option<ItemStack> {
    let item = match &template.item {
        Some(id) => crate::ingredients::item(host, id)?,
        None => input?,
    };
    let mut stack = ItemStack::new(item, template.count)?;
    if let Some(Tag::Compound(patch)) = &template.components {
        stack.set_components(patch.clone()).ok()?;
    }
    Some(stack)
}
/// `TransmuteRecipe.createWithOriginalComponents`: the template, with what the input had and it doesn't say.
pub fn transmute(host: &dyn ClientHost, template: &RecipeTemplate, input: &ItemStack) -> Option<ItemStack> {
    let mut made = create(host, template, Some(input.item()))?;
    let own = made.components().map(|own| own.as_nbt().clone());
    if let Some(patch) = input.components() {
        made.apply_components(patch.as_nbt()).ok()?;
    }
    if let Some(damage) = input.damage_component() {
        made.set_damage(damage);
    }
    if let Some(own) = own {
        made.apply_components(&own).ok()?;
    }
    Some(made)
}

fn number(tag: Tag) -> Option<i32> {
    match tag {
        Tag::Byte(n) => Some(n.into()),
        Tag::Short(n) => Some(n.into()),
        Tag::Int(n) => Some(n),
        _ => None,
    }
}
/// `getMaxDamage`.
pub fn max_damage(host: &dyn ClientHost, stack: &ItemStack) -> i32 {
    component(host, stack, "minecraft:max_damage").and_then(number).or_else(|| host.max_damage(stack.item()).and_then(|max| i32::try_from(max).ok())).unwrap_or(0)
}
/// `getMaxStackSize`.
pub fn max_stack(host: &dyn ClientHost, stack: &ItemStack) -> u32 {
    component(host, stack, "minecraft:max_stack_size").and_then(number).and_then(|max| u32::try_from(max).ok()).or_else(|| host.max_stack_size(stack.item())).unwrap_or(1).max(1)
}
/// `isDamageableItem`.
pub fn is_damageable(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    max_damage(host, stack) > 0 && component(host, stack, "minecraft:unbreakable").is_none()
}
/// `getDamageValue`.
fn damage(host: &dyn ClientHost, stack: &ItemStack) -> i32 {
    i32::try_from(stack.damage()).unwrap_or(i32::MAX).clamp(0, max_damage(host, stack))
}
/// The same stack with this damage.
#[must_use]
pub fn damaged(host: &dyn ClientHost, stack: &ItemStack, damage: i32) -> ItemStack {
    let mut stack = stack.clone();
    set_damage(host, &mut stack, damage);
    stack
}
fn set_damage(host: &dyn ClientHost, stack: &mut ItemStack, damage: i32) {
    match damage.clamp(0, max_damage(host, stack)) {
        0 => stack.copy_component_from(&ItemStack::of(stack.item()), "minecraft:damage"),
        damage => stack.set_damage(damage as u32),
    }
}
/// `REPAIR_COST`.
fn repair_cost(host: &dyn ClientHost, stack: &ItemStack) -> i32 {
    component(host, stack, REPAIR_COST).and_then(number).unwrap_or(0)
}
fn set_repair_cost(host: &dyn ClientHost, stack: &mut ItemStack, cost: i32) {
    if cost == 0 {
        stack.copy_component_from(&ItemStack::of(stack.item()), REPAIR_COST);
    } else {
        set(host, stack, REPAIR_COST, Tag::Int(cost));
    }
}
/// `AnvilMenu.calculateIncreasedRepairCost`.
fn increased(cost: i32) -> i32 {
    (i64::from(cost) * 2 + 1).min(i64::from(i32::MAX)) as i32
}
/// Makes it as dear to repair as after one time in an anvil.
pub fn raise_repair_cost(host: &dyn ClientHost, stack: &mut ItemStack) {
    let cost = increased(repair_cost(host, stack));
    set_repair_cost(host, stack, cost);
}

type Levels = Vec<(String, i32)>;

fn levels_component(host: &dyn ClientHost, stack: &ItemStack) -> &'static str {
    if stack.item().id(host) == "minecraft:enchanted_book" { STORED } else { ENCHANTMENTS }
}
fn levels(host: &dyn ClientHost, stack: &ItemStack, id: &str) -> Levels {
    let Some(Tag::Compound(levels)) = component(host, stack, id) else { return Vec::new() };
    levels.iter().filter_map(|(id, level)| Some((id.to_string_lossy(), number(level.clone())?))).collect()
}
/// `getEnchantmentsForCrafting`: what is on it, or in it for a book.
pub fn enchantments(host: &dyn ClientHost, stack: &ItemStack) -> Levels {
    levels(host, stack, levels_component(host, stack))
}
/// `EnchantmentHelper.setEnchantments`.
fn set_enchantments(host: &dyn ClientHost, stack: &mut ItemStack, levels: &Levels) {
    let id = levels_component(host, stack);
    if levels.is_empty() {
        stack.copy_component_from(&ItemStack::of(stack.item()), id);
    } else {
        let levels = levels.iter().map(|(id, level)| (id.as_str().into(), Tag::Int(*level))).collect();
        set(host, stack, id, Tag::Compound(levels));
    }
}
/// The stack with one more enchantment.
#[must_use]
pub fn enchanted(host: &dyn ClientHost, stack: &ItemStack, id: &str, level: i32) -> ItemStack {
    let mut stack = stack.clone();
    let mut all = enchantments(host, &stack);
    put_level(&mut all, id, level);
    set_enchantments(host, &mut stack, &all);
    stack
}
fn put_level(levels: &mut Levels, id: &str, level: i32) {
    match levels.iter_mut().find(|entry| entry.0 == id) {
        Some(entry) => entry.1 = level,
        None => levels.push((id.into(), level)),
    }
}
fn removed(stack: &ItemStack, id: &str) -> bool {
    stack.components().is_some_and(|patch| patch.as_nbt().contains_key(&format!("!{id}").as_str().into()))
}
/// `isEnchantable`: it can still be enchanted at a table.
pub fn is_enchantable(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    component(host, stack, "minecraft:enchantable").is_some() && !removed(stack, ENCHANTMENTS) && levels(host, stack, ENCHANTMENTS).is_empty()
}
/// NeoForge's `ItemStack.supportsEnchantment`: a book takes them all.
pub fn supports(host: &dyn ClientHost, stack: &ItemStack, enchantment: &str) -> bool {
    stack.item().id(host) == "minecraft:enchanted_book" || host.enchantment_supports(enchantment, stack.item())
}
/// The items that a component names, one by one or as a tag, such as `repairable`.
pub fn holder_items(host: &dyn ClientHost, items: &Tag) -> Vec<ItemKey> {
    match items {
        Tag::String(id) => {
            let id = id.to_string_lossy();
            match id.strip_prefix('#') {
                Some(tag) => Identifier::parse(tag).ok().and_then(|tag| host.tags().items(host.tags().key(&tag)?)).unwrap_or_default(),
                None => crate::ingredients::item(host, &id).into_iter().collect(),
            }
        }
        Tag::List(all) => all.iter().flat_map(|one| holder_items(host, one)).collect(),
        _ => Vec::new(),
    }
}
/// What repairs an item in an anvil.
pub fn repair_items(host: &dyn ClientHost, stack: &ItemStack) -> Vec<ItemKey> {
    match component(host, stack, "minecraft:repairable") {
        Some(Tag::Compound(repairable)) => repairable.get(&"items".into()).map(|items| holder_items(host, items)).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// `AnvilMenu.createResult` without a new name: what comes out, and what it costs. `creative` players may
/// put any enchantment on anything.
pub fn anvil(host: &dyn ClientHost, known: &[EnchantmentInfo], input: &ItemStack, addition: &ItemStack, creative: bool) -> (Option<ItemStack>, i32) {
    const NOTHING: (Option<ItemStack>, i32) = (None, 0);
    if removed(input, levels_component(host, input)) {
        return NOTHING;
    }
    let mut result = input.clone();
    let mut all = enchantments(host, input);
    let tax = i64::from(repair_cost(host, input)) + i64::from(repair_cost(host, addition));
    let mut price = 0i64;
    let book = !removed(addition, STORED) && (addition.item().id(host) == "minecraft:enchanted_book" || component(host, addition, STORED).is_some());
    let max = max_damage(host, input);
    if is_damageable(host, input) && repair_items(host, input).contains(&addition.item()) {
        let step = |stack: &ItemStack| damage(host, stack).min(max / 4);
        let mut repair = step(&result);
        if repair <= 0 {
            return NOTHING;
        }
        let mut used = 0;
        while repair > 0 && used < addition.count() {
            let left = damage(host, &result) - repair;
            set_damage(host, &mut result, left);
            price += 1;
            repair = step(&result);
            used += 1;
        }
    } else {
        if !book && (input.item() != addition.item() || !is_damageable(host, input)) {
            return NOTHING;
        }
        if is_damageable(host, input) && !book {
            let after = same_item_damage(host, input, addition);
            if after < damage(host, &result) {
                set_damage(host, &mut result, after);
                price += 2;
            }
        }
        let (mut good, mut bad) = (false, false);
        for (id, level) in enchantments(host, addition) {
            let now = all.iter().find(|entry| entry.0 == id).map_or(0, |entry| entry.1);
            let level = if now == level { level + 1 } else { level.max(now) };
            let Some(info) = known.iter().find(|info| info.id == id) else { continue };
            let mut fits = creative || supports(host, input, &id);
            for (other, _) in &all {
                if *other != id && !host.enchantments_compatible(&id, other) {
                    fits = false;
                    price += 1;
                }
            }
            if !fits {
                bad = true;
                continue;
            }
            good = true;
            let level = level.min(info.max_level as i32);
            put_level(&mut all, &id, level);
            let fee = if book { (info.anvil_cost / 2).max(1) } else { info.anvil_cost };
            price += i64::from(fee) * i64::from(level);
            if input.count() > 1 {
                price = 40;
            }
        }
        if bad && !good {
            return NOTHING;
        }
    }
    let only_name = component(host, input, "minecraft:custom_name").is_some();
    if only_name {
        price += 1;
        result.copy_component_from(&ItemStack::of(result.item()), "minecraft:custom_name");
    }
    if price <= 0 {
        return NOTHING;
    }
    let mut cost = (tax + price).clamp(0, i64::from(i32::MAX)) as i32;
    let only_name = only_name && price == 1;
    if only_name && cost >= 40 {
        cost = 39;
    }
    if cost >= 40 && !creative {
        return (None, cost);
    }
    let base = repair_cost(host, &result).max(repair_cost(host, addition));
    set_repair_cost(host, &mut result, if only_name { base } else { increased(base) });
    set_enchantments(host, &mut result, &all);
    (Some(result), cost)
}
/// The damage of two of the same item made into one in an anvil.
pub fn same_item_damage(host: &dyn ClientHost, input: &ItemStack, addition: &ItemStack) -> i32 {
    let max = max_damage(host, input);
    let left = |stack: &ItemStack| max_damage(host, stack) - damage(host, stack);
    (max - (left(input) + left(addition) + max * 12 / 100)).max(0)
}

/// `GrindstoneMenu.computeResult` for one stack, or two that wear.
pub fn grindstone(host: &dyn ClientHost, known: &[EnchantmentInfo], top: &ItemStack, bottom: Option<&ItemStack>) -> Option<ItemStack> {
    if top.count() > 1 || bottom.is_some_and(|bottom| bottom.count() > 1) {
        return None;
    }
    let Some(bottom) = bottom else {
        let any = [ENCHANTMENTS, STORED].iter().any(|id| !levels(host, top, id).is_empty());
        return any.then(|| without_enchantments(host, known, top.clone()));
    };
    if top.item() != bottom.item() || !is_damageable(host, top) {
        return None;
    }
    let max = max_damage(host, top).max(max_damage(host, bottom));
    let left = |stack: &ItemStack| max_damage(host, stack) - damage(host, stack);
    let left = left(top) + left(bottom) + max * 5 / 100;
    let mut out = top.clone();
    set(host, &mut out, "minecraft:max_damage", Tag::Int(max));
    set_damage(host, &mut out, max - left);
    let mut all = enchantments(host, &out);
    for (id, level) in enchantments(host, bottom) {
        match all.iter_mut().find(|entry| entry.0 == id) {
            Some(entry) if !is_curse(known, &id) => entry.1 = entry.1.max(level),
            Some(_) => {}
            None => all.push((id, level)),
        }
    }
    set_enchantments(host, &mut out, &all);
    Some(without_enchantments(host, known, out))
}
fn is_curse(known: &[EnchantmentInfo], id: &str) -> bool {
    known.iter().any(|info| info.id == id && info.curse)
}
/// `removeNonCursesFrom`.
fn without_enchantments(host: &dyn ClientHost, known: &[EnchantmentInfo], mut stack: ItemStack) -> ItemStack {
    let mut kept = enchantments(host, &stack);
    kept.retain(|entry| is_curse(known, &entry.0));
    set_enchantments(host, &mut stack, &kept);
    if kept.is_empty()
        && stack.item().id(host) == "minecraft:enchanted_book"
        && let Some(book) = crate::ingredients::item(host, "minecraft:book")
    {
        let template = RecipeTemplate::new(None, stack.count(), None);
        let mut plain = create(host, &template, Some(book)).unwrap_or_else(|| ItemStack::of(book));
        if let Some(patch) = stack.components() {
            _ = plain.apply_components(patch.as_nbt());
            plain.copy_component_from(&ItemStack::of(book), STORED);
        }
        stack = plain;
    }
    let cost = kept.iter().fold(0, |cost, _| increased(cost));
    set_repair_cost(host, &mut stack, cost);
    stack
}
/// The least experience a grindstone gives.
pub fn least_experience(host: &dyn ClientHost, known: &[EnchantmentInfo], stacks: [Option<&ItemStack>; 2]) -> i32 {
    let sum: i32 = stacks
        .into_iter()
        .flatten()
        .flat_map(|stack| enchantments(host, stack))
        .filter(|(id, _)| !is_curse(known, id))
        .filter_map(|(id, level)| host.enchantment_min_cost(&id, u32::try_from(level).ok()?))
        .sum();
    sum.max(0) / 2 + sum.max(0) % 2
}

/// `getDescriptionId`: `item.minecraft.potion`.
pub fn description_id(host: &dyn ClientHost, item: ItemKey) -> String {
    if let Some(Tag::Compound(name)) = host.item_default_component(item, "minecraft:item_name")
        && let Some(Tag::String(key)) = name.get(&"translate".into())
    {
        return key.to_string_lossy();
    }
    let id = item.id(host);
    let kind = if host.item_block(item).is_some() { "block" } else { "item" };
    format!("{kind}.{}", id.replacen(':', ".", 1).replace('/', "."))
}
/// `ResourceLocationUtil.sanitizePath`: a dot for all that can't be in a name.
pub fn sanitize(path: &str) -> String {
    path.encode_utf16().map(|c| char::from_u32(u32::from(c)).filter(|c| matches!(c, 'a'..='z' | '0'..='9' | '/' | '.' | '_' | '-')).unwrap_or('.')).collect()
}
/// A name for a recipe that only JEI has.
pub fn made_id(namespace: &str, path: &str) -> Option<Identifier> {
    Identifier::from_parts(namespace, &sanitize(path)).ok()
}
