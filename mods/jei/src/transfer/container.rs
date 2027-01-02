//! Moves a recipe into the slots of a block's own window, such as a furnace or a mod's machine. Horizon lets
//! a mod change those itself. Windows with a crafting grid go through `game/fill.rs`.
use super::fill::{Request, Window, fill};
use mod_api::{HostTransaction, ItemPlace, ItemResource, ItemStack, MenuRef, PlayerRef, ServerHost};

/// The window as it would become.
struct Planned<'a> {
    host: &'a dyn ServerHost,
    menu: MenuRef,
    slots: Vec<Option<ItemStack>>,
    /// What has no place left.
    fallen: Vec<ItemStack>,
}

impl Window for Planned<'_> {
    type Stack = ItemStack;
    fn slots(&self) -> usize {
        self.slots.len()
    }
    fn get(&self, slot: usize) -> Option<ItemStack> {
        self.slots[slot].clone()
    }
    fn set(&mut self, slot: usize, stack: Option<ItemStack>) {
        self.slots[slot] = stack;
    }
    fn is_fake(&self, _: usize) -> bool {
        // Only a crafting grid has such a slot.
        false
    }
    fn gives(&self, slot: usize) -> bool {
        self.menu.slot_gives(self.host, slot) == Some(true)
    }
    fn takes(&self, slot: usize, stack: &ItemStack) -> bool {
        self.room(slot, stack) > 0
    }
    fn room(&self, slot: usize, stack: &ItemStack) -> u32 {
        self.menu.slot_holds(self.host, slot, stack).unwrap_or(0)
    }
    fn stackable(&self, stack: &ItemStack) -> bool {
        self.host.max_stack_size(stack.item()).unwrap_or(64) > 1
    }
    fn give_or_drop(&mut self, mut stack: ItemStack) {
        // `Inventory.add`: the player's slots are the last 36, the hotbar at the very end. With others of its kind first.
        let bag = self.slots.len().saturating_sub(36);
        for empty in [false, true] {
            for slot in (bag + 27..self.slots.len()).chain(bag..self.slots.len().saturating_sub(9)) {
                let has = self.slots[slot].as_ref();
                if has.is_none() != empty || has.is_some_and(|has| !Self::same(has, &stack)) {
                    continue;
                }
                let has = has.map_or(0, ItemStack::count);
                let moves = self.room(slot, &stack).saturating_sub(has).min(stack.count());
                if moves == 0 {
                    continue;
                }
                self.slots[slot] = Some(Self::with_count(&stack, has + moves));
                if moves == stack.count() {
                    return;
                }
                stack = Self::with_count(&stack, stack.count() - moves);
            }
        }
        self.fallen.push(stack);
    }
    fn count(stack: &ItemStack) -> u32 {
        stack.count()
    }
    fn with_count(stack: &ItemStack, count: u32) -> ItemStack {
        let mut stack = stack.clone();
        _ = stack.set_count(count);
        stack
    }
    fn same(one: &ItemStack, other: &ItemStack) -> bool {
        one.is_stackable_with(other)
    }
}

/// Whether anything moved.
pub(crate) fn run(host: &mut dyn ServerHost, player: PlayerRef, request: &Request) -> bool {
    let done = plan(host, player, request).and_then(|(menu, changes, fallen)| apply(host, player, menu, &changes, fallen));
    if let Err(why) = &done {
        crate::log::error(format_args!("JEI can't move a recipe: {why}"));
    }
    done.is_ok()
}

type Change = (usize, Option<ItemStack>, Option<ItemStack>);

fn plan(host: &dyn ServerHost, player: PlayerRef, request: &Request) -> Result<(MenuRef, Vec<Change>, Vec<ItemStack>), String> {
    let menu = player.container_menu(host).ok_or("this window can't be changed")?;
    let count = menu.slot_count(host).ok_or("the window closed")?;
    let before: Vec<_> = (0..count).map(|slot| menu.slot(host, slot).flatten()).collect();
    let mut window = Planned { host, menu, slots: before.clone(), fallen: Vec::new() };
    fill(&mut window, request)?;
    let changes = before.into_iter().zip(window.slots).enumerate().map(|(slot, (before, after))| (slot, before, after));
    let changes = changes.filter(|(_, before, after)| match (before, after) {
        (Some(before), Some(after)) => before.count() != after.count() || !before.is_stackable_with(after),
        (None, None) => false,
        _ => true,
    });
    Ok((menu, changes.collect(), window.fallen))
}

/// All of it, or nothing: first everything out, then everything in.
fn apply(host: &mut dyn ServerHost, player: PlayerRef, menu: MenuRef, changes: &[Change], fallen: Vec<ItemStack>) -> Result<(), String> {
    host.transaction(|host, tx| {
        let place = |slot: usize| ItemPlace::MenuSlot { menu, slot };
        for (slot, before, _) in changes {
            if let Some(stack) = before
                && place(*slot).extract(host, tx, &ItemResource::of(stack), stack.count()) != stack.count()
            {
                return Err(format!("slot {slot} keeps what it has"));
            }
        }
        for (slot, _, after) in changes {
            if let Some(stack) = after
                && place(*slot).insert(host, tx, &ItemResource::of(stack), stack.count()) != stack.count()
            {
                return Err(format!("slot {slot} doesn't take what goes there"));
            }
        }
        for stack in fallen {
            if player.drop_stack(host, stack, false).map_err(|why| format!("{why:?}"))?.is_some() {
                return Err("what has no place can't be dropped".into());
            }
        }
        Ok(())
    })
}
