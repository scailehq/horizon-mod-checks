//! What the server does with what everybody wears, each tick and at every change: `CuriosCommonEvents.tick` and
//! `CurioStacksHandler`.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use mod_api::{
    AttributeModifier, Compound, CriterionContext, CriterionTest, CriterionTestError, EntityRef, Holder, Host, Identifier, ItemStack, LevelRef, LivingRef,
    ModifierLifetime, PlayerRef, RandomSource, ServerHost, SoundSource, serde_json,
};

use crate::attributes::{self, Gives};
use crate::commands::Deed;
use crate::curio::{self, Change, Sound};
use crate::inventory::{Stack, WORN, Worn, size_shift};
use crate::net::{self, OneStack, OneState, Saved, Wears};
use crate::rules::Slot;
use crate::slots::{Side, on};

/// What every loaded entity with slots wears, the same as in its `WORN`. Hooks that may only read can look here, and so can
/// other threads.
static NOW: LazyLock<RwLock<HashMap<Holder, Arc<Worn>>>> = LazyLock::new(Default::default);

/// Somebody who can wear something.
#[derive(Clone, Debug)]
pub struct Wearer {
    pub entity: EntityRef,
    pub living: LivingRef,
    pub player: Option<PlayerRef>,
    /// Such as `minecraft:zombie`.
    pub kind: String,
}

impl Wearer {
    pub fn of(host: &dyn Host, entity: EntityRef) -> Option<Self> {
        let living = host.living(entity)?;
        let kind = entity.kind(host).map(|kind| kind.id(host)).unwrap_or_default();
        let player = living.player(host);
        // With regions on, a player that another region holds has a body here without a kind, and nothing about it can be changed.
        (player.is_some() || !matches!(kind.as_str(), "" | "minecraft:player")).then_some(Self { entity, living, player, kind })
    }

    pub fn player(host: &dyn Host, player: PlayerRef) -> Option<Self> {
        Self::of(host, player.entity())
    }

    pub fn holder(&self) -> Holder {
        self.player.map_or(Holder::Entity(self.entity.id()), |player| Holder::Player(player.uuid()))
    }

    pub fn slot<'a>(&self, worn: &Worn, id: &'a str, index: usize, cosmetic: bool) -> Slot<'a> {
        let visible = worn.get(id).is_some_and(|handler| handler.is_drawn(index));
        Slot { id, wearer: Some(self.entity), index: index as i32, cosmetic, visible }
    }
}

/// What this entity wears now, if it has slots at all.
pub fn worn_by(holder: Holder) -> Option<Arc<Worn>> {
    NOW.read().unwrap_or_else(|broken| broken.into_inner()).get(&holder).cloned()
}

/// A player, and the world they were in at their last tick.
type InWorld = (u128, Option<LevelRef>);

/// Which player an entity is. Some questions of the game come with the number of an entity only.
static PLAYERS: LazyLock<RwLock<HashMap<u32, InWorld>>> = LazyLock::new(Default::default);

pub fn worn_by_entity(entity: u32) -> Option<Arc<Worn>> {
    let player = PLAYERS.read().unwrap_or_else(|broken| broken.into_inner()).get(&entity).copied();
    worn_by(player.map_or(Holder::Entity(entity), |(player, _)| Holder::Player(player)))
}

/// Whether they stand in another world than before. Not from `player_changed_dimension`: Horizon forgets that event when the
/// player moves a little before the ground there is ready, and with regions on (nightly-2026-12-25-0342a42).
fn is_player(entity: u32, player: u128, level: Option<LevelRef>) -> bool {
    let known = PLAYERS.read().unwrap_or_else(|broken| broken.into_inner()).get(&entity).copied();
    if known == Some((player, level)) {
        return false;
    }
    let mut players = PLAYERS.write().unwrap_or_else(|broken| broken.into_inner());
    let before = players.iter().find(|(_, (one, _))| *one == player).map(|(_, (_, level))| *level);
    players.retain(|_, (one, _)| *one != player);
    players.insert(entity, (player, level));
    before.is_some_and(|before| before != level)
}

