//! What a player pays for research, and what they get for it.
use crate::game;
use crate::log;
use crate::research::cost::{Cost, Purse, Taken, plan};
use crate::research::data::Effect;
use mod_api::{
    Hand, RandomSource, EquipmentSlot, Host, ItemStack, ParticleKey, ParticleOptions, PermissionLevel, PlayerRef, ServerHost, SoundSource, Tag, Text,
};
use std::sync::OnceLock;

const MAIN: usize = 36;
const OFF_HAND: usize = 40;
const SLOTS: usize = 43;

/// `ParticleTypes.ITEM`.
pub static CRUMBS: OnceLock<ParticleKey> = OnceLock::new();

/// Everything in a player's inventory, by the numbers of `Inventory`.
pub fn slots(host: &dyn ServerHost, player: PlayerRef) -> Vec<Option<ItemStack>> {
    let mut slots = vec![None; SLOTS];
    for (slot, stack) in player.inventory_slots(host).unwrap_or_default() {
        if let Some(there) = slots.get_mut(slot as usize) {
            *there = Some(stack);
        }
    }
    slots
}

fn free(host: &dyn ServerHost, player: PlayerRef) -> bool {
    player.has_infinite_materials(host).unwrap_or(false)
}

fn with_purse<T>(host: &dyn ServerHost, player: PlayerRef, ask: impl FnOnce(&Purse) -> T) -> T {
    ask(&Purse {
        slots: slots(host, player),
        selected: player.selected_slot(host).unwrap_or(0),
        levels: player.experience(host).map_or(0, |experience| experience.level),
        free: free(host, player),
        fits: &|item, stack| game::fits(host, item, stack),
        damageable: &|stack| game::wears(host, stack),
    })
}

/// `ResearchCostPlan`: what will be taken, and what the player had then.
pub struct Reserved {
    taken: Vec<Taken>,
    slots: Vec<Option<ItemStack>>,
}

pub fn reserve(host: &dyn ServerHost, player: PlayerRef, costs: &[Cost]) -> Option<Reserved> {
    with_purse(host, player, |purse| Some(Reserved { taken: plan(costs, purse).ok()?, slots: purse.slots.clone() }))
}

/// The costs that the player can't pay now.
pub fn missing(host: &dyn ServerHost, player: PlayerRef, costs: &[Cost]) -> Vec<Text> {
    let name = |stack: &ItemStack| host.hover_name_text(stack).unwrap_or_default();
    with_purse(host, player, |purse| {
        let missing = plan(costs, purse).err().unwrap_or_default();
        missing.into_iter().map(|cost| cost.describe(&name)).collect()
    })
}

impl Reserved {
    /// `isStillValid`.
    fn is_valid(&self, now: &Purse) -> bool {
        let mut needed = vec![0; self.slots.len()];
        let mut levels = 0;
        for taken in &self.taken {
            match taken {
                Taken::Items { slot, count } => needed[*slot] += count,
                Taken::Wear { slot, .. } => needed[*slot] = self.slots[*slot].as_ref().map_or(0, |stack| stack.count() as i32),
                Taken::Levels(amount) => levels += amount,
            }
        }
        let same = |(slot, needed): (usize, &i32)| match (&self.slots[slot], &now.slots[slot]) {
            _ if *needed <= 0 => true,
            (Some(old), Some(new)) => old.same_item(new) && old.same_components(new) && new.count() as i32 >= *needed,
            _ => false,
        };
        needed.iter().enumerate().all(same) && now.levels >= levels
    }
}

/// `ResearchCost.pay`.
pub fn pay(host: &mut dyn ServerHost, player: PlayerRef, costs: &[Cost], reserved: Reserved) {
    if free(host, player) {
        return;
    }
    let (valid, selected) = with_purse(host, player, |purse| (reserved.is_valid(purse), purse.selected));
    let Some(reserved) = (if valid { Some(reserved) } else { reserve(host, player, costs) }) else {
        let name = player.name(host).unwrap_or_default();
        log::warn(&format!("Research cost {costs:?} could not be paid after its state change for player {name}"));
        return;
    };
    for taken in reserved.taken {
        match taken {
            Taken::Items { slot, count } => {
                let left = slots(host, player)[slot].take().and_then(|stack| stack.shrink(count as u32));
                put(host, player, slot, left);
            }
            Taken::Wear { slot, amount } => wear(host, player, slot, amount, selected),
            Taken::Levels(amount) => {
                player.give_levels(host, -amount);
            }
        }
    }
}

fn put(host: &mut dyn ServerHost, player: PlayerRef, slot: usize, stack: Option<ItemStack>) -> bool {
    let put = player.set_inventory_slot(host, slot as u32, stack);
    if let Err(why) = &put {
        log::error(&format!("A player's inventory can't be changed: {why:?}"));
    }
    put.is_ok()
}

/// Changes what a player has in a hand.
pub fn hold(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, stack: Option<ItemStack>) {
    if let Some(Err(why)) = host.living(player.entity()).map(|living| living.set_hand_item(host, hand, stack)) {
        log::error(&format!("What a player holds can't be changed: {why:?}"));
    }
}

