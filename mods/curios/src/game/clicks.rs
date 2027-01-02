// Clicks in the inventory while it shows the extra slots, the same on the server and in a player's own game:
// `crate::game::native_hooks::fnr_curios_clicks`. Slots have the numbers they have in `CuriosMenu`: the inventory's own 46,
// then the extra ones.
//
// Two of Horizon's own windows do the work. `own` is the inventory's, with the crafting. `all` is one with every slot but
// the crafting result: first the extra ones, then the grid, the bag, the armour and the off hand. What the original does
// itself, moving with Shift and gathering with a double click, is written out here.
use ::horizon_client::containers::ModMenuType;
use ::horizon_client::items::ItemStack;
use ::horizon_client::menu::{Env, Input, Kind, Menu};
use ::mod_curios::view::{MENU, OWN};
use ::std::collections::HashMap;
use ::std::sync::{LazyLock, Mutex};

type Stack = Option<ItemStack>;

/// Kinds of windows live as long as the game, so each size is made once.
static KINDS: LazyLock<Mutex<HashMap<usize, &'static ModMenuType>>> = LazyLock::new(Default::default);

/// The window with every slot, for so many extra ones.
pub fn all(extra: usize) -> Box<Menu> {
    let mut kinds = KINDS.lock().unwrap_or_else(|broken| broken.into_inner());
    let kind = kinds.entry(extra).or_insert_with(|| {
        Box::leak(Box::new(ModMenuType {
            id: MENU,
            slots: extra + 4,
            data_slots: 0,
            results: Vec::new(),
            inputs: Vec::new(),
            crafting: None,
            links: None,
            player_equipment: true,
        }))
    });
    let mut all = Box::new(Menu::new(Kind::Mod(kind)));
    all.set_registry_id(Some(MENU));
    all
}

/// How many extra slots it was made for.
pub fn extra(all: &Menu) -> usize {
    all.slot_count() - 45
}

/// The number of a slot of the original's window in the one with every slot. None for the crafting result.
fn in_all(extra: usize, slot: usize) -> Option<usize> {
    Some(match slot {
        0 => return None,
        1..=4 => extra + slot - 1,
        5..=8 => extra + 40 + slot - 5,
        9..=45 if slot < 45 => extra + 4 + slot - 9,
        45 => extra + 44,
        _ => slot - OWN,
    })
}

/// The part of a player's own things that each slot of the inventory shows.
fn part(slot: usize) -> Option<usize> {
    Some(match slot {
        5..=8 => 39 - (slot - 5),
        9..=35 => slot,
        36..=44 => slot - 36,
        45 => 40,
        _ => return None,
    })
}

const ARMOUR: [&str; 4] = ["head", "chest", "legs", "feet"];

pub struct Click {
    pub slot: i32,
    pub button: i32,
    pub input: Input,
}

/// Both windows together, and what a click needs to know.
pub struct Both<'a> {
    pub own: &'a mut Menu,
    pub all: &'a mut Menu,
    pub env: &'a Env<'a>,
}

