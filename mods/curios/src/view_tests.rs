use super::*;
use crate::inventory::Handler;
use crate::slots::SlotType;

fn worn(kinds: &[(&str, i32, bool)]) -> Worn {
    let handler = |(id, size, cosmetic): &(&str, i32, bool)| {
        Handler::new(&SlotType { id: (*id).into(), size: *size, cosmetic: *cosmetic, native_gui: true, ..SlotType::default() })
    };
    Worn { handlers: kinds.iter().map(handler).collect(), ..Worn::default() }
}

fn limits(least_columns: i32, most_on_a_page: i32) -> Limits {
    Limits { least_columns, most_on_a_page }
}

fn at(layout: &Layout) -> Vec<[i32; 2]> {
    layout.places.iter().map(|place| [place.x, place.y]).collect()
}

/// Up to eight under each other, against the left side of the inventory.
#[test]
fn one_column() {
    let layout = layout(&worn(&[("ring", 2, false), ("belt", 1, false)]), limits(1, 48), 0, false);
    assert_eq!(at(&layout), [[-25, 8], [-25, 26], [-25, 44]]);
    assert_eq!((layout.grid, layout.width, layout.pages, layout.has_cosmetics), (vec![3], 32, 1, false));
}

/// A ninth slot makes a second column, and they fill from left to right.
#[test]
fn two_columns() {
    let layout = layout(&worn(&[("ring", 9, false)]), limits(1, 48), 0, false);
    assert_eq!(at(&layout)[..3], [[-43, 8], [-25, 8], [-43, 26]]);
    assert_eq!((layout.grid, layout.width), (vec![5, 4], 50));
}

#[test]
fn the_least_columns_only_count_when_there_are_slots_for_them() {
    let ring = worn(&[("ring", 2, false)]);
    assert_eq!(layout(&ring, limits(4, 48), 0, false).grid, [1, 1]);
}

#[test]
fn pages() {
    let all = worn(&[("ring", 3, false), ("belt", 2, false)]);
    let first = layout(&all, limits(1, 2), 0, false);
    assert_eq!((first.pages, at(&first)), (3, vec![[-25, 16], [-25, 34]]));
    assert_eq!(first.others.iter().map(|(page, place)| (*page, &*place.id, place.index)).collect::<Vec<_>>(), [(1, "ring", 2), (1, "belt", 0), (2, "belt", 1)]);
    let last = layout(&all, limits(1, 2), 2, false);
    assert_eq!(last.places.iter().map(|place| (&*place.id, place.index)).collect::<Vec<_>>(), [("belt", 1)]);
}

/// Only kinds that have cosmetic slots change when those are looked at.
#[test]
fn cosmetics() {
    let all = worn(&[("ring", 1, true), ("belt", 1, false)]);
    let cosmetic = |on| layout(&all, limits(1, 48), 0, on).places.iter().map(|place| place.cosmetic).collect::<Vec<_>>();
    assert_eq!((cosmetic(false), cosmetic(true)), (vec![false, false], vec![true, false]));
    assert!(layout(&all, limits(1, 48), 0, false).has_cosmetics);
}

/// Slots went away while somebody looked at the last page.
#[test]
fn a_page_that_is_gone_is_empty() {
    let layout = layout(&worn(&[("ring", 1, false)]), limits(1, 2), 1, false);
    assert!(layout.places.is_empty() && layout.grid.is_empty());
    assert_eq!(layout.others.len(), 1);
}

#[test]
fn what_a_player_wants_is_done_once() {
    wants(1, Wants::Open(None));
    wants(2, Wants::Close(None));
    assert_eq!(wanted_by(1), [Wants::Open(None)]);
    assert!(wanted_by(1).is_empty());
    assert_eq!(wanted_by(2), [Wants::Close(None)]);
}