pub fn worn(wearer: &Wearer) -> Arc<Worn> {
    worn_by(wearer.holder()).unwrap_or_default()
}

/// The world's over, or another one starts.
pub fn forget_all() {
    NOW.write().unwrap_or_else(|broken| broken.into_inner()).clear();
    PLAYERS.write().unwrap_or_else(|broken| broken.into_inner()).clear();
    SOON.lock().unwrap_or_else(|broken| broken.into_inner()).clear();
    TELL.lock().unwrap_or_else(|broken| broken.into_inner()).clear();
}

/// What a command or a reload wants of a player that another region holds, for that player's own next tick.
static SOON: Mutex<Vec<(u128, Deed)>> = Mutex::new(Vec::new());

pub fn soon(player: u128, deed: Deed) {
    SOON.lock().unwrap_or_else(|broken| broken.into_inner()).push((player, deed));
}

fn due(player: u128) -> Vec<Deed> {
    let mut waiting = SOON.lock().unwrap_or_else(|broken| broken.into_inner());
    if waiting.iter().all(|(one, _)| *one != player) {
        return Vec::new();
    }
    let (own, others): (Vec<_>, Vec<_>) = std::mem::take(&mut *waiting).into_iter().partition(|(one, _)| *one == player);
    *waiting = others;
    own.into_iter().map(|(_, deed)| deed).collect()
}

/// Players who came into another world, or got a new body: they are told what they wear once they stand there.
static TELL: Mutex<Vec<u128>> = Mutex::new(Vec::new());

pub fn tell_soon(player: u128) {
    TELL.lock().unwrap_or_else(|broken| broken.into_inner()).push(player);
}

/// Somebody who left before anything of it happened.
pub fn leaves(player: u128) {
    to_tell(player);
    due(player);
    PLAYERS.write().unwrap_or_else(|broken| broken.into_inner()).retain(|_, (one, _)| *one != player);
}

/// Only the player's own tick asks this, so that it is told by the region they are in.
fn to_tell(player: u128) -> bool {
    let mut waiting = TELL.lock().unwrap_or_else(|broken| broken.into_inner());
    let before = waiting.len();
    waiting.retain(|one| *one != player);
    waiting.len() != before
}

pub fn forget(holder: Holder) {
    NOW.write().unwrap_or_else(|broken| broken.into_inner()).remove(&holder);
}

fn save(host: &mut dyn ServerHost, wearer: &Wearer, worn: Arc<Worn>) {
    if let Err(refusal) = WORN.set(host, wearer.holder(), worn.clone()) {
        say!("{}: what a {} wears couldn't be saved: {refusal:?}", crate::ID, wearer.kind);
    }
    NOW.write().unwrap_or_else(|broken| broken.into_inner()).insert(wearer.holder(), worn);
}

/// Changes what somebody wears, and nothing else. [`settle`] must follow when the number of slots may change.
pub fn change<T>(host: &mut dyn ServerHost, wearer: &Wearer, change: impl FnOnce(&mut Worn) -> T) -> T {
    let before = worn(wearer);
    let mut after = Worn::clone(&before);
    let answer = change(&mut after);
    if after != *before {
        save(host, wearer, Arc::new(after));
    }
    answer
}

/// An entity came: what was saved with it, or the slots its kind has. Nothing for a kind without slots.
/// False when it couldn't be read. Then nothing may be made or saved in its place, or what was saved would be lost.
pub fn arrives(host: &mut dyn ServerHost, wearer: &Wearer) -> bool {
    if worn_by(wearer.holder()).is_some() {
        return true;
    }
    match WORN.get_existing(host, wearer.holder()) {
        Ok(Some(saved)) => {
            let worn = if saved.handlers.is_empty() {
                // `CurioInventory.deserialize`: the kind's own slots, when there were none.
                let slots = on(Side::Server);
                Arc::new(Worn { handlers: slots.of(&wearer.kind).iter().map(|slot| crate::inventory::Handler::new(slot)).collect(), ..Worn::default() })
            } else {
                saved
            };
            NOW.write().unwrap_or_else(|broken| broken.into_inner()).insert(wearer.holder(), worn);
        }
        Ok(None) => {
            if on(Side::Server).has_any(&wearer.kind) {
                configure(host, wearer);
            }
        }
        Err(refusal) => {
            say!("{}: what a {} wore can't be read: {refusal:?}", crate::ID, wearer.kind);
            return false;
        }
    }
    true
}

