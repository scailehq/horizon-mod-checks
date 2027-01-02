//! The wand, the keys and what a block keeps, with a made-up player.
use super::*;
use mod_api::prelude::*;
use mod_api::testing::{FakeHost, with_mods};
use mod_api::{Compound, Host, Identifier, Tag};

const PLAYER: u128 = 7;
const PLACE: [i32; 3] = [1, 2, 3];

/// A world where the wand and a stick exist, and the mod is loaded.
fn world<R>(test: impl FnOnce(&mut FakeHost) -> R) -> R {
    let mods = [mod_api::ModEntry::new(ID, Box::new(crate::Mod::default()))];
    with_mods(mods.into(), || {
        let mut host = FakeHost::new();
        host.registries.resolve_items([wand::WAND, "minecraft:stick"].map(|id| Identifier::parse(id).unwrap())).unwrap();
        wand::know(host.item_key(&Identifier::parse(wand::WAND).unwrap()).unwrap());
        test(&mut host)
    })
}

fn item(host: &FakeHost, id: &str) -> ItemStack {
    ItemStack::new(host.item_key(&Identifier::parse(id).unwrap()).unwrap(), 1).unwrap()
}

fn painted(host: &FakeHost, colour: i32, glows: bool) -> ItemStack {
    let mut stack = item(host, wand::WAND);
    wand::set_colour(&mut stack, colour);
    wand::set_glow(&mut stack, glows);
    stack
}

#[test]
fn a_new_wand_is_white_and_doesnt_glow_and_keeps_nothing_of_that() {
    world(|host| {
        let new = item(host, wand::WAND);
        assert_eq!((wand::colour_of(&new), wand::glow_of(&new)), (Some(WHITE), Some(false)));
        let mut changed = painted(host, 0x12_3456, true);
        assert_eq!((wand::colour_of(&changed), wand::glow_of(&changed)), (Some(0x12_3456), Some(true)));
        wand::set_colour(&mut changed, WHITE);
        wand::set_glow(&mut changed, false);
        assert_eq!(changed, new);
    });
}

#[test]
fn the_main_hand_goes_before_the_off_hand() {
    world(|host| {
        let (stick, red, blue) = (item(host, "minecraft:stick"), painted(host, 0xFF_0000, false), painted(host, 0xFF, false));
        let find = |main: &ItemStack, off: &ItemStack| {
            wand::find(|hand| Some(if hand == Hand::Main { main.clone() } else { off.clone() })).map(|(hand, _)| hand)
        };
        assert_eq!(find(&red, &blue), Some(Hand::Main));
        assert_eq!(find(&stick, &blue), Some(Hand::Off));
        assert_eq!(find(&stick, &stick), None);
    });
}

#[test]
fn switching_the_glow_changes_the_held_wand_and_says_so() {
    world(|host| {
        let wand = painted(host, 5, false);
        host.join(PLAYER, 1).slots.insert(0, wand);
        set_glow(host, PLAYER, true);
        let player = host.players.get(PLAYER).unwrap();
        let held = player.main_hand().unwrap();
        assert_eq!((wand::colour_of(held), wand::glow_of(held)), (Some(5), Some(true)));
        assert_eq!(player.action_bar.len(), 1);
    });
}

#[test]
fn without_a_wand_nothing_happens() {
    world(|host| {
        let stick = item(host, "minecraft:stick");
        host.join(PLAYER, 1).slots.insert(0, stick.clone());
        set_glow(host, PLAYER, true);
        let player = host.players.get(PLAYER).unwrap();
        assert_eq!(player.main_hand(), Some(&stick));
        assert!(player.action_bar.is_empty());
    });
}

#[test]
fn a_block_keeps_its_new_colour() {
    world(|host| {
        host.level.block_entity(PLACE).data = crate::blocks::everything(WHITE, Compound::new());
        let level = host.level.level();
        crate::blocks::set_colour(host, level, PLACE, 0x12_3456);
        let data = &host.level.block_entity_at(PLACE).unwrap().data;
        assert_eq!(wand::read(data), 0x12_3456);
        assert!(data.get(&"components".into()).is_some());
    });
}

#[test]
fn a_block_forgets_what_it_doesnt_know_and_reads_any_number() {
    let mut given = Compound::new();
    given.insert("color".into(), Tag::Double((-1.5f64).to_bits()));
    given.insert("other".into(), Tag::Int(1));
    let kept = crate::loaded(&given);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept.get(&"color".into()), Some(&Tag::Int(-2)));
    assert_eq!(kept.get(&"components".into()), Some(&Tag::Compound(Compound::new())));
    assert_eq!(wand::read(&crate::loaded(&Compound::new())), WHITE);
}

#[test]
fn what_was_there_is_given_back_once_and_only_in_its_place() {
    let data = wand::saved(9);
    crate::remember(PLACE, Some(data.clone()));
    assert_eq!(crate::recall(PLACE), Some(data.clone()));
    assert_eq!(crate::recall(PLACE), None);
    crate::remember(PLACE, Some(data));
    assert_eq!(crate::recall([0; 3]), None);
    crate::remember(PLACE, None);
    assert_eq!(crate::recall(PLACE), None);
}

/// The game of a player, with what they hold.
struct Player {
    held: ItemStack,
}
impl Host for Player {}
mod_api::impl_host_areas!(Player);
impl ClientHost for Player {}
mod_api::impl_client_host_areas!(Player, except(client_view, players, screens));
impl ClientViewClientHost for Player {
    fn local_held_stack(&self, hand: Hand) -> Option<ItemStack> {
        (hand == Hand::Main).then(|| self.held.clone())
    }
}
impl PlayersClientHost for Player {
    fn local_selected_slot(&self) -> Option<u8> {
        Some(0)
    }
}

impl ScreensClientHost for Player {
    fn mod_screen(&self) -> Option<&str> {
        None
    }
}

#[test]
fn a_change_counts_at_once_until_the_wand_is_another() {
    world(|host| {
        let (old, new) = (painted(host, 1, false), painted(host, 2, false));
        let mut player = Player { held: old.clone() };
        let keys = Keys::default();
        let shown = |player: &Player| wand::colour_of(&keys.wand(player).unwrap().wand);
        let mut held = keys.wand(&player).unwrap();
        wand::set_colour(&mut held.wand, 2);
        keys.remember(held);
        assert_eq!(shown(&player), Some(2));
        // The server's answer. After it the same old wand again, such as from a chest, has its own colour.
        player.held = new;
        keys.tick(&mut player);
        player.held = old;
        assert_eq!(shown(&player), Some(1));
    });
}

/// Both a server and its players need the mod, since it adds blocks. Horizon would refuse a mod that can't load.
#[test]
fn players_need_the_mod() {
    world(|_| assert!(mod_api::__private::client_requirement(ID).is_some()));
}
