//! What a player's own game knows of what everybody wears: `CuriosClientPackets`.
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use mod_api::{ClientHost, InteractionResult, MobCategory, SoundPlay, SoundSource};

use crate::curio;
use crate::inventory::Worn;
use crate::net::{Broke, OneStack, OneState, Shows, Wears, unpack};
use crate::rules::Slot;
use crate::view;

/// By the number of the entity.
static SEEN: LazyLock<RwLock<HashMap<u32, Arc<Worn>>>> = LazyLock::new(Default::default);

/// Who wasn't there at the last look, and how many ticks ago that was.
static MISSED: LazyLock<Mutex<HashSet<u32>>> = LazyLock::new(Default::default);
static SINCE: AtomicU32 = AtomicU32::new(0);
const LOOKS: u32 = 100;

pub fn worn(entity: u32) -> Option<Arc<Worn>> {
    SEEN.read().unwrap_or_else(|broken| broken.into_inner()).get(&entity).cloned()
}

/// Also what a click will do, before the server says so.
pub fn change(entity: u32, change: impl FnOnce(&mut Worn)) {
    if let Some(worn) = SEEN.write().unwrap_or_else(|broken| broken.into_inner()).get_mut(&entity) {
        change(Arc::make_mut(worn));
    }
}

pub fn forget_all() {
    SEEN.write().unwrap_or_else(|broken| broken.into_inner()).clear();
    view::set_shown(None);
    view::turns();
    crate::settings::told(None);
    crate::slots::set(crate::slots::Side::Client, Default::default());
}

/// Everybody who isn't there now and wasn't at the last look either. What somebody wears may be told a moment before they are there, and
/// the server tells it again to whoever comes back.
fn forget_gone(is_there: impl Fn(u32) -> bool) {
    let mut missed = MISSED.lock().unwrap_or_else(|broken| broken.into_inner());
    let mut seen = SEEN.write().unwrap_or_else(|broken| broken.into_inner());
    let gone: HashSet<u32> = seen.keys().copied().filter(|entity| !is_there(*entity)).collect();
    seen.retain(|entity, _| !(gone.contains(entity) && missed.contains(entity)));
    *missed = gone;
}

pub fn wears(wears: Wears) {
    let read = Worn::read(&wears.worn.0);
    if wears.whole {
        SEEN.write().unwrap_or_else(|broken| broken.into_inner()).insert(wears.entity as u32, Arc::new(read));
        return;
    }
    change(wears.entity as u32, |worn| {
        for handler in read.handlers {
            if let Some(known) = worn.get_mut(&handler.id) {
                *known = handler;
            }
        }
    });
}

pub fn stack(told: OneStack) {
    let stack = unpack(&told.stack);
    let Ok(index) = usize::try_from(told.index) else { return };
    if !told.data.0.is_empty()
        && let Some(stack) = &stack
        && let Some(curio) = curio::of(stack)
    {
        let visible = worn(told.entity as u32).is_some_and(|worn| worn.get(&told.id).is_some_and(|handler| handler.is_drawn(index)));
        let slot = Slot { id: &told.id, wearer: None, index: told.index, cosmetic: told.cosmetic, visible };
        curio.read_sync(slot, told.entity as u32, &told.data.0, stack);
    }
    change(told.entity as u32, |worn| {
        let Some(handler) = worn.get_mut(&told.id) else { return };
        let stacks = if told.cosmetic { &mut handler.cosmetics } else { &mut handler.stacks };
        if let Some(place) = stacks.now.get_mut(index) {
            *place = stack;
        }
    });
}

pub fn state(told: OneState) {
    let Ok(index) = usize::try_from(told.index) else { return };
    change(told.entity as u32, |worn| {
        let Some(handler) = worn.get_mut(&told.id) else { return };
        let states = if told.drawn { &mut handler.renders } else { &mut handler.active };
        if let Some(state) = states.get_mut(index) {
            *state = told.value;
        }
    });
}

pub fn shows(shows: Shows) {
    view::told(shows);
}

/// `SPacketBreak`: the sound and the bits of an item that broke.
pub fn broke(host: &mut dyn ClientHost, broke: &Broke) {
    let Some(worn) = worn(broke.entity as u32) else { return };
    let Ok(index) = usize::try_from(broke.index) else { return };
    let Some(handler) = worn.get(&broke.id) else { return };
    let Some(stack) = handler.stacks.get(index) else { return };
    let slot = Slot { id: &broke.id, wearer: host.entity(broke.entity as u32), index: broke.index, cosmetic: false, visible: handler.is_drawn(index) };
    let done = curio::of(stack).is_some_and(|curio| curio.on_break(host, slot, stack));
    if !done {
        break_animation(host, broke.entity as u32, broke.silent, stack);
    }
}

