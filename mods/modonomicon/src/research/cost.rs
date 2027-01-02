//! What a player pays, `ResearchCost`.
use crate::i18n;
use crate::items::Matcher;
use crate::json::{self, Result, Value, need, object, or};
use crate::model::Known;
use mod_api::{ItemStack, Text};
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
pub enum Cost {
    Item { item: Matcher, count: i32 },
    Durability { item: Matcher, amount: i32 },
    Levels(i32),
}

pub(super) fn ranged(value: i32, low: i32, high: i32) -> Result<i32> {
    match (low..=high).contains(&value) {
        true => Ok(value),
        false => Err(format!("Value {value} outside of range [{low}:{high}]")),
    }
}

impl Cost {
    pub fn read(value: &Value, known: &dyn Known) -> Result<Cost> {
        let json = object(value);
        let item = || Matcher::read(json.get("item").ok_or("No key item")?, known);
        let kind = json::id(json, "type")?;
        match kind.strip_prefix("modonomicon:").unwrap_or(&kind) {
            "item" => Ok(Cost::Item { item: item()?, count: ranged(or(json, "count", 1)?, 1, 6400)? }),
            "durability" => {
                Ok(Cost::Durability { item: item()?, amount: ranged(need(json, "amount")?, 1, i32::MAX)? })
            }
            "levels" => Ok(Cost::Levels(ranged(need(json, "amount")?, 1, i32::MAX)?)),
            _ => Err(format!("Unknown research cost type {kind}")),
        }
    }

    pub fn list(value: Option<&Value>, known: &dyn Known) -> Result<Vec<Cost>> {
        match value {
            None => Ok(Vec::new()),
            Some(Value::Array(all)) => all.iter().map(|cost| Cost::read(cost, known)).collect(),
            Some(other) => Err(format!("Not a list: {other}")),
        }
    }

    /// `heldCount`.
    pub fn held(&self, purse: &Purse) -> i32 {
        let slots = purse.slots.iter().flatten();
        match self {
            Cost::Item { item, .. } => {
                slots.filter(|stack| (purse.fits)(item, stack)).map(|stack| stack.count() as i32).sum()
            }
            Cost::Durability { item, .. } => slots.filter(|stack| purse.usable(item, stack)).count() as i32,
            Cost::Levels(_) => purse.levels,
        }
    }

    /// `describe`.
    pub fn describe(&self, hover_name: &dyn Fn(&ItemStack) -> Text) -> Text {
        let number = |number: &i32| Text::literal(number.to_string());
        match self {
            Cost::Item { item, count } => {
                Text::translate(i18n::SCHOLARSHIP_COST_ITEM, vec![number(count), item.name(hover_name)])
            }
            Cost::Durability { item, amount } => {
                Text::translate(i18n::SCHOLARSHIP_COST_DURABILITY, vec![number(amount), item.name(hover_name)])
            }
            Cost::Levels(amount) => Text::translate(i18n::SCHOLARSHIP_COST_LEVELS, vec![number(amount)]),
        }
    }
}

/// What a player has to pay with.
pub struct Purse<'a> {
    /// The inventory, armour and off hand too.
    pub slots: Vec<Option<ItemStack>>,
    pub selected: usize,
    pub levels: i32,
    /// Creative: nothing has to be paid.
    pub free: bool,
    pub fits: &'a dyn Fn(&Matcher, &ItemStack) -> bool,
    /// Whether it can wear out and hasn't broken yet.
    pub damageable: &'a dyn Fn(&ItemStack) -> bool,
}

/// Where the main part of the inventory ends, and where the armour and the off hand are.
const MAIN: usize = 36;
const OFF_HAND: usize = 40;

impl Purse<'_> {
    fn usable(&self, item: &Matcher, stack: &ItemStack) -> bool {
        (self.fits)(item, stack) && (self.damageable)(stack)
    }
}

/// One thing to take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Taken {
    Items { slot: usize, count: i32 },
    Wear { slot: usize, amount: i32 },
    Levels(i32),
}

