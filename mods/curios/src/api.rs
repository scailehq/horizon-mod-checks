//! What other mods ask about somebody's slots: `CuriosApi` and `ICuriosItemHandler`. How an item becomes something to wear is
//! in [`crate::curio`], and rules for what fits where are in [`crate::rules`].
//!
//! Every question is about an entity, on either side. A change is only for the server, and is seen and told to the players at
//! the wearer's next tick, as in the original.
use std::sync::Arc;

use mod_api::{AttributeModifier, ClientHost, EntityRef, Host, Identifier, ItemKey, ItemStack, ServerHost, Tag};

use crate::inventory::{Handler, Worn};
use crate::rules::{self, Slot};
use crate::server::{self, Wearer};
use crate::slots::{Side, SlotType, on};
use crate::{client, net};

/// `SlotResult`: a worn stack and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub index: usize,
    pub visible: bool,
    pub stack: ItemStack,
}

impl Found {
    pub fn slot(&self, wearer: EntityRef) -> Slot<'_> {
        Slot { id: &self.id, wearer: Some(wearer), index: self.index as i32, cosmetic: false, visible: self.visible }
    }
}

/// `getCuriosInventory` on the server. None for who has no slots. A player who is dead and didn't come back yet has them too, but Horizon
/// doesn't count that one as living.
pub fn worn(host: &dyn Host, wearer: EntityRef) -> Option<Arc<Worn>> {
    server::worn_by_entity(wearer.id()).or_else(|| server::worn_by(Wearer::of(host, wearer)?.holder()))
}

/// The same for the player's own game, which knows of every entity that it sees.
pub fn worn_seen(_: &dyn ClientHost, wearer: EntityRef) -> Option<Arc<Worn>> {
    client::worn(wearer.id())
}

/// The kinds of slots a player's own game knows, or the server.
pub fn kinds(side: Side) -> Vec<Arc<SlotType>> {
    on(side).types.values().cloned().collect()
}

impl Worn {
    /// `findCurios`: everything worn that `fits`, in the order of the slots. Slots that are off don't count.
    pub fn find<'a>(&'a self, fits: impl Fn(&ItemStack) -> bool + 'a) -> impl Iterator<Item = Found> + 'a {
        self.find_also_off(fits).filter(|(on, _)| *on).map(|(_, found)| found)
    }

    /// The same, with whether each slot is on.
    pub fn find_also_off<'a>(&'a self, fits: impl Fn(&ItemStack) -> bool + 'a) -> impl Iterator<Item = (bool, Found)> + 'a {
        let found = self.handlers.iter().flat_map(|handler| handler.stacks.now.iter().enumerate().map(move |(index, stack)| (handler, index, stack)));
        found.filter_map(move |(handler, index, stack)| {
            let stack = stack.as_ref().filter(|stack| fits(stack))?;
            let found = Found { id: handler.id.clone(), index, visible: handler.is_drawn(index), stack: stack.clone() };
            Some((!handler.is_inactive(index), found))
        })
    }

    /// `findFirstCurio`.
    pub fn first(&self, fits: impl Fn(&ItemStack) -> bool) -> Option<Found> {
        self.find(fits).next()
    }

    /// `isEquipped`.
    pub fn has(&self, item: ItemKey) -> bool {
        self.find(|stack| stack.item() == item).next().is_some()
    }

    /// `getVisibleSlots`.
    pub fn visible_slots(&self) -> usize {
        self.handlers.iter().filter(|handler| handler.visible).map(Handler::size).sum()
    }
}

/// `setEquippedCurio`. False where there's no such slot.
pub fn put(host: &mut dyn ServerHost, wearer: EntityRef, id: &str, index: usize, stack: Option<ItemStack>) -> bool {
    put_in(host, wearer, id, index, false, stack)
}

