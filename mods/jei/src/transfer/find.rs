//! Which of the player's items go into which slot: `RecipeTransferUtil.getRecipeTransferOperations`.
use super::Operation;
use crate::api::Uid;
use std::collections::HashMap;

/// Something the player has.
pub(crate) struct Stock {
    pub slot: u32,
    pub uid: Uid,
    pub count: u32,
}

/// What one slot of a recipe accepts, and how many of each. None: an empty slot.
pub(crate) type Wanted = Option<HashMap<Uid, u32>>;

/// Items that are the same, in the order in which they are used.
struct Group {
    count: u32,
    total: u32,
    /// Numbers in the stock.
    from: Vec<usize>,
}

struct Slot {
    index: usize,
    groups: Vec<Group>,
}

struct Assigned {
    index: usize,
    from: usize,
    count: u32,
}

struct Search<'a> {
    slots: &'a [Slot],
    left: Vec<u32>,
    tried: Vec<bool>,
    filled: Vec<bool>,
    now: Vec<Assigned>,
    best: Vec<(usize, usize, u32)>,
    best_filled: Vec<bool>,
}

impl Search<'_> {
    fn number(filled: &[bool]) -> usize {
        filled.iter().filter(|&&it| it).count()
    }
    fn run(&mut self) -> bool {
        let filled = Self::number(&self.filled);
        if filled > Self::number(&self.best_filled) {
            self.best = self.now.iter().map(|it| (it.index, it.from, it.count)).collect();
            self.best_filled.clone_from(&self.filled);
        }
        // The slot with the fewest choices left goes first.
        let choices = |slot: &Slot| slot.groups.iter().filter(|group| group.from.iter().map(|&from| self.left[from]).sum::<u32>() >= group.count).count();
        let Some(at) = (0..self.slots.len()).filter(|&at| !self.tried[at]).min_by_key(|&at| choices(&self.slots[at])) else {
            return filled == self.slots.len();
        };
        self.tried[at] = true;
        let mut any = false;
        for group in &self.slots[at].groups {
            let before = self.now.len();
            if !self.take(self.slots[at].index, group) {
                continue;
            }
            any = true;
            self.filled[at] = true;
            if self.run() {
                return true;
            }
            self.filled[at] = false;
            self.give_back(before);
        }
        if !any && self.run() {
            return true;
        }
        self.tried[at] = false;
        false
    }
    fn take(&mut self, index: usize, group: &Group) -> bool {
        let before = self.now.len();
        let mut open = group.count;
        for &from in &group.from {
            let count = self.left[from].min(open);
            if count > 0 {
                self.left[from] -= count;
                self.now.push(Assigned { index, from, count });
                open -= count;
            }
            if open == 0 {
                return true;
            }
        }
        self.give_back(before);
        false
    }
    fn give_back(&mut self, before: usize) {
        for it in self.now.drain(before..) {
            self.left[it.from] += it.count;
        }
    }
}

/// What has to move for these slots. Else the numbers of the wanted slots for which something is
/// missing.
pub(crate) fn operations(stock: &[Stock], wanted: &[Wanted], crafting: &[u32]) -> Result<Vec<Operation>, Vec<usize>> {
    let (mut slots, mut missing) = (Vec::new(), Vec::new());
    for (index, wants) in wanted.iter().enumerate() {
        let Some(wants) = wants else { continue };
        let groups = groups(stock, wants);
        if groups.is_empty() {
            missing.push(index);
        } else {
            slots.push(Slot { index, groups });
        }
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    let none = vec![false; slots.len()];
    let mut search = Search { slots: &slots, left: stock.iter().map(|it| it.count).collect(), tried: none.clone(), filled: none.clone(), now: Vec::new(), best: Vec::new(), best_filled: none };
    search.run();
    let Search { mut best, best_filled, .. } = search;
    let missing: Vec<_> = slots.iter().zip(&best_filled).filter(|(_, filled)| !**filled).map(|(slot, _)| slot.index).collect();
    if !missing.is_empty() {
        return Err(missing);
    }
    best.sort_by_key(|&(index, ..)| index);
    Ok(best.into_iter().map(|(index, from, count)| Operation { from: stock[from].slot, to: crafting[index], count }).collect())
}

/// `getCandidateGroups`: what the player has most of comes first, and of that the smallest stacks.
fn groups(stock: &[Stock], wants: &HashMap<Uid, u32>) -> Vec<Group> {
    let mut by_uid: HashMap<&Uid, Vec<usize>> = HashMap::new();
    for (at, it) in stock.iter().enumerate() {
        if wants.contains_key(&it.uid) {
            by_uid.entry(&it.uid).or_default().push(at);
        }
    }
    let mut groups: Vec<_> = by_uid
        .into_iter()
        .filter_map(|(uid, mut from)| {
            from.sort_by_key(|&at| (stock[at].count, stock[at].slot));
            let total = from.iter().map(|&at| stock[at].count).sum();
            let count = wants[uid];
            (total >= count).then_some(Group { count, total, from })
        })
        .collect();
    groups.sort_by_key(|group| (std::cmp::Reverse(group.total), group.from.iter().map(|&at| stock[at].slot).min()));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uid(name: &str) -> Uid {
        Uid::Other(name.into())
    }
    fn stock(all: &[(u32, &str, u32)]) -> Vec<Stock> {
        all.iter().map(|&(slot, name, count)| Stock { slot, uid: uid(name), count }).collect()
    }
    fn wants(all: &[(&str, u32)]) -> Wanted {
        Some(all.iter().map(|&(name, count)| (uid(name), count)).collect())
    }
    fn moved(all: &[Operation]) -> Vec<(u32, u32, u32)> {
        all.iter().map(|op| (op.from, op.to, op.count)).collect()
    }

    #[test]
    fn the_most_common_goes_first_and_from_the_smallest_stack() {
        let has = stock(&[(10, "oak", 3), (11, "birch", 20), (12, "birch", 2), (13, "birch", 2)]);
        let found = operations(&has, &[wants(&[("oak", 1), ("birch", 1)]), None, wants(&[("birch", 1)])], &[1, 2, 3]).unwrap();
        assert_eq!(moved(&found), [(12, 1, 1), (12, 3, 1)]);
    }

    #[test]
    fn a_slot_with_one_choice_gets_it() {
        // Both want birch, but only the second can't do without.
        let has = stock(&[(10, "birch", 1), (11, "oak", 1)]);
        let found = operations(&has, &[wants(&[("oak", 1), ("birch", 1)]), wants(&[("birch", 1)])], &[1, 2]).unwrap();
        assert_eq!(moved(&found), [(11, 1, 1), (10, 2, 1)]);
    }

    #[test]
    fn counts_come_from_several_stacks() {
        let has = stock(&[(10, "a", 3), (11, "a", 2)]);
        assert_eq!(moved(&operations(&has, &[wants(&[("a", 4)])], &[1]).unwrap()), [(11, 1, 2), (10, 1, 2)]);
        assert_eq!(operations(&has, &[wants(&[("a", 6)])], &[1]).unwrap_err(), [0]);
    }

    #[test]
    fn only_what_is_missing_is_named() {
        let has = stock(&[(10, "a", 2)]);
        let a = || wants(&[("a", 1)]);
        assert_eq!(operations(&has, &[a(), a(), a()], &[1, 2, 3]).unwrap_err(), [2]);
        assert_eq!(operations(&has, &[a(), wants(&[("b", 1)]), a()], &[1, 2, 3]).unwrap_err(), [1]);
        assert!(operations(&has, &[None], &[1]).unwrap().is_empty());
    }
}
