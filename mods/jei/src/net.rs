//! What JEI on a player's computer and JEI on the server say to each other.
use crate::config::GiveMode;
use crate::{log, server};
use crate::transfer::{Operation, Request};
use mod_api::{ClientHost, IPayloadContext, Identifier, ItemStack, LevelRef, PayloadBytes, PayloadCodec, PayloadId, PayloadSendError, PlayerRef, Registrar, ServerHost, Text, ToClient, VarInt, encode_payload};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock, PoisonError};

const TRANSFER: &str = "jei:recipe_transfer_counted_with_result";
const TRANSFER_RESULT: &str = "jei:recipe_transfer_result";
/// More slots than any window has.
const MOST_SLOTS: usize = 4096;

/// `PacketRecipeTransferCountedWithResult`: JEI has another one for when every count is one. Only
/// this one is sent, because both sides are always this JEI.
#[derive(PayloadCodec)]
struct AskTransfer {
    operations: Vec<Move>,
    crafting: Vec<VarInt>,
    inventory: Vec<VarInt>,
    max: bool,
    complete_sets: bool,
    id: VarInt,
}

#[derive(PayloadCodec)]
struct Move {
    from: VarInt,
    to: VarInt,
    count: VarInt,
}

/// `PacketRecipeTransferResult`.
#[derive(PayloadCodec)]
struct Transferred {
    id: VarInt,
    moved: bool,
}

const ASK_PERMISSION: &str = "jei:request_cheat_permission";
const PERMISSION: &str = "jei:cheat_permission";
const GIVE: &str = "jei:give_item_stack";
const HOTBAR: &str = "jei:set_hotbar_item_stack";
const HIDDEN_TABS: &str = "jei:hidden_creative_tabs";
const DELETE: &str = "jei:delete_player_item";

/// `PacketRequestCheatPermission`.
#[derive(PayloadCodec)]
struct AskPermission {}
/// `PacketCheatPermission`: whether the player may cheat, and else who may.
#[derive(PayloadCodec)]
struct Permission {
    allowed: bool,
    who_may: Vec<String>,
}
/// The creative tabs with the tag that hides them from JEI. Java's server sends this tag by itself; Horizon's doesn't.
#[derive(PayloadCodec)]
struct HiddenTabs {
    tabs: Vec<String>,
}
/// Items are sent as the text Minecraft writes for them.
#[derive(PayloadCodec)]
struct Give {
    stack: String,
    on_mouse: bool,
}
#[derive(PayloadCodec)]
struct Hotbar {
    stack: String,
    slot: VarInt,
}
#[derive(PayloadCodec)]
struct Delete {
    stack: String,
}

/// A player's request, until the game has time for it: first `game/fill.rs`, then [`tick`].
#[derive(Clone)]
pub struct Asked {
    /// Who.
    pub player: PlayerRef,
    /// What.
    pub wants: Wants,
}
/// What a player can ask for.
#[derive(Clone)]
pub enum Wants {
    /// Moves a recipe into the open window.
    Recipe {
        /// The number the answer needs.
        id: i32,
        /// What goes where.
        request: Request,
    },
    /// This goes on the mouse: `ServerCommandUtil.mousePickupItemStack`.
    OnMouse(ItemStack),
    /// This is thrown away, when it is on the mouse: `PacketDeletePlayerItem`.
    OffMouse(ItemStack),
}

static ASKED: Mutex<Vec<Asked>> = Mutex::new(Vec::new());
static LEFT: Mutex<Vec<Asked>> = Mutex::new(Vec::new());
static ANSWERS: Mutex<Vec<(PlayerRef, i32, bool)>> = Mutex::new(Vec::new());
static GIVEN: Mutex<Vec<Given>> = Mutex::new(Vec::new());
static RESULT: OnceLock<ToClient<Transferred>> = OnceLock::new();
static MAY_CHEAT: OnceLock<ToClient<Permission>> = OnceLock::new();
static HIDDEN: OnceLock<ToClient<HiddenTabs>> = OnceLock::new();
static HIDDEN_NOW: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The server hides other tabs than when JEI started.
static HIDDEN_CHANGED: AtomicBool = AtomicBool::new(false);
/// Players who still have to hear which tabs are hidden, and for how many ticks that was tried.
static NOT_TOLD: Mutex<Vec<(PlayerRef, u32)>> = Mutex::new(Vec::new());
/// So long a player may take to get into the world.
const TRIES: u32 = 200;
static TOLD: Mutex<Option<(bool, Vec<String>)>> = Mutex::new(None);


