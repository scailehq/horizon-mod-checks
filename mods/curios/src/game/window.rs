// The window with the extra slots on the server: `crate::game::lan_crafting::fnr_curios_window`. A player who has it open
// clicks in their own inventory, window 0, where the extra slots have the numbers after the game's own 46.
use ::mod_api::{Host, PlayerRef, ServerHost};
use ::mod_curios::inventory::Worn;
use ::mod_curios::server::{self, Wearer};
use ::mod_curios::slots::{Side, on};
use ::mod_curios::view::{self, Asked, Layout, OWN, Wants};
use ::mod_curios::{curio, net, rules};
use ::std::collections::HashMap;
use ::std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use super::*;
use crate::game::api_values::{TryIntoApi, TryIntoEngine};
use crate::game::native_hooks::fnr_curios_clicks::{self as clicks, Both, Click};

type Stack = Option<ItemStack>;

#[derive(Default)]
struct Kept {
    /// The window with every slot. It remembers a drag from one message to the next.
    all: Option<Box<Menu>>,
    /// What was in the 2 by 2 grid of the inventory itself. In the original that is another window, which stays as it is.
    grid: [Stack; 4],
}

static KEPT: LazyLock<Mutex<HashMap<u128, Kept>>> = LazyLock::new(Default::default);

fn kept() -> MutexGuard<'static, HashMap<u128, Kept>> {
    KEPT.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// A player with the window open, and everything about the slots they see.
struct Seen {
    gi: usize,
    uuid: u128,
    player: PlayerRef,
    wearer: Wearer,
    worn: Arc<Worn>,
    layout: Layout,
    creative: bool,
}

fn seen(game: &Game<'_>, conn: u32) -> Option<Seen> {
    let guests = &game.lan.as_ref()?.hub.guests;
    let gi = guests.iter().position(|guest| guest.conn == conn && guest.placed)?;
    let (uuid, creative) = (guests[gi].uuid, guests[gi].creative());
    if !view::is_open(uuid) || guests[gi].spectator() {
        return None;
    }
    let host: &dyn Host = game;
    let player = host.player(uuid)?;
    let wearer = Wearer::player(host, player)?;
    let worn = server::worn(&wearer);
    let layout = view::seen_by(uuid, &worn)?;
    Some(Seen { gi, uuid, player, wearer, worn, layout, creative })
}

/// What a click of a player with the window open does. False when it isn't about this window.
pub fn clicked(game: &mut Game<'_>, conn: u32, p: &play::ContainerClick) -> bool {
    if p.container != 0 || game.guest_window_open(conn) {
        return false;
    }
    let Some(seen) = seen(game, conn) else { return false };
    run(game, &seen, p);
    true
}

fn run(game: &mut Game<'_>, seen: &Seen, p: &play::ContainerClick) {
    let Seen { gi, uuid, .. } = *seen;
    let places = &seen.layout.places;
    let read = |place: &view::Place| place.stack(&seen.worn).map(|stack| stack.try_into_engine(game.items())).transpose();
    // Something the game can't show mustn't be written over.
    let Ok(before) = places.iter().map(read).collect::<Result<Vec<Stack>, _>>() else { return };
    let has_kinds = has_kinds(game, seen, p);
    let Some(host) = game.lan.as_mut() else { return };
    if p.slot == 0
        && host.hub.provenance_host().is_some_and(|standing| {
            host.hub.guests[gi].craft_grid.iter().flatten().any(|stack| standing.holds(stack))
        })
    {
        host.hub.send_inventory(gi);
        return;
    }
    let conn = host.hub.guests[gi].conn;
    let mut own = host.menus.entry(conn).or_default().crafting.inventory.take().unwrap_or_else(|| Box::new(Menu::new(Kind::Inventory)));
    let grid = host.hub.guests[gi].craft_grid.clone();
    let shown = host.hub.guests[gi].craft_result.clone();
    let mut all = kept().entry(uuid).or_default().all.take().filter(|all| clicks::extra(all) == places.len()).unwrap_or_else(|| clicks::all(places.len()));
    for (index, stack) in before.iter().enumerate() {
        all.load_slot(index, stack.clone());
    }
    let click = Click { slot: i32::from(p.slot), button: i32::from(p.button), input: input(p.input) };
    let mut observation = game.provenance_click_before(conn, p);
    let mut transformed = false;
    let asked = Asked { places: places.clone(), worn: seen.worn.clone(), wearer: seen.wearer.clone(), creative: seen.creative, side: Side::Server };
    let done = view::ask_about(asked, || {
        game.guest_menu_op(gi, &mut own, |own, env| {
            load_craft_grid(own, env, grid);
            if own.slot(0) != shown.as_ref() {
                own.set_prepared_craft(shown);
            }
            let mut both = Both { own, all: &mut all, env };
            let before = both.stacks();
            let goes_on = both.click(&click, has_kinds).unwrap_or(false);
            let after = both.stacks();
            transformed = !own.crafted_counts.is_empty() || !own.item_crafted.is_empty() || !own.crafted.is_empty();
            let changed: Vec<usize> = (0..OWN).filter(|slot| before[*slot] != after[*slot]).collect();
            (changed, goes_on)
        })
    });
    let after: Vec<Stack> = (0..places.len()).map(|index| all.slot(index).cloned()).collect();
    kept().entry(uuid).or_default().all = Some(all);
    let Some((mut changed, goes_on)) = done else { return };
    if game.prepare_guest_craft(gi, None, &mut own) == Some(true) && !changed.contains(&0) {
        changed.push(0);
    }
    let Some(host) = game.lan.as_mut() else { return };
    host.hub.guests.update(gi, |guest| {
        for cell in 0..4 {
            guest.craft_grid[cell] = own.slot(1 + cell).cloned();
        }
        guest.craft_result = own.slot(0).cloned();
    });
    *host.menus.entry(conn).or_default().crafting.inventory = Some(own);
    host.hub.inventory_clicked(conn, p, &game.world, &changed);
    // What the player's own game thinks is in the extra slots.
    let claimed: HashMap<usize, _> = p.changed.iter().map(|(slot, stack)| (*slot as usize, stack)).collect();
    let agrees = (0..places.len()).all(|index| match claimed.get(&(OWN + index)) {
        Some(claim) => host.hub.claim_matches(claim, &after[index]),
        None => before[index] == after[index],
    });
    if let Some(observation) = &mut observation {
        observation.closed = !transformed;
        if transformed {
            observation.mint = ::horizon_core::provenance::MintSource::Craft;
            observation.provenance_consumed_crafting_grid();
        }
    }
    game.provenance_click_after(observation, p);
    write(game, seen, click.input, &before, &after);
    if !agrees {
        let wears = server::everything(&seen.wearer);
        net::send_worn(game, seen.player, &wears);
    }
    if goes_on {
        goes_to_other_page(game, seen, p);
    }
}

