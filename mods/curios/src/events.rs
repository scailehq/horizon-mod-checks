//! What happens to worn items when their wearer dies, picks up experience, uses an item, breaks a block or meets an enderman:
//! the rest of `CuriosCommonEvents`.
use std::cell::Cell;

use mod_api::{
    BlockDropsEvent, Component, EnchantmentEffect, EndermanAngerEvent, EntityRef, GameRuleValue, Hand, Holder, Host, InteractionResult,
    ItemDrop, ItemResource, ItemStack, LivingDropsEvent, PickupXpEvent, PlayerRef, RandomSource, ServerHost, Tag,
};

use crate::curio::{self, DropRules};
use crate::inventory::Worn;
use crate::server::{self, Wearer};
use crate::settings::{self, Keep};
use crate::slots::{DropRule, Side, on};

/// `playerDrops`: what they wear falls to the ground, or stays, or is gone.
pub fn drops(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    let Some(wearer) = host.entity(event.entity).and_then(|entity| Wearer::of(host, entity)) else { return };
    let worn = server::worn(&wearer);
    if worn.handlers.is_empty() || wearer.player.is_some_and(|player| player.is_spectator(host) == Some(true)) {
        return;
    }
    let mut rules = DropRules::new();
    for listener in curio::listeners().iter() {
        listener.drop_rules(host, wearer.entity, &worn, event.source, event.recently_hit, &mut rules);
    }
    let keeps = wearer.player.is_some()
        && match settings::all().keep {
            Keep::On => true,
            Keep::Off => false,
            Keep::Default => host.game_rule("minecraft:keep_inventory") == Ok(GameRuleValue::Bool(true)),
        };
    let mut drops = Vec::new();
    for id in worn.handlers.iter().map(|handler| handler.id.clone()) {
        for cosmetic in [false, true] {
            drop_kind(host, &wearer, &worn, (&id, cosmetic), event, &rules, keeps, &mut drops);
        }
    }
    let mut stay = true;
    for listener in curio::listeners().iter() {
        stay &= listener.drops(host, wearer.entity, event.source, &mut drops, event.recently_hit);
    }
    if stay {
        event.drops.extend(drops);
    }
}

#[allow(clippy::too_many_arguments)]
fn drop_kind(
    host: &mut dyn ServerHost,
    wearer: &Wearer,
    worn: &Worn,
    (id, cosmetic): (&str, bool),
    event: &LivingDropsEvent<'_>,
    rules: &DropRules,
    keeps: bool,
    drops: &mut Vec<ItemDrop>,
) {
    let Some(handler) = worn.get(id) else { return };
    let stacks = if cosmetic { &handler.cosmetics } else { &handler.stacks };
    for (index, stack) in stacks.now.iter().enumerate() {
        let Some(stack) = stack else { continue };
        let slot = wearer.slot(worn, id, index, cosmetic);
        let other = rules.iter().rev().find(|(fits, _)| fits(stack)).map(|(_, rule)| *rule);
        let mut rule = other.unwrap_or_else(|| {
            curio::of(stack).map_or(DropRule::Default, |curio| curio.drop_rule(host, slot, event.source, event.recently_hit, stack))
        });
        if rule == DropRule::Default
            && let Some(kind) = on(Side::Server).get(id)
        {
            rule = kind.drop_rule;
        }
        if rule == DropRule::AlwaysKeep || (rule == DropRule::Default && keeps) {
            continue;
        }
        if rule != DropRule::Destroy
            && !ItemResource::of(stack).has_enchantment_effect(host, EnchantmentEffect::new("minecraft:prevent_equipment_drop").expect("a known one"))
            && let Some(drop) = falls(host, wearer.entity, stack.clone())
        {
            drops.push(drop);
        }
        server::change(host, wearer, |worn| {
            let Some(handler) = worn.get_mut(id) else { return };
            let stacks = if cosmetic { &mut handler.cosmetics } else { &mut handler.stacks };
            if let Some(place) = stacks.now.get_mut(index) {
                *place = None;
            }
        });
    }
}

/// `getDroppedItem`: from the eyes, in any direction, as what a player drops when dying.
pub fn falls(host: &mut dyn ServerHost, entity: EntityRef, stack: ItemStack) -> Option<ItemDrop> {
    let [x, y, z] = entity.position(host)?;
    let eyes = f64::from(entity.eye_height(host)? as f32);
    let turn = entity.level(host)?.with_random(host, |random| (random.next_float() * 0.5, random.next_float() * std::f32::consts::TAU));
    let (far, around) = turn.unwrap_or_default();
    let motion = [-(around.sin() * far), 0.2, around.cos() * far].map(f64::from);
    Some(ItemDrop::new(stack, [x, y - 0.300_000_011_920_928_96 + eyes, z], motion, 40))
}