/// Every request that came in since the last time, of the players that `mine` knows. Players far from
/// each other can have a thread each.
pub fn take_asked(mine: impl Fn(PlayerRef) -> bool) -> Vec<Asked> {
    ASKED.lock().unwrap_or_else(PoisonError::into_inner).extract_if(.., |asked| mine(asked.player)).collect()
}
/// A recipe for a window that has no grid of its own: [`level_tick`] does it.
pub fn leave(asked: Asked) {
    LEFT.lock().unwrap_or_else(PoisonError::into_inner).push(asked);
}
/// Whether the items were moved. The player hears it at the end of the tick.
pub fn answer(player: PlayerRef, id: i32, moved: bool) {
    ANSWERS.lock().unwrap_or_else(PoisonError::into_inner).push((player, id, moved));
}
/// What a player got, to be said as `/give` does.
struct Given {
    player: PlayerRef,
    stack: ItemStack,
    /// The player's name as their team shows it, which only the game itself knows: [`name_given`].
    name: Option<Text>,
    waited: bool,
}
/// So many were given to a player. It is said at the end of the tick, as `/give` does.
pub fn given(player: PlayerRef, stack: ItemStack) {
    GIVEN.lock().unwrap_or_else(PoisonError::into_inner).push(Given { player, stack, name: None, waited: false });
}
/// Fills in the names of who got something.
pub fn name_given(name: impl Fn(PlayerRef) -> Option<Text>) {
    for given in GIVEN.lock().unwrap_or_else(PoisonError::into_inner).iter_mut().filter(|given| given.name.is_none()) {
        given.name = name(given.player);
    }
}
fn ask(player: PlayerRef, wants: Wants) {
    ASKED.lock().unwrap_or_else(PoisonError::into_inner).push(Asked { player, wants });
}
/// What the server said about cheating since the last time: whether the player may, and else who may.
pub(crate) fn take_told() -> Option<(bool, Vec<String>)> {
    TOLD.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// Whether this server hides a creative tab from the list.
pub(crate) fn is_hidden_tab(tab: &Identifier) -> bool {
    let tab = tab.to_string();
    HIDDEN_NOW.lock().unwrap_or_else(PoisonError::into_inner).contains(&tab)
}
/// Remembers what the server hides.
fn hides(tabs: Vec<String>) {
    if std::mem::replace(&mut *HIDDEN_NOW.lock().unwrap_or_else(PoisonError::into_inner), tabs.clone()) != tabs {
        HIDDEN_CHANGED.store(true, Relaxed);
    }
}
/// Whether that changed since the last time.
pub(crate) fn take_hidden_changed() -> bool {
    HIDDEN_CHANGED.swap(false, Relaxed)
}
/// Another server may hide nothing.
pub(crate) fn forget_hidden() {
    HIDDEN_NOW.lock().unwrap_or_else(PoisonError::into_inner).clear();
    HIDDEN_CHANGED.store(false, Relaxed);
}
/// Tells a player which tabs are hidden. The original does it just before the recipes that let JEI start. Horizon asks for those
/// before it lets anything be sent to someone who joins, so that player hears it a moment later.
pub(crate) fn tell_hidden_tabs(host: &mut dyn ServerHost, player: PlayerRef) {
    NOT_TOLD.lock().unwrap_or_else(PoisonError::into_inner).retain(|(other, _)| *other != player);
    if !told_hidden_tabs(host, player) {
        NOT_TOLD.lock().unwrap_or_else(PoisonError::into_inner).push((player, 0));
    }
}
/// False: the player isn't in the world yet.
fn told_hidden_tabs(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    let tabs = server::hidden_tabs(host);
    match HIDDEN.get().map(|channel| channel.send(host, player, &HiddenTabs { tabs })) {
        Some(Err(PayloadSendError::StaleEpoch)) => false,
        Some(Err(error)) => {
            log::warn(format_args!("A player can't be told something: {error:?}"));
            true
        }
        _ => true,
    }
}

/// At the end of a level's tick: the recipes for a window that Horizon lets a mod change. With regions on, only the region that
/// holds a player can touch that window, and each region calls this for itself. Only that one knows the player's selected slot.
pub(crate) fn level_tick(host: &mut dyn ServerHost, level: LevelRef) {
    let mine = |player: PlayerRef| player.level(host) == Some(level) && player.selected_slot(host).is_some();
    let asked: Vec<_> = LEFT.lock().unwrap_or_else(PoisonError::into_inner).extract_if(.., |asked| mine(asked.player)).collect();
    for Asked { player, wants } in asked {
        if let Wants::Recipe { id, request } = wants {
            answer(player, id, crate::transfer::container::run(host, player, &request));
        }
    }
}

/// Once a tick of the server.
pub(crate) fn tick(host: &mut dyn ServerHost) {
    // Whoever left the server needs no answer.
    LEFT.lock().unwrap_or_else(PoisonError::into_inner).retain(|asked| host.player(asked.player.uuid()).is_some());
    let ready: Vec<_> = GIVEN.lock().unwrap_or_else(PoisonError::into_inner).extract_if(.., |given| given.name.is_some() || std::mem::replace(&mut given.waited, true)).collect();
    for Given { player, stack, name, .. } in ready {
        server::tell(host, player, &stack, name);
    }
    server::watch(host);
    for (player, tries) in std::mem::take(&mut *NOT_TOLD.lock().unwrap_or_else(PoisonError::into_inner)) {
        // Whoever left while joining is forgotten after a while.
        if !told_hidden_tabs(host, player) && tries < TRIES {
            NOT_TOLD.lock().unwrap_or_else(PoisonError::into_inner).push((player, tries + 1));
        }
    }
    for (player, id, moved) in std::mem::take(&mut *ANSWERS.lock().unwrap_or_else(PoisonError::into_inner)) {
        tell(host, player, RESULT.get(), &Transferred { id: VarInt(id), moved });
    }
}
fn tell<T: PayloadCodec + 'static>(host: &mut dyn ServerHost, player: PlayerRef, channel: Option<&ToClient<T>>, value: &T) {
    if let Some(Err(error)) = channel.map(|channel| channel.send(host, player, value)) {
        log::warn(format_args!("A player can't be told something: {error:?}"));
    }
}

