//! What another mod's item can do while it's worn, and what other mods can hear: `ICurioItem`, `CuriosExtensions` and the
//! events of `api/event`.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use mod_api::{ClientHost, Compound, EntityRef, Host, HurtSource, ItemDrop, ItemKey, ItemResource, ItemStack, PREVENT_ARMOR_CHANGE, ServerHost, Text};

use crate::attributes::Bonuses;
use crate::inventory::Worn;
use crate::rules::{Slot, in_tag};
use crate::slots::DropRule;

/// `ICurio.SoundInfo`.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub id: String,
    pub volume: f32,
    pub pitch: f32,
}

/// An item that can be worn and does something then: `ICurioItem`. Register it with [`register`].
///
/// An item without one can be worn too, when a tag says so. It then only gives the bonuses of its own part.
#[allow(unused_variables)]
pub trait Curio: Send + Sync + 'static {
    /// `hasCurioCapability`.
    fn applies(&self, stack: &ItemStack) -> bool {
        true
    }
    /// Whether [`Curio::tick`] and [`Curio::client_tick`] do anything. Without it they aren't called.
    fn ticks(&self) -> bool {
        false
    }
    /// `curioTick` on the server.
    fn tick(&self, host: &mut dyn ServerHost, slot: Slot<'_>, stack: &mut ItemStack) {}
    /// `curioTick` in a player's own game.
    fn client_tick(&self, host: &mut dyn ClientHost, slot: Slot<'_>, stack: &ItemStack) {}
    fn on_equip(&self, host: &mut dyn ServerHost, slot: Slot<'_>, before: Option<&ItemStack>, stack: &mut ItemStack) {}
    fn on_unequip(&self, host: &mut dyn ServerHost, slot: Slot<'_>, now: Option<&ItemStack>, stack: &ItemStack) {}
    /// The same item, but not exactly as it was.
    fn on_state_change(&self, host: &mut dyn ServerHost, slot: Slot<'_>, before: &ItemStack, stack: &mut ItemStack) {}
    fn can_equip(&self, host: &dyn Host, slot: Slot<'_>, stack: &ItemStack) -> bool {
        true
    }
    fn can_unequip(&self, host: &dyn Host, slot: Slot<'_>, stack: &ItemStack) -> bool {
        true
    }
    /// `getSlotsTooltip`: the line that says in which slots it fits.
    fn slots_tooltip(&self, lines: &mut Vec<Text>, stack: &ItemStack) {}
    /// `getAttributesTooltip`: the lines with its bonuses.
    fn bonuses_tooltip(&self, lines: &mut Vec<Text>, stack: &ItemStack) {}
    /// `getDefaultCurioAttributeModifiers`: for a stack whose own part says nothing.
    fn bonuses(&self, stack: &ItemStack) -> Bonuses {
        Bonuses::default()
    }
    fn equip_sound(&self, slot: Slot<'_>, stack: &ItemStack) -> Sound {
        Sound { id: "minecraft:item.armor.equip_generic".into(), volume: 1.0, pitch: 1.0 }
    }
    /// Whether a right click puts it on.
    fn can_equip_from_use(&self, host: &dyn Host, slot: Slot<'_>, stack: &ItemStack) -> bool {
        false
    }
    /// After a right click put it on. In the original this makes the sound.
    fn on_equip_from_use(&self, host: &mut dyn ServerHost, slot: Slot<'_>, stack: &ItemStack) {
        if let Some(wearer) = slot.wearer {
            let sound = self.equip_sound(slot, stack);
            crate::server::play_for_all(host, wearer, &sound);
        }
    }
    /// `curioBreak`, in the games of those who see it. False for the usual sound and bits.
    fn on_break(&self, host: &mut dyn ClientHost, slot: Slot<'_>, stack: &ItemStack) -> bool {
        false
    }
    fn can_sync(&self, slot: Slot<'_>, stack: &ItemStack) -> bool {
        false
    }
    fn write_sync(&self, slot: Slot<'_>, stack: &ItemStack) -> Compound {
        Compound::new()
    }
    fn read_sync(&self, slot: Slot<'_>, entity: u32, data: &Compound, stack: &ItemStack) {}
    fn drop_rule(&self, host: &dyn Host, slot: Slot<'_>, source: &HurtSource<'_>, recently_hit: bool, stack: &ItemStack) -> DropRule {
        DropRule::Default
    }
    fn fortune(&self, slot: Slot<'_>, stack: &ItemStack) -> i32 {
        enchantment(stack, "minecraft:fortune")
    }
    fn looting(&self, slot: Slot<'_>, stack: &ItemStack) -> i32 {
        enchantment(stack, "minecraft:looting")
    }
    fn calms_piglins(&self, host: &dyn Host, slot: Slot<'_>, stack: &ItemStack) -> bool {
        in_tag(host, stack, "minecraft:piglin_safe_armor")
    }
    fn walks_on_powder_snow(&self, host: &dyn Host, slot: Slot<'_>, stack: &ItemStack) -> bool {
        stack.item().id(host) == "minecraft:leather_boots"
    }
    fn hides_from_endermen(&self, host: &dyn Host, slot: Slot<'_>, enderman: EntityRef, stack: &ItemStack) -> bool {
        in_tag(host, stack, "minecraft:gaze_disguise_equipment")
    }
}

pub fn enchantment(stack: &ItemStack, name: &str) -> i32 {
    stack.enchantments().iter().find(|(id, _)| id == name).map_or(0, |(_, level)| *level as i32)
}

type Curios = HashMap<ItemKey, Arc<dyn Curio>>;
static CURIOS: LazyLock<RwLock<Arc<Curios>>> = LazyLock::new(Default::default);

/// `CuriosApi.registerCurio`. The last one that's registered for an item counts.
pub fn register(item: ItemKey, curio: Arc<dyn Curio>) {
    let mut curios = CURIOS.write().unwrap_or_else(|broken| broken.into_inner());
    Arc::make_mut(&mut curios).insert(item, curio);
}

/// `CuriosApi.getCurio`.
pub fn of(stack: &ItemStack) -> Option<Arc<dyn Curio>> {
    let curios = CURIOS.read().unwrap_or_else(|broken| broken.into_inner()).clone();
    curios.get(&stack.item()).filter(|curio| curio.applies(stack)).cloned()
}

/// What happened to a slot: `CurioChangeEvent.Item` and `CurioChangeEvent.State`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Item,
    /// Still the same item, but something about it changed.
    State,
}

/// Which stacks a mod gives another drop rule: `DropRulesEvent.addOverride`. The last one that fits counts.
pub type DropRules = Vec<(Box<dyn Fn(&ItemStack) -> bool>, DropRule)>;

/// What another mod hears of everybody's slots: the events of `api/event`. Register it with [`listen`].
#[allow(unused_variables)]
pub trait Listener: Send + Sync + 'static {
    /// `CurioCanEquipEvent`: Some says it goes or doesn't go, whatever `answer` is.
    fn can_equip(&self, host: &dyn Host, slot: Slot<'_>, stack: &ItemStack, answer: bool) -> Option<bool> {
        None
    }
    /// `CurioCanUnequipEvent`.
    fn can_unequip(&self, host: &dyn Host, slot: Slot<'_>, stack: Option<&ItemStack>, answer: bool) -> Option<bool> {
        None
    }
    /// `CurioChangeEvent`.
    fn changed(&self, host: &mut dyn ServerHost, slot: Slot<'_>, from: Option<&ItemStack>, to: Option<&ItemStack>, change: Change) {}
    /// `CurioAttributeModifierEvent`.
    fn bonuses(&self, stack: &ItemStack, bonuses: &mut Bonuses) {}
    /// `DropRulesEvent`.
    fn drop_rules(&self, host: &mut dyn ServerHost, wearer: EntityRef, worn: &Worn, source: &HurtSource<'_>, recently_hit: bool, rules: &mut DropRules) {}
    /// `CurioDropsEvent`: false and none of them drop. They're gone then.
    fn drops(&self, host: &mut dyn ServerHost, wearer: EntityRef, source: &HurtSource<'_>, drops: &mut Vec<ItemDrop>, recently_hit: bool) -> bool {
        true
    }
    /// `SlotModifiersUpdatedEvent`: these slots became more or fewer.
    fn resized(&self, wearer: EntityRef, id: &str) {}
}

type Listeners = Arc<Vec<Arc<dyn Listener>>>;
static LISTENERS: LazyLock<RwLock<Listeners>> = LazyLock::new(Default::default);

pub fn listen(listener: Arc<dyn Listener>) {
    let mut listeners = LISTENERS.write().unwrap_or_else(|broken| broken.into_inner());
    Arc::make_mut(&mut listeners).push(listener);
}

pub fn listeners() -> Listeners {
    LISTENERS.read().unwrap_or_else(|broken| broken.into_inner()).clone()
}

/// `DynamicStackHandler.isItemValid`.
pub fn may_equip(host: &dyn Host, slots: &crate::slots::Slots, slot: Slot<'_>, kind: &str, stack: &ItemStack) -> bool {
    let answer = crate::rules::is_valid(host, slots, stack, slot, kind)
        && of(stack).is_none_or(|curio| curio.can_equip(host, slot, stack));
    listeners().iter().fold(None, |said, listener| listener.can_equip(host, slot, stack, answer).or(said)).unwrap_or(answer)
}

/// Whether what is in a slot may be taken out: `DynamicStackHandler.extractItem`. An empty slot is asked about too.
pub fn may_unequip(host: &dyn Host, slot: Slot<'_>, creative: bool, stack: Option<&ItemStack>) -> bool {
    let answer = stack.is_none_or(|stack| {
        (creative || !ItemResource::of(stack).has_enchantment_effect(host, PREVENT_ARMOR_CHANGE))
            && of(stack).is_none_or(|curio| curio.can_unequip(host, slot, stack))
    });
    listeners().iter().fold(None, |said, listener| listener.can_unequip(host, slot, stack, answer).or(said)).unwrap_or(answer)
}
