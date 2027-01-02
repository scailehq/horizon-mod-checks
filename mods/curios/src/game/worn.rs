// What the game itself asks about the things somebody wears: `crate::game::native_hooks::fnr_curios_worn`. The original
// changes the same questions in `LivingEntity`, `PowderSnowBlock`, `PiglinAi` and `Inventory`.
use ::horizon_client::items::ItemStack;
use ::horizon_core::nbt::Tag;
use ::mod_curios::inventory::{self, Worn};
use ::mod_curios::rules::Slot;
use ::mod_curios::{client, curio, server};
use ::std::cell::{Cell, RefCell};
use ::std::sync::Arc;

use super::Game;
use crate::game::commands::Target;
use crate::game::api_values::{TryIntoApi, TryIntoEngine};

/// The one whose turn it is on a server, or the player of this window.
fn worn(game: &Game<'_>) -> Option<Arc<Worn>> {
    match game.lan_acting_uuid {
        Some(player) => server::worn_by(::mod_api::Holder::Player(player)),
        None => client::worn(game.player.as_ref()?.entity_id as u32),
    }
}

fn any(game: &Game<'_>, is_so: impl Fn(&dyn curio::Curio, Slot<'_>, &::mod_api::ItemStack) -> bool) -> bool {
    worn(game).is_some_and(|worn| {
        worn.each().any(|(handler, index, stack)| {
            let slot = Slot { index: index as i32, visible: handler.is_drawn(index), ..Slot::kind(&handler.id) };
            curio::of(stack).is_some_and(|curio| is_so(&*curio, slot, stack))
        })
    })
}

pub fn calms_piglins(game: &Game<'_>) -> bool {
    let host: &dyn ::mod_api::Host = game;
    any(game, |curio, slot, stack| curio.calms_piglins(host, slot, stack))
}

/// Here the original doesn't ask the item's code, only its tag.
pub fn never_freezes(game: &Game<'_>) -> bool {
    let Some(immune) = game.res.items().item_tags.get("minecraft:freeze_immune_wearables") else { return false };
    let host: &dyn ::mod_api::Host = game;
    worn(game).is_some_and(|worn| worn.each().any(|(_, _, stack)| immune.contains(&*stack.item().id(host).to_string())))
}

::std::thread_local! {
    /// Whether the player whose boots are looked at now wears something else to walk on powder snow with.
    static WALKS: Cell<bool> = const { Cell::new(false) };
    /// So that a function that calls itself through a change of ours goes on the second time.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    /// The same, for the data that commands ask for.
    static ASKED: Cell<bool> = const { Cell::new(false) };
    /// The stacks that sit behind the player's own for a moment, with the slots they are from.
    static LENT: RefCell<Vec<(String, usize, ItemStack)>> = const { RefCell::new(Vec::new()) };
}

/// Answers once, for the player it was found out for.
pub fn walks() -> bool {
    WALKS.replace(false)
}

fn walks_on_snow(game: &Game<'_>) -> bool {
    let host: &dyn ::mod_api::Host = game;
    any(game, |curio, slot, stack| curio.walks_on_powder_snow(host, slot, stack))
}

pub fn boots_soon(game: &Game<'_>) {
    if game.lan_acting_uuid.is_some() {
        WALKS.set(walks_on_snow(game));
    }
}

/// The body of this window's own player. False when it needs nothing of ours, or when this runs already.
pub fn my_boots(game: &mut Game<'_>, mod_boxes: &[::horizon_core::geometry::Aabb]) -> bool {
    if INSIDE.get() || !walks_on_snow(game) {
        return false;
    }
    INSIDE.set(true);
    WALKS.set(true);
    game.sync_player_body(mod_boxes);
    INSIDE.set(false);
    true
}

