use super::*;
use mod_api::{decode_payload, encode_payload};

fn there_and_back<T: PayloadCodec>(value: &T) -> T {
    decode_payload(&encode_payload(value, 1 << 20).unwrap()).unwrap()
}

#[test]
fn saved_data_arrives_as_it_was() {
    let mut inner = Compound::new();
    inner.insert("bytes".into(), Tag::ByteArray(vec![1, 255]));
    inner.insert("numbers".into(), Tag::List(vec![Tag::Int(-3), Tag::Double(0.1f64.to_bits()), Tag::Float(f32::NAN.to_bits())]));
    inner.insert("more".into(), Tag::List(vec![Tag::LongArray(vec![i64::MIN]), Tag::IntArray(vec![7]), Tag::List(vec![])]));
    let mut outer = Compound::new();
    outer.insert("é🎉".into(), Tag::Compound(inner));
    outer.insert("long".into(), Tag::String("x".repeat(9000).as_str().into()));
    outer.insert("small".into(), Tag::Byte(-1));
    let saved = Saved(outer);
    assert_eq!(there_and_back(&saved), saved);
}

#[test]
fn a_count_that_cannot_be_is_refused() {
    let bytes = encode_payload(&i32::MAX, 16).unwrap();
    assert!(decode_payload::<Saved>(&bytes).is_err());
    let bytes = encode_payload(&-1i32, 16).unwrap();
    assert!(decode_payload::<Saved>(&bytes).is_err());
}

#[test]
fn the_kinds_of_slots_arrive_as_they_were() {
    let file = |id: &str, text: &str| (mod_api::Identifier::parse(id).unwrap(), mod_api::serde_json::from_str(text).unwrap());
    let files = [file("a:slots/ring", r#"{"size": 2, "entities": ["minecraft:player"], "drop_rule": "always_keep"}"#)];
    let slots = Slots::read(&files, &[], &crate::slots::Kinds { all: &["minecraft:player".into()], in_tag: &|_, _| false }).0;
    let arrived = there_and_back(&AllSlots::of(&slots)).slots();
    assert_eq!(arrived.entities, slots.entities);
    assert_eq!(arrived.types["ring"].size, 2);
    assert_eq!(arrived.types["ring"].drop_rule, slots.types["ring"].drop_rule);
}
