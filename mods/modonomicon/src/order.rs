//! The order in which Java's maps give back what is in them. The original keeps categories and entries in such maps, and
//! things with the same sort number stand in that order on the screen.

/// `String.hashCode`.
pub fn text_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)))
}

/// `Identifier.hashCode`.
fn hash(id: &str) -> i32 {
    let (space, path) = id.split_once(':').unwrap_or(("minecraft", id));
    text_hash(space).wrapping_mul(31).wrapping_add(text_hash(path))
}

/// `java.util.HashMap` with nothing taken out again.
pub fn hash_map<T>(items: Vec<(String, T)>) -> Vec<(String, T)> {
    hash_map_by(items, hash)
}

/// The same with other names than `Identifier`s.
pub fn hash_map_by<T>(items: Vec<(String, T)>, hash: impl Fn(&str) -> i32) -> Vec<(String, T)> {
    let mut size = 16usize;
    while items.len() > size / 4 * 3 {
        size *= 2;
    }
    let mut buckets: Vec<(usize, (String, T))> = items
        .into_iter()
        .map(|item| {
            let hash = hash(&item.0) as u32;
            ((hash ^ hash >> 16) as usize & (size - 1), item)
        })
        .collect();
    buckets.sort_by_key(|bucket| bucket.0);
    buckets.into_iter().map(|bucket| bucket.1).collect()
}

/// `Object2ObjectOpenHashMap` of fastutil, which grows the same way and is read from its end.
pub fn open_hash_map<T>(items: Vec<(String, T)>) -> Vec<(String, T)> {
    open_hash_map_by(items, |id| hash(id))
}

/// The same after `putAll` of all of them at once, which first makes room.
pub fn open_hash_map_at_once<T>(items: Vec<(String, T)>) -> Vec<(String, T)> {
    let room = (items.len() * 4).div_ceil(3).next_power_of_two().max(OPEN);
    open_hash_map_from(room, items, |id| hash(id))
}

/// The same with other names than `Identifier`s. No name may be there twice.
pub fn open_hash_map_by<K, T>(items: Vec<(K, T)>, hash: impl Fn(&K) -> i32) -> Vec<(K, T)> {
    open_hash_map_from(OPEN, items, hash)
}

/// How many places a new one has.
const OPEN: usize = 32;

fn open_hash_map_from<K, T>(room: usize, items: Vec<(K, T)>, hash: impl Fn(&K) -> i32) -> Vec<(K, T)> {
    fn place<I>(slots: &mut [Option<I>], hash: i32, item: I) {
        let mixed = (hash as u32).wrapping_mul(0x9E37_79B9);
        let mask = slots.len() - 1;
        let mut at = (mixed ^ mixed >> 16) as usize & mask;
        while slots[at].is_some() {
            at = (at + 1) & mask;
        }
        slots[at] = Some(item);
    }
    let empty = |size: usize| std::iter::repeat_with(|| None).take(size).collect::<Vec<_>>();
    let mut slots = empty(room);
    for (count, item) in items.into_iter().enumerate() {
        let code = hash(&item.0);
        place(&mut slots, code, item);
        let most = (slots.len() * 3).div_ceil(4).min(slots.len() - 1);
        if count >= most {
            // `size++ >= maxFill`, and then room for `arraySize(size + 1)`.
            let size = ((count + 2) * 4).div_ceil(3).next_power_of_two().max(2);
            let old = std::mem::replace(&mut slots, empty(size));
            for item in old.into_iter().rev().flatten() {
                let code = hash(&item.0);
                place(&mut slots, code, item);
            }
        }
    }
    slots.into_iter().rev().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_those_of_java() {
        assert_eq!(text_hash("hello"), 99_162_322);
        assert_eq!(hash("minecraft:stone"), text_hash("minecraft").wrapping_mul(31).wrapping_add(text_hash("stone")));
    }

    #[test]
    fn nothing_gets_lost() {
        for many in [0, 1, 12, 13, 24, 25, 26, 200] {
            let items: Vec<_> = (0..many).map(|at| (format!("a:b/{at}"), at)).collect();
            for got in [hash_map(items.clone()), open_hash_map(items.clone()), open_hash_map_at_once(items.clone())] {
                let mut numbers: Vec<_> = got.into_iter().map(|item| item.1).collect();
                numbers.sort_unstable();
                assert_eq!(numbers, (0..many).collect::<Vec<_>>());
            }
        }
    }

    /// Seen in Java, with a pack of books of our own on a server.
    #[test]
    fn many_books_stand_as_in_java() {
        let ids = "demo demo_index demo_leaflet t_features_command t_features_component_icon t_features_custom_icon t_features_empty t_features_entity t_features_image t_features_multiblock t_features_page_splitting t_features_recipe t_features_spotlight t_formatting_advanced t_formatting_always_locked t_formatting_basic t_formatting_link t_scholarship_condition_advancement t_scholarship_first_page_display t_scholarship_hand_authored t_scholarship_notes t_scholarship_placed_pages t_scholarship_sources t_scholarship_stages t_scholarship_trailing_page t_scholarship_two_parents t_z_mobs";
        // The files stand in a map by their own names first.
        let files = hash_map(ids.split(' ').map(|id| (format!("modonomicon:{id}/book"), id)).collect());
        let books = files.into_iter().map(|(_, id)| (format!("modonomicon:{id}"), ())).collect();
        let once = open_hash_map(books);
        let twice: Vec<String> = open_hash_map_at_once(once).into_iter().map(|book| book.0[12..].to_owned()).collect();
        let seen = [(0, "t_features_image"), (1, "t_scholarship_notes"), (4, "t_formatting_link"), (9, "t_features_component_icon"), (10, "t_features_recipe"), (11, "t_formatting_basic"), (12, "t_formatting_advanced"), (13, "demo_index"), (14, "demo_leaflet"), (18, "t_scholarship_placed_pages"), (19, "t_features_custom_icon"), (20, "t_features_command"), (21, "t_scholarship_first_page_display"), (22, "t_features_multiblock")];
        for (at, name) in seen {
            assert_eq!(twice[at], name, "{twice:?}");
        }
    }
}