/// `loadDatapacks`: the slots this entity should have now.
pub fn configure(host: &mut dyn ServerHost, wearer: &Wearer) {
    let slots = on(Side::Server);
    let before = worn(wearer);
    let mut after = Worn::clone(&before);
    let fits = |_: &Worn, id: &str, index: usize, stack: &ItemStack| {
        // The original asks the new slot, which shows everything until it hears otherwise.
        let slot = Slot { id, wearer: Some(wearer.entity), index: index as i32, cosmetic: false, visible: true };
        curio::may_equip(host, &slots, slot, &wearer.kind, stack)
    };
    after.configure(&slots, &wearer.kind, fits);
    save(host, wearer, Arc::new(after.clone()));
    // What had to go takes all that it gave along (PORT.md, B58, B70).
    for (handler, index, stack) in before.each() {
        if after.get(&handler.id).and_then(|handler| handler.stacks.get(index)).is_none() {
            bonuses(host, wearer, wearer.slot(&before, &handler.id, index, false), stack, false, false);
        }
    }
    settle(host, wearer);
}

/// `resetInventory`: the slots its kind has, with nothing in them. What was in them is gone, and nobody hears of it.
///
/// In the original the new slots can't get more or fewer before the next reload. Here they can (PORT.md, B48). There the
/// wearer also keeps the bonuses of what is gone, and here they go with it (B63).
pub fn reset(host: &mut dyn ServerHost, wearer: &Wearer) {
    let before = worn(wearer);
    for (handler, index, stack) in before.each() {
        bonuses(host, wearer, wearer.slot(&before, &handler.id, index, false), stack, false, false);
    }
    let new = |slot| {
        let mut handler = crate::inventory::Handler::new(slot);
        handler.ready = true;
        handler
    };
    let handlers = on(Side::Server).of(&wearer.kind).iter().map(|slot| new(slot)).collect();
    change(host, wearer, |worn| worn.handlers = handlers);
    net::send_worn_to_all(host, wearer.entity, wearer.player, &everything(wearer));
    if let Some(player) = wearer.player {
        crate::view::slots_changed(host, player);
    }
}

/// `Level.playSound(null, ...)` where the wearer is.
pub fn play_for_all(host: &mut dyn ServerHost, wearer: EntityRef, sound: &Sound) {
    let (Some(level), Some(at)) = (wearer.level(host), wearer.position(host)) else { return };
    let source = match host.living(wearer).and_then(|living| living.player(host)) {
        Some(_) => SoundSource::Players,
        None => SoundSource::Neutral,
    };
    level.play_sound(host, &sound.id, at, source, sound.volume, sound.pitch);
}

/// An attribute's name, and what is added to it.
type Bonuses = Vec<(String, AttributeModifier)>;

/// The bonuses players have from what they wear. In the original they stay on a player who's teleported, because the player
/// stays the same. Horizon makes a new body then, and leaves such bonuses out: `src/mixins/new_body.rs` puts them on again.
static GIVEN: LazyLock<Mutex<HashMap<u128, Bonuses>>> = LazyLock::new(Mutex::default);

pub fn given(player: u128) -> Bonuses {
    GIVEN.lock().unwrap_or_else(|broken| broken.into_inner()).get(&player).cloned().unwrap_or_default()
}

/// After dying, and after leaving the game, nothing of it is left.
pub fn gives_nothing(player: u128) {
    GIVEN.lock().unwrap_or_else(|broken| broken.into_inner()).remove(&player);
}

