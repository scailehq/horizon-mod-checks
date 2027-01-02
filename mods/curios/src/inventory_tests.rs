use super::*;
use mod_api::prelude::*;
use mod_api::testing::FakeHost;

fn slots(sizes: &[(&str, i32)]) -> Slots {
    let mut slots = Slots::default();
    for (order, (id, size)) in sizes.iter().enumerate() {
        let slot = SlotType {
            id: (*id).into(),
            order: order as i32,
            size: *size,
            native_gui: true,
            cosmetic: true,
            icon: String::new(),
            drop_rule: DropRule::Default,
            render_toggle: true,
            validators: BTreeSet::new(),
            entities: BTreeSet::new(),
        };
        slots.types.insert((*id).into(), Arc::new(slot));
        slots.entities.entry("minecraft:player".into()).or_default().insert((*id).into());
    }
    slots
}

fn modifier(name: &str, amount: f64, operation: AttributeOperation) -> AttributeModifier {
    AttributeModifier::new(Identifier::parse(name).unwrap(), amount, operation)
}

fn worn(sizes: &[(&str, i32)]) -> Worn {
    let mut worn = Worn::default();
    worn.configure(&slots(sizes), "minecraft:player", |_, _, _, _| true);
    worn
}

fn items() -> [ItemStack; 2] {
    let mut host = FakeHost::new();
    let ids = ["minecraft:stick", "minecraft:stone"].map(|id| Identifier::parse(id).unwrap());
    let _ = host.registries.resolve_items(ids.clone());
    ids.map(|id| ItemStack::new(host.item_key(&id).unwrap(), 3).unwrap())
}

#[test]
fn modifiers_change_the_size_as_the_original_does() {
    let mut ring = worn(&[("ring", 2)]).handlers.remove(0);
    ring.add_transient(modifier("a:one", 1.0, AttributeOperation::AddValue));
    ring.add_transient(modifier("a:two", 1.5, AttributeOperation::AddMultipliedBase));
    assert_eq!(ring.next_size(), Some(6));
    ring.resize(6);
    assert_eq!(ring.next_size(), None);
    // Half as many again, as such a bonus does everywhere in Minecraft. The original halves them (PORT.md, B62).
    ring.add_transient(modifier("a:three", 0.5, AttributeOperation::AddMultipliedTotal));
    assert_eq!(ring.next_size(), Some(9));
    ring.clear_modifiers();
    assert_eq!(ring.next_size(), Some(2));
}

#[test]
fn a_modifier_that_comes_again_with_another_amount_counts_twice() {
    let mut ring = worn(&[("ring", 1)]).handlers.remove(0);
    ring.add_transient(modifier("a:one", 1.0, AttributeOperation::AddValue));
    ring.add_transient(modifier("a:one", 1.0, AttributeOperation::AddValue));
    assert_eq!(ring.next_size(), Some(2));
    ring.add_transient(modifier("a:one", 3.0, AttributeOperation::AddValue));
    assert_eq!((ring.next_size(), ring.modifiers().len()), (Some(5), 1));
    ring.remove_modifier(&Identifier::parse("a:one").unwrap());
    assert_eq!(ring.wanted(), 1.0);
}

#[test]
fn what_is_saved_comes_back() {
    let [stick, stone] = items();
    let mut before = worn(&[("ring", 2), ("belt", 1)]);
    let ring = before.get_mut("ring").unwrap();
    ring.stacks.now[1] = Some(stick.clone());
    ring.cosmetics.now[0] = Some(stone.clone());
    ring.renders[1] = false;
    ring.active[0] = false;
    ring.add_permanent(modifier("a:kept", 1.0, AttributeOperation::AddValue));
    ring.add_transient(modifier("a:lost", 1.0, AttributeOperation::AddValue));
    let after = Worn::read(&before.write(false));
    let ring = after.get("ring").unwrap();
    assert_eq!((ring.stacks.get(1), ring.cosmetics.get(0)), (Some(&stick), Some(&stone)));
    assert_eq!((&ring.renders[..], &ring.active[..]), (&[true, false][..], &[false, true][..]));
    assert_eq!(ring.modifiers().iter().map(|known| known.id.to_string()).collect::<Vec<_>>(), ["a:kept"]);
    assert_eq!(Worn::read(&before.write(true)).get("ring").unwrap().modifiers().len(), 2);
    assert_eq!(after.handlers.len(), 2);
}

#[test]
fn what_no_longer_fits_comes_back_to_its_wearer() {
    let [stick, stone] = items();
    let mut worn = worn(&[("ring", 3), ("belt", 1)]);
    let ring = worn.get_mut("ring").unwrap();
    ring.stacks.now = vec![Some(stick.clone()), Some(stone.clone()), Some(stick.clone())];
    worn.get_mut("belt").unwrap().cosmetics.now[0] = Some(stone.clone());
    worn.configure(&slots(&[("ring", 2)]), "minecraft:player", |_, _, _, stack| stack.same_item(&stick));
    assert_eq!(worn.invalid, [stone.clone(), stone]);
    let ring = worn.get_mut("ring").unwrap();
    // For one tick it's as big as it was, and what is in it stays: something worn may give that slot again.
    assert_eq!(ring.stacks.now, [Some(stick.clone()), None, Some(stick)]);
    assert_eq!(ring.next_size(), None);
    ring.remove_modifier(size_shift());
    assert_eq!(ring.next_size(), Some(2));
}

#[test]
fn what_is_saved_for_elsewhere_comes_back() {
    let [stick, stone] = items();
    let mut worn = worn(&[("ring", 2), ("charm", 1)]);
    worn.get_mut("ring").unwrap().stacks.now[1] = Some(stick.clone());
    worn.get_mut("charm").unwrap().cosmetics.now[0] = Some(stone.clone());
    let full = worn.clone();
    let saved = worn.save_items(false);
    assert_eq!(worn, full);
    assert_eq!(worn.save_items(true), saved);
    assert_eq!(worn.each().count(), 0);
    worn.load_items(&saved);
    assert_eq!(worn, full);
    // What is worn by now stays, and what was saved goes to the wearer (PORT.md, B60).
    worn.get_mut("ring").unwrap().stacks.now[1] = Some(stone.clone());
    worn.load_items(&saved);
    assert_eq!(worn.get("ring").unwrap().stacks.now[1], Some(stone.clone()));
    assert_eq!(worn.invalid, [stick, stone]);
}
