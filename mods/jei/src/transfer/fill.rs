//! What the server does when a recipe is moved into the slots of a window:
//! `BasicRecipeTransferHandlerServer`.
use super::Operation;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Debug;

/// A player's open window, as the server has it.
pub trait Window {
    /// A stack of items, never an empty one.
    type Stack: Clone + Debug;
    /// How many slots it has.
    fn slots(&self) -> usize;
    /// What is in a slot.
    fn get(&self, slot: usize) -> Option<Self::Stack>;
    /// Puts something in a slot, whatever the slot allows.
    fn set(&mut self, slot: usize, stack: Option<Self::Stack>);
    /// `Slot.isFake`: it only shows what would be made.
    fn is_fake(&self, slot: usize) -> bool;
    /// `Slot.mayPickup`.
    fn gives(&self, slot: usize) -> bool;
    /// `Slot.mayPlace`.
    fn takes(&self, slot: usize, stack: &Self::Stack) -> bool;
    /// `Slot.getMaxStackSize`: how many of these fit in the slot.
    fn room(&self, slot: usize, stack: &Self::Stack) -> u32;
    /// `ItemStack.isStackable`.
    fn stackable(&self, stack: &Self::Stack) -> bool;
    /// `Inventory.add`, and what doesn't fit falls to the ground.
    fn give_or_drop(&mut self, stack: Self::Stack);
    /// How many there are.
    fn count(stack: &Self::Stack) -> u32;
    /// The same with another count.
    fn with_count(stack: &Self::Stack, count: u32) -> Self::Stack;
    /// `ItemStack.isSameItemSameComponents`.
    fn same(one: &Self::Stack, other: &Self::Stack) -> bool;
}

/// What a player asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// From which slot how many go to which.
    pub operations: Vec<Operation>,
    /// The slots of the recipe.
    pub crafting: Vec<u32>,
    /// The slots the ingredients may come from.
    pub inventory: Vec<u32>,
    /// As many as fit.
    pub max: bool,
    /// Never more of one ingredient than of another.
    pub complete_sets: bool,
}

struct Required<S> {
    to: usize,
    hint: usize,
    stack: S,
}

type Taken<S> = BTreeMap<usize, S>;

/// Moves the ingredients, or says why not.
pub fn fill<W: Window>(window: &mut W, request: &Request) -> Result<(), String> {
    check_slots(window, request)?;
    let list = |slots: &[u32]| slots.iter().map(|&slot| slot as usize).collect::<Vec<_>>();
    let (crafting, inventory) = (list(&request.crafting), list(&request.inventory));
    for &slot in &crafting {
        if window.get(slot).is_some_and(|stack| !window.gives(slot) || !window.takes(slot, &stack)) {
            return Err(format!("crafting slot {slot} contains an item that cannot be moved"));
        }
    }
    let required = required(window, &request.operations)?;
    let complete = request.complete_sets || !request.max;
    let taken = if request.max { take_all(window, required, &crafting, &inventory, complete) } else { take_set(window, &required, &crafting, &inventory, complete) };
    if taken.is_empty() {
        return Err("unable to remove any items from the inventory".into());
    }
    let mut left = Vec::new();
    for &slot in &crafting {
        if let Some(stack) = window.get(slot).filter(|stack| window.gives(slot) && window.takes(slot, stack)) {
            window.set(slot, None);
            left.push(stack);
        }
    }
    // As many in every slot as fit in the one with the least room.
    let limit = if request.complete_sets { taken.iter().map(|(&slot, stack)| room(window, slot, stack)).min().unwrap_or(u32::MAX) } else { u32::MAX };
    for (slot, stack) in taken {
        left.extend(insert(window, slot, stack, limit));
    }
    for stack in left {
        if let Some(rest) = stow(window, &inventory, stack) {
            window.give_or_drop(rest);
        }
    }
    Ok(())
}