/// Gives or takes what a stack gives in this slot. When another mod says that a slot doesn't count for a while, the original
/// only looks at slots of its own kind (`own`), and leaves those of another kind as they are.
fn bonuses(host: &mut dyn ServerHost, wearer: &Wearer, slot: Slot<'_>, stack: &ItemStack, give: bool, own: bool) {
    let slots = on(Side::Server);
    let all = attributes::of(host, &slots, stack);
    for (gives, modifier) in if give { all.in_slot(slot, &slots) } else { all.from_slot(slot) } {
        match gives {
            Gives::Attribute(name) => {
                let name = name.to_string();
                if let Some(player) = wearer.player {
                    let mut given = GIVEN.lock().unwrap_or_else(|broken| broken.into_inner());
                    let given = given.entry(player.uuid()).or_default();
                    given.retain(|(known, old)| *known != name || old.id != modifier.id);
                    if give {
                        given.push((name.clone(), modifier.clone()));
                    }
                }
                if give {
                    wearer.living.replace_attribute_modifier(host, &name, modifier, ModifierLifetime::Transient);
                } else {
                    wearer.living.remove_attribute_modifier(host, &name, &modifier.id);
                }
            }
            Gives::Slots(id) if !own || id == slot.id => change(host, wearer, |worn| {
                let Some(handler) = worn.get_mut(&id) else { return };
                if give {
                    handler.add_transient(modifier);
                } else if handler.modifiers().iter().any(|known| known.id == modifier.id) {
                    handler.remove_modifier(&modifier.id);
                } else {
                    return;
                }
                worn.updates.insert(id);
            }),
            Gives::Slots(_) => {}
        }
    }
}

/// `CurioStacksHandler.update`: makes every kind of slot as many as its modifiers say. What doesn't fit any more goes back to
/// its wearer, and takes all that it gave along. In the original slots of another kind stay (PORT.md, B58), and what was
/// there for its looks is lost (B59).
pub fn settle(host: &mut dyn ServerHost, wearer: &Wearer) {
    // What falls out can take slots away of a kind that was looked at already.
    while worn(wearer).handlers.iter().any(|handler| handler.stale && handler.ready) {
        let ids: Vec<String> = worn(wearer).handlers.iter().map(|handler| handler.id.clone()).collect();
        for id in ids {
            settle_kind(host, wearer, &id);
        }
    }
}

fn settle_kind(host: &mut dyn ServerHost, wearer: &Wearer, id: &str) {
    let mut resized = false;
    loop {
        let current = worn(wearer);
        let Some(handler) = current.get(id).filter(|handler| handler.stale && handler.ready) else { break };
        let size = handler.size();
        let next = change(host, wearer, |worn| worn.get_mut(id).and_then(|handler| handler.next_size()));
        let Some(next) = next else { continue };
        for index in next..size {
            let taken = change(host, wearer, |worn| {
                let handler = worn.get_mut(id)?;
                let cosmetic = handler.cosmetics.now.get_mut(index).and_then(Option::take);
                let stack = handler.stacks.now.get_mut(index).and_then(Option::take);
                worn.invalid.extend(stack.iter().cloned().chain(cosmetic));
                stack
            });
            let Some(stack) = taken else { continue };
            let slot = Slot { id, wearer: Some(wearer.entity), index: index as i32, cosmetic: false, visible: true };
            bonuses(host, wearer, slot, &stack, false, false);
            if let Some(curio) = curio::of(&stack) {
                curio.on_unequip(host, slot, None, &stack);
            }
        }
        change(host, wearer, |worn| {
            if let Some(handler) = worn.get_mut(id) {
                handler.resize(next);
            }
            worn.updates.insert(id.into());
        });
        resized = true;
    }
    if resized {
        curio::listeners().iter().for_each(|listener| listener.resized(wearer.entity, id));
        if let Some(player) = wearer.player {
            crate::view::slots_changed(host, player);
        }
    }
}