/// `ResearchCost.planEntries`: what to take, or the costs that can't be paid.
pub fn plan<'a>(costs: &'a [Cost], purse: &Purse) -> std::result::Result<Vec<Taken>, Vec<&'a Cost>> {
    if purse.free {
        return Ok(Vec::new());
    }
    let mut left: Vec<i32> = purse.slots.iter().map(|slot| slot.as_ref().map_or(0, |stack| stack.count() as i32)).collect();
    let mut levels = purse.levels;
    let (mut taken, mut missing) = (Vec::new(), Vec::new());
    // Tools first: they take a whole slot.
    for cost in costs {
        let Cost::Durability { item, amount } = cost else { continue };
        let others = (0..MAIN).filter(|slot| *slot != purse.selected);
        let slots = [purse.selected, OFF_HAND].into_iter().chain(others).chain(MAIN..MAIN + 4);
        let fits = |slot: &usize| {
            left.get(*slot).is_some_and(|left| *left > 0)
                && purse.slots[*slot].as_ref().is_some_and(|stack| purse.usable(item, stack))
        };
        match { slots }.find(fits) {
            Some(slot) => {
                left[slot] = 0;
                taken.push(Taken::Wear { slot, amount: *amount });
            }
            None => missing.push(cost),
        }
    }
    let items: Vec<(&Cost, &Matcher, i32)> = costs
        .iter()
        .filter_map(|cost| match cost {
            Cost::Item { item, count } => Some((cost, item, *count)),
            _ => None,
        })
        .collect();
    let mut planned = false;
    for cost in costs {
        match cost {
            Cost::Levels(amount) if levels < *amount => missing.push(cost),
            Cost::Levels(amount) => {
                levels -= amount;
                taken.push(Taken::Levels(*amount));
            }
            // All of them together, at the place of the first.
            Cost::Item { .. } if !std::mem::replace(&mut planned, true) => {
                let mut shares = Shares::new(&items, &left, purse);
                for (at, (cost, _, count)) in items.iter().enumerate() {
                    if (0..*count).any(|_| !shares.add(at)) {
                        shares.release(at);
                        missing.push(cost);
                    }
                }
                for from in &shares.taken {
                    let slots = from.iter().enumerate().filter(|part| *part.1 > 0);
                    taken.extend(slots.map(|(slot, count)| Taken::Items { slot, count: *count }));
                }
            }
            _ => {}
        }
    }
    if missing.is_empty() { Ok(taken) } else { Err(missing) }
}

/// `ItemCostEntry.Assignment`: one thing may fit more than one cost, so what is given to one can move to another slot.
struct Shares {
    matches: Vec<Vec<bool>>,
    taken: Vec<Vec<i32>>,
    left: Vec<i32>,
}

impl Shares {
    fn new(items: &[(&Cost, &Matcher, i32)], left: &[i32], purse: &Purse) -> Shares {
        let fits = |item: &Matcher| {
            let slots = purse.slots.iter().zip(left);
            slots
                .map(|(slot, left)| *left > 0 && slot.as_ref().is_some_and(|stack| (purse.fits)(item, stack)))
                .collect()
        };
        Shares {
            matches: items.iter().map(|item| fits(item.1)).collect(),
            taken: vec![vec![0; left.len()]; items.len()],
            left: left.to_vec(),
        }
    }

    /// Gives one more thing to this cost.
    fn add(&mut self, cost: usize) -> bool {
        let slots = self.left.len();
        let mut reached: Vec<Option<usize>> = vec![None; slots];
        let mut out_of = vec![0; self.matches.len()];
        let mut seen = vec![false; self.matches.len()];
        seen[cost] = true;
        let mut queue = VecDeque::new();
        for slot in (0..slots).filter(|slot| self.matches[cost][*slot]) {
            reached[slot] = Some(cost);
            queue.push_back(slot);
        }
        while let Some(slot) = queue.pop_front() {
            if self.left[slot] > 0 {
                self.left[slot] -= 1;
                let mut enter = reached[slot].unwrap_or(cost);
                self.taken[enter][slot] += 1;
                while enter != cost {
                    let from = out_of[enter];
                    self.taken[enter][from] -= 1;
                    enter = reached[from].unwrap_or(cost);
                    self.taken[enter][from] += 1;
                }
                return true;
            }
            for other in 0..self.matches.len() {
                if seen[other] || self.taken[other][slot] == 0 {
                    continue;
                }
                seen[other] = true;
                out_of[other] = slot;
                for next in 0..slots {
                    if reached[next].is_none() && self.matches[other][next] {
                        reached[next] = Some(other);
                        queue.push_back(next);
                    }
                }
            }
        }
        false
    }

    fn release(&mut self, cost: usize) {
        for (left, taken) in self.left.iter_mut().zip(&mut self.taken[cost]) {
            *left += std::mem::take(taken);
        }
    }
}