/// `getItemSlotTypes` of what is in the clicked slot. Only moving with Shift asks for it.
fn has_kinds(game: &Game<'_>, seen: &Seen, p: &play::ContainerClick) -> bool {
    if input(p.input) != Input::QuickMove {
        return false;
    }
    let Some(stack) = in_own_slot(game, seen.gi, p.slot) else { return false };
    !rules::kinds_for(game, &on(Side::Server), &stack, Some((seen.wearer.entity, &seen.wearer.kind))).is_empty()
}

fn in_own_slot(game: &Game<'_>, gi: usize, slot: i16) -> Option<::mod_api::ItemStack> {
    let guest = game.lan.as_ref()?.hub.guests.get(gi)?;
    let stack = match slot {
        9..=35 => guest.inventory.get(slot as usize)?.as_ref(),
        36..=44 => guest.inventory.get(slot as usize - 36)?.as_ref(),
        45 => guest.offhand.as_ref(),
        _ => None,
    };
    stack?.try_into_api().ok()
}

/// What a click changed in the extra slots.
fn write(game: &mut Game<'_>, seen: &Seen, input: Input, before: &[Stack], after: &[Stack]) {
    let changed: Vec<usize> = (0..before.len()).filter(|index| before[*index] != after[*index]).collect();
    if changed.is_empty() {
        return;
    }
    let mut stacks = Vec::new();
    for &index in &changed {
        match after[index].as_ref().map(TryIntoApi::try_into_api).transpose() {
            Ok(stack) => stacks.push((index, stack)),
            Err(_) => ::log::error!("curios: what a player put in a slot can't be kept"),
        }
    }
    let host: &mut dyn ServerHost = game;
    server::change(host, &seen.wearer, |worn| {
        for (index, stack) in &stacks {
            seen.layout.places[*index].put(worn, stack.clone());
        }
    });
    let sounds = clicks::put_on(input, before, after);
    for (index, stack) in stacks {
        let place = &seen.layout.places[index];
        if let Some(stack) = stack
            && sounds.contains(&index)
            && place.is_active(&seen.worn)
            && let Some(curio) = curio::of(&stack)
        {
            curio.on_equip_from_use(host, place.slot(&seen.worn, Some(seen.wearer.entity)), &stack);
        }
    }
}

fn goes_to_other_page(game: &Game<'_>, seen: &Seen, p: &play::ContainerClick) {
    let Some(stack) = in_own_slot(game, seen.gi, p.slot) else { return };
    let worn = server::worn(&seen.wearer);
    if let Some(page) = view::other_page(game, &seen.wearer, &worn, &seen.layout, &stack) {
        view::wants(seen.uuid, Wants::Move { page, from: p.slot as usize });
    }
}

::std::thread_local! {
    static INSIDE: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
}

fn uuid_of(game: &Game<'_>, conn: u32) -> Option<(usize, u128)> {
    let guests = &game.lan.as_ref()?.hub.guests;
    let gi = guests.iter().position(|guest| guest.conn == conn)?;
    Some((gi, guests[gi].uuid))
}

