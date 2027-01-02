use super::*;

fn fits(conditions: &str, slot: &str, index: i32) -> bool {
    slot_fits(&serde_json::from_str(conditions).expect("right JSON"), slot, index)
}

#[test]
fn an_advancement_asks_for_a_slot() {
    assert!(fits("{}", "ring", 3));
    let two = r#"{"curios:slot":{"slots":["ring","charm"]}}"#;
    assert!(fits(two, "ring", 0) && fits(two, "charm", 5) && !fits(two, "belt", 0));
    assert!(!fits(r#"{"curios:slot":{"slots":[]}}"#, "ring", 0));
    assert!(!fits(r#"{"curios:slot":{"index":0}}"#, "ring", 0));
}

#[test]
fn an_advancement_asks_for_a_place() {
    let first = r#"{"curios:slot":{"slots":["ring"],"index":0}}"#;
    assert!(fits(first, "ring", 0) && !fits(first, "ring", 1));
    let some = r#"{"curios:slot":{"slots":["ring"],"index":{"min":1,"max":2}}}"#;
    assert!(!fits(some, "ring", 0) && fits(some, "ring", 1) && fits(some, "ring", 2) && !fits(some, "ring", 3));
}