/// `RecipeTransferUtil.validateSlots`.
pub(super) fn check_slots<W: Window>(window: &W, request: &Request) -> Result<(), String> {
    if [&request.crafting, &request.inventory].iter().any(|slots| slots.len() > window.slots()) {
        return Err("more slots than the window has".into());
    }
    let known = |slot: u32| (slot as usize) < window.slots();
    let named = request.operations.iter().flat_map(|op| [op.from, op.to]).chain(request.crafting.iter().copied()).chain(request.inventory.iter().copied());
    let unknown: Vec<_> = named.filter(|&slot| !known(slot)).collect();
    if !unknown.is_empty() {
        return Err(format!("slots that don't exist: {unknown:?}"));
    }
    let crafting: HashSet<_> = request.crafting.iter().copied().collect();
    let inventory: HashSet<_> = request.inventory.iter().copied().collect();
    if let Some(op) = request.operations.iter().find(|op| !crafting.contains(&op.to)) {
        return Err(format!("slot {} is not one of the crafting slots", op.to));
    }
    if let Some(op) = request.operations.iter().find(|op| !crafting.contains(&op.from) && !inventory.contains(&op.from)) {
        return Err(format!("slot {} is not one of the inventory or crafting slots", op.from));
    }
    if let Some(slot) = crafting.intersection(&inventory).next() {
        return Err(format!("slot {slot} is both an inventory and a crafting slot"));
    }
    if let Some(slot) = crafting.union(&inventory).find(|&&slot| window.is_fake(slot as usize)) {
        return Err(format!("slot {slot} only shows what a recipe makes"));
    }
    Ok(())
}

/// `Slot.allowModification`.
fn may_change<W: Window>(window: &W, slot: usize, holds: &W::Stack) -> bool {
    window.gives(slot) && window.takes(slot, holds)
}

fn room<W: Window>(window: &W, slot: usize, stack: &W::Stack) -> u32 {
    if window.takes(slot, stack) { window.room(slot, stack) } else { u32::MAX }
}

fn required<W: Window>(window: &W, operations: &[Operation]) -> Result<Vec<Required<W::Stack>>, String> {
    let mut all: Vec<Required<W::Stack>> = Vec::with_capacity(operations.len());
    for op in operations {
        let (from, to) = (op.from as usize, op.to as usize);
        let Some(holds) = window.get(from) else {
            // In Java an empty slot can fail either of these two; the answer is the same.
            return Err(format!("slot {from} is empty"));
        };
        if !may_change(window, from, &holds) {
            return Err(format!("the player can't take from slot {from}"));
        }
        let stack = W::with_count(&holds, op.count);
        if !window.takes(to, &stack) {
            return Err(format!("crafting slot {to} doesn't accept {stack:?}"));
        }
        if all.iter().find(|other| other.to == to).is_some_and(|other| !W::same(&other.stack, &stack)) {
            return Err(format!("different ingredients for crafting slot {to}"));
        }
        all.push(Required { to, hint: from, stack });
    }
    Ok(all)
}

fn add<W: Window>(all: &mut Taken<W::Stack>, slot: usize, stack: W::Stack) {
    let sum = all.get(&slot).map_or(0, W::count) + W::count(&stack);
    all.insert(slot, W::with_count(&stack, sum));
}

fn take_all<W: Window>(window: &mut W, mut required: Vec<Required<W::Stack>>, crafting: &[usize], inventory: &[usize], complete: bool) -> Taken<W::Stack> {
    let mut all = Taken::new();
    loop {
        // Full slots need nothing more.
        let full: HashSet<usize> = required
            .iter()
            .filter(|want| {
                let set: u32 = required.iter().filter(|other| other.to == want.to).map(|other| W::count(&other.stack)).fold(0, u32::saturating_add);
                all.get(&want.to).is_some_and(|has| W::count(has).saturating_add(set) > room(window, want.to, has))
            })
            .map(|want| want.to)
            .collect();
        required.retain(|want| !full.contains(&want.to));
        if required.is_empty() {
            return all;
        }
        let set = take_set(window, &required, crafting, inventory, complete);
        if set.is_empty() {
            return all;
        }
        for (slot, stack) in set {
            add::<W>(&mut all, slot, stack);
        }
    }
}

/// `removeOneSetOfItemsFromInventory`.
fn take_set<W: Window>(window: &mut W, required: &[Required<W::Stack>], crafting: &[usize], inventory: &[usize], complete: bool) -> Taken<W::Stack> {
    let mut before = Taken::new();
    let mut found = Taken::new();
    for want in required {
        let count = W::count(&want.stack);
        let source = std::iter::once(&want.hint).chain(crafting).chain(inventory).copied().find_map(|slot| {
            let holds = window.get(slot)?;
            (W::same(&want.stack, &holds) && W::count(&holds) >= count && may_change(window, slot, &holds)).then_some((slot, holds))
        });
        match source {
            Some((slot, holds)) => {
                let left = W::count(&holds) - count;
                window.set(slot, (left > 0).then(|| W::with_count(&holds, left)));
                add::<W>(&mut found, want.to, W::with_count(&holds, count));
                before.entry(slot).or_insert(holds);
            }
            None if complete => {
                for (slot, stack) in before {
                    window.set(slot, Some(stack));
                }
                return Taken::new();
            }
            None => {}
        }
    }
    found
}