/// The same for a cosmetic slot, when `cosmetic`.
pub fn put_in(host: &mut dyn ServerHost, wearer: EntityRef, id: &str, index: usize, cosmetic: bool, stack: Option<ItemStack>) -> bool {
    let Some(wearer) = Wearer::of(host, wearer) else { return false };
    // Air is an item too, but nothing can be worn of it.
    let stack = stack.filter(|stack| stack.item().id(host) != "minecraft:air");
    server::change(host, &wearer, |worn| {
        let handler = worn.get_mut(id)?;
        let stacks = if cosmetic { &mut handler.cosmetics } else { &mut handler.stacks };
        *stacks.now.get_mut(index)? = stack;
        Some(())
    })
    .is_some()
}

/// Makes a slot count or not: `getActiveStates().set`.
pub fn set_active(host: &mut dyn ServerHost, wearer: EntityRef, id: &str, index: usize, active: bool) -> bool {
    let Some(wearer) = Wearer::of(host, wearer) else { return false };
    server::change(host, &wearer, |worn| {
        *worn.get_mut(id)?.active.get_mut(index)? = active;
        Some(())
    })
    .is_some()
}

/// `addTransientSlotModifier`, or with `stays` `addPermanentSlotModifier`, which is saved with the wearer.
pub fn add_slots(host: &mut dyn ServerHost, wearer: EntityRef, id: &str, modifier: AttributeModifier, stays: bool) -> bool {
    modify(host, wearer, id, |handler| if stays { handler.add_permanent(modifier) } else { handler.add_transient(modifier) })
}

/// `removeSlotModifier`.
pub fn remove_slots(host: &mut dyn ServerHost, wearer: EntityRef, id: &str, modifier: &Identifier) -> bool {
    modify(host, wearer, id, |handler| handler.remove_modifier(modifier))
}

/// Changes how many slots of a kind there are, now and not at the next tick.
pub(crate) fn modify(host: &mut dyn ServerHost, wearer: EntityRef, id: &str, how: impl FnOnce(&mut Handler)) -> bool {
    let Some(wearer) = Wearer::of(host, wearer) else { return false };
    let known = server::change(host, &wearer, |worn| {
        how(worn.get_mut(id)?);
        worn.updates.insert(id.into());
        Some(())
    });
    server::settle(host, &wearer);
    known.is_some()
}

/// `isStackValid`: whether a stack may be in a slot by its rules. Without a wearer every kind of slot counts.
pub fn may_be_in(host: &dyn Host, side: Side, stack: &ItemStack, slot: Slot<'_>) -> bool {
    let slots = on(side);
    match slot.wearer.map(|wearer| Wearer::of(host, wearer)) {
        Some(Some(wearer)) => rules::is_valid(host, &slots, stack, slot, &wearer.kind),
        Some(None) => false,
        None => rules::kinds_for(host, &slots, stack, None).iter().any(|kind| kind.id == slot.id),
    }
}

/// `saveInventory`: all that somebody wears, to keep elsewhere, for example in a grave. With `clear` the slots are empty then.
pub fn save_items(host: &mut dyn ServerHost, wearer: EntityRef, clear: bool) -> Vec<Tag> {
    let Some(wearer) = Wearer::of(host, wearer) else { return Vec::new() };
    server::change(host, &wearer, |worn| worn.save_items(clear))
}

/// `loadInventory`: puts back what [`save_items`] gave.
pub fn load_items(host: &mut dyn ServerHost, wearer: EntityRef, saved: &[Tag]) -> bool {
    let Some(wearer) = Wearer::of(host, wearer) else { return false };
    server::change(host, &wearer, |worn| worn.load_items(saved));
    true
}

/// `broadcastCurioBreakEvent`: everybody around sees and hears a worn item break.
pub fn broke(host: &mut dyn ServerHost, wearer: EntityRef, slot: Slot<'_>) {
    let own = host.living(wearer).and_then(|living| living.player(host));
    let broke = net::Broke { entity: wearer.id() as i32, id: slot.id.into(), index: slot.index, silent: wearer.is_silent(host) == Some(true) };
    net::send_broke(host, wearer, own, &broke);
}
