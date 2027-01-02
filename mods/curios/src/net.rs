//! What the server and a player's own game tell each other: `common/network`.
use std::sync::{Arc, OnceLock};

use mod_api::{
    Compound, EntityRef, ItemStack, PayloadCodec, PayloadDecodeError, PayloadId, PayloadReader, PayloadWriter, PlayerRef, Registrar,
    ServerHost, Tag, ToClient, ToServer, payload_schema_leaf,
};

use crate::inventory::{self, Stack};
use crate::settings::Limits;
use crate::slots::{DropRule, Side, SlotType, Slots};
use crate::{ID, client, view};

/// Saved data in a message.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved(pub Compound);

fn write_text(text: &[u16], out: &mut PayloadWriter) {
    text.to_vec().encode(out);
}

fn write_tag(tag: &Tag, out: &mut PayloadWriter) {
    tag.id().encode(out);
    match tag {
        Tag::End => {}
        Tag::Byte(value) => value.encode(out),
        Tag::Short(value) => value.encode(out),
        Tag::Int(value) => value.encode(out),
        Tag::Long(value) => value.encode(out),
        Tag::Float(bits) => (*bits as i32).encode(out),
        Tag::Double(bits) => (*bits as i64).encode(out),
        Tag::ByteArray(bytes) => bytes.encode(out),
        Tag::String(text) => write_text(&text.0, out),
        Tag::IntArray(values) => values.encode(out),
        Tag::LongArray(values) => values.encode(out),
        Tag::List(tags) => {
            (tags.len() as i32).encode(out);
            out.nested(|out| tags.iter().for_each(|tag| write_tag(tag, out)));
        }
        Tag::Compound(entries) => out.nested(|out| write_entries(entries, out)),
    }
}

fn write_entries(entries: &Compound, out: &mut PayloadWriter) {
    (entries.len() as i32).encode(out);
    for (name, tag) in entries {
        write_text(&name.0, out);
        write_tag(tag, out);
    }
}

/// How many follow. Each takes a byte at least, so no more than are left.
fn count(input: &mut PayloadReader<'_>) -> Result<i32, PayloadDecodeError> {
    let length = i32::decode(input)?;
    if length < 0 {
        return Err(PayloadDecodeError::NegativeLength { length });
    }
    if length as usize > input.remaining() {
        return Err(PayloadDecodeError::LengthOverLimit { length: length as u32, limit: input.remaining() as u32 });
    }
    Ok(length)
}

fn read_text(input: &mut PayloadReader<'_>) -> Result<String, PayloadDecodeError> {
    Ok(String::from_utf16_lossy(&Vec::decode(input)?))
}

fn read_tag(input: &mut PayloadReader<'_>) -> Result<Tag, PayloadDecodeError> {
    Ok(match u8::decode(input)? {
        1 => Tag::Byte(i8::decode(input)?),
        2 => Tag::Short(i16::decode(input)?),
        3 => Tag::Int(i32::decode(input)?),
        4 => Tag::Long(i64::decode(input)?),
        5 => Tag::Float(i32::decode(input)? as u32),
        6 => Tag::Double(i64::decode(input)? as u64),
        7 => Tag::ByteArray(Vec::decode(input)?),
        8 => Tag::String(read_text(input)?.as_str().into()),
        9 => {
            let count = count(input)?;
            input.nested(|input| (0..count).map(|_| read_tag(input)).collect::<Result<_, _>>().map(Tag::List))?
        }
        10 => Tag::Compound(input.nested(read_entries)?),
        11 => Tag::IntArray(Vec::decode(input)?),
        12 => Tag::LongArray(Vec::decode(input)?),
        _ => Tag::End,
    })
}

fn read_entries(input: &mut PayloadReader<'_>) -> Result<Compound, PayloadDecodeError> {
    let count = count(input)?;
    (0..count).map(|_| Ok((read_text(input)?.as_str().into(), read_tag(input)?))).collect()
}

impl PayloadCodec for Saved {
    fn encode(&self, out: &mut PayloadWriter) {
        write_entries(&self.0, out);
    }
    fn decode(input: &mut PayloadReader<'_>) -> Result<Self, PayloadDecodeError> {
        read_entries(input).map(Self)
    }
    fn schema(_: &mut Vec<std::any::TypeId>) -> u64 {
        payload_schema_leaf("curios:saved/1")
    }
}

/// A stack, or none.
pub fn pack(stack: Option<&ItemStack>) -> Saved {
    Saved(stack.and_then(inventory::stack_to_nbt).unwrap_or_default())
}