thread_local! {
    /// What is left of an orb that mended something worn. It goes to the player as it is, and no longer to other things.
    static MENDED: Cell<Option<u32>> = const { Cell::new(None) };
}

/// For the mixin `mending`: once after [`experience`] used an orb, what is left of it.
pub fn mended() -> Option<u32> {
    MENDED.take()
}

/// `minecraft:damage`, only to take it off a stack.
struct Damage;

impl Component for Damage {
    type Value = ();
    fn id(&self) -> &str {
        "minecraft:damage"
    }
    fn decode(&self, _: &Tag) -> Option<()> {
        None
    }
    fn encode(&self, _: ()) -> Tag {
        Tag::Int(0)
    }
}

/// `playerXPPickUp`: the first damaged worn item with Mending gets the orb, also before what is in the hands. Of an orb that
/// stands for more, one is used, as for what is in the hands. In the original all are gone (PORT.md, B64).
pub fn experience(host: &mut dyn ServerHost, event: &mut PickupXpEvent<'_>) {
    MENDED.set(None);
    if event.value <= 0 {
        return;
    }
    let worn = server::worn_by(Holder::Player(event.player));
    let mends = |stack: &ItemStack| stack.is_damaged() && curio::enchantment(stack, "minecraft:mending") > 0;
    let found = worn.iter().flat_map(|worn| &worn.handlers).find_map(|handler| {
        let place = |stacks: &crate::inventory::Stacks| stacks.now.iter().position(|stack| stack.as_ref().is_some_and(mends));
        let (cosmetic, index) = place(&handler.stacks).map(|i| (false, i)).or_else(|| Some((true, place(&handler.cosmetics)?)))?;
        Some((handler.id.clone(), cosmetic, index))
    });
    let Some((id, cosmetic, index)) = found else { return };
    let Some(wearer) = host.player(event.player).and_then(|player| Wearer::player(host, player)) else { return };
    let value = event.value;
    let left = server::change(host, &wearer, |worn| {
        let handler = worn.get_mut(&id)?;
        let stacks = if cosmetic { &mut handler.cosmetics } else { &mut handler.stacks };
        let stack = stacks.now.get_mut(index)?.as_mut()?;
        let damage = stack.damage() as i32;
        let repaired = value.wrapping_mul(2).min(damage);
        match (damage - repaired).max(0) as u32 {
            // As good as new is what the item says by itself, so that it lies on a stack that was never damaged.
            0 => stack.remove(&Damage),
            left => stack.set_damage(left),
        }
        Some(value - repaired / 2)
    });
    let Some(left) = left else { return };
    // The event's own value would stay on the others of an orb that stands for more.
    MENDED.set(Some(left.max(0).unsigned_abs()));
}

/// `curioRightClick`: which slot a used item goes to, and whether what was there comes to the hand.
struct Goes {
    id: String,
    index: usize,
    swaps: bool,
}

/// `worn` is what this side knows. The first free slot counts, or else the first one that lets go of what it holds.
fn goes(host: &dyn Host, player: PlayerRef, worn: &Worn, side: Side, stack: &ItemStack) -> Option<Goes> {
    let curio = curio::of(stack)?;
    let slots = on(side);
    let wearer = Wearer::player(host, player)?;
    let creative = player.is_creative(host) == Some(true);
    let mut swaps = None;
    for handler in &worn.handlers {
        for index in (0..handler.size()).filter(|index| handler.is_active(*index)) {
            let slot = wearer.slot(worn, &handler.id, index, false);
            if !curio::may_equip(host, &slots, slot, &wearer.kind, stack) || !curio.can_equip_from_use(host, slot, stack) {
                continue;
            }
            let there = handler.stacks.get(index);
            if there.is_none() {
                return Some(Goes { id: handler.id.clone(), index, swaps: false });
            }
            if swaps.is_none() {
                let out = there.filter(|there| curio::may_unequip(host, slot, creative, Some(there)));
                let most = most_on_a_stack(host, stack).min(out.map_or(0, |out| most_on_a_stack(host, out)));
                if out.map_or(0, |out| out.count().min(most)) == stack.count() {
                    swaps = Some(Goes { id: handler.id.clone(), index, swaps: true });
                }
            }
        }
    }
    swaps
}

