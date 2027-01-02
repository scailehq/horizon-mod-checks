//! What comes back to a player out of a slot: `ItemHandlerHelper.giveItemToPlayer` of NeoForge. `/give` does it in another way: it
//! starts with the slot in the hand, uses the off hand too, and throws the rest forward.
use mod_api::{ItemStack, PlayerRef, RandomSource, ServerHost, SoundSource};

use crate::events::most_on_a_stack;

/// The slots of the bag, hotbar first. Not the armour and not the off hand.
const BAG: usize = 36;

/// How many go in which slot, first beside the same, then in empty slots. `there` says of each slot how many of the same are in it, or
/// None for something else.
fn places(mut count: u32, most: u32, there: &[Option<u32>; BAG]) -> Vec<(usize, u32)> {
    let mut places = Vec::new();
    for filled in [true, false] {
        for (slot, known) in there.iter().enumerate() {
            let Some(known) = known.filter(|known| (*known > 0) == filled) else { continue };
            let more = most.saturating_sub(known).min(count);
            if more > 0 {
                places.push((slot, more));
                count -= more;
            }
        }
    }
    places
}

/// Puts it in the bag. What doesn't fit falls at their feet, for anyone. The stack comes back when neither could be done.
pub fn give(host: &mut dyn ServerHost, player: PlayerRef, stack: ItemStack) -> Result<(), ItemStack> {
    let entity = player.entity();
    let (Some(level), Some([x, y, z]), Some(bag)) = (entity.level(host), entity.position(host), player.inventory_slots(host)) else { return Err(stack) };
    let mut there = [Some(0); BAG];
    for (slot, other) in &bag {
        if let Some(place) = there.get_mut(*slot as usize) {
            *place = other.is_stackable_with(&stack).then_some(other.count());
        }
    }
    let mut left = stack.count();
    for (slot, more) in places(left, most_on_a_stack(host, &stack), &there) {
        let count = there[slot].unwrap_or(0) + more;
        let mut there = stack.clone();
        if there.set_count(count).is_ok() && player.set_inventory_slot(host, slot as u32, Some(there)).is_ok() {
            left -= more;
        }
    }
    if left < stack.count() {
        let pitch = level.with_random(host, |random| ((random.next_float() - random.next_float()) * 0.7 + 1.0) * 2.0).unwrap_or(2.0);
        level.play_sound(host, "minecraft:entity.item.pickup", [x, y + 0.5, z], SoundSource::Players, 0.2, pitch);
    }
    if left == 0 {
        return Ok(());
    }
    let mut rest = stack;
    // Fewer than there were always fits.
    let _ = rest.set_count(left);
    match level.spawn_item_with_motion(host, x, y + 0.5, z, rest.clone(), [0.0, 0.2, 0.0], 40) {
        Ok(_) => Ok(()),
        Err(_) => Err(rest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beside_the_same_first_and_then_in_empty_slots() {
        let mut there = [None; BAG];
        there[3] = Some(0);
        there[5] = Some(60);
        there[7] = Some(64);
        there[9] = Some(0);
        assert_eq!(places(10, 64, &there), [(5, 4), (3, 6)]);
        assert_eq!(places(3, 1, &[Some(0); BAG]), [(0, 1), (1, 1), (2, 1)]);
        assert_eq!(places(200, 64, &there), [(5, 4), (3, 64), (9, 64)]);
        assert_eq!(places(5, 64, &[None; BAG]), []);
    }
}