pub(crate) fn register(registrar: &mut dyn Registrar) {
    let mut payloads = registrar.payload_handlers();
    let mut view = payloads.registrar("1").optional();
    view.play_to_server_typed::<AskTransfer>(PayloadId(TRANSFER.into()), |ask, cx| {
        let player = cx.player().map_err(|error| format!("{error:?}"))?;
        if ask.operations.iter().any(|op| op.count.0 < 1) {
            // As in Java: nobody's JEI sends this, so whoever does is thrown out.
            return Err("an operation that moves nothing".into());
        }
        let host = cx.server_host().map_err(|error| format!("{error:?}"))?;
        let watches = player.is_spectator(host) == Some(true); // they move nothing (B84), whatever their game sends
        match ask.request().filter(|_| !watches) {
            Some(request) => self::ask(player, Wants::Recipe { id: ask.id.0, request }),
            None => answer(player, ask.id.0, false),
        }
        Ok(())
    });
    let result = view.play_to_client_typed::<Transferred>(PayloadId(TRANSFER_RESULT.into()), |result, cx| {
        let host = cx.client_host().map_err(|error| format!("{error:?}"))?;
        if let Some(jei) = crate::jei::running() {
            let cx = crate::api::Context { host: &*host, jei: &jei };
            jei.transfers().complete(&cx, result.id.0, result.moved);
        }
        Ok(())
    });
    let _ = RESULT.set(result);

    view.play_to_server_typed::<AskPermission>(PayloadId(ASK_PERMISSION.into()), |_, cx| {
        let player = cx.player().map_err(|error| format!("{error:?}"))?;
        let host = cx.server_host().map_err(|error| format!("{error:?}"))?;
        let answer = Permission { allowed: server::may(host, player), who_may: server::who_may() };
        tell(host, player, MAY_CHEAT.get(), &answer);
        Ok(())
    });
    let told = view.play_to_client_typed::<Permission>(PayloadId(PERMISSION.into()), |answer, _| {
        *TOLD.lock().unwrap_or_else(PoisonError::into_inner) = Some((answer.allowed, answer.who_may));
        Ok(())
    });
    let _ = MAY_CHEAT.set(told);
    let hidden = view.play_to_client_typed::<HiddenTabs>(PayloadId(HIDDEN_TABS.into()), |hidden, _| {
        hides(hidden.tabs);
        Ok(())
    });
    let _ = HIDDEN.set(hidden);
    view.play_to_server_typed::<Give>(PayloadId(GIVE.into()), |give, cx| {
        cheat(cx, &give.stack, |host, player, stack| if give.on_mouse { ask(player, Wants::OnMouse(stack)) } else { server::give(host, player, stack) })
    });
    view.play_to_server_typed::<Hotbar>(PayloadId(HOTBAR.into()), |put, cx| {
        let slot = u32::try_from(put.slot.0).ok().filter(|slot| *slot < 9).ok_or("a slot that isn't in the hotbar")?;
        cheat(cx, &put.stack, |host, player, stack| server::set_hotbar(host, player, stack, slot))
    });
    view.play_to_server_typed::<Delete>(PayloadId(DELETE.into()), |delete, cx| cheat(cx, &delete.stack, |_, player, stack| ask(player, Wants::OffMouse(stack))));
}

