use super::*;
use mod_api::{AttributeOperation, Identifier};

use crate::slots::Kinds;

/// `ring` with two slots, and `curio`.
fn slots() -> Slots {
    let file = |id: &str, text: &str| (Identifier::parse(id).unwrap(), mod_api::serde_json::from_str(text).unwrap());
    let files = [file("a:slots/ring", r#"{"size": 2}"#), file("a:slots/curio", r#"{"add_cosmetic": true}"#)];
    Slots::read(&files, &[], &Kinds { all: &[], in_tag: &|_, _| false }).0
}

fn words(text: &str) -> Tag {
    Tag::String(text.into())
}

fn compound(entries: &[(&str, Tag)]) -> Tag {
    Tag::Compound(entries.iter().map(|(name, tag)| ((*name).into(), tag.clone())).collect())
}

fn bonus(gives: &str, slot: Option<Tag>) -> Tag {
    let mut entries = vec![
        ("type", words(gives)),
        ("id", words("a:b")),
        ("amount", Tag::Int(2)),
        ("operation", words("add_value")),
    ];
    entries.extend(slot.map(|slot| ("slot", slot)));
    compound(&entries)
}

fn read(tag: &Tag) -> Option<Bonuses> {
    Bonuses::read(tag, &slots(), &|name| name == "minecraft:armor")
}

#[test]
fn a_bonus_is_for_the_wearer_or_for_their_slots() {
    let gives = |name: &str| read(&Tag::List(vec![bonus(name, None)])).unwrap().list[0].gives.clone();
    assert_eq!(gives("armor"), Gives::Attribute(Identifier::parse("minecraft:armor").unwrap()));
    assert_eq!(gives("curios:ring"), Gives::Slots("ring".into()));
    assert_eq!(gives("curios:nothing"), Gives::Slots("curio".into()));
    assert_eq!(gives("other:thing"), Gives::Slots("curio".into()));
}

#[test]
fn a_bonus_counts_in_its_slots_and_gets_their_name() {
    let names = |slot: Option<Tag>, id: &str| {
        let bonuses = read(&Tag::List(vec![bonus("armor", slot)])).unwrap();
        let slot = Slot { index: 1, ..Slot::kind(id) };
        bonuses.in_slot(slot, &slots()).iter().map(|(_, modifier)| modifier.id.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(names(None, "ring"), ["a:b/ring/1"]);
    assert_eq!(names(None, "gone"), [""; 0]);
    assert_eq!(names(Some(words("ring")), "curio"), [""; 0]);
    // Two names: either of them, where the original wants both at once (PORT.md, B66).
    let two = Some(Tag::List(vec![words("ring"), words("curio")]));
    assert_eq!((names(two.clone(), "ring").len(), names(two, "curio").len()), (1, 1));
    assert_eq!(names(Some(words("other")), "ring"), [""; 0]);
    let size = compound(&[("size", compound(&[("min", Tag::Int(2))]))]);
    assert_eq!((names(Some(size.clone()), "ring").len(), names(Some(size), "curio").len()), (1, 0));
    let cosmetic = compound(&[("add_cosmetic", Tag::Byte(1))]);
    assert_eq!((names(Some(cosmetic.clone()), "ring").len(), names(Some(cosmetic), "curio").len()), (0, 1));
}

#[test]
fn one_wrong_bonus_and_none_count() {
    let shown = compound(&[("modifiers", Tag::List(vec![bonus("armor", None)])), ("show_in_tooltip", Tag::Byte(0))]);
    let bonuses = read(&shown).unwrap();
    assert!(!bonuses.in_tooltip && bonuses.list[0].modifier.operation == AttributeOperation::AddValue);
    assert_eq!(read(&Tag::List(vec![bonus("armor", None), Tag::Int(1)])), None);
    assert_eq!(read(&Tag::List(vec![bonus("armor", Some(Tag::Int(1)))])), None);
}
