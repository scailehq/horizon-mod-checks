use super::*;
use mod_api::serde_json::json;

fn read(files: &[(&str, Value)], setting: &[&str]) -> (Slots, Vec<Trouble>) {
    let all: Vec<String> = ["minecraft:player", "minecraft:armor_stand", "minecraft:zombie"].map(Into::into).into();
    let in_tag = |kind: &str, tag: &str| tag == PLAYER_LIKE && kind != "minecraft:zombie";
    let mut files: Vec<_> = files.iter().map(|(id, value)| (Identifier::parse(id).unwrap(), value.clone())).collect();
    in_order(&mut files);
    let setting: Vec<String> = setting.iter().map(|line| (*line).into()).collect();
    Slots::read(&files, &setting, &Kinds { all: &all, in_tag: &in_tag })
}

fn one(files: &[(&str, Value)]) -> SlotType {
    let slots = read(files, &[]).0;
    SlotType::clone(slots.get("ring").unwrap())
}

#[test]
fn what_a_file_leaves_out() {
    let slot = one(&[("a:slots/ring", json!({}))]);
    assert_eq!((slot.order, slot.size, slot.icon.as_str(), slot.drop_rule), (1000, 1, GENERIC_ICON, DropRule::Default));
    assert_eq!((slot.native_gui, slot.cosmetic, slot.render_toggle), (true, false, true));
    assert_eq!(slot.validators, ["curios:tag".to_owned()].into());
    assert_eq!(slot.entities, ["minecraft:armor_stand".to_owned(), "minecraft:player".into()].into());
}

#[test]
fn several_files_add_up() {
    let slot = one(&[
        ("a:slots/ring", json!({"order": 5, "size": 2, "add_cosmetic": true, "use_native_gui": false, "icon": "a:x"})),
        ("b:slots/ring", json!({"order": 9, "size": 1, "add_cosmetic": false, "use_native_gui": true, "icon": "b:x"})),
        ("c:slots/ring", json!({"operation": "ADD", "size": 3})),
        ("d:slots/ring", json!({"operation": "remove"})),
    ]);
    assert_eq!((slot.order, slot.size, slot.cosmetic, slot.native_gui, slot.icon.as_str()), (5, 4, true, false, "b:x"));
}

#[test]
fn replacing_forgets_what_came_before() {
    let slot = one(&[
        ("a:slots/ring", json!({"order": 1, "size": 5, "validators": ["a:rule"]})),
        ("b:slots/ring", json!({"operation": "add", "size": 2})),
        ("c:slots/ring", json!({"replace": true, "order": 7, "size": 1, "validators": ["c:rule"]})),
    ]);
    assert_eq!((slot.order, slot.size), (7, 1));
    assert_eq!(slot.validators, ["c:rule".to_owned()].into());
}

#[test]
fn this_mods_own_files_come_first_and_never_fewer_than_no_slots() {
    let slot = one(&[("a:slots/ring", json!({"operation": "remove", "size": 9})), ("curios:slots/ring", json!({"icon": "a:b"}))]);
    assert_eq!((slot.size, slot.icon.as_str()), (0, "a:b"));
}

#[test]
fn a_wrong_file_counts_for_nothing() {
    for wrong in [
        json!({"order": "5"}),
        json!({"size": true}),
        json!({"use_native_gui": "true"}),
        json!({"icon": "A B"}),
        json!({"drop_rule": "DESTROY"}),
        json!([]),
    ] {
        assert_eq!(read(&[("a:slots/ring", wrong)], &[]).0, Slots::default());
    }
    assert_eq!(one(&[("a:slots/ring", json!({"size": 2.9, "order": null}))]).size, 2);
}

#[test]
fn a_file_of_entities_gives_and_makes_slots() {
    let (slots, troubles) = read(
        &[
            ("a:slots/ring", json!({"order": 2})),
            ("a:entities/some", json!({"entities": ["#curios:player_like", "minecraft:zombie", "x:gone"], "slots": ["ring", "own"]})),
            ("b:entities/more", json!({"entities": ["minecraft:zombie"], "slots": [
                {"create": false, "slot": {"id": "nothing"}}, {"slot": {"id": "big", "size": 4, "order": 1}}, {"slot": {}}]})),
        ],
        &[],
    );
    assert_eq!(troubles, []);
    let names = |kind: &str| slots.of(kind).iter().map(|slot| slot.id.clone()).collect::<Vec<_>>();
    assert_eq!(names("minecraft:player"), ["ring", "own"]);
    assert_eq!(names("minecraft:zombie"), ["big", "ring", "own"]);
    assert_eq!(slots.get("big").unwrap().size, 4);
    assert!(slots.has_any("minecraft:player") && !slots.has_any("minecraft:pig"));
}

#[test]
fn replacing_an_entitys_slots() {
    let file = json!({"replace": true, "entities": ["minecraft:player"], "slots": ["b"]});
    let first = json!({"entities": ["minecraft:player"], "slots": ["a"]});
    let (slots, troubles) = read(&[("a:entities/one", first), ("b:entities/two", file.clone())], &[]);
    assert_eq!((slots.entities["minecraft:player"].clone(), troubles), (["b".to_owned()].into(), vec![]));
    // The original stops here: see PORT.md B2.
    assert!(matches!(read(&[("b:entities/two", file)], &[]).1[..], [Trouble::Stops(_)]));
}

#[test]
fn the_setting_changes_a_slot_and_gives_it_to_players() {
    let files = [("a:slots/ring", json!({"order": 2, "size": 5, "validators": ["a:rule"]}))];
    let (slots, troubles) = read(&files, &["id=ring;size=2;drop_rule=Always_Keep;;toggle_render=TRUE;add_cosmetic=yes", "id=new"]);
    assert_eq!(troubles, []);
    let ring = slots.get("ring").unwrap();
    assert_eq!((ring.order, ring.size, ring.drop_rule, ring.render_toggle, ring.cosmetic), (2, 2, DropRule::AlwaysKeep, true, false));
    assert_eq!(ring.validators, ["a:rule".to_owned()].into());
    assert!(slots.get("new").unwrap().validators.is_empty());
    assert_eq!(slots.of("minecraft:armor_stand").len(), 2);
    assert_eq!(slots.from_setting.len(), 2);
}

#[test]
fn a_wrong_line_in_the_setting() {
    let files = [("a:slots/ring", json!({}))];
    let told = |line: &str| {
        let (slots, troubles) = read(&files, &["id=other", line]);
        assert!(slots.from_setting.is_empty() && slots.entities.is_empty());
        troubles
    };
    let missing = "Cannot load config entry size=2 due to missing id field";
    assert_eq!(told("size=2"), [Trouble::Told(missing.into())]);
    assert_eq!(told("id=ring;size=many"), [Trouble::Told("For input string: \"many\"".into())]);
    assert!(matches!(told("id=ring;size")[..], [Trouble::Stops(_)]));
    assert!(matches!(told("id=ring;icon=A B")[..], [Trouble::Stops(_)]));
}