/// `curioRightClick` in the player's own game: the hand moves at once when the server will put it on.
pub fn would_equip(host: &mut dyn ClientHost, player: u128, entity: i32, stack: &mod_api::ItemStack) -> Option<InteractionResult> {
    let worn = worn(entity as u32)?;
    let player = host.player(player)?;
    crate::events::would_equip(host, player, &worn, stack).then_some(InteractionResult::Success)
}

/// `curioTick` in the player's own game, for everybody they see.
pub fn tick(host: &mut dyn ClientHost) {
    if SINCE.fetch_add(1, Ordering::Relaxed).is_multiple_of(LOOKS) {
        forget_gone(|entity| host.entity(entity).is_some());
    }
    let all: Vec<(u32, Arc<Worn>)> =
        SEEN.read().unwrap_or_else(|broken| broken.into_inner()).iter().map(|(entity, worn)| (*entity, worn.clone())).collect();
    for (entity, worn) in all {
        for (handler, index, stack) in worn.each().filter(|(handler, index, _)| handler.is_active(*index)) {
            let Some(curio) = curio::of(stack).filter(|curio| curio.ticks()) else { continue };
            let slot = Slot { id: &handler.id, wearer: host.entity(entity), index: index as i32, cosmetic: false, visible: handler.is_drawn(index) };
            curio.client_tick(host, slot, stack);
        }
    }
}

/// Numbers from 0 to 1 that nobody can foresee, for what only is to look at.
fn chance() -> impl FnMut() -> f64 {
    use std::hash::{BuildHasher, RandomState};
    let state = RandomState::new();
    let mut turn = 0u64;
    move || {
        turn += 1;
        (state.hash_one(turn) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `Vec3.xRot` and then `Vec3.yRot`, as the game turns something that comes out of a face.
fn turned([x, y, z]: [f64; 3], yaw: f32, pitch: f32) -> [f64; 3] {
    let (pitch, yaw) = (f64::from(-pitch.to_radians()), f64::from(-yaw.to_radians()));
    let (y, z) = (y * pitch.cos() + z * pitch.sin(), z * pitch.cos() - y * pitch.sin());
    [x * yaw.cos() + z * yaw.sin(), y, z * yaw.cos() - x * yaw.sin()]
}

/// `ICurio.playBreakAnimation`.
/// Only the server knows who is `silent`.
pub fn break_animation(host: &mut dyn ClientHost, entity: u32, silent: bool, stack: &mod_api::ItemStack) {
    let Some(entity) = host.entity(entity) else { return };
    let (Some(at), Some([yaw, pitch])) = (entity.position(host), entity.rotation(host)) else { return };
    let mut chance = chance();
    if !silent {
        let kind = entity.kind(host).map(|kind| kind.id(host)).unwrap_or_default();
        let source = match entity.classification(host) {
            _ if kind == "minecraft:player" => SoundSource::Players,
            Some(MobCategory::Monster) => SoundSource::Hostile,
            _ => SoundSource::Neutral,
        };
        let sound = SoundPlay::at("minecraft:entity.item.break", source, at).with_volume(0.8).with_pitch(0.8 + chance() as f32 * 0.4);
        host.play_local_sound(&sound, 0);
    }
    let Some(bits) = host.item_particle_options(stack) else { return };
    let eyes = entity.eye_height(host).unwrap_or_default();
    for _ in 0..5 {
        let [dx, dy, dz] = turned([(chance() - 0.5) * 0.1, chance() * 0.1 + 0.1, 0.0], yaw, pitch);
        let down = -chance() * 0.6 - 0.3;
        let [x, y, z] = turned([(chance() - 0.5) * 0.3, down, 0.6], yaw, pitch);
        host.add_particle(&bits, [at[0] + x, at[1] + eyes + y, at[2] + z], [dx, dy + 0.05, dz]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Told a moment too early, or away for a moment: that counts on.
    #[test]
    fn who_is_gone_is_forgotten_at_the_second_look() {
        for entity in [1, 2] {
            SEEN.write().unwrap().insert(entity, Default::default());
        }
        forget_gone(|entity| entity == 2);
        assert!(worn(1).is_some());
        forget_gone(|_| true);
        forget_gone(|entity| entity == 2);
        assert!(worn(1).is_some());
        forget_gone(|entity| entity == 2);
        assert!(worn(1).is_none() && worn(2).is_some());
    }

    /// What comes out of a face goes where it looks: south at 0, west at 90, down at 90 below.
    #[test]
    fn it_flies_where_the_face_looks() {
        let near = |one: [f64; 3], other: [f64; 3]| one.iter().zip(other).all(|(one, other)| (one - other).abs() < 1e-6);
        assert!(near(turned([0.0, 0.0, 1.0], 0.0, 0.0), [0.0, 0.0, 1.0]));
        assert!(near(turned([0.0, 0.0, 1.0], 90.0, 0.0), [-1.0, 0.0, 0.0]));
        assert!(near(turned([0.0, 0.0, 1.0], 0.0, 90.0), [0.0, -1.0, 0.0]));
    }
}
