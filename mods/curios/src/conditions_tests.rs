use super::*;
use mod_api::serde_json::json;

struct Small;

impl Game for Small {
    fn has_mod(&self, id: &str) -> bool {
        id == "there"
    }
    fn has_entry(&self, registry: &str, id: &str) -> bool {
        (registry, id) == ("minecraft:item", "minecraft:stick")
    }
    fn is_tag_empty(&self, registry: &str, tag: &str) -> bool {
        (registry, tag) != ("minecraft:block", "minecraft:logs")
    }
    fn has_flag(&self, flag: &str) -> Option<bool> {
        ["minecraft:vanilla", "minecraft:other"].contains(&flag).then_some(flag == "minecraft:vanilla")
    }
}

fn said(conditions: Value) -> Result<bool, String> {
    hold(&Small, &json!({ KEY: conditions, "size": 2 }))
}

fn has(id: &str) -> Value {
    json!({"type": "neoforge:mod_loaded", "modid": id})
}

#[test]
fn a_file_counts_when_all_of_its_conditions_hold() {
    assert_eq!(hold(&Small, &json!({"size": 2})), Ok(true));
    assert_eq!(said(json!([])), Ok(true));
    assert_eq!(said(json!([has("there")])), Ok(true));
    assert_eq!(said(json!([has("there"), has("gone")])), Ok(false));
}

#[test]
fn every_kind_of_condition() {
    for (yes, condition) in [
        (true, json!({"type": "neoforge:always"})),
        (false, json!({"type": "neoforge:never"})),
        (true, json!({"type": "neoforge:not", "value": has("gone")})),
        (false, json!({"type": "neoforge:and", "values": [has("there"), has("gone")]})),
        (true, json!({"type": "neoforge:or", "values": [has("there"), has("gone")]})),
        (false, json!({"type": "neoforge:or", "values": []})),
        (true, json!({"type": "neoforge:registered", "value": "stick"})),
        (false, json!({"type": "neoforge:registered", "registry": "minecraft:block", "value": "minecraft:stick"})),
        (true, json!({"type": "neoforge:tag_empty", "tag": "a:nothing"})),
        (false, json!({"type": "neoforge:tag_empty", "registry": "block", "tag": "minecraft:logs"})),
        (true, json!({"type": "neoforge:feature_flags_enabled", "flags": ["vanilla"]})),
        (false, json!({"type": "neoforge:feature_flags_enabled", "flags": ["minecraft:vanilla", "minecraft:other"]})),
    ] {
        assert_eq!(said(json!([condition])), Ok(yes), "{condition}");
    }
}

#[test]
fn one_that_cannot_be_read_never_lets_a_file_count() {
    let unknown = json!({"type": "a:thing"});
    for wrong in [
        json!([unknown]),
        json!([{"type": "neoforge:not", "value": unknown}]),
        json!([{"type": "neoforge:or", "values": [has("there"), unknown]}]),
        json!([{"modid": "there"}]),
        json!([{"type": "neoforge:mod_loaded"}]),
        json!([{"type": "neoforge:feature_flags_enabled", "flags": []}]),
        json!([{"type": "neoforge:feature_flags_enabled", "flags": ["a:b"]}]),
        json!(has("there")),
    ] {
        assert!(said(wrong.clone()).is_err(), "{wrong}");
    }
}