impl Both<'_> {
    fn extra(&self) -> usize {
        extra(self.all)
    }

    fn count(&self) -> usize {
        OWN + self.extra()
    }

    fn get(&self, slot: usize) -> Stack {
        if slot < OWN { self.own.slot(slot).cloned() } else { self.all.slot(slot - OWN).cloned() }
    }

    fn put(&mut self, slot: usize, stack: Stack) {
        if slot < OWN { self.own.set_slot(self.env, slot, stack) } else { self.all.set_slot(self.env, slot - OWN, stack) }
    }

    /// `Slot.setByPlayer`: armour and the off hand are put on.
    fn put_by_player(&mut self, slot: usize, stack: Stack) {
        let name = match slot {
            5..=8 => Some(ARMOUR[slot - 5]),
            45 => Some("offhand"),
            _ => None,
        };
        if let Some(name) = name {
            self.own.equipped.push((name, stack.clone()));
        }
        self.put(slot, stack);
    }

    /// `Slot.getMaxStackSize(stack)`, or nothing when it doesn't go there.
    fn holds(&self, slot: usize, stack: &ItemStack) -> u32 {
        if slot < OWN { self.own.slot_holds(self.env, slot, stack) } else { self.all.slot_holds(self.env, slot - OWN, stack) }
    }

    fn gives(&self, slot: usize) -> bool {
        if slot < OWN { self.own.slot_gives(self.env, slot) } else { self.all.slot_gives(self.env, slot - OWN) }
    }

    /// `ItemStack.getMaxStackSize`: a slot of the bag takes that many.
    fn most(&self, stack: &ItemStack) -> u32 {
        self.own.slot_holds(self.env, 9, stack)
    }

    /// `moveItemStackTo`, forwards. True when something went over.
    fn move_to(&mut self, stack: &mut Stack, to: ::std::ops::Range<usize>) -> bool {
        let mut changed = false;
        if stack.as_ref().is_some_and(|stack| self.most(stack) > 1) {
            for slot in to.clone() {
                let Some(moving) = stack.as_mut() else { break };
                let Some(mut there) = self.get(slot).filter(|there| there.same_item_same_components(moving)) else { continue };
                let most = self.holds(slot, &there);
                let goes = moving.count.min(most.saturating_sub(there.count));
                if goes == 0 {
                    continue;
                }
                there.count += goes;
                moving.count -= goes;
                changed = true;
                self.put(slot, Some(there));
                if stack.as_ref().is_some_and(|stack| stack.count == 0) {
                    *stack = None;
                }
            }
        }
        for slot in to {
            let Some(moving) = stack.as_mut() else { break };
            if self.get(slot).is_some() {
                continue;
            }
            let goes = self.holds(slot, moving).min(moving.count);
            if goes == 0 {
                continue;
            }
            let part = ItemStack { count: goes, ..moving.clone() };
            moving.count -= goes;
            if moving.count == 0 {
                *stack = None;
            }
            self.put_by_player(slot, Some(part));
            return true;
        }
        changed
    }

    /// `Player.getEquipmentSlotForItem`: the armour slot or the off hand slot a stack is for. An empty inventory shows it.
    fn is_worn_in(&self, stack: &ItemStack) -> Option<usize> {
        let mut empty = Menu::new(Kind::Inventory);
        empty.load_slot(9, Some(stack.clone()));
        empty.quick_move_landing(self.env, 9).into_iter().find(|slot| matches!(slot, 5..=8 | 45))
    }

    /// `quickMoveStack` until nothing goes any more. True when the stack has to go on to another page.
    fn quick_move(&mut self, from: usize, has_kinds: bool) -> bool {
        if !self.gives(from) {
            return false;
        }
        while let Some(stack) = self.get(from) {
            let worn_in = self.is_worn_in(&stack);
            let armour = worn_in.filter(|slot| *slot < 9 && self.get(*slot).is_none());
            let mut rest = Some(stack.clone());
            let mut other_page = false;
            let moved = if let Some(slot) = armour {
                self.move_to(&mut rest, slot..slot + 1)
            } else if from < OWN && has_kinds {
                let moved = self.move_to(&mut rest, OWN..self.count());
                other_page = !moved;
                moved
            } else if worn_in == Some(45) && self.get(45).is_none() {
                self.move_to(&mut rest, 45..46)
            } else if from < 36 {
                self.move_to(&mut rest, 36..45)
            } else if from < 45 {
                self.move_to(&mut rest, 9..36)
            } else {
                self.move_to(&mut rest, 9..45)
            };
            if !moved {
                return other_page;
            }
            let same = rest.as_ref().is_some_and(|rest| rest.item == stack.item);
            self.put(from, rest);
            if !same {
                return false;
            }
        }
        false
    }

    /// `ContainerInput.PICKUP_ALL`. The crafting result counts here: only the game's own inventory leaves it out.
    fn gather(&mut self, slot: usize, button: i32) {
        let Some(held) = self.own.carried.clone() else { return };
        if self.get(slot).is_some() && self.gives(slot) {
            return;
        }
        let most = self.most(&held);
        let slots: Vec<usize> = if button == 0 { (0..self.count()).collect() } else { (0..self.count()).rev().collect() };
        for full in [false, true] {
            for &slot in &slots {
                let count = self.own.carried.as_ref().map_or(0, |held| held.count);
                if count >= most {
                    return;
                }
                let Some(there) = self.get(slot) else { continue };
                if !there.same_item_same_components(&held)
                    || there.count > most
                    || !self.gives(slot)
                    || (!full && there.count == most)
                {
                    continue;
                }
                if slot == 0 {
                    // Taken whole or not at all, and the grid pays for it.
                    let _ = self.own.click(self.env, 0, 0, Input::Pickup);
                    continue;
                }
                let goes = there.count.min(most - count);
                let left = (there.count > goes).then(|| ItemStack { count: there.count - goes, ..there.clone() });
                if left.is_none() { self.put_by_player(slot, None) } else { self.put(slot, left) }
                if let Some(held) = self.own.carried.as_mut() {
                    held.count += goes;
                }
            }
        }
    }

    /// Everything but the extra slots goes from one window into the other.
    fn hand_over(&mut self) {
        let extra = self.extra();
        for part in 0..41 {
            if self.all.player_item(part) != self.own.player_item(part) {
                self.all.set_player_item(part, self.own.player_item(part).cloned());
            }
        }
        for cell in 0..4 {
            self.all.load_slot(extra + cell, self.own.slot(1 + cell).cloned());
        }
        self.all.carried = self.own.carried.clone();
        self.all.creative = self.own.creative;
        self.all.selected = self.own.selected;
        self.all.throws_left = self.own.throws_left;
    }

    fn take_back(&mut self) {
        let extra = self.extra();
        for part in 0..41 {
            if self.all.player_item(part) != self.own.player_item(part) {
                self.own.set_player_item(part, self.all.player_item(part).cloned());
            }
        }
        for cell in 0..4 {
            let after = self.all.slot(extra + cell).cloned();
            if self.own.slot(1 + cell) != after.as_ref() {
                self.own.set_slot(self.env, 1 + cell, after);
            }
        }
        self.own.carried = self.all.carried.clone();
        self.own.throws_left = self.all.throws_left;
        let (dropped, equipped) = (::std::mem::take(&mut self.all.dropped), ::std::mem::take(&mut self.all.equipped));
        self.own.dropped.extend(dropped);
        self.own.equipped.extend(equipped);
        let sounds = ::std::mem::take(&mut self.all.player_sounds);
        self.own.player_sounds.extend(sounds);
        self.all.drops.clear();
    }

    /// One click: `AbstractContainerMenu.clicked`. `has_kinds` says whether what is in the clicked slot fits a kind of extra
    /// slot. The answer is true when it has to go on to another page. None when Horizon refuses the click.
    pub fn click(&mut self, click: &Click, has_kinds: bool) -> Option<bool> {
        let slot = usize::try_from(click.slot).ok();
        if slot.is_some_and(|slot| slot >= self.count()) {
            return None;
        }
        // Another click ends a drag, and does nothing else.
        if self.all.quick_crafting() && click.input != Input::QuickCraft {
            self.all.reset_quick_craft();
            return Some(false);
        }
        match (click.input, slot) {
            (Input::QuickMove, Some(from @ 9..)) => return Some(self.quick_move(from, has_kinds)),
            (Input::PickupAll, Some(slot)) => self.gather(slot, click.button),
            (Input::QuickCraft, slot) => {
                let slot = match slot {
                    // `mayPlace` of the result says no, so a drag never takes it.
                    Some(0) => return Some(false),
                    Some(slot) => in_all(self.extra(), slot)? as i32,
                    None => click.slot,
                };
                self.through_all(slot, click)?;
            }
            (_, Some(slot @ OWN..)) => self.through_all((slot - OWN) as i32, click)?,
            _ => self.own.click(self.env, click.slot, click.button, click.input).ok()?,
        }
        Some(false)
    }

    fn through_all(&mut self, slot: i32, click: &Click) -> Option<()> {
        self.hand_over();
        let done = self.all.click(self.env, slot, click.button, click.input);
        self.take_back();
        done.ok()
    }

    /// Whether a drag takes this slot too.
    pub fn accepts(&mut self, slot: usize, kind: i32, dragged: usize) -> bool {
        self.hand_over();
        in_all(self.extra(), slot).is_some_and(|slot| self.all.quick_craft_accepts(self.env, slot, kind, dragged))
    }

    /// What a drag shows in each slot, and what's left in the hand.
    #[allow(clippy::type_complexity)]
    pub fn preview(&mut self, kind: i32, slots: &[usize]) -> Option<(Vec<Option<(u32, bool)>>, u32)> {
        self.hand_over();
        let slots: Option<Vec<usize>> = slots.iter().map(|slot| in_all(self.extra(), *slot)).collect();
        self.all.quick_craft_preview(self.env, kind, &slots?)
    }

    /// Shift and a double click move every slot of the same part of the window that has the same item. Whether this is one.
    pub fn is_same(&self, slot: usize, clicked: usize, moved: &ItemStack) -> bool {
        let of = |slot: usize| match slot {
            0 => 0,
            1..=4 => 1,
            slot if part(slot).is_some() => 2,
            _ => 3,
        };
        let most = self.most(moved);
        of(slot) == of(clicked)
            && self.get(slot).is_some_and(|there| there.same_item_same_components(moved) && there.count <= most)
            && self.gives(slot)
    }

    /// Everything as it is now, by the original's numbers.
    pub fn stacks(&self) -> Vec<Stack> {
        (0..self.count()).map(|slot| self.get(slot)).collect()
    }
}

/// `CurioSlot.set` makes the sound of putting on. Which extra slots did so: `before` and `after` are those alone.
pub fn put_on(input: Input, before: &[Stack], after: &[Stack]) -> Vec<usize> {
    let is_new = |before: &Stack, after: &Stack| match (before, after) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(before), Some(after)) => match input {
            Input::Swap | Input::QuickCraft => before != after,
            _ => !before.same_item_same_components(after),
        },
    };
    before.iter().zip(after).enumerate().filter(|(_, (before, after))| is_new(before, after)).map(|(index, _)| index).collect()
}