pub fn unpack(saved: &Saved) -> Stack {
    if saved.0.is_empty() { None } else { inventory::stack_from_nbt(&saved.0) }
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct SlotEntry {
    id: String,
    order: i32,
    size: i32,
    native_gui: bool,
    cosmetic: bool,
    icon: String,
    drop_rule: DropRule,
    render_toggle: bool,
    validators: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct EntityEntry {
    kind: String,
    slots: Vec<String>,
}

/// `SPacketSyncData`: every kind of slot, and who has it.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct AllSlots {
    slots: Vec<SlotEntry>,
    entities: Vec<EntityEntry>,
}

impl AllSlots {
    pub fn of(slots: &Slots) -> Self {
        let entry = |slot: &Arc<SlotType>| SlotEntry {
            id: slot.id.clone(),
            order: slot.order,
            size: slot.size,
            native_gui: slot.native_gui,
            cosmetic: slot.cosmetic,
            icon: slot.icon.clone(),
            drop_rule: slot.drop_rule,
            render_toggle: slot.render_toggle,
            validators: slot.validators.iter().cloned().collect(),
        };
        let entities = slots.entities.iter();
        Self {
            slots: slots.types.values().map(entry).collect(),
            entities: entities.map(|(kind, ids)| EntityEntry { kind: kind.clone(), slots: ids.iter().cloned().collect() }).collect(),
        }
    }

    pub fn slots(self) -> Slots {
        let slot = |entry: SlotEntry| {
            let slot = SlotType {
                id: entry.id,
                order: entry.order,
                size: entry.size,
                native_gui: entry.native_gui,
                cosmetic: entry.cosmetic,
                icon: entry.icon,
                drop_rule: entry.drop_rule,
                render_toggle: entry.render_toggle,
                validators: entry.validators.into_iter().collect(),
                entities: Default::default(),
            };
            (slot.id.clone(), Arc::new(slot))
        };
        Slots {
            types: self.slots.into_iter().map(slot).collect(),
            entities: self.entities.into_iter().map(|entry| (entry.kind, entry.slots.into_iter().collect())).collect(),
            ..Slots::default()
        }
    }
}

/// Everything an entity wears (`SPacketSyncCurios`), or only the slots that became more or fewer (`SPacketSyncModifiers`).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Wears {
    pub entity: i32,
    pub whole: bool,
    pub worn: Saved,
}

/// `SPacketSyncStack`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct OneStack {
    pub entity: i32,
    pub id: String,
    pub index: i32,
    pub stack: Saved,
    pub cosmetic: bool,
    pub data: Saved,
}

/// `SPacketSyncRender` and `SPacketSyncActiveState`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct OneState {
    pub entity: i32,
    pub id: String,
    pub index: i32,
    pub drawn: bool,
    pub value: bool,
}

/// `SPacketBreak`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Broke {
    pub silent: bool,
    pub entity: i32,
    pub id: String,
    pub index: i32,
}

/// `CPacketToggleRender`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct ToggleRender {
    pub id: String,
    pub index: i32,
}

/// Everything a player does with the window: `CPacketOpenCurios`, `CPacketOpenVanilla`, `CPacketPage`,
/// `CPacketToggleCosmetics` and `CPacketDestroy`.
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub enum Window {
    /// With what is held: a creative player's own game decides that.
    Open(Saved),
    Close(Saved),
    NextPage,
    PreviousPage,
    ToggleCosmetics,
    DestroyAll,
}

/// `SPacketPage`, and whether the window is the one with the extra slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PayloadCodec)]
pub struct Shows {
    pub open: bool,
    /// It opens now. Without this a page that comes after the player closed it would open it again.
    pub opens: bool,
    pub page: i32,
    pub cosmetics: bool,
}

pub struct Tokens {
    limits: ToClient<Limits>,
    slots: ToClient<AllSlots>,
    wears: ToClient<Wears>,
    stack: ToClient<OneStack>,
    state: ToClient<OneState>,
    broke: ToClient<Broke>,
    shows: ToClient<Shows>,
    pub toggle: ToServer<ToggleRender>,
    pub window: ToServer<Window>,
}

static TOKENS: OnceLock<Tokens> = OnceLock::new();

pub fn tokens() -> Option<&'static Tokens> {
    TOKENS.get()
}