/// `handleInvalidStacks`.
fn give_back(host: &mut dyn ServerHost, wearer: &Wearer) {
    if worn(wearer).invalid.is_empty() {
        return;
    }
    for stack in change(host, wearer, |worn| std::mem::take(&mut worn.invalid)) {
        if let Some(player) = wearer.player {
            if let Err(stack) = crate::bag::give(host, player, stack) {
                // Nothing may get lost: it's tried again in the next tick.
                change(host, wearer, |worn| worn.invalid.push(stack));
            }
        } else if let Ok(Some(item)) = wearer.entity.spawn_at_location(host, stack, 0.0)
            && let Some([x, y, z]) = item.velocity(host)
            && let Some(level) = wearer.entity.level(host)
        {
            let moves = level.with_random(host, |random| {
                let mut next = || random.next_float();
                [(next() - next()) * 0.1, next() * 0.05, (next() - next()) * 0.1].map(f64::from)
            });
            let [dx, dy, dz] = moves.unwrap_or_default();
            item.set_velocity(host, [x + dx, y + dy, z + dz]);
        }
    }
}

/// Whether nothing happened to this and nothing on it does something each tick. Nearly always, and then a tick costs only
/// this.
fn is_quiet(worn: &Worn) -> bool {
    let shift = size_shift();
    worn.invalid.is_empty()
        && worn.updates.is_empty()
        && worn.handlers.iter().all(|handler| {
            !(handler.stale && handler.ready)
                && handler.active == handler.active_before
                && handler.stacks.now == handler.stacks.before
                && handler.cosmetics.now == handler.cosmetics.before
                && handler.modifiers().iter().all(|modifier| modifier.id != *shift)
        })
        && !worn.each().any(|(_, _, stack)| ticks(stack))
}

fn ticks(stack: &ItemStack) -> bool {
    curio::of(stack).is_some_and(|curio| curio.ticks())
}

/// One tick of one entity.
pub fn tick(host: &mut dyn ServerHost, entity: u32, kind: &str) {
    // `Holder::Player` needs the player, so only their kind asks for it.
    // A mob is only looked up when there is something to do: there can be a thousand of them.
    if kind != "minecraft:player" && worn_by(Holder::Entity(entity)).is_none_or(|worn| is_quiet(&worn)) {
        return;
    }
    let Some(wearer) = host.entity(entity).and_then(|entity| Wearer::of(host, entity)) else { return };
    if let Some(player) = wearer.player {
        if is_player(entity, player.uuid(), wearer.entity.level(host)) {
            // The original sends a player what they wear every time their body comes into a world.
            tell_soon(player.uuid());
            crate::view::wants(player.uuid(), crate::view::Wants::Left);
        }
        if to_tell(player.uuid()) {
            net::send_worn(host, player, &everything(&wearer));
        }
        due(player.uuid()).into_iter().for_each(|deed| deed.done(host, &wearer));
    }
    let current = worn(&wearer);
    if is_quiet(&current) {
        return;
    }
    settle(host, &wearer);
    give_back(host, &wearer);
    for id in current.handlers.iter().map(|handler| handler.id.clone()) {
        let mut index = 0;
        while worn(&wearer).get(&id).is_some_and(|handler| index < handler.size()) {
            tick_slot(host, &wearer, &id, index);
            settle(host, &wearer);
            index += 1;
        }
    }
    let shift = size_shift();
    if worn(&wearer).handlers.iter().any(|handler| handler.modifiers().iter().any(|modifier| modifier.id == *shift)) {
        change(host, &wearer, |worn| {
            let ids: Vec<_> = worn.handlers.iter().filter(|handler| handler.modifiers().iter().any(|known| known.id == *shift)).map(|handler| handler.id.clone()).collect();
            for id in ids {
                if let Some(handler) = worn.get_mut(&id) {
                    handler.remove_modifier(shift);
                }
                worn.updates.insert(id);
            }
        });
        settle(host, &wearer);
    }
    let updates = change(host, &wearer, |worn| std::mem::take(&mut worn.updates));
    if !updates.is_empty() {
        let mut some = Worn::clone(&worn(&wearer));
        some.handlers.retain(|handler| updates.contains(&handler.id));
        let wears = Wears { entity: wearer.entity.id() as i32, whole: false, worn: Saved(some.write(true)) };
        net::send_worn_to_all(host, wearer.entity, wearer.player, &wears);
    }
}