/// `ItemStack.inventoryTick`, which the original calls for what is worn: maps, compasses and items of mods. They sit in the
/// player's own inventory while that is ticked, behind the last slot.
pub fn lend(game: &mut Game<'_>) {
    let Some(player) = game.lan_acting_uuid else { return };
    let Some(worn) = server::worn_by(::mod_api::Holder::Player(player)) else { return };
    let lent: Vec<_> = worn
        .each()
        .filter(|(handler, index, _)| handler.is_active(*index))
        .filter_map(|(handler, index, stack)| {
            let stack = stack.try_into_engine(game.items()).ok()?;
            let ticks = matches!(&*stack.item, "minecraft:compass" | "minecraft:filled_map")
                || ::mod_api::__private::item_listens(::mod_api::HookId::InventoryTick, &stack.item);
            ticks.then(|| (handler.id.clone(), index, stack))
        })
        .collect();
    if lent.is_empty() {
        return;
    }
    game.inventory.extend(lent.iter().map(|(_, _, stack)| Some(stack.clone())));
    LENT.set(lent);
}

pub fn take_back(game: &mut Game<'_>) {
    let lent = LENT.take();
    if lent.is_empty() {
        return;
    }
    let own = game.inventory.len().saturating_sub(lent.len());
    let after = game.inventory.split_off(own);
    let Some(player) = game.lan_acting_uuid else { return };
    for ((id, index, before), after) in lent.into_iter().zip(after) {
        if after.as_ref() == Some(&before) {
            continue;
        }
        let Ok(before) = before.try_into_api() else { continue };
        let after = after.as_ref().and_then(|stack| stack.try_into_api().ok());
        server::ticked(game, player, &id, index, &before, after);
    }
}

/// `Inventory.contains`, for a filled bottle in creative.
pub fn has_already(game: &Game<'_>, stack: &ItemStack) -> bool {
    let Ok(stack) = stack.try_into_api() else { return false };
    worn(game).is_some_and(|worn| worn.each().any(|(_, _, one)| one.item() == stack.item() && one.components() == stack.components()))
}

/// `CuriosCommonMixinHooks.mergeCuriosInventory`: what commands and predicates compare of anything alive has a list
/// `Inventory`, and what is worn stands at its end, in slot 255. `target` is None when the game asks for something else.
pub fn with_worn(
    game: &mut Game<'_>,
    target: Option<Target>,
    ask: impl FnOnce(&mut Game<'_>) -> Option<Tag>,
) -> ::core::ops::ControlFlow<Option<Tag>> {
    if ASKED.get() {
        return ::core::ops::ControlFlow::Continue(());
    }
    ASKED.set(true);
    let data = ask(game);
    ASKED.set(false);
    let mut data = data;
    if let Some(Tag::Compound(data)) = &mut data
        && let Some(worn) = target.and_then(|target| worn_by_target(game, target))
    {
        let list = data.entry("Inventory".into()).or_insert_with(|| Tag::List(Vec::new()));
        if !matches!(list, Tag::List(_)) {
            *list = Tag::List(Vec::new());
        }
        if let Tag::List(list) = list {
            // Data that was written back keeps what Horizon doesn't know. In Java it's gone.
            list.retain(|one| one.get("Slot") != Some(&Tag::Byte(-1)));
            list.extend(worn.iter().flat_map(|worn| worn.each()).filter_map(|(_, _, stack)| {
                let mut one = inventory::stack_to_nbt(stack)?;
                one.insert("Slot".into(), Tag::Byte(-1));
                Some(Tag::Compound(one))
            }));
        }
    }
    ::core::ops::ControlFlow::Break(data)
}

/// None for what isn't alive.
fn worn_by_target(game: &Game<'_>, target: Target) -> Option<Option<Arc<Worn>>> {
    Some(match target {
        Target::Player => worn(game),
        Target::Guest(conn) => {
            let player = game.lan.as_ref()?.hub.guests.iter().find(|guest| guest.conn == conn)?.uuid;
            server::worn_by(::mod_api::Holder::Player(player))
        }
        Target::Mob(id) | Target::Stand(id) => server::worn_by_entity(id),
        _ => return None,
    })
}

/// The names of the players as their teams show them, for the answers of `/curios`.
pub fn names(game: &Game<'_>) -> Vec<(u128, ::mod_api::Text)> {
    let Some(host) = game.lan.as_ref() else { return Vec::new() };
    let players = host.hub.guests.iter().map(|guest| (guest.uuid, guest.name.clone()));
    players.filter_map(|(player, name)| Some((player, game.player_text(&name, player).try_into_api().ok()?))).collect()
}