/// `DurabilityCostEntry.damage`.
fn wear(host: &mut dyn ServerHost, player: PlayerRef, slot: usize, amount: i32, selected: usize) {
    let worn = match slot {
        _ if slot == selected => Some(EquipmentSlot::MainHand),
        36 => Some(EquipmentSlot::Feet),
        37 => Some(EquipmentSlot::Legs),
        38 => Some(EquipmentSlot::Chest),
        39 => Some(EquipmentSlot::Head),
        OFF_HAND => Some(EquipmentSlot::OffHand),
        _ => None,
    };
    if let Some(slot) = worn {
        if let Some(living) = host.living(player.entity()) {
            living.hurt_and_break(host, slot, amount);
        }
        return;
    }
    let entity = player.entity();
    let (Some(stack), Some(level), Some([x, y, z])) =
        (slots(host, player)[slot].take(), entity.level(host), entity.position(host))
    else {
        return;
    };
    let left = match stack.hurt_and_break(host, level, amount, Some(player)) {
        Ok(left) => left,
        Err(why) => return log::error(&format!("A tool can't be used up: {why:?}")),
    };
    if left.is_none() {
        let mut chance = 0.0;
        if let Some(mut random) = level.random(host) {
            chance = random.next_float();
            level.set_random(host, random);
        }
        let pitch = 0.8 + chance * 0.4;
        level.play_sound(host, "minecraft:entity.item.break", [x, y, z], SoundSource::Players, 0.8, pitch);
        if let Some(crumbs) = CRUMBS.get() {
            let mut crumbs = ParticleOptions::simple(*crumbs);
            crumbs.item_stack = Some(ItemStack::of(stack.item()));
            level.send_particles(host, &crumbs, None, [x, y + 1.0, z], [0.1; 3], 0.05, 8);
        }
    }
    put(host, player, slot, left);
}

/// `ResearchEffect.isAvailable`.
pub fn is_available(host: &dyn ServerHost, player: PlayerRef, effect: &Effect) -> bool {
    match effect {
        Effect::GiveItem { stack, only_when_absent: true } => {
            let there = slots(host, player);
            !there.iter().flatten().any(|there| there.same_item(stack) && there.same_components(stack))
        }
        _ => true,
    }
}

/// `ResearchEffect.apply`, for what isn't research itself.
pub fn act(host: &mut dyn ServerHost, player: PlayerRef, effect: &Effect) {
    let run = |host: &mut dyn ServerHost, line: String| {
        player.entity().run_command_silent(host, &line, PermissionLevel::Gamemasters);
    };
    match effect {
        Effect::GiveItem { stack, .. } => give(host, player, stack.clone()),
        Effect::Experience { amount, levels: true } => {
            player.give_levels(host, *amount);
        }
        // The game's own call for a mod repairs tools with it first, as an orb does. The command doesn't.
        Effect::Experience { amount, levels: false } => run(host, format!("experience add @s {amount} points")),
        Effect::Function(id) => run(host, format!("function {id}")),
        Effect::GrantFact(_) | Effect::AddValue { .. } => {}
    }
}

fn most(host: &dyn Host, stack: &ItemStack) -> u32 {
    let own = |item, component: &str| host.item_default_component(item, component);
    match crate::items::component(stack, "minecraft:max_stack_size", &own) {
        Some(Tag::Int(most)) => most.max(1) as u32,
        _ => 1,
    }
}

/// `Inventory.getSlotWithRemainingSpace`, and else `getFreeSlot`.
fn room(host: &dyn ServerHost, player: PlayerRef, slots: &[Option<ItemStack>], stack: &ItemStack) -> Option<usize> {
    let selected = player.selected_slot(host).unwrap_or(0);
    let fits = |slot: &usize| {
        slots[*slot].as_ref().is_some_and(|there| {
            let most = most(host, there);
            let one = most == 1 || (game::wears(host, there) && there.is_damaged());
            !one && there.count() < most && there.same_item(stack) && there.same_components(stack)
        })
    };
    let there = [selected, OFF_HAND].into_iter().chain(0..MAIN).find(fits);
    there.or_else(|| (0..MAIN).find(|slot| slots[*slot].is_none()))
}

/// Puts it in the inventory, and gives back what has no place there.
pub fn put_in(host: &mut dyn ServerHost, player: PlayerRef, stack: ItemStack) -> Option<ItemStack> {
    let mut left = Some(stack);
    while let Some(stack) = left.take() {
        let slots = slots(host, player);
        let Some(slot) = room(host, player, &slots, &stack) else { return Some(stack) };
        let there = slots[slot].as_ref().map_or(0, |there| there.count());
        let part = (most(host, &stack).saturating_sub(there)).clamp(1, stack.count());
        let mut whole = stack.clone();
        if whole.set_count(there + part).is_err() || !put(host, player, slot, Some(whole)) {
            return Some(stack);
        }
        left = stack.shrink(part);
    }
    None
}

/// `placeItemBackInInventory`.
pub fn give(host: &mut dyn ServerHost, player: PlayerRef, stack: ItemStack) {
    if let Some(left) = put_in(host, player, stack) {
        toss(host, player, left);
    }
}

pub fn toss(host: &mut dyn ServerHost, player: PlayerRef, stack: ItemStack) {
    if let Err(why) = player.drop_stack(host, stack, false) {
        log::error(&format!("Something can't be dropped: {why:?}"));
    }
}