fn tick_slot(host: &mut dyn ServerHost, wearer: &Wearer, id: &str, index: usize) {
    active_state(host, wearer, id, index);
    let current = worn(wearer);
    let Some(handler) = current.get(id) else { return };
    let functional = handler.is_active(index);
    let slot = wearer.slot(&current, id, index, false);
    if functional
        && let Some(stack) = handler.stacks.get(index)
        && ticks(stack)
    {
        let mut after = stack.clone();
        if let Some(curio) = curio::of(&after) {
            curio.tick(host, slot, &mut after);
        }
        put_if_still(host, wearer, id, index, stack, after);
    }
    let current = worn(wearer);
    let Some(handler) = current.get(id) else { return };
    let (Some(now), Some(before)) = (handler.stacks.now.get(index), handler.stacks.before.get(index)) else { return };
    if now != before {
        send_stack(host, wearer, slot, now.as_ref(), before.as_ref());
        if functional {
            changed(host, wearer, slot, before, now);
        }
        change(host, wearer, |worn| {
            if let Some(handler) = worn.get_mut(id)
                && let Some(now) = handler.stacks.now.get(index).cloned()
                && let Some(before) = handler.stacks.before.get_mut(index)
            {
                *before = now;
            }
        });
    }
    let current = worn(wearer);
    let Some(handler) = current.get(id) else { return };
    let (Some(now), Some(before)) = (handler.cosmetics.now.get(index), handler.cosmetics.before.get(index)) else { return };
    if now != before {
        send_stack(host, wearer, Slot { cosmetic: true, visible: true, ..slot }, now.as_ref(), before.as_ref());
        let now = now.clone();
        change(host, wearer, |worn| {
            if let Some(before) = worn.get_mut(id).and_then(|handler| handler.cosmetics.before.get_mut(index)) {
                *before = now;
            }
        });
    }
}

/// What the game's own tick of an item did to a worn stack.
pub fn ticked(host: &mut dyn ServerHost, player: u128, id: &str, index: usize, before: &ItemStack, after: Option<ItemStack>) {
    let Some(player) = host.players().server_players().into_iter().find(|one| one.uuid() == player) else { return };
    let Some(wearer) = Wearer::player(host, player) else { return };
    change(host, &wearer, |worn| {
        if let Some(place) = worn.get_mut(id).and_then(|handler| handler.stacks.now.get_mut(index))
            && place.as_ref() == Some(before)
        {
            *place = after;
        }
    });
}

/// What an item did to its own stack, unless somebody put another one there meanwhile.
fn put_if_still(host: &mut dyn ServerHost, wearer: &Wearer, id: &str, index: usize, before: &ItemStack, after: ItemStack) {
    if after == *before {
        return;
    }
    change(host, wearer, |worn| {
        if let Some(place) = worn.get_mut(id).and_then(|handler| handler.stacks.now.get_mut(index))
            && place.as_ref() == Some(before)
        {
            *place = Some(after);
        }
    });
}

/// Another stack in a slot, or the same item with something else about it.
fn changed(host: &mut dyn ServerHost, wearer: &Wearer, slot: Slot<'_>, before: &Stack, now: &Stack) {
    let same = match (before, now) {
        (Some(before), Some(now)) => before.item() == now.item(),
        _ => false,
    };
    let change = if same { Change::State } else { Change::Item };
    for listener in curio::listeners().iter() {
        listener.changed(host, slot, before.as_ref(), now.as_ref(), change);
    }
    if let Some(stack) = before {
        bonuses(host, wearer, slot, stack, false, false);
        if let Some(curio) = curio::of(stack).filter(|_| !same) {
            curio.on_unequip(host, slot, now.as_ref(), stack);
        }
    }
    if let Some(stack) = now {
        bonuses(host, wearer, slot, stack, true, false);
        put_on(host, wearer, slot, before.as_ref(), stack, same);
    }
}