/// `Slot.safeInsert`; returns what is left.
fn insert<W: Window>(window: &mut W, slot: usize, stack: W::Stack, limit: u32) -> Option<W::Stack> {
    if !window.takes(slot, &stack) {
        return Some(stack);
    }
    let there = window.get(slot);
    let has = there.as_ref().map_or(0, W::count);
    if there.as_ref().is_some_and(|there| !W::same(there, &stack)) {
        return Some(stack);
    }
    let count = W::count(&stack);
    let moves = count.min(limit).min(window.room(slot, &stack).saturating_sub(has));
    if moves == 0 {
        return Some(stack);
    }
    // What was there stays the one that is there.
    let kept = W::with_count(there.as_ref().unwrap_or(&stack), has + moves);
    window.set(slot, Some(kept));
    (count > moves).then(|| W::with_count(&stack, count - moves))
}

/// `stowItem`: with others of its kind first, then in empty slots.
fn stow<W: Window>(window: &mut W, slots: &[usize], stack: W::Stack) -> Option<W::Stack> {
    let mut rest = stack;
    for &slot in slots {
        if window.gives(slot) && window.get(slot).is_some_and(|there| window.stackable(&there)) {
            rest = insert(window, slot, rest, u32::MAX)?;
        }
    }
    for &slot in slots {
        if window.get(slot).is_none() {
            rest = insert(window, slot, rest, u32::MAX)?;
        }
    }
    Some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Slots 0-3 are for the recipe, 4 shows the result, 5-10 are the player's.
    struct Chest {
        slots: Vec<Option<(char, u32)>>,
        most: u32,
        locked: Option<usize>,
        fallen: Vec<(char, u32)>,
    }

    impl Window for Chest {
        type Stack = (char, u32);
        fn slots(&self) -> usize {
            self.slots.len()
        }
        fn get(&self, slot: usize) -> Option<Self::Stack> {
            self.slots[slot]
        }
        fn set(&mut self, slot: usize, stack: Option<Self::Stack>) {
            self.slots[slot] = stack;
        }
        fn is_fake(&self, slot: usize) -> bool {
            slot == 4
        }
        fn gives(&self, slot: usize) -> bool {
            self.locked != Some(slot)
        }
        fn takes(&self, _: usize, _: &Self::Stack) -> bool {
            true
        }
        fn room(&self, slot: usize, stack: &Self::Stack) -> u32 {
            if stack.0 == 'S' { 1 } else if slot < 4 { self.most } else { 64 }
        }
        fn stackable(&self, stack: &Self::Stack) -> bool {
            stack.0 != 'S'
        }
        fn give_or_drop(&mut self, stack: Self::Stack) {
            self.fallen.push(stack);
        }
        fn count(stack: &Self::Stack) -> u32 {
            stack.1
        }
        fn with_count(stack: &Self::Stack, count: u32) -> Self::Stack {
            (stack.0, count)
        }
        fn same(one: &Self::Stack, other: &Self::Stack) -> bool {
            one.0 == other.0
        }
    }

    fn chest(grid: [Option<(char, u32)>; 4], own: [Option<(char, u32)>; 6]) -> Chest {
        Chest { slots: grid.into_iter().chain([None]).chain(own).collect(), most: 64, locked: None, fallen: Vec::new() }
    }
    fn ask(operations: &[(u32, u32, u32)], max: bool, complete_sets: bool) -> Request {
        Request { operations: operations.iter().map(|&(from, to, count)| Operation { from, to, count }).collect(), crafting: (0..4).collect(), inventory: (5..11).collect(), max, complete_sets }
    }
    const NO: Option<(char, u32)> = None;

    #[test]
    fn one_set_goes_in_and_what_was_there_goes_back() {
        let mut it = chest([Some(('x', 3)), NO, NO, NO], [Some(('a', 5)), Some(('b', 2)), Some(('x', 62)), NO, NO, NO]);
        fill(&mut it, &ask(&[(5, 0, 1), (6, 1, 1)], false, true)).unwrap();
        assert_eq!(it.slots, [Some(('a', 1)), Some(('b', 1)), NO, NO, NO, Some(('a', 4)), Some(('b', 1)), Some(('x', 64)), Some(('x', 1)), NO, NO]);
    }

    #[test]
    fn as_many_as_fit_in_whole_sets() {
        let mut it = chest([NO; 4], [Some(('a', 64)), Some(('b', 5)), Some(('b', 4)), NO, NO, NO]);
        fill(&mut it, &ask(&[(5, 0, 1), (6, 1, 1)], true, true)).unwrap();
        assert_eq!(it.slots[..2], [Some(('a', 9)), Some(('b', 9))]);
        assert_eq!(it.slots[5..], [Some(('a', 55)), NO, NO, NO, NO, NO]);
        // One slot has room for only one: so all of them get one.
        let mut it = chest([NO; 4], [Some(('a', 64)), Some(('S', 1)), Some(('S', 1)), NO, NO, NO]);
        fill(&mut it, &ask(&[(5, 0, 1), (6, 1, 1)], true, true)).unwrap();
        assert_eq!(it.slots[..2], [Some(('a', 1)), Some(('S', 1))]);
        assert_eq!(it.slots[5], Some(('a', 63)));
    }

    #[test]
    fn without_whole_sets_every_slot_gets_what_there_is() {
        let mut it = chest([NO; 4], [Some(('a', 64)), Some(('b', 2)), NO, NO, NO, NO]);
        fill(&mut it, &ask(&[(5, 0, 1), (6, 1, 1)], true, false)).unwrap();
        assert_eq!(it.slots[..2], [Some(('a', 64)), Some(('b', 2))]);
    }

    #[test]
    fn a_set_that_isnt_whole_goes_back() {
        // Two slots of the recipe name the same place, that holds only one.
        let mut it = chest([NO; 4], [Some(('a', 1)), NO, NO, NO, NO, NO]);
        assert!(fill(&mut it, &ask(&[(5, 0, 1), (5, 1, 1)], false, true)).is_err());
        assert_eq!(it.slots[5], Some(('a', 1)));
        assert_eq!(it.slots[0], NO);
    }

    #[test]
    fn several_places_into_one_slot() {
        let mut it = chest([NO; 4], [Some(('a', 2)), Some(('a', 3)), NO, NO, NO, NO]);
        fill(&mut it, &ask(&[(5, 0, 2), (6, 0, 2)], false, true)).unwrap();
        assert_eq!(it.slots[0], Some(('a', 4)));
        assert_eq!(it.slots[6], Some(('a', 1)));
    }

    #[test]
    fn what_fits_nowhere_falls() {
        let mut it = chest([Some(('x', 3)), NO, NO, NO], [Some(('a', 2)), Some(('q', 64)), Some(('q', 64)), Some(('q', 64)), Some(('q', 64)), Some(('q', 64))]);
        fill(&mut it, &ask(&[(5, 0, 1)], false, true)).unwrap();
        assert_eq!(it.fallen, [('x', 3)]);
    }

    #[test]
    fn wrong_requests_change_nothing() {
        let own = [Some(('a', 5)), Some(('b', 2)), NO, NO, NO, NO];
        for wrong in [
            ask(&[(99, 0, 1)], false, true),
            ask(&[(5, 6, 1)], false, true),
            ask(&[(4, 0, 1)], false, true),
            ask(&[(7, 0, 1)], false, true),
            ask(&[(5, 0, 1), (6, 0, 1)], false, true),
            Request { crafting: (0..6).collect(), ..ask(&[(5, 0, 1)], false, true) },
            Request { crafting: (0..5).collect(), ..ask(&[(5, 0, 1)], false, true) },
            Request { inventory: vec![5; 12], ..ask(&[(5, 0, 1)], false, true) },
            Request { inventory: vec![5, 400], ..ask(&[(5, 0, 1)], false, true) },
        ] {
            let mut it = chest([NO; 4], own);
            assert!(fill(&mut it, &wrong).is_err(), "{wrong:?}");
            assert_eq!(it.slots[5..], own);
        }
        let mut it = chest([Some(('x', 1)), NO, NO, NO], own);
        it.locked = Some(0);
        assert!(fill(&mut it, &ask(&[(5, 1, 1)], false, true)).is_err());
    }
}