/// Does something for a player who may cheat, and tells one who may not.
fn cheat(cx: &mut dyn IPayloadContext, stack: &str, does: impl FnOnce(&mut dyn ServerHost, PlayerRef, ItemStack)) -> Result<(), String> {
    let player = cx.player().map_err(|error| format!("{error:?}"))?;
    let host = cx.server_host().map_err(|error| format!("{error:?}"))?;
    // Java reads the message before it looks at who sent it.
    let stack = host.item_from_snbt(stack).ok_or("an item that isn't one")?;
    if server::may(host, player) {
        does(host, player, stack);
    } else {
        tell(host, player, MAY_CHEAT.get(), &Permission { allowed: false, who_may: server::who_may() });
    }
    Ok(())
}

/// `isJeiOnServer`.
pub(crate) fn jei_on_server(host: &dyn ClientHost) -> bool {
    host.has_channel(&PayloadId(TRANSFER.into()))
}

/// Asks the server to move the ingredients.
pub(crate) fn transfer(host: &dyn ClientHost, id: i32, request: &Request) {
    send(host, TRANSFER, &AskTransfer::new(id, request));
}

/// `CheatModeUtil`: asks whether the player may cheat.
pub(crate) fn ask_permission(host: &dyn ClientHost) {
    send(host, ASK_PERMISSION, &AskPermission {});
}
fn written(host: &dyn ClientHost, stack: &ItemStack) -> Option<String> {
    let text = host.item_to_snbt(stack);
    if text.is_none() {
        log::error(format_args!("An item can't be sent to the server"));
    }
    text
}
/// `PacketGiveItemStack`.
pub(crate) fn give(host: &dyn ClientHost, stack: &ItemStack, mode: GiveMode) {
    if let Some(stack) = written(host, stack) {
        send(host, GIVE, &Give { stack, on_mouse: mode == GiveMode::MousePickup });
    }
}
/// `PacketSetHotbarItemStack`.
pub(crate) fn set_hotbar(host: &dyn ClientHost, stack: &ItemStack, slot: i32) {
    if let Some(stack) = written(host, stack) {
        send(host, HOTBAR, &Hotbar { stack, slot: VarInt(slot) });
    }
}
/// `PacketDeletePlayerItem`: throws away what the player holds with the mouse.
pub(crate) fn delete(host: &dyn ClientHost, stack: &ItemStack) {
    if let Some(stack) = written(host, stack) {
        send(host, DELETE, &Delete { stack });
    }
}

fn send<T: PayloadCodec>(host: &dyn ClientHost, channel: &str, value: &T) {
    let sent = encode_payload(value, 32767).map_err(|error| format!("{error:?}")).and_then(|body| host.queue_payload_to_server(&PayloadId(channel.into()), PayloadBytes(body)).map_err(|error| format!("{error:?}")));
    if let Err(error) = sent {
        log::error(format_args!("{channel} can't be sent: {error}"));
    }
}

impl AskTransfer {
    fn new(id: i32, request: &Request) -> Self {
        let number = |number: u32| VarInt(i32::try_from(number).unwrap_or(i32::MAX));
        Self {
            operations: request.operations.iter().map(|op| Move { from: number(op.from), to: number(op.to), count: number(op.count) }).collect(),
            crafting: request.crafting.iter().copied().map(number).collect(),
            inventory: request.inventory.iter().copied().map(number).collect(),
            max: request.max,
            complete_sets: request.complete_sets,
            id: VarInt(id),
        }
    }
    /// None for what no JEI would send.
    fn request(&self) -> Option<Request> {
        if [self.operations.len(), self.crafting.len(), self.inventory.len()].iter().any(|&count| count > MOST_SLOTS) {
            return None;
        }
        let number = |number: &VarInt| u32::try_from(number.0).ok();
        Some(Request {
            operations: self.operations.iter().map(|op| Some(Operation { from: number(&op.from)?, to: number(&op.to)?, count: number(&op.count)? })).collect::<Option<_>>()?,
            crafting: self.crafting.iter().map(number).collect::<Option<_>>()?,
            inventory: self.inventory.iter().map(number).collect::<Option<_>>()?,
            max: self.max,
            complete_sets: self.complete_sets,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::decode_payload;

    #[test]
    fn a_request_arrives_as_it_was_sent() {
        let request = Request { operations: vec![Operation { from: 10, to: 1, count: 3 }], crafting: vec![1, 2], inventory: vec![10, 300], max: true, complete_sets: false };
        let body = encode_payload(&AskTransfer::new(7, &request), 32767).unwrap();
        let read: AskTransfer = decode_payload(&body).unwrap();
        assert_eq!((read.id.0, read.request()), (7, Some(request)));
    }
    #[test]
    fn numbers_below_zero_are_refused() {
        let ask = AskTransfer { crafting: vec![VarInt(-1)], ..AskTransfer::new(1, &Request::default()) };
        assert_eq!(ask.request(), None);
    }
}