fn put_on(host: &mut dyn ServerHost, wearer: &Wearer, slot: Slot<'_>, before: Option<&ItemStack>, stack: &ItemStack, same: bool) {
    let mut after = stack.clone();
    if let Some(curio) = curio::of(stack) {
        match before.filter(|_| same) {
            Some(before) => curio.on_state_change(host, slot, before, &mut after),
            None => curio.on_equip(host, slot, before, &mut after),
        }
    }
    if let Some(player) = wearer.player {
        let test = Equipped { slot: slot.id.into(), index: slot.index, stack: after.clone() };
        let trigger = Identifier::parse("curios:equip_curio").expect("a right name");
        OWN_TRIGGER.set(true);
        let told = player.trigger_criterion(host, &trigger, Arc::new(test));
        OWN_TRIGGER.set(false);
        if let Err(refusal) = told {
            log::debug!("{}: an advancement couldn't hear what a player put on: {refusal:?}", crate::ID);
        }
    }
    put_if_still(host, wearer, slot.id, slot.index as usize, stack, after);
}

/// `updateActiveState`: another mod can say that a slot doesn't count for a while.
fn active_state(host: &mut dyn ServerHost, wearer: &Wearer, id: &str, index: usize) {
    let current = worn(wearer);
    let Some(handler) = current.get(id) else { return };
    let (Some(&active), Some(&before)) = (handler.active.get(index), handler.active_before.get(index)) else { return };
    if active == before {
        return;
    }
    change(host, wearer, |worn| {
        if let Some(before) = worn.get_mut(id).and_then(|handler| handler.active_before.get_mut(index)) {
            *before = active;
        }
    });
    let state = OneState { entity: wearer.entity.id() as i32, id: id.into(), index: index as i32, drawn: false, value: active };
    net::send_state(host, wearer.entity, wearer.player, &state);
    let slot = wearer.slot(&current, id, index, false);
    let stack = handler.stacks.get(index);
    let (from, to) = if active { (None, stack) } else { (stack, None) };
    for listener in curio::listeners().iter() {
        listener.changed(host, slot, from, to, Change::Item);
    }
    let Some(stack) = stack else { return };
    bonuses(host, wearer, slot, stack, active, true);
    if active {
        put_on(host, wearer, slot, None, stack, false);
    } else if let Some(curio) = curio::of(stack) {
        curio.on_unequip(host, slot, Some(stack), stack);
    }
}

fn send_stack(host: &mut dyn ServerHost, wearer: &Wearer, slot: Slot<'_>, now: Option<&ItemStack>, before: Option<&ItemStack>) {
    let syncs = |stack: Option<&ItemStack>| stack.is_some_and(|stack| curio::of(stack).is_some_and(|curio| curio.can_sync(slot, stack)));
    let data = match now {
        Some(stack) if syncs(now) || syncs(before) => curio::of(stack).map(|curio| curio.write_sync(slot, stack)).unwrap_or_default(),
        _ => Compound::new(),
    };
    let stack = OneStack {
        entity: wearer.entity.id() as i32,
        id: slot.id.into(),
        index: slot.index,
        stack: net::pack(now),
        cosmetic: slot.cosmetic,
        data: Saved(data),
    };
    net::send_stack(host, wearer.entity, wearer.player, &stack);
}

pub fn everything(wearer: &Wearer) -> Wears {
    Wears { entity: wearer.entity.id() as i32, whole: true, worn: Saved(worn(wearer).write(true)) }
}

/// Everything goes: the creative inventory's slot that destroys, with Shift.
pub fn destroy_all(host: &mut dyn ServerHost, wearer: &Wearer) {
    let current = worn(wearer);
    for handler in &current.handlers {
        for index in (0..handler.size()).rev() {
            let slot = wearer.slot(&current, &handler.id, index, false);
            if let Some(stack) = handler.stacks.get(index) {
                bonuses(host, wearer, slot, stack, false, false);
                if let Some(curio) = curio::of(stack) {
                    curio.on_unequip(host, slot, Some(stack), stack);
                }
            }
            change(host, wearer, |worn| {
                let Some(handler) = worn.get_mut(&handler.id) else { return };
                for stacks in [&mut handler.stacks, &mut handler.cosmetics] {
                    if let Some(place) = stacks.now.get_mut(index) {
                        *place = None;
                    }
                }
            });
            for cosmetic in [false, true] {
                send_stack(host, wearer, Slot { cosmetic, ..slot }, None, None);
            }
        }
    }
    settle(host, wearer);
}