/// `CuriosMenu.removed`, when a player closes the window. False when they didn't have it open, or when this runs already.
pub fn closing(game: &mut Game<'_>, conn: u32, window: Option<i32>) -> bool {
    if INSIDE.get() || window != Some(0) {
        return false;
    }
    let Some((gi, uuid)) = uuid_of(game, conn) else { return false };
    if !view::closed(uuid) {
        return false;
    }
    // What is held and what is in the grid go back into the bag.
    INSIDE.set(true);
    game.lan_crafting_closed(conn, window);
    INSIDE.set(false);
    let grid = kept().remove(&uuid).unwrap_or_default().grid;
    if game.lan.as_ref().is_some_and(|host| host.hub.guests[gi].dead) {
        let stacks: Vec<ItemStack> = grid.into_iter().flatten().collect();
        if !stacks.is_empty() {
            game.lan_place_back(gi, stacks);
        }
    } else if let Some(host) = game.lan.as_mut() {
        host.hub.guests.update(gi, |guest| guest.craft_grid = grid);
        game.guest_craft_result(conn);
        if let Some(host) = game.lan.as_mut() {
            host.hub.send_inventory(gi);
        }
    }
    let host: &mut dyn ServerHost = game;
    if let Some(player) = host.player(uuid) {
        view::tell(host, player);
    }
    true
}

/// `CPacketOpenCurios`.
fn open(game: &mut Game<'_>, conn: u32, held: Option<::mod_api::ItemStack>) {
    if game.guest_window_open(conn) {
        return;
    }
    let Some((gi, uuid)) = uuid_of(game, conn) else { return };
    let held = held.and_then(|stack| stack.try_into_engine(game.items()).ok());
    let Some(host) = game.lan.as_mut() else { return };
    let mut carried = host.hub.guests.update(gi, |guest| guest.carried.take());
    if view::is_open(uuid) {
        closing(game, conn, Some(0));
    }
    let Some(host) = game.lan.as_mut() else { return };
    *host.menus.entry(conn).or_default().crafting.inventory = None;
    if host.hub.guests[gi].creative() {
        carried = held;
    }
    let grid = host.hub.guests.update(gi, |guest| {
        guest.craft_result = None;
        guest.carried = carried;
        ::std::mem::take(&mut guest.craft_grid)
    });
    kept().insert(uuid, Kept { all: None, grid });
    host.hub.send_inventory(gi);
    let host: &mut dyn ServerHost = game;
    if let Some(player) = host.player(uuid) {
        view::opened(host, player);
    }
}

/// `CPacketOpenVanilla`: back to the inventory, with what is held.
fn close(game: &mut Game<'_>, conn: u32, held: Option<::mod_api::ItemStack>) {
    let Some((gi, _)) = uuid_of(game, conn) else { return };
    let held = held.and_then(|stack| stack.try_into_engine(game.items()).ok());
    let Some(host) = game.lan.as_mut() else { return };
    let creative = host.hub.guests[gi].creative();
    let mut carried = host.hub.guests.update(gi, |guest| guest.carried.take());
    if creative {
        carried = held;
    }
    closing(game, conn, Some(0));
    if let Some(host) = game.lan.as_mut() {
        host.hub.guests.update(gi, |guest| guest.carried = carried);
        host.hub.send_inventory(gi);
    }
}

/// `checkQuickMove`: the other page comes, and the stack goes there.
fn move_on(game: &mut Game<'_>, conn: u32, page: i32, from: usize) {
    let player = uuid_of(game, conn).and_then(|(_, uuid)| host_player(game, uuid));
    let Some(player) = player else { return };
    view::set_page(game, player, page);
    let p = play::ContainerClick { container: 0, state: 0, slot: from as i16, button: 0, input: 1, changed: Vec::new(), carried: None };
    clicked(game, conn, &p);
}

fn host_player(game: &Game<'_>, uuid: u128) -> Option<PlayerRef> {
    let host: &dyn Host = game;
    host.player(uuid)
}

/// Once in a tick, when it's nobody's own turn.
pub fn tick(game: &mut Game<'_>) {
    if view::is_quiet() {
        return;
    }
    let Some(host) = game.lan.as_ref() else { return };
    let guests: Vec<(u32, u128, bool)> =
        host.hub.guests.iter().filter(|guest| host.hub.here(guest)).map(|guest| (guest.conn, guest.uuid, guest.dead)).collect();
    for (conn, uuid, dead) in guests {
        for wants in view::wanted_by(uuid) {
            match wants {
                Wants::Open(held) if !dead => open(game, conn, held),
                Wants::Open(_) => {}
                Wants::Close(held) => close(game, conn, held),
                Wants::Move { page, from } => move_on(game, conn, page, from),
                Wants::Left => {
                    closing(game, conn, Some(0));
                }
            }
        }
        // Another window came. For a dead player the game closes this one itself, once their body is gone.
        if view::is_open(uuid) && game.guest_window_open(conn) {
            closing(game, conn, Some(0));
        }
    }
}

/// A player leaves with the window open: what was in the grid of the inventory itself isn't lost.
pub fn leaving(guest: &mut Guest) {
    if let Some(kept) = kept().remove(&guest.uuid) {
        guest.retained_inputs.extend(kept.grid.into_iter().flatten());
    }
}
