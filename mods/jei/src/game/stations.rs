// The windows of blocks that work on items while the player looks, such as an anvil: they are private to the file that has
// them, so this is a part of that file: `crate::game::lan_stations::fnr_jei_stations`.
use ::mod_jei::transfer::fill::Request;

use super::{Answer, Game};

/// Moves a recipe into the open one. None: it isn't open any more.
pub fn fill(game: &mut Game, conn: u32, window: i32, request: &Request) -> Option<bool> {
    let (mut moved, mut fallen) = (false, Vec::new());
    let open = game.lan_station_op(conn, Some(window), Answer::Whole, |menu, env| {
        moved = crate::game::lan_crafting::fnr_jei_fill::run(menu, env, request, &mut fallen);
    });
    if let Some(gi) = game.lan.as_ref().and_then(|host| host.hub.guests.iter().position(|guest| guest.conn == conn)) {
        game.drop_guest_items(gi, fallen);
    }
    open.then_some(moved)
}