thread_local! {
    /// Whether the advancement being looked at asks for our trigger: only then `location` is ours to read.
    static OWN_TRIGGER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// For the piece inside the game that reads an advancement's `location`.
pub fn own_trigger() -> bool {
    OWN_TRIGGER.get()
}

/// `EquipCurioTrigger`: what an advancement can ask about what was put on.
struct Equipped {
    slot: String,
    index: i32,
    stack: ItemStack,
}

/// `SlotPredicate.matches`. A list of slots without this one never fits, an empty list too.
fn slot_fits(conditions: &serde_json::Value, slot: &str, index: i32) -> bool {
    let Some(wanted) = conditions.get("curios:slot") else { return true };
    let named = wanted.get("slots").and_then(|slots| slots.as_array()).is_some_and(|slots| slots.iter().any(|name| name == slot));
    let place = wanted.get("index");
    let end = |name: &str| place.and_then(|place| place.get(name)).and_then(serde_json::Value::as_i64);
    let exactly = place.and_then(serde_json::Value::as_i64);
    let index = i64::from(index);
    named && exactly.is_none_or(|exactly| index == exactly) && end("min").is_none_or(|min| index >= min) && end("max").is_none_or(|max| index <= max)
}

impl CriterionTest for Equipped {
    fn test(&self, criterion: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
        let conditions = serde_json::from_str(&criterion.conditions_json()).unwrap_or_default();
        Ok(slot_fits(&conditions, &self.slot, self.index) && criterion.item("item", &self.stack))
    }
}

/// The slots that armour gives, when a mod made it so: `livingEquipmentChange`.
pub fn armour_changed(host: &mut dyn ServerHost, wearer: &Wearer, slot: mod_api::EquipmentSlot, from: Option<&ItemStack>, to: Option<&ItemStack>) {
    if worn_by(wearer.holder()).is_none() {
        return;
    }
    let given = |host: &dyn Host, stack: Option<&ItemStack>| -> Vec<(String, mod_api::AttributeModifier)> {
        let all = stack.and_then(|stack| host.item_stack_attribute_modifiers(stack, slot)).unwrap_or_default();
        let own = all.into_iter().filter(|given| given.attribute.namespace() == crate::ID);
        own.map(|given| (given.attribute.path().to_owned(), given.modifier)).collect()
    };
    let (gone, come) = (given(host, from), given(host, to));
    if gone.is_empty() && come.is_empty() {
        return;
    }
    change(host, wearer, |worn| {
        for (id, modifier) in gone {
            if let Some(handler) = worn.get_mut(&id) {
                handler.remove_modifier(&modifier.id);
                worn.updates.insert(id);
            }
        }
        for (id, modifier) in come {
            if let Some(handler) = worn.get_mut(&id) {
                handler.add_transient(modifier);
                worn.updates.insert(id);
            }
        }
    });
    settle(host, wearer);
}

/// A player's data went over to their new body: read again as if it were saved, as the original's copy is.
pub fn cloned(host: &mut dyn ServerHost, player: u128) {
    let holder = Holder::Player(player);
    let copy = WORN.get_existing(host, holder).ok().flatten().or_else(|| worn_by(holder));
    let Some(copy) = copy else { return };
    let mut read = Worn::read(&copy.write(false));
    // `copyOnDeath` copies the slots only. What had no place any more is gone in the original.
    read.invalid.clear();
    let read = Arc::new(read);
    if let Err(refusal) = WORN.set(host, holder, read.clone()) {
        say!("{}: what a player wore couldn't be saved: {refusal:?}", crate::ID);
    }
    NOW.write().unwrap_or_else(|broken| broken.into_inner()).insert(holder, read);
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
