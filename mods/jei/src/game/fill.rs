// Moves a recipe into the slots of a window that has a crafting grid, on the server:
// `crate::game::lan_crafting::fnr_jei_fill`. What is moved where is JEI's own, in `transfer/fill.rs`; here is the window it
// is done to. Windows of a block with slots, such as a furnace, need nothing of this: Horizon lets a mod write those.
use ::horizon_client::items::ItemStack;
use ::horizon_client::menu::{Env, Menu};
use ::horizon_protocol::packets::play::{self, Clientbound as C};
use ::mod_jei::net::{Asked, Wants};
use ::mod_jei::transfer::fill::{Request, Window, fill};

use super::Game;
use crate::game::api_values::{TryIntoApi, TryIntoEngine};

/// The game's window. The player's slots are the last 36.
struct Open<'a, 'e> {
    menu: &'a mut Menu,
    env: &'a Env<'e>,
    fallen: &'a mut Vec<ItemStack>,
}

impl Window for Open<'_, '_> {
    type Stack = ItemStack;
    fn slots(&self) -> usize {
        self.menu.slot_count()
    }
    fn get(&self, slot: usize) -> Option<ItemStack> {
        self.menu.slot(slot).cloned()
    }
    fn set(&mut self, slot: usize, stack: Option<ItemStack>) {
        self.menu.set_slot(self.env, slot, stack);
    }
    fn is_fake(&self, slot: usize) -> bool {
        self.menu.is_result(slot)
    }
    fn gives(&self, slot: usize) -> bool {
        self.menu.slot_gives(self.env, slot)
    }
    fn takes(&self, slot: usize, stack: &ItemStack) -> bool {
        self.room(slot, stack) > 0
    }
    fn room(&self, slot: usize, stack: &ItemStack) -> u32 {
        self.menu.slot_holds(self.env, slot, stack)
    }
    fn stackable(&self, stack: &ItemStack) -> bool {
        (0..self.slots()).any(|slot| self.room(slot, stack) > 1)
    }
    fn give_or_drop(&mut self, mut stack: ItemStack) {
        if !self.menu.give(self.env, &mut stack) && stack.count > 0 {
            self.fallen.push(stack);
        }
    }
    fn count(stack: &ItemStack) -> u32 {
        stack.count
    }
    fn with_count(stack: &ItemStack, count: u32) -> ItemStack {
        ItemStack { count, ..stack.clone() }
    }
    fn same(one: &ItemStack, other: &ItemStack) -> bool {
        Self::with_count(one, 1) == Self::with_count(other, 1)
    }
}

/// Does it, and says whether anything moved. `fallen` gets what has no place left: the menu's own list for that would say
/// that the player threw it.
pub fn run(menu: &mut Menu, env: &Env, request: &Request, fallen: &mut Vec<ItemStack>) -> bool {
    match fill(&mut Open { menu, env, fallen }, request) {
        Ok(()) => true,
        Err(why) => {
            ::log::error!("JEI can't move a recipe: {why}");
            false
        }
    }
}

/// Every tick: what players asked for since the last one.
pub fn tick(game: &mut Game) {
    let asked = ::mod_jei::net::take_asked(|player| game.online_player_record(player).is_some());
    for asked in asked {
        let Some(conn) = game.online_player_record(asked.player).map(|guest| guest.conn) else { continue };
        match &asked.wants {
            Wants::Recipe { id, request } => match recipe(game, conn, request) {
                Some(moved) => ::mod_jei::net::answer(asked.player, *id, moved),
                None => ::mod_jei::net::leave(asked),
            },
            Wants::OnMouse(stack) => on_mouse(game, conn, asked.player, stack),
            Wants::OffMouse(stack) => off_mouse(game, conn, stack),
        }
    }
    ::mod_jei::net::name_given(|player| {
        let guest = game.online_player_record(player)?;
        game.player_text(&guest.name, guest.uuid).try_into_api().ok()
    });
}

/// None: this window isn't one of these.
fn recipe(game: &mut Game, conn: u32, request: &Request) -> Option<bool> {
    let host = game.lan.as_ref()?;
    let gi = host.hub.guests.iter().position(|guest| guest.conn == conn)?;
    let play = host.menus.get(&conn);
    let table = play.and_then(|play| play.crafting.table.as_ref()).map(|table| table.0);
    let station = play.and_then(|play| play.station.as_ref()).map(|station| station.window);
    let window = host.hub.guests[gi].menu.as_ref().map(|menu| menu.window);
    if let Some(window) = station {
        return crate::game::lan_stations::fnr_jei_stations::fill(game, conn, window, request);
    }
    let window = match (table, window) {
        (Some(table), _) => table,
        (None, Some(window)) => game.lan_mod_crafting_window(gi, window).map(|_| window)?,
        (None, None) => 0,
    };
    let mut fallen = Vec::new();
    let moved = game.lan_apply_recipe(gi, window, |menu, env| run(menu, env, request, &mut fallen));
    game.drop_guest_items(gi, fallen);
    moved
}

/// `ServerCommandUtil.mousePickupItemStack`: more of the same, or this instead of what was there.
fn on_mouse(game: &mut Game, conn: u32, player: ::mod_api::PlayerRef, stack: &::mod_api::ItemStack) {
    let Ok(new) = stack.try_into_engine(game.items()) else { return };
    let there = guest(game, conn).and_then(|gi| game.lan.as_ref()?.hub.guests[gi].carried.clone());
    let (all, given) = match there {
        Some(there) if Open::same(&there, &new) => {
            let most = ::horizon_client::menu::item_max_stack(Some(&game.loop_context), game.items(), &there).max(there.count);
            let count = most.min(there.count + new.count);
            (ItemStack { count, ..there.clone() }, count - there.count)
        }
        _ => (new.clone(), new.count),
    };
    if given > 0 && hold(game, conn, Some(all)) {
        let mut stack = stack.clone();
        if stack.set_count(given).is_ok() {
            ::mod_jei::net::given(player, stack);
        }
    }
}

/// `PacketDeletePlayerItem`: only the item that the player's game thinks is there.
fn off_mouse(game: &mut Game, conn: u32, stack: &::mod_api::ItemStack) {
    let Ok(asked) = stack.try_into_engine(game.items()) else { return };
    match guest(game, conn).and_then(|gi| game.lan.as_ref()?.hub.guests[gi].carried.clone()) {
        Some(there) if there.item == asked.item => _ = hold(game, conn, None),
        Some(_) => ::log::warn!("A player tried to delete another item than the one on the mouse"),
        None => {}
    }
}

fn guest(game: &Game, conn: u32) -> Option<usize> {
    game.lan.as_ref()?.hub.guests.iter().position(|guest| guest.conn == conn)
}

/// Puts something on a player's mouse, and shows it to them.
fn hold(game: &mut Game, conn: u32, stack: Option<ItemStack>) -> bool {
    let Some(gi) = guest(game, conn) else { return false };
    let Some(host) = game.lan.as_mut() else { return false };
    let item = host.hub.stack(&stack);
    host.hub.guests.update(gi, |guest| guest.carried = stack);
    host.hub.guests[gi].send(&C::SetCursorItem(play::SetCursorItem { item }));
    true
}