/// `ItemStack.getMaxStackSize`.
pub fn most_on_a_stack(host: &dyn Host, stack: &ItemStack) -> u32 {
    let own = stack.components().and_then(|parts| parts.as_nbt().get(&"minecraft:max_stack_size".into()).cloned());
    match own {
        Some(Tag::Int(most)) => most.max(1) as u32,
        _ => host.max_stack_size(stack.item()).unwrap_or(64),
    }
}

/// Whether a right click puts this on, in a player's own game. The server does it.
pub fn would_equip(host: &dyn Host, player: PlayerRef, worn: &Worn, stack: &ItemStack) -> bool {
    goes(host, player, worn, Side::Client, stack).is_some()
}

pub fn equip_from_use(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand, stack: &ItemStack) -> Option<InteractionResult> {
    let wearer = Wearer::player(host, player)?;
    let worn = server::worn(&wearer);
    let goes = goes(host, player, &worn, Side::Server, stack)?;
    let there = server::change(host, &wearer, |worn| {
        let place = worn.get_mut(&goes.id)?.stacks.now.get_mut(goes.index)?;
        place.replace(stack.clone())
    });
    if let Some(curio) = curio::of(stack) {
        curio.on_equip_from_use(host, wearer.slot(&worn, &goes.id, goes.index, false), stack);
    }
    if (goes.swaps || player.is_creative(host) != Some(true))
        && let Err(refusal) = wearer.living.set_hand_item(host, hand, there)
    {
        say!("{}: a player's hand couldn't be changed: {refusal:?}", crate::ID);
    }
    Some(InteractionResult::SuccessServer)
}

/// `onBreakBlock`: for every slot, what the tool makes of the worn item's Fortune as if that were experience.
pub fn block_experience(event: &mut BlockDropsEvent<'_>) {
    if event.experience == 0 {
        return;
    }
    let holder = event.breaker.map(Holder::Player).or_else(|| event.breaker_entity.map(|entity| Holder::Entity(entity.id())));
    let Some(worn) = holder.and_then(server::worn_by) else { return };
    // Silk Touch makes it nothing. It's the only one of the game's own enchantments that changes it.
    if event.tool.is_some_and(|tool| curio::enchantment(tool, "minecraft:silk_touch") > 0) {
        return;
    }
    let extra: i32 = worn.each().map(|(handler, index, stack)| level_of(handler, index, stack, |curio, slot| curio.fortune(slot, stack))).sum();
    event.experience = event.experience.saturating_add_signed(extra);
}

fn level_of(
    handler: &crate::inventory::Handler,
    index: usize,
    stack: &ItemStack,
    level: impl Fn(&dyn curio::Curio, crate::rules::Slot<'_>) -> i32,
) -> i32 {
    let slot = crate::rules::Slot { index: index as i32, visible: handler.is_drawn(index), ..crate::rules::Slot::kind(&handler.id) };
    curio::of(stack).map_or(0, |curio| level(&*curio, slot))
}

/// `getFortuneLevel` and `getLootingLevel`: of everything worn together.
pub fn fortune(entity: u32) -> i32 {
    let Some(worn) = server::worn_by_entity(entity) else { return 0 };
    worn.each().map(|(handler, index, stack)| level_of(handler, index, stack, |curio, slot| curio.fortune(slot, stack))).sum()
}

pub fn looting(entity: u32) -> i32 {
    let Some(worn) = server::worn_by_entity(entity) else { return 0 };
    worn.each().map(|(handler, index, stack)| level_of(handler, index, stack, |curio, slot| curio.looting(slot, stack))).sum()
}

/// `enderManAnger`. In the original only the first enderman that looks in a tick lets itself be fooled (PORT.md, B67).
pub fn enderman(host: &dyn Host, event: &mut EndermanAngerEvent) {
    let Some(worn) = server::worn_by(Holder::Player(event.player.uuid())) else { return };
    let entity = Some(event.player.entity());
    let hides = worn.each().any(|(handler, index, stack)| {
        let slot = crate::rules::Slot { wearer: entity, index: index as i32, visible: handler.is_drawn(index), ..crate::rules::Slot::kind(&handler.id) };
        curio::of(stack).is_some_and(|curio| curio.hides_from_endermen(host, slot, event.enderman, stack))
    });
    if hides {
        event.cancelled = true;
    }
}