pub fn register(registrar: &mut dyn Registrar) {
    let id = |name: &str| PayloadId(format!("{ID}:{name}"));
    let mut payloads = registrar.payload_handlers();
    let mut view = payloads.registrar("1");
    let tokens = Tokens {
        limits: view.play_to_client_typed::<Limits>(id("limits"), |limits, _| {
            crate::settings::told(Some(limits));
            Ok(())
        }),
        slots: view.play_to_client_typed::<AllSlots>(id("sync_data"), |all, _| {
            crate::slots::set(Side::Client, all.slots());
            Ok(())
        }),
        wears: view.play_to_client_typed::<Wears>(id("sync_curios"), |wears, _| {
            client::wears(wears);
            Ok(())
        }),
        stack: view.play_to_client_typed::<OneStack>(id("sync_stack"), |stack, _| {
            client::stack(stack);
            Ok(())
        }),
        state: view.play_to_client_typed::<OneState>(id("sync_state"), |state, _| {
            client::state(state);
            Ok(())
        }),
        broke: view.play_to_client_typed::<Broke>(id("break"), |broke, cx| {
            client::broke(cx.client_host().map_err(|e| format!("{e:?}"))?, &broke);
            Ok(())
        }),
        shows: view.play_to_client_typed::<Shows>(id("server_page"), |shows, _| {
            client::shows(shows);
            Ok(())
        }),
        toggle: view.play_to_server_typed::<ToggleRender>(id("toggle_render"), |toggle, cx| {
            let player = cx.player().map_err(|e| format!("{e:?}"))?;
            view::toggle_render(cx.server_host().map_err(|e| format!("{e:?}"))?, player, &toggle);
            Ok(())
        }),
        window: view.play_to_server_typed::<Window>(id("window"), |what, cx| {
            let player = cx.player().map_err(|e| format!("{e:?}"))?;
            view::asked(cx.server_host().map_err(|e| format!("{e:?}"))?, player, &what);
            Ok(())
        }),
    };
    let _ = TOKENS.set(tokens);
}

/// A player who left between two lines isn't there to be told.
fn to<T: PayloadCodec>(host: &mut dyn ServerHost, player: PlayerRef, token: &ToClient<T>, value: &T) {
    if let Err(refusal) = token.send(host, player, value) {
        log::debug!("{ID}: a player wasn't told: {refusal:?}");
    }
}

/// `sendToPlayersTrackingEntityAndSelf`.
fn to_all<T: PayloadCodec>(host: &mut dyn ServerHost, wearer: EntityRef, own: Option<PlayerRef>, token: &ToClient<T>, value: &T) {
    if let Err(refusal) = token.send_tracking_entity(host, wearer, value) {
        log::debug!("{ID}: the players around weren't told: {refusal:?}");
    }
    if let Some(player) = own {
        to(host, player, token, value);
    }
}

pub fn send_limits(host: &mut dyn ServerHost, player: PlayerRef, limits: Limits) {
    if let Some(tokens) = tokens() {
        to(host, player, &tokens.limits, &limits);
    }
}

pub fn send_limits_to_all(host: &mut dyn ServerHost, limits: Limits) {
    if let Some(tokens) = tokens()
        && let Err(refusal) = tokens.limits.send_to_all(host, &limits)
    {
        log::debug!("{ID}: the players weren't told the settings: {refusal:?}");
    }
}

pub fn send_slots(host: &mut dyn ServerHost, player: PlayerRef, slots: &Slots) {
    if let Some(tokens) = tokens() {
        to(host, player, &tokens.slots, &AllSlots::of(slots));
    }
}

pub fn send_worn(host: &mut dyn ServerHost, player: PlayerRef, wears: &Wears) {
    if let Some(tokens) = tokens() {
        to(host, player, &tokens.wears, wears);
    }
}

pub fn send_worn_to_all(host: &mut dyn ServerHost, wearer: EntityRef, own: Option<PlayerRef>, wears: &Wears) {
    if let Some(tokens) = tokens() {
        to_all(host, wearer, own, &tokens.wears, wears);
    }
}

pub fn send_stack(host: &mut dyn ServerHost, wearer: EntityRef, own: Option<PlayerRef>, stack: &OneStack) {
    if let Some(tokens) = tokens() {
        to_all(host, wearer, own, &tokens.stack, stack);
    }
}

pub fn send_state(host: &mut dyn ServerHost, wearer: EntityRef, own: Option<PlayerRef>, state: &OneState) {
    if let Some(tokens) = tokens() {
        to_all(host, wearer, own, &tokens.state, state);
    }
}

pub fn send_broke(host: &mut dyn ServerHost, wearer: EntityRef, own: Option<PlayerRef>, broke: &Broke) {
    if let Some(tokens) = tokens() {
        to_all(host, wearer, own, &tokens.broke, broke);
    }
}

pub fn send_shows(host: &mut dyn ServerHost, player: PlayerRef, shows: Shows) {
    if let Some(tokens) = tokens() {
        to(host, player, &tokens.shows, &shows);
    }
}

#[cfg(test)]
#[path = "net_tests.rs"]
mod tests;
